//! Storage and event policy. The index only describes files created by this app;
//! we never walk, import, rename, or delete the user's existing screenshot library.
use chrono::{DateTime, Local};
use image::{ImageFormat, ImageReader, Limits};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}
fn corrupt(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
const INDEX: &str = ".nexus-index";
pub const MAX_BYTES: usize = 96 * 1024 * 1024;
const MAX_PIXELS: u64 = 40_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capture {
    pub path: PathBuf,
    pub app: String,
    pub created_at: SystemTime,
    pub width: u32,
    pub height: u32,
    key: String,
}
#[derive(Serialize, Deserialize)]
struct Entry {
    app: String,
    basename: String,
    time_ms: u64,
    width: u32,
    height: u32,
}

#[derive(Default, Debug)]
pub struct CaptureMonitor {
    active: bool,
    last: u32,
}
impl CaptureMonitor {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn set_active(&mut self, on: bool, current: u32) {
        self.last = current;
        self.active = on;
    }
    pub fn active(&self) -> bool {
        self.active
    }
    pub fn pending(&self, current: u32) -> bool {
        self.active && current != 0 && current != self.last
    }
    pub fn ack(&mut self, current: u32) {
        self.last = current;
    }
}
fn reserved(s: &str) -> bool {
    let base = s
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$" | "CONIN$" | "CONOUT$"
    ) || ["LPT", "COM"].iter().any(|p| {
        base.strip_prefix(p).is_some_and(|n| {
            matches!(
                n,
                "0" | "1"
                    | "2"
                    | "3"
                    | "4"
                    | "5"
                    | "6"
                    | "7"
                    | "8"
                    | "9"
                    | "\u{00b9}"
                    | "\u{00b2}"
                    | "\u{00b3}"
            )
        })
    })
}
fn safe_name(s: &str) -> bool {
    !s.is_empty()
        && s.encode_utf16().count() <= 120
        && !s.starts_with('.')
        && s.trim() == s
        && !s.ends_with('.')
        && !reserved(s)
        && s.chars()
            .all(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(c))
}
fn app_label(s: &str) -> String {
    let t: String = s
        .chars()
        .take(40)
        .map(|c| {
            if c.is_alphanumeric() || " _-.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let t = t.trim_matches(|c: char| c.is_whitespace() || c == '.');
    if safe_name(t) {
        t.to_owned()
    } else {
        "Unknown app".into()
    }
}
fn reject_link(path: &Path) -> io::Result<fs::Metadata> {
    let m = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    let link = {
        use std::os::windows::fs::MetadataExt;
        m.file_type().is_symlink() || m.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let link = m.file_type().is_symlink();
    if link {
        return Err(invalid(
            "The capture location must not be a link or junction.",
        ));
    }
    Ok(m)
}
fn checked_dir(path: &Path) -> io::Result<()> {
    if !reject_link(path)?.is_dir() {
        return Err(invalid("Expected a capture directory."));
    }
    Ok(())
}
fn ensure_dir(path: &Path) -> io::Result<()> {
    match fs::create_dir(path) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    };
    checked_dir(path)
}

pub(crate) struct Validated<'a> {
    pub bytes: &'a [u8],
    pub width: u32,
    pub height: u32,
    pub fingerprint: Option<u64>,
}
pub(crate) fn validate(data: &[u8], compare_pixels: bool) -> io::Result<Validated<'_>> {
    if data.len() > MAX_BYTES
        || data.len() < 45
        || !data.starts_with(b"\x89PNG\r\n\x1a\n")
        || &data[12..16] != b"IHDR"
        || !data.ends_with(b"\x00\x00\x00\x00IEND\xaeB\x60\x82")
    {
        return Err(corrupt("Not a complete supported PNG image."));
    }
    let w = u32::from_be_bytes(data[16..20].try_into().unwrap());
    let h = u32::from_be_bytes(data[20..24].try_into().unwrap());
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(invalid("Image exceeds the capture size limit."));
    }
    let mut reader = ImageReader::with_format(Cursor::new(data), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let img = reader
        .decode()
        .map_err(|_| corrupt("Couldn't decode that PNG."))?;
    let fingerprint = compare_pixels.then(|| {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hsh = DefaultHasher::new();
        w.hash(&mut hsh);
        h.hash(&mut hsh);
        img.into_rgba8().as_raw().hash(&mut hsh);
        hsh.finish()
    });
    Ok(Validated {
        bytes: data,
        width: w,
        height: h,
        fingerprint,
    })
}

#[cfg(windows)]
fn publish(from: &Path, to: &Path, replace: bool) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }
    let from: Vec<u16> = from.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = to.as_os_str().encode_wide().chain(Some(0)).collect();
    // Same-volume atomic move. Never replace a real image. Replacement is only for
    // one of our UUID-named internal index records after an explicit rename.
    let ok = unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 8 | u32::from(replace)) };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
#[cfg(not(windows))]
fn publish(from: &Path, to: &Path, replace: bool) -> io::Result<()> {
    if replace {
        fs::rename(from, to)
    } else {
        fs::hard_link(from, to)?;
        fs::remove_file(from)
    }
}
fn store_atomic(dest: &Path, bytes: &[u8], replace: bool) -> io::Result<()> {
    let parent = dest
        .parent()
        .ok_or_else(|| invalid("Missing destination."))?;
    let tmp = parent.join(format!(".nexus-{}.part", Uuid::new_v4()));
    let mut f = OpenOptions::new().create_new(true).write(true).open(&tmp)?;
    let written = f.write_all(bytes).and_then(|_| f.sync_data());
    drop(f);
    let result = written.and_then(|_| publish(&tmp, dest, replace));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}
#[derive(Clone)]
pub struct Vault {
    root: PathBuf,
}
impl Vault {
    pub fn new(root_dir: PathBuf) -> io::Result<Self> {
        if !root_dir.is_absolute() {
            return Err(invalid("Choose an absolute capture folder."));
        }
        if root_dir
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(invalid("Capture folder cannot traverse its parent."));
        }
        Ok(Self { root: root_dir })
    }
    pub fn root_dir(&self) -> &Path {
        &self.root
    }
    pub fn ensure_root(&self) -> io::Result<()> {
        let p = self
            .root
            .parent()
            .ok_or_else(|| invalid("Missing parent folder."))?;
        fs::create_dir_all(p)?;
        ensure_dir(&self.root)
    }
    fn meta_path(&self, key: &str) -> io::Result<PathBuf> {
        if Uuid::parse_str(key).is_err() {
            return Err(invalid("Invalid capture identifier."));
        }
        Ok(self.root.join(INDEX).join(format!("{key}.json")))
    }
    fn resolve(&self, key: &str) -> io::Result<Capture> {
        checked_dir(&self.root)?;
        checked_dir(&self.root.join(INDEX))?;
        let p = self.meta_path(key)?;
        let m = reject_link(&p)?;
        if !m.is_file() || m.len() > 8192 {
            return Err(corrupt("Invalid capture entry."));
        }
        let e: Entry = serde_json::from_reader(File::open(p)?.take(8192))
            .map_err(|_| corrupt("Unreadable capture entry."))?;
        if !safe_name(&e.app) || !safe_name(&e.basename) || !e.basename.ends_with(".png") {
            return Err(corrupt("Invalid filename in capture entry."));
        }
        let group = self.root.join(&e.app);
        checked_dir(&group)?;
        let path = group.join(&e.basename);
        if !reject_link(&path)?.is_file() {
            return Err(invalid("Not a capture file."));
        }
        let created_at = UNIX_EPOCH
            .checked_add(Duration::from_millis(e.time_ms))
            .ok_or_else(|| corrupt("Invalid capture date."))?;
        Ok(Capture {
            key: key.to_string(),
            path,
            app: e.app,
            width: e.width,
            height: e.height,
            created_at,
        })
    }
    fn put(&self, c: &Capture, replace: bool) -> io::Result<()> {
        let time_ms = c
            .created_at
            .duration_since(UNIX_EPOCH)
            .map_err(|_| invalid("Invalid clock."))?
            .as_millis() as u64;
        let e = Entry {
            time_ms,
            app: c.app.clone(),
            basename: c
                .path
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or_else(|| invalid("Invalid filename."))?
                .into(),
            width: c.width,
            height: c.height,
        };
        let bytes = serde_json::to_vec(&e).map_err(io::Error::other)?;
        store_atomic(&self.meta_path(&c.key)?, &bytes, replace)
    }
    pub fn save_png(&self, png: &[u8], app: &str) -> io::Result<Capture> {
        self.save_validated(validate(png, false)?, app)
    }
    pub(crate) fn save_validated(&self, checked: Validated<'_>, app: &str) -> io::Result<Capture> {
        let Validated {
            bytes: png,
            width,
            height,
            ..
        } = checked;
        self.ensure_root()?;
        ensure_dir(&self.root.join(INDEX))?;
        let app = app_label(app);
        let group = self.root.join(&app);
        ensure_dir(&group)?;
        let key = Uuid::new_v4().to_string();
        let now = SystemTime::now();
        let name = format!(
            "Capture {} {}.png",
            DateTime::<Local>::from(now).format("%Y-%m-%d %H.%M.%S"),
            &key[..8]
        );
        let path = group.join(name);
        store_atomic(&path, png, false)?;
        let c = Capture {
            path,
            app,
            created_at: now,
            width,
            height,
            key,
        };
        // If index metadata cannot be saved, keep the user's capture on disk.
        self.put(&c, false)?;
        Ok(c)
    }
    pub fn records(&self) -> io::Result<Vec<Capture>> {
        let idx = self.root.join(INDEX);
        if let Err(e) = checked_dir(&self.root).and_then(|_| checked_dir(&idx)) {
            if e.kind() == io::ErrorKind::NotFound {
                return Ok(vec![]);
            }
            return Err(e);
        }
        let mut found = Vec::new();
        for entry in fs::read_dir(idx)? {
            let p = entry?.path();
            if p.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Some(key) = p.file_stem().and_then(|s| s.to_str()) {
                if let Ok(c) = self.resolve(key) {
                    found.push(c);
                }
            }
        }
        found.sort_unstable_by(|a, b| b.created_at.cmp(&a.created_at).then(b.key.cmp(&a.key)));
        Ok(found)
    }
    pub fn verify(&self, record: &Capture) -> io::Result<Capture> {
        let actual = self.resolve(&record.key)?;
        if actual.path != record.path {
            return Err(invalid("The capture has moved. Refresh the library."));
        }
        Ok(actual)
    }
    pub fn rename(&self, record: &Capture, stem: &str) -> io::Result<Capture> {
        if !safe_name(stem) || !safe_name(&format!("{stem}.png")) {
            return Err(invalid(
                "Use a normal Windows filename without paths or reserved characters.",
            ));
        }
        let mut c = self.verify(record)?;
        let old = c.path.clone();
        let new = old.with_file_name(format!("{stem}.png"));
        if old == new {
            return Ok(c);
        }
        publish(&old, &new, false)?;
        c.path = new;
        if let Err(e) = self.put(&c, true) {
            let _ = publish(&c.path, &old, false);
            return Err(e);
        }
        Ok(c)
    }
}

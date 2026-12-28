//! Opt-in, read-only import of *new* PNGs in the Windows Screenshots folder.
//! Recreate this watcher when capture resumes; construction and folder
//! reappearance baseline existing names without opening any of those files.
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    time::SystemTime,
};

const MAX_NAMES: usize = 10_000;
const MAX_READ: u64 = 96 * 1024 * 1024;
const MAX_ATTEMPTS_PER_POLL: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: SystemTime,
}
impl Stamp {
    fn from(m: &fs::Metadata) -> io::Result<Self> {
        Ok(Self {
            len: m.len(),
            modified: m.modified()?,
        })
    }
}
#[derive(Clone, Copy)]
enum Entry {
    Done,
    Pending(Stamp),
    Rejected(Stamp),
}
#[derive(PartialEq, Eq)]
struct Folder {
    real: PathBuf,
    birth: Option<SystemTime>,
}

fn refused(m: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, m)
}
fn is_link(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        m.file_type().is_symlink()
    }
}

fn folder_info(folder: &Path) -> io::Result<Option<Folder>> {
    // Explicitly refuse symlinks/junctions at any level, including a later
    // replacement of the originally selected local directory.
    for a in folder.ancestors() {
        let m = match fs::symlink_metadata(a) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        if is_link(&m) || !m.is_dir() {
            return Err(refused(
                "Screenshot source must be a real local folder, not a link",
            ));
        }
    }
    let meta = fs::symlink_metadata(folder)?;
    Ok(Some(Folder {
        real: fs::canonicalize(folder)?,
        birth: meta.created().ok(),
    }))
}

#[cfg(windows)]
fn check_local(folder: &Path) -> io::Result<()> {
    use std::path::{Component, Prefix};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    let Some(Component::Prefix(prefix)) = folder.components().next() else {
        return Err(refused("Expected a local Windows drive"));
    };
    let letter = match prefix.kind() {
        Prefix::Disk(l) | Prefix::VerbatimDisk(l) => l,
        _ => {
            return Err(refused(
                "Network and device screenshot paths are not watched",
            ))
        }
    };
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    if matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 0 | 1 | 4) {
        return Err(refused("Network or unavailable drives are not watched"));
    }
    Ok(())
}
/// Validate the *open file handle*, not just the previously listed path.
#[cfg(windows)]
fn inside(f: &File, real_folder: &Path, _: &Path) -> io::Result<bool> {
    use std::os::windows::{ffi::OsStringExt, io::AsRawHandle};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFinalPathNameByHandleW(
            h: *mut std::ffi::c_void,
            out: *mut u16,
            len: u32,
            flags: u32,
        ) -> u32;
    }
    let mut s = vec![0u16; 32768];
    let n =
        unsafe { GetFinalPathNameByHandleW(f.as_raw_handle(), s.as_mut_ptr(), s.len() as u32, 0) };
    if n == 0 {
        return Err(io::Error::last_os_error());
    }
    if n as usize >= s.len() {
        return Err(refused("Screenshot source path is too long"));
    }
    Ok(PathBuf::from(OsString::from_wide(&s[..n as usize])).parent() == Some(real_folder))
}
#[cfg(not(windows))]
fn inside(_: &File, real_folder: &Path, path: &Path) -> io::Result<bool> {
    Ok(fs::canonicalize(path)?.parent() == Some(real_folder))
}

pub struct FileSource {
    folder: PathBuf,
    identity: Option<Folder>,
    entries: BTreeMap<OsString, Entry>,
    cursor: Option<OsString>,
}
impl FileSource {
    pub fn new(folder: PathBuf) -> io::Result<Self> {
        if !folder.is_absolute()
            || folder
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(refused("Select an absolute screenshot folder"));
        }
        #[cfg(windows)]
        check_local(&folder)?;
        let mut src = Self {
            folder,
            identity: None,
            entries: BTreeMap::new(),
            cursor: None,
        };
        src.advance()?; // first pass is baseline-only
        Ok(src)
    }
    pub fn poll(&mut self) -> io::Result<Option<Vec<u8>>> {
        let result = self.advance();
        if result.is_err() {
            // An unreadable or partly enumerated folder must re-baseline.
            self.identity = None;
            self.entries.clear();
            self.cursor = None;
        }
        result
    }
    fn advance(&mut self) -> io::Result<Option<Vec<u8>>> {
        let Some(id) = folder_info(&self.folder)? else {
            self.identity = None;
            self.entries.clear();
            self.cursor = None;
            return Ok(None);
        };
        let mut names = BTreeSet::new();
        for entry in fs::read_dir(&self.folder)? {
            let name = entry?.file_name();
            if Path::new(&name)
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("png"))
            {
                names.insert(name);
                if names.len() > MAX_NAMES {
                    return Err(refused(
                        "Too many PNGs to watch safely; select a smaller screenshots folder",
                    ));
                }
            }
        }
        if self.identity.as_ref() != Some(&id) {
            self.entries = names.into_iter().map(|n| (n, Entry::Done)).collect();
            self.identity = Some(id);
            self.cursor = None;
            return Ok(None);
        }
        self.entries.retain(|n, _| names.contains(n));
        let mut ready = Vec::new();
        for n in names {
            if matches!(self.entries.get(&n), Some(Entry::Done)) {
                continue;
            }
            let p = self.folder.join(&n);
            let Ok(m) = fs::symlink_metadata(&p) else {
                continue;
            };
            if is_link(&m) || !m.is_file() {
                self.entries.insert(n, Entry::Done);
                continue;
            }
            let stamp = Stamp::from(&m)?;
            if stamp.len == 0 || stamp.len > MAX_READ {
                self.entries.insert(n, Entry::Rejected(stamp));
                continue;
            }
            match self.entries.get(&n) {
                Some(Entry::Pending(prev)) if *prev == stamp => ready.push((n, stamp)),
                Some(Entry::Rejected(prev)) if *prev == stamp => {}
                _ => {
                    self.entries.insert(n, Entry::Pending(stamp));
                }
            }
        }
        if let Some(cursor) = &self.cursor {
            let offset = ready.partition_point(|(n, _)| n <= cursor);
            ready.rotate_left(offset);
        }
        for (n, stamp) in ready.into_iter().take(MAX_ATTEMPTS_PER_POLL) {
            self.cursor = Some(n.clone());
            let p = self.folder.join(&n);
            match read_stable(&p, &id.real, stamp) {
                Ok(Some(png)) => {
                    self.entries.insert(n, Entry::Done);
                    return Ok(Some(png));
                }
                Ok(None) => {} // removed/changing or currently in use: try on a later tick
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput
                    ) =>
                {
                    self.entries.insert(n, Entry::Rejected(stamp));
                }
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }
}
fn read_stable(path: &Path, root: &Path, stamp: Stamp) -> io::Result<Option<Vec<u8>>> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // No following reparse points. Refuse writers/renames for this bounded read.
        opts.custom_flags(0x0020_0000).share_mode(1);
    }
    let f = match opts.open(path) {
        Ok(f) => f,
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
            ) || matches!(e.raw_os_error(), Some(32 | 33)) =>
        {
            return Ok(None)
        }
        Err(e) => return Err(e),
    };
    let m = f.metadata()?;
    if !m.is_file() || is_link(&m) || !inside(&f, root, path)? {
        return Err(refused("Screenshot path changed"));
    }
    if Stamp::from(&m)? != stamp || stamp.len > MAX_READ {
        return Ok(None);
    }
    let mut raw = Vec::with_capacity(stamp.len as usize);
    (&f).take(stamp.len + 1).read_to_end(&mut raw)?;
    if raw.len() as u64 != stamp.len || Stamp::from(&f.metadata()?)? != stamp {
        return Ok(None);
    }
    // Re-encode validated pixels to avoid saving private PNG comments and to
    // normalize clipboard / screenshot-file representations for deduplication.
    crate::native::normalize_png(&raw).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct FolderFixture(PathBuf);
    impl FolderFixture {
        fn create() -> Self {
            let path = std::env::temp_dir().join(format!(
                "nexus-filewatch-{}-{}",
                std::process::id(),
                uuid::Uuid::new_v4()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for FolderFixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn sample() -> Vec<u8> {
        use image::{codecs::png::PngEncoder, ImageEncoder};
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(&[23, 95, 187], 1, 1, image::ExtendedColorType::Rgb8)
            .unwrap();
        png
    }
    #[test]
    fn folder_source_preserves_baseline_and_partial_original() {
        let d = FolderFixture::create();
        let png = sample();
        let old = d.0.join("historical.png");
        fs::write(&old, &png).unwrap();
        let mut w = FileSource::new(d.0.clone()).unwrap();
        let new = d.0.join("Fresh.PNG");
        fs::write(&new, &png[..16]).unwrap();
        assert!(w.poll().unwrap().is_none());
        assert!(w.poll().unwrap().is_none());
        fs::write(&new, &png).unwrap();
        assert!(w.poll().unwrap().is_none());
        let got = w.poll().unwrap().unwrap();
        assert_eq!(
            image::load_from_memory(&got).unwrap().into_rgb8().as_raw(),
            &[23, 95, 187]
        );
        assert!(w.poll().unwrap().is_none());
        assert_eq!(fs::read(old).unwrap(), png);
        assert_eq!(fs::read(new).unwrap(), png);
    }
    #[test]
    fn folder_appearing_or_rearming_never_backfills() {
        let d = FolderFixture::create();
        let path = d.0.join("Screenshots");
        let png = sample();
        let mut w = FileSource::new(path.clone()).unwrap();
        assert!(w.poll().unwrap().is_none());
        fs::create_dir(&path).unwrap();
        fs::write(path.join("old.png"), &png).unwrap();
        assert!(w.poll().unwrap().is_none());
        assert!(w.poll().unwrap().is_none());
        fs::create_dir(path.join("nested")).unwrap();
        fs::write(path.join("nested/deep.png"), &png).unwrap();
        fs::write(path.join("ignore.txt"), &png).unwrap();
        assert!(w.poll().unwrap().is_none());
        assert!(w.poll().unwrap().is_none());
        drop(w);
        fs::write(path.join("paused.png"), &png).unwrap();
        let mut w = FileSource::new(path.clone()).unwrap();
        assert!(w.poll().unwrap().is_none());
        assert!(w.poll().unwrap().is_none());
        fs::rename(&path, d.0.join("away")).unwrap();
        assert!(w.poll().unwrap().is_none());
        fs::create_dir(&path).unwrap();
        fs::write(path.join("back.png"), &png).unwrap();
        assert!(w.poll().unwrap().is_none());
        assert!(w.poll().unwrap().is_none());
    }
}

//! Image-only clipboard adapter for Windows. No screenshot APIs, keyboard hooks,
//! clipboard writes, window titles, or process command lines are used here.
//! Construct once on the capture worker; the controller handles opt-in,
//! sequence baselines, pause/resume, and disk deduplication.

use image::{
    codecs::{
        bmp::BmpDecoder,
        png::{CompressionType, FilterType, PngEncoder},
    },
    DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits,
};
use std::io::{self, Cursor, Write};

const MAX_BYTES: usize = 160 * 1024 * 1024;
const MAX_PIXELS: u64 = 36_000_000; // Includes an 8K display.
const MAX_EDGE: u32 = 32_768;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Format {
    Png,
    Dib,
}

const CF_DIB: u32 = 8;
const CF_DIBV5: u32 = 17;

// Match only whitelisted image formats. The sole non-image payload ever read
// is the privacy metadata flag; no text or file lists are requested.
fn choose_format(
    png: u32,
    exclude: u32,
    history: u32,
    mut has: impl FnMut(u32) -> bool,
    history_allowed: impl FnOnce(u32) -> bool,
) -> Option<(u32, Format)> {
    if has(exclude) {
        return None;
    }
    let best = [
        (png, Format::Png),
        (CF_DIBV5, Format::Dib),
        (CF_DIB, Format::Dib),
    ]
    .into_iter()
    .find(|(id, _)| has(*id))?;
    if has(history) && !history_allowed(history) {
        return None;
    }
    Some(best)
}

fn invalid(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

fn dimensions(src: &[u8], kind: Format) -> io::Result<(u32, u32)> {
    let bad = || invalid("Invalid clipboard image header");
    let pair = match kind {
        Format::Png => {
            if src.len() < 24 || src[..16] != *b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR" {
                return Err(bad());
            }
            (
                u32::from_be_bytes(src[16..20].try_into().unwrap()),
                u32::from_be_bytes(src[20..24].try_into().unwrap()),
            )
        }
        Format::Dib => {
            if src.len() < 12 {
                return Err(bad());
            }
            let header = u32::from_le_bytes(src[0..4].try_into().unwrap()) as usize;
            if header > src.len() {
                return Err(bad());
            }
            match header {
                12 => (
                    u16::from_le_bytes(src[4..6].try_into().unwrap()) as u32,
                    u16::from_le_bytes(src[6..8].try_into().unwrap()) as u32,
                ),
                40 | 52 | 56 | 108 | 124 => (
                    u32::from_le_bytes(src[4..8].try_into().unwrap()),
                    i32::from_le_bytes(src[8..12].try_into().unwrap()).unsigned_abs(),
                ),
                _ => return Err(invalid("Unsupported Windows bitmap header")),
            }
        }
    };
    let (w, h) = pair;
    if w == 0 || h == 0 || w > MAX_EDGE || h > MAX_EDGE || u64::from(w) * u64::from(h) > MAX_PIXELS
    {
        return Err(invalid("Image dimensions exceed capture limits"));
    }
    Ok(pair)
}

#[derive(Default)]
struct BoundedOutput(Vec<u8>);
impl Write for BoundedOutput {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() > MAX_BYTES.saturating_sub(self.0.len()) {
            return Err(invalid("PNG exceeds capture limit"));
        }
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Some clipboard writers include a second set of RGB masks after a V4/V5
/// BI_BITFIELDS header, while others use only the masks already inside it.
/// image's headerless BMP decoder expects the former. For true-color images
/// with embedded-only masks, collapse the header to V3 (which defines the
/// identical four masks) and leave the pixel rows untouched.
fn dib_for_decoder(bytes: &[u8], w: u32, h: u32) -> std::borrow::Cow<'_, [u8]> {
    use std::borrow::Cow;
    let header = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
    if !matches!(header, 108 | 124)
        || bytes.len() < header
        || bytes[16..20] != 3u32.to_le_bytes()
        || bytes[32..36] != 0u32.to_le_bytes()
    {
        return Cow::Borrowed(bytes);
    }
    let bpp = u16::from_le_bytes(bytes[14..16].try_into().unwrap());
    if !matches!(bpp, 16 | 32) {
        return Cow::Borrowed(bytes);
    }
    let size = (u64::from(w) * u64::from(bpp)).div_ceil(32) * 4 * u64::from(h);
    let after = &bytes[header..];
    if after.len() < size as usize
        || (after.len() >= size as usize + 12 && after[..12] == bytes[40..52])
    {
        return Cow::Borrowed(bytes);
    }
    let mut v = Vec::with_capacity(56 + size as usize);
    v.extend_from_slice(&56u32.to_le_bytes());
    v.extend_from_slice(&bytes[4..56]);
    v.extend_from_slice(&after[..size as usize]);
    Cow::Owned(v)
}

/// Only the pixels are kept. Clipboard comment chunks, profiles and other
/// metadata do not pass through to the saved file.
fn encode_pixels(bytes: &[u8], kind: Format) -> io::Result<Vec<u8>> {
    if bytes.len() > MAX_BYTES {
        return Err(invalid("Clipboard image exceeds capture limit"));
    }
    let (w, h) = dimensions(bytes, kind)?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(w);
    limits.max_image_height = Some(h);
    limits.max_alloc = Some((MAX_BYTES as u64) * 2);
    let err = |_| invalid("Clipboard image cannot be decoded");
    let img = match kind {
        Format::Png => {
            let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
            reader.limits(limits);
            reader.decode().map_err(err)?
        }
        Format::Dib => {
            let dib = dib_for_decoder(bytes, w, h);
            let mut decoder =
                BmpDecoder::new_without_file_header(Cursor::new(dib.as_ref())).map_err(err)?;
            decoder.set_limits(limits).map_err(err)?;
            DynamicImage::from_decoder(decoder).map_err(err)?
        }
    };
    if (img.width(), img.height()) != (w, h) {
        return Err(invalid("Image decoder dimension mismatch"));
    }
    let mut out = BoundedOutput::default();
    // Use the raw buffer to avoid passing source metadata into the encoder.
    use image::ImageEncoder;
    let encoder =
        PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive);
    if img.color().has_alpha() {
        let pixels = img.into_rgba8();
        encoder.write_image(pixels.as_raw(), w, h, image::ExtendedColorType::Rgba8)
    } else {
        let pixels = img.into_rgb8();
        encoder.write_image(pixels.as_raw(), w, h, image::ExtendedColorType::Rgb8)
    }
    .map_err(|_| invalid("Cannot encode captured image"))?;
    Ok(out.0)
}

// Recognizable labels for common applications; only an executable
// basename is used, never document text, a title, or a command line.
fn process_label(name: &str) -> Option<String> {
    let name = name.trim();
    let name = if name.to_ascii_lowercase().ends_with(".exe") {
        &name[..name.len() - 4]
    } else {
        name
    };
    let lower = name.to_ascii_lowercase();
    if name.is_empty()
        || matches!(
            lower.as_str(),
            "unknown"
                | "unknown app"
                | "nexus"
                | "snapvault"
                | "snapvault-core"
                | "snippingtool"
                | "screenclippinghost"
                | "screensketch"
                | "snipandsketch"
                | "explorer"
                | "shellexperiencehost"
                | "shellhost"
                | "startmenuexperiencehost"
                | "searchhost"
                | "searchapp"
                | "searchui"
                | "applicationframehost"
                | "runtimebroker"
                | "textinputhost"
                | "ctfmon"
                | "dwm"
                | "sihost"
                | "taskhostw"
                | "clipboarduserservice"
                | "rdpclip"
                | "gamebar"
                | "gamebarftserver"
                | "gamebarpresencewriter"
                | "sharex"
                | "greenshot"
                | "lightshot"
                | "flameshot"
                | "screenpresso"
                | "screenrec"
                | "capturepicker"
                | "systemsettingsbroker"
                | "lockapp"
                | "logonui"
        )
    {
        return None;
    }
    let label = match lower.as_str() {
        "chrome" => "Chrome",
        "msedge" => "Edge",
        "firefox" => "Firefox",
        "helium" => "Helium",
        "brave" => "Brave",
        "opera" => "Opera",
        "vivaldi" => "Vivaldi",
        "arc" => "Arc",
        "zen" => "Zen Browser",
        "discord" | "discordcanary" | "discordptb" => "Discord",
        "robloxplayerbeta" | "robloxplayerlauncher" => "Roblox",
        "robloxstudiobeta" | "robloxstudiolauncher" => "Roblox Studio",
        "mspaint" | "paintapp" => "Paint",
        "microsoft.photos" | "photos" => "Photos",
        "code" | "code - insiders" => "Visual Studio Code",
        "devenv" => "Visual Studio",
        "notepad" => "Notepad",
        "notepad++" => "Notepad Plus Plus",
        "steam" | "steamwebhelper" => "Steam",
        "epicgameslauncher" => "Epic Games Launcher",
        "obs" | "obs64" => "OBS Studio",
        "windowsterminal" => "Windows Terminal",
        "powershell" | "pwsh" => "PowerShell",
        "cmd" => "Command Prompt",
        "winword" => "Word",
        "excel" => "Excel",
        "powerpnt" => "PowerPoint",
        "onenote" => "OneNote",
        "outlook" => "Outlook",
        "telegram" => "Telegram",
        "whatsapp" => "WhatsApp",
        "slack" => "Slack",
        "teams" | "ms-teams" => "Teams",
        "valorant" | "valorant-win64-shipping" => "VALORANT",
        "gta5" => "GTA V",
        "gta6" => "GTA VI",
        _ => name,
    };
    Some(label.to_owned())
}

#[derive(Default)]
struct Attribution {
    last: Option<(String, std::time::Instant)>,
}
impl Attribution {
    fn sample(&mut self, process: Option<&str>, now: std::time::Instant) -> String {
        // Overlay, shell, self and temporarily unavailable process lookups
        // must not overwrite a recent real app.
        if let Some(label) = process.and_then(process_label) {
            self.last = Some((label.clone(), now));
            return label;
        }
        self.last
            .as_ref()
            .filter(|(_, t)| now.saturating_duration_since(*t) < std::time::Duration::from_secs(60))
            .map(|(name, _)| name.clone())
            .unwrap_or_else(|| "Unknown app".into())
    }
    fn clipboard_source(owner: Option<&str>, sampled: &str) -> String {
        // A real owner is useful for direct image copies. Snipping Tool
        // and system brokers are not the app being photographed.
        owner
            .and_then(process_label)
            .unwrap_or_else(|| sampled.to_owned())
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::{ffi::c_void, ptr::null_mut, time::Instant};

    type Handle = *mut c_void;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(owner: Handle) -> i32;
        fn CloseClipboard() -> i32;
        fn IsClipboardFormatAvailable(format: u32) -> i32;
        fn GetClipboardData(format: u32) -> Handle;
        fn RegisterClipboardFormatW(name: *const u16) -> u32;
        fn GetClipboardSequenceNumber() -> u32;
        fn GetForegroundWindow() -> Handle;
        fn GetClipboardOwner() -> Handle;
        fn GetWindowThreadProcessId(hwnd: Handle, pid: *mut u32) -> u32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalLock(handle: Handle) -> *mut u8;
        fn GlobalUnlock(handle: Handle) -> i32;
        fn GlobalSize(handle: Handle) -> usize;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn CloseHandle(handle: Handle) -> i32;
        fn QueryFullProcessImageNameW(
            process: Handle,
            flags: u32,
            name: *mut u16,
            size: *mut u32,
        ) -> i32;
    }

    fn register(name: &str) -> io::Result<u32> {
        let wide: Vec<_> = name.encode_utf16().chain(Some(0)).collect();
        // SAFETY: wide is NUL-terminated and lives for the duration of this call.
        let id = unsafe { RegisterClipboardFormatW(wide.as_ptr()) };
        if id == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(id)
        }
    }
    struct Clipboard;
    impl Clipboard {
        fn open() -> io::Result<Self> {
            // A null owner is allowed for read-only opens. Never empty the clipboard.
            if unsafe { OpenClipboard(null_mut()) } == 0 {
                Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "Clipboard is busy",
                ))
            } else {
                Ok(Self)
            }
        }
        fn has(&self, id: u32) -> bool {
            unsafe { IsClipboardFormatAvailable(id) != 0 }
        }
        fn with_data<T>(
            &self,
            id: u32,
            max: usize,
            read: impl FnOnce(&[u8]) -> T,
        ) -> io::Result<T> {
            // SAFETY: the clipboard guard keeps clipboard-owned HGLOBALs valid.
            // Only registered memory formats, CF_DIB and CF_DIBV5 are passed.
            let h = unsafe { GetClipboardData(id) };
            if h.is_null() {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "Clipboard image is not ready",
                ));
            }
            let n = unsafe { GlobalSize(h) };
            if n == 0 || n > max {
                return Err(invalid("Unsupported clipboard image size"));
            }
            let p = unsafe { GlobalLock(h) };
            if p.is_null() {
                return Err(io::Error::last_os_error());
            }
            struct Lock(Handle);
            impl Drop for Lock {
                fn drop(&mut self) {
                    unsafe { GlobalUnlock(self.0) };
                }
            }
            let _lock = Lock(h);
            // SAFETY: GlobalLock succeeded, n is the OS-reported allocation
            // size and capped well below isize::MAX. The borrow never escapes.
            Ok(read(unsafe { std::slice::from_raw_parts(p, n) }))
        }
    }
    impl Drop for Clipboard {
        fn drop(&mut self) {
            unsafe { CloseClipboard() };
        }
    }
    struct Process(Handle);
    impl Drop for Process {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    /// Use only the authorized foreground/clipboard-owner HWND. Never
    /// enumerate unrelated processes or inspect their titles/command lines.
    fn window_process(hwnd: Handle) -> Option<String> {
        let mut pid = 0;
        if hwnd.is_null()
            || unsafe { GetWindowThreadProcessId(hwnd, &mut pid) } == 0
            || pid == 0
            || pid == std::process::id()
        {
            return None;
        }
        let raw = unsafe { OpenProcess(0x1000, 0, pid) }; // PROCESS_QUERY_LIMITED_INFORMATION
        if raw.is_null() {
            return None;
        }
        let proc = Process(raw);
        let mut buf = vec![0u16; 32_768];
        let mut len = buf.len() as u32;
        if unsafe { QueryFullProcessImageNameW(proc.0, 0, buf.as_mut_ptr(), &mut len) } == 0
            || len as usize > buf.len()
        {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        // Full executable path is transient; only its basename survives.
        let base = path.rsplit(['\\', '/']).next().unwrap_or_default();
        if base.is_empty() {
            None
        } else {
            Some(base.to_owned())
        }
    }

    pub struct NativeSource {
        png: u32,
        exclude: u32,
        history: u32,
        attribution: Attribution,
    }
    impl NativeSource {
        pub fn new() -> io::Result<Self> {
            Ok(Self {
                png: register("PNG")?,
                exclude: register("ExcludeClipboardContentFromMonitorProcessing")?,
                history: register("CanIncludeInClipboardHistory")?,
                attribution: Attribution::default(),
            })
        }
        pub fn sequence(&self) -> u32 {
            unsafe { GetClipboardSequenceNumber() }
        }
        /// Reset on each explicit resume; do not carry over previous sessions.
        pub fn reset_attribution(&mut self) {
            self.attribution = Attribution::default();
        }

        /// Best effort: foreground process basename; recent legitimate
        /// external app retained during a snipping overlay or utility focus.
        pub fn foreground_app(&mut self) -> String {
            let process = window_process(unsafe { GetForegroundWindow() });
            self.attribution.sample(process.as_deref(), Instant::now())
        }

        /// Call only after reading a stable new image. No clipboard payload
        /// is read here; attribution considers only its owner's executable.
        pub fn clipboard_app(&mut self, sampled: &str) -> String {
            let owner = window_process(unsafe { GetClipboardOwner() });
            Attribution::clipboard_source(owner.as_deref(), sampled)
        }

        /// Read only PNG or device-independent bitmap data, and only when the
        /// controller has observed a new sequence while explicitly armed.
        pub fn read_png(&self) -> io::Result<Option<Vec<u8>>> {
            let (kind, bytes) = {
                let c = Clipboard::open()?;
                let Some((id, kind)) = choose_format(
                    self.png,
                    self.exclude,
                    self.history,
                    |id| c.has(id),
                    |flag| {
                        c.with_data(flag, 64, |b| {
                            b.get(..4) == Some(1u32.to_le_bytes().as_slice())
                        })
                        .unwrap_or(false)
                    },
                ) else {
                    return Ok(None);
                };
                (kind, c.with_data(id, MAX_BYTES, |b| b.to_vec())?)
            }; // Release promptly; PNG conversion runs outside the clipboard lock.
            encode_pixels(&bytes, kind).map(Some)
        }
    }
}
#[cfg(windows)]
pub use platform::NativeSource;

#[cfg(not(windows))]
pub struct NativeSource;
#[cfg(not(windows))]
impl NativeSource {
    pub fn new() -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Windows clipboard required",
        ))
    }
    pub fn sequence(&self) -> u32 {
        0
    }
    pub fn foreground_app(&mut self) -> String {
        "Unknown app".into()
    }
    pub fn reset_attribution(&mut self) {}
    pub fn clipboard_app(&mut self, sampled: &str) -> String {
        sampled.into()
    }
    pub fn read_png(&self) -> io::Result<Option<Vec<u8>>> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn attribution_ignores_utility_and_overlay_until_cache_expires() {
        use std::time::{Duration, Instant};
        let t = Instant::now();
        let after = |n| t + Duration::from_secs(n);
        let mut a = Attribution::default();
        assert_eq!(a.sample(Some("Nexus.exe"), t), "Unknown app");
        assert_eq!(a.sample(Some("chrome.exe"), after(1)), "Chrome");
        for (i, name) in [
            "ScreenClippingHost.EXE",
            "Nexus",
            "SnippingTool.exe",
            "explorer.exe",
            "ShellExperienceHost.exe",
            "SnapVault",
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(a.sample(Some(name), after(i as u64 + 2)), "Chrome");
        }
        assert_eq!(a.sample(None, after(8)), "Chrome");
        assert_eq!(a.sample(Some("DiscordCanary.exe"), after(10)), "Discord");
        assert_eq!(
            a.sample(Some("ScreenClippingHost.exe"), after(69)),
            "Discord"
        );
        assert_eq!(a.sample(Some("Nexus.exe"), after(70)), "Unknown app");
        a = Attribution::default(); // new monitoring session, no stale history
        assert_eq!(a.sample(Some("SnippingTool.exe"), after(71)), "Unknown app");
        assert_eq!(a.sample(Some("SomeEditor.exe"), after(72)), "SomeEditor");
        assert_eq!(
            Attribution::clipboard_source(Some("mspaint.exe"), "Chrome"),
            "Paint"
        );
        assert_eq!(
            Attribution::clipboard_source(Some("ScreenClippingHost.exe"), "Chrome"),
            "Chrome"
        );
        assert_eq!(
            Attribution::clipboard_source(Some("Nexus.exe"), "Unknown app"),
            "Unknown app"
        );
        assert_eq!(Attribution::clipboard_source(None, "Roblox"), "Roblox");
    }
    // Two rows of 24-bit BGR, padded to 4-byte boundaries as required by DIB.
    fn dib(top_down: bool) -> Vec<u8> {
        let mut b = vec![0; 40];
        b[..4].copy_from_slice(&40u32.to_le_bytes());
        b[4..8].copy_from_slice(&2u32.to_le_bytes());
        b[8..12].copy_from_slice(&(if top_down { -2i32 } else { 2i32 }).to_le_bytes());
        b[12..14].copy_from_slice(&1u16.to_le_bytes());
        b[14..16].copy_from_slice(&24u16.to_le_bytes());
        let top = [0, 0, 255, 0, 255, 0, 0, 0];
        let bottom = [255, 0, 0, 255, 255, 255, 0, 0];
        if top_down {
            b.extend(top);
            b.extend(bottom)
        } else {
            b.extend(bottom);
            b.extend(top)
        }
        b
    }
    #[test]
    fn dib_orientation_channels_and_row_padding() {
        for top_down in [true, false] {
            let png = encode_pixels(&dib(top_down), Format::Dib).unwrap();
            let pix = image::load_from_memory(&png).unwrap().into_rgb8();
            assert_eq!(pix.dimensions(), (2, 2));
            assert_eq!(
                pix.as_raw(),
                &[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255]
            );
        }
    }
    #[test]
    fn valid_png_roundtrip_preserves_pixels() {
        let a = encode_pixels(&dib(false), Format::Dib).unwrap();
        let b = encode_pixels(&a, Format::Png).unwrap();
        assert_eq!(a, b);
    }
    #[test]
    fn source_whitelist_and_exclusion_flags() {
        let ids = (100, 101, 102);
        let select = |available: &[u32], allow: bool| {
            choose_format(ids.0, ids.1, ids.2, |id| available.contains(&id), |_| allow)
        };
        assert_eq!(select(&[1, 13, 15], true), None); // text and file lists
        assert_eq!(select(&[100, 8, 17], true), Some((100, Format::Png)));
        assert_eq!(select(&[8, 17], true), Some((17, Format::Dib)));
        assert_eq!(select(&[100, 101], true), None); // excluded from monitoring
        assert_eq!(select(&[100, 102], false), None); // history opt-out
        assert_eq!(select(&[100, 102], true), Some((100, Format::Png)));
    }
    #[test]
    fn dibv5_transparency_is_preserved() {
        let mut d = vec![0u8; 128];
        d[..4].copy_from_slice(&124u32.to_le_bytes());
        d[4] = 1;
        d[8] = 1;
        d[12] = 1;
        d[14] = 32;
        d[16] = 3; // BI_BITFIELDS
        for (i, mask) in [0x00ff0000u32, 0x0000ff00, 0x000000ff, 0xff000000]
            .iter()
            .enumerate()
        {
            d[40 + i * 4..44 + i * 4].copy_from_slice(&mask.to_le_bytes());
        }
        d[124..128].copy_from_slice(&[3, 2, 1, 128]);
        let png = encode_pixels(&d, Format::Dib).unwrap();
        assert_eq!(
            image::load_from_memory(&png).unwrap().into_rgba8().as_raw(),
            &[1, 2, 3, 128]
        );
    }
    #[test]
    fn truncated_and_large_images_fail_before_allocation() {
        for n in 0..40 {
            assert!(encode_pixels(&dib(false)[..n], Format::Dib).is_err());
        }
        let mut big = dib(false);
        big[4..8].copy_from_slice(&32000u32.to_le_bytes());
        big[8..12].copy_from_slice(&32000u32.to_le_bytes());
        assert!(dimensions(&big, Format::Dib).is_err());
        assert!(encode_pixels(b"not an image", Format::Png).is_err());
    }
}

#[cfg(all(test, windows))]
#[path = "../tests/support/windows_clipboard.rs"]
mod private_station_qa;

pub(crate) fn normalize_png(bytes: &[u8]) -> io::Result<Vec<u8>> {
    encode_pixels(bytes, Format::Png)
}

//! Native Windows shell dispatch. Respect the user's selected file handler.
use std::{io, path::Path};
#[cfg(windows)]
mod platform {
    use super::*;
    use std::ffi::{c_void, OsString};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> i32;
        fn CoUninitialize();
    }
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: isize,
            verb: *const u16,
            file: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
        fn SHOpenWithDialog(hwnd: isize, info: *const OpenAsInfo) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemDirectoryW(buffer: *mut u16, len: u32) -> u32;
    }
    #[repr(C)]
    struct OpenAsInfo {
        file: *const u16,
        class: *const u16,
        flags: u32,
    }
    struct Apartment(bool);
    impl Apartment {
        fn init() -> Self {
            Self(unsafe { CoInitializeEx(std::ptr::null_mut(), 2 | 4) } >= 0)
        }
    }
    impl Drop for Apartment {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() }
            }
        }
    }
    fn shell(path: &[u16], verb: Option<&str>) -> isize {
        let verb = verb.map(|v| v.encode_utf16().chain(Some(0)).collect::<Vec<_>>());
        unsafe {
            ShellExecuteW(
                0,
                verb.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()),
                path.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        }
    }
    fn system_paint(path: &Path) -> io::Result<()> {
        let mut buf = vec![0u16; 32768];
        let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if n == 0 || n >= buf.len() {
            return Err(io::Error::last_os_error());
        }
        let program = std::path::PathBuf::from(OsString::from_wide(&buf[..n])).join("mspaint.exe");
        // Launch the trusted Windows executable directly, never cmd.exe/PATH.
        std::process::Command::new(program)
            .arg(path)
            .spawn()
            .map(|_| ())
    }
    pub fn open_local(path: &Path) -> io::Result<()> {
        if !path.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "An absolute file path is required.",
            ));
        }
        let _apartment = Apartment::init();
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        // Explicit "open" can fail when a handler (e.g. Paint / PBrush) only
        // registers "edit". NULL lets Windows choose its default verb.
        let rc = shell(&wide, None);
        if rc > 32 {
            return Ok(());
        }
        if path.is_file()
            && path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("png"))
        {
            if shell(&wide, Some("edit")) > 32 {
                return Ok(());
            }
            if system_paint(path).is_ok() {
                return Ok(());
            }
            // Native chooser for machines lacking a packaged/default viewer;
            // hide registration and only open this file. Don't change defaults.
            let hr = unsafe {
                SHOpenWithDialog(
                    0,
                    &OpenAsInfo {
                        file: wide.as_ptr(),
                        class: std::ptr::null(),
                        flags: 0x24,
                    },
                )
            };
            if hr >= 0 || (hr as u32) == 0x800704c7 {
                return Ok(());
            }
        }
        let why = match rc {
            2 => "file not found",
            3 => "path not found",
            5 => "access denied",
            8 => "out of memory",
            26 => "sharing violation",
            27 => "invalid or incomplete association",
            28 => "shell request timed out",
            29 => "shell request failed",
            30 => "shell is busy",
            31 => "no registered handler",
            32 => "handler DLL unavailable",
            _ => "shell launch failed",
        };
        Err(io::Error::other(format!("Windows could not open this item ({why}; shell status {rc}). Try Open folder and open the file there.")))
    }
}
#[cfg(windows)]
pub use platform::open_local;
#[cfg(not(windows))]
pub fn open_local(_: &Path) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Windows only."))
}

//! Per-user startup preferences. No machine-wide settings or elevation.
use std::{io, path::Path};
pub fn parse_monitor_flags(flags: u32) -> (bool, bool) {
    match flags {
        1 => (true, false),
        3 => (true, true),
        _ => (false, false),
    }
}
#[cfg(windows)]
mod platform {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    const HKCU: isize = 0x80000001u32 as i32 as isize;
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const SETTINGS: &str = r"Software\Crin\Nexus";
    const RUN_VALUE: &str = "Crin.Nexus";
    const MONITOR_VALUE: &str = "CaptureAtSignIn";
    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(
            h: isize,
            key: *const u16,
            value: *const u16,
            flags: u32,
            ty: *mut u32,
            data: *mut std::ffi::c_void,
            len: *mut u32,
        ) -> i32;
        fn RegSetKeyValueW(
            h: isize,
            key: *const u16,
            value: *const u16,
            ty: u32,
            data: *const std::ffi::c_void,
            len: u32,
        ) -> i32;
        fn RegDeleteKeyValueW(h: isize, key: *const u16, value: *const u16) -> i32;
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    fn result(code: i32) -> io::Result<()> {
        if code == 0 {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(code))
        }
    }
    fn has_run_value() -> io::Result<bool> {
        let mut size = 0u32;
        let code = unsafe {
            RegGetValueW(
                HKCU,
                wide(RUN).as_ptr(),
                wide(RUN_VALUE).as_ptr(),
                2,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut size,
            )
        };
        match code {
            0 => Ok(size > 2),
            2 => Ok(false),
            n => Err(io::Error::from_raw_os_error(n)),
        }
    }
    pub fn enabled() -> io::Result<bool> {
        has_run_value()
    }
    pub fn set_enabled(on: bool, exe: &Path) -> io::Result<()> {
        let key = wide(RUN);
        let value = wide(RUN_VALUE);
        if !on {
            let code = unsafe { RegDeleteKeyValueW(HKCU, key.as_ptr(), value.as_ptr()) };
            return if code == 2 { Ok(()) } else { result(code) };
        }
        if !exe.is_absolute() || !exe.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "Nexus executable is not available.",
            ));
        }
        let mut args = vec![b'"' as u16];
        args.extend(exe.as_os_str().encode_wide());
        args.extend("\" --background".encode_utf16());
        args.push(0);
        let n = (args.len() * 2)
            .try_into()
            .map_err(|_| io::Error::other("Startup path is too long."))?;
        result(unsafe {
            RegSetKeyValueW(
                HKCU,
                key.as_ptr(),
                value.as_ptr(),
                1,
                args.as_ptr().cast(),
                n,
            )
        })
    }
    pub fn monitor_flags() -> io::Result<u32> {
        let mut flags = 0u32;
        let mut n = 4u32;
        let code = unsafe {
            RegGetValueW(
                HKCU,
                wide(SETTINGS).as_ptr(),
                wide(MONITOR_VALUE).as_ptr(),
                0x10,
                std::ptr::null_mut(),
                (&mut flags as *mut u32).cast(),
                &mut n,
            )
        };
        match code {
            0 if n == 4 => Ok(flags),
            2 => Ok(0),
            0 => Err(io::Error::other("Invalid capture startup preference.")),
            n => Err(io::Error::from_raw_os_error(n)),
        }
    }
    pub fn set_monitor_flags(flags: u32) -> io::Result<()> {
        let key = wide(SETTINGS);
        let value = wide(MONITOR_VALUE);
        // RegSetKeyValue creates the named subkey when needed.
        result(unsafe {
            RegSetKeyValueW(
                HKCU,
                key.as_ptr(),
                value.as_ptr(),
                4,
                (&flags as *const u32).cast(),
                4,
            )
        })
    }
}
#[cfg(not(windows))]
mod platform {
    use super::*;
    pub fn enabled() -> io::Result<bool> {
        Ok(false)
    }
    pub fn set_enabled(_: bool, _: &Path) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "Windows only"))
    }
    pub fn monitor_flags() -> io::Result<u32> {
        Ok(0)
    }
    pub fn set_monitor_flags(_: u32) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "Windows only"))
    }
}
pub use platform::*;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_capture_defaults_to_paused_and_folder_cannot_enable_capture() {
        assert_eq!(parse_monitor_flags(0), (false, false));
        assert_eq!(parse_monitor_flags(1), (true, false));
        assert_eq!(parse_monitor_flags(2), (false, false));
        assert_eq!(parse_monitor_flags(3), (true, true));
    }
}

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use snapvault_core::{controller::Controller, core::Vault, demo, ui, APP_NAME};
use std::io;
use std::path::PathBuf;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> io::Result<Self> {
        let dir = std::env::temp_dir().join(format!("nexus-smoke-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn launch() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args
        .iter()
        .any(|a| a == "--self-test" || a == "--ui-smoke" || a == "--demo")
    {
        let fixture = Fixture::new()?;
        let vault = Vault::new(fixture.0.join(APP_NAME))?;
        demo::seed(&vault)?;
        let records = vault.records()?;
        let first = records
            .first()
            .ok_or("No synthetic captures were indexed")?;
        let before = std::fs::read(&first.path)?;
        let renamed = vault.rename(first, "Release check")?;
        if before != std::fs::read(&renamed.path)?
            || !vault.records()?.iter().any(|r| r.path == renamed.path)
        {
            return Err("Synthetic save and reopen validation failed".into());
        }
        if args.iter().any(|x| x == "--ui-smoke" || x == "--demo") {
            let _ = vault.rename(
                &renamed,
                first
                    .path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .ok_or("Invalid synthetic filename")?,
            )?;
            ui::run(
                Controller::new(vault, false)?,
                args.iter().any(|x| x == "--ui-smoke"),
            )?;
        }
        return Ok(());
    }
    if args.len() == 1 && args[0] == "--licenses" {
        snapvault_core::controller::open_licenses()?;
        return Ok(());
    }
    if !args.is_empty() {
        return Err("Unrecognized launch option.".into());
    }
    let vault = Vault::new(pictures()?.join(APP_NAME))?;
    ui::run(Controller::new(vault, true)?, false)?;
    Ok(())
}
#[cfg(windows)]
fn pictures() -> io::Result<PathBuf> {
    use std::ffi::{c_void, OsString};
    use std::os::windows::ffi::OsStringExt;
    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);
    #[link(name = "shell32")]
    extern "system" {
        fn SHGetKnownFolderPath(
            id: *const Guid,
            flags: u32,
            token: *mut c_void,
            path: *mut *mut u16,
        ) -> i32;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoTaskMemFree(ptr: *mut c_void);
    }
    let id = Guid(
        0x33E28130,
        0x4E1E,
        0x4676,
        [0x83, 0x5A, 0x98, 0x39, 0x5C, 0x3B, 0xC3, 0xBB],
    );
    let mut ptr = std::ptr::null_mut();
    let hr = unsafe { SHGetKnownFolderPath(&id, 0x4000, std::ptr::null_mut(), &mut ptr) };
    if hr >= 0 && !ptr.is_null() {
        let path = unsafe {
            let mut n = 0;
            while *ptr.add(n) != 0 {
                n += 1;
            }
            let path = PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(ptr, n)));
            CoTaskMemFree(ptr.cast());
            path
        };
        return Ok(path);
    }
    if !ptr.is_null() {
        unsafe {
            CoTaskMemFree(ptr.cast());
        }
    }
    Err(io::Error::other(
        "Windows did not provide your Pictures folder.",
    ))
}
#[cfg(not(windows))]
fn pictures() -> io::Result<PathBuf> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Windows 10 or newer is required.",
    ))
}
fn main() {
    if let Err(err) = launch() {
        eprintln!("Nexus: {err}");
        if !std::env::args_os().any(|x| x == "--self-test" || x == "--ui-smoke") {
            show_error(&err.to_string());
        }
        std::process::exit(1);
    }
}
#[cfg(windows)]
fn show_error(text: &str) {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(w: isize, t: *const u16, c: *const u16, s: u32) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    unsafe {
        MessageBoxW(
            0,
            wide(text).as_ptr(),
            wide("Nexus could not start").as_ptr(),
            16,
        );
    }
}
#[cfg(not(windows))]
fn show_error(_: &str) {}

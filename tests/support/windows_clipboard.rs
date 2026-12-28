//! This fixture only ever calls EmptyClipboard on a newly created, verified,
//! noninteractive window station inside a short-lived child test process.
use super::NativeSource;
use std::{
    ffi::c_void,
    process::Command,
    ptr::{null, null_mut},
};

type H = *mut c_void;
#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowStationW(name: *const u16, flags: u32, access: u32, sa: H) -> H;
    fn SetProcessWindowStation(station: H) -> i32;
    fn GetProcessWindowStation() -> H;
    fn GetUserObjectInformationW(h: H, index: i32, p: H, n: u32, needed: *mut u32) -> i32;
    fn CreateDesktopW(
        name: *const u16,
        device: *const u16,
        mode: H,
        flags: u32,
        access: u32,
        sa: H,
    ) -> H;
    fn SetThreadDesktop(desk: H) -> i32;
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        text: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: H,
        menu: H,
        instance: H,
        param: H,
    ) -> H;
    fn OpenClipboard(owner: H) -> i32;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(fmt: u32, memory: H) -> H;
    fn RegisterClipboardFormatW(name: *const u16) -> u32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalAlloc(flags: u32, bytes: usize) -> H;
    fn GlobalLock(h: H) -> *mut u8;
    fn GlobalUnlock(h: H) -> i32;
    fn SetLastError(code: u32);
    fn GetLastError() -> u32;
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn station_name(station: H) -> String {
    let mut out = [0u16; 256];
    let mut needed = 0;
    assert_ne!(
        unsafe { GetUserObjectInformationW(station, 2, out.as_mut_ptr().cast(), 512, &mut needed) },
        0
    );
    let len = out.iter().position(|v| *v == 0).unwrap();
    String::from_utf16(&out[..len]).unwrap()
}
/// The station-name check is deliberately repeated at the point of the write.
fn replace_fixture(name: &str, hwnd: H, fields: &[(u32, &[u8])]) {
    assert!(!name.is_empty() && !name.eq_ignore_ascii_case("WinSta0"));
    assert_eq!(station_name(unsafe { GetProcessWindowStation() }), name);
    unsafe {
        assert_ne!(OpenClipboard(hwnd), 0);
        assert_ne!(EmptyClipboard(), 0);
        for (fmt, data) in fields {
            let handle = GlobalAlloc(2, data.len());
            assert!(!handle.is_null());
            let dst = GlobalLock(handle);
            assert!(!dst.is_null());
            std::ptr::copy_nonoverlapping(data.as_ptr(), dst, data.len());
            GlobalUnlock(handle);
            assert!(!SetClipboardData(*fmt, handle).is_null());
        }
        assert_ne!(CloseClipboard(), 0);
    }
}

#[test]
#[ignore = "Run explicitly on Windows: cargo test isolated_windows_clipboard -- --ignored"]
fn isolated_windows_clipboard() {
    const CHILD: &str = "NEXUS_ISOLATED_CLIPBOARD_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let status = Command::new(std::env::current_exe().unwrap())
            .env(CHILD, "1")
            .args([
                "isolated_windows_clipboard",
                "--ignored",
                "--test-threads=1",
                "--nocapture",
            ])
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let original_name = station_name(unsafe { GetProcessWindowStation() });
    let station = unsafe {
        // A system-generated name does not need administrator access. CREATE_ONLY
        // refuses existing stations; request only the rights needed for this fixture.
        SetLastError(0);
        // On hosts that allow named stations, use a unique private name.
        // Non-admin hosts can instead create a system-named noninteractive station
        // if the generated name is not in use. Never attach an existing one.
        let unique = format!(
            "NexusPrivateFixture-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let mut h = CreateWindowStationW(wide(&unique).as_ptr(), 1, 0x002F, null_mut());
        if h.is_null() {
            SetLastError(0);
            h = CreateWindowStationW(null(), 1, 0x002F, null_mut());
        }
        assert!(
            !h.is_null(),
            "Cannot create fresh noninteractive station: {}",
            std::io::Error::last_os_error()
        );
        assert_ne!(GetLastError(), 183, "Existing station refused");
        h
    };
    let name = station_name(station);
    assert!(
        !name.is_empty()
            && !name.eq_ignore_ascii_case("WinSta0")
            && !name.eq_ignore_ascii_case(&original_name)
    );
    let mut flags = [0u32; 3];
    let mut needed = 0;
    assert_ne!(
        unsafe {
            GetUserObjectInformationW(station, 1, flags.as_mut_ptr().cast(), 12, &mut needed)
        },
        0
    );
    assert_eq!(flags[2] & 1, 0, "Visible window station refused");
    assert_ne!(unsafe { SetProcessWindowStation(station) }, 0);
    assert_eq!(station_name(unsafe { GetProcessWindowStation() }), name);
    let desktop = unsafe {
        CreateDesktopW(
            wide("Fixture").as_ptr(),
            null(),
            null_mut(),
            0,
            0x000F01FF,
            null_mut(),
        )
    };
    assert!(!desktop.is_null(), "Cannot create isolated desktop");
    assert_ne!(
        unsafe { SetThreadDesktop(desktop) },
        0,
        "Cannot attach isolated desktop"
    );
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            wide("Nexus test").as_ptr(),
            0,
            0,
            0,
            1,
            1,
            (-3isize) as H,
            null_mut(),
            null_mut(),
            null_mut(),
        )
    };
    assert!(!hwnd.is_null(), "Cannot create synthetic clipboard owner");
    let src = NativeSource::new().unwrap();
    let before = src.sequence();
    let mut dib = vec![0u8; 44]; // one blue 24-bit pixel + padding
    dib[..4].copy_from_slice(&40u32.to_le_bytes());
    dib[4..8].copy_from_slice(&1u32.to_le_bytes());
    dib[8..12].copy_from_slice(&1u32.to_le_bytes());
    dib[12] = 1;
    dib[14] = 24;
    dib[40] = 255;
    replace_fixture(&name, hwnd, &[(8, &dib)]);
    assert_ne!(src.sequence(), before);
    let png = src.read_png().unwrap().expect("Synthetic DIB not captured");
    let image = image::load_from_memory(&png).unwrap().into_rgb8();
    assert_eq!(image.dimensions(), (1, 1));
    assert_eq!(image.as_raw(), &[0, 0, 255]);
    let fmt = unsafe { RegisterClipboardFormatW(wide("PNG").as_ptr()) };
    assert_ne!(fmt, 0);
    replace_fixture(&name, hwnd, &[(fmt, &png)]);
    assert!(src.read_png().unwrap().is_some());
    replace_fixture(&name, hwnd, &[(13, &[b'A', 0, 0, 0])]); // dummy text must not be captured
    assert!(src.read_png().unwrap().is_none());
    let excluded = unsafe {
        RegisterClipboardFormatW(wide("ExcludeClipboardContentFromMonitorProcessing").as_ptr())
    };
    assert_ne!(excluded, 0);
    replace_fixture(&name, hwnd, &[(fmt, &png), (excluded, &[0; 4])]);
    assert!(src.read_png().unwrap().is_none());
    let history =
        unsafe { RegisterClipboardFormatW(wide("CanIncludeInClipboardHistory").as_ptr()) };
    assert_ne!(history, 0);
    replace_fixture(&name, hwnd, &[(fmt, &png), (history, &[0; 4])]);
    assert!(src.read_png().unwrap().is_none());
    // All private desktop/station/window test handles are process-scoped.
}

//! User-visible regression contracts. All records and images belong to temporary
//! test directories. No test reads the live clipboard, windows, or screenshot folders.
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use snapvault_core::core::{CaptureMonitor, Vault};
use std::collections::HashSet;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::time::{SystemTime, UNIX_EPOCH};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let tick = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "capture-regression-{}-{tick}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap(); // exclusive private test directory
        Self(path)
    }
    fn vault(&self) -> Vault {
        Vault::new(self.0.join("Library")).unwrap()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn png(tone: u8) -> Vec<u8> {
    let image = RgbaImage::from_pixel(8, 4, Rgba([tone, 98, 181, 255]));
    let mut bytes = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image)
        .write_to(&mut bytes, ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}
fn assert_inside(path: &Path, root: &Path) {
    assert!(path
        .canonicalize()
        .unwrap()
        .starts_with(root.canonicalize().unwrap()));
}

#[test]
fn monitoring_starts_off_even_for_nonempty_clipboard() {
    let m = CaptureMonitor::new();
    assert!(!m.active());
    assert!(!m.pending(42));
}
#[test]
fn starting_with_an_existing_image_never_backfills_it() {
    let mut m = CaptureMonitor::new();
    m.set_active(true, 13);
    assert!(m.active());
    assert!(!m.pending(13));
    assert!(m.pending(14));
}
#[test]
fn a_change_is_pending_until_acknowledged_and_only_once_after() {
    let mut m = CaptureMonitor::new();
    m.set_active(true, 13);
    assert!(m.pending(14));
    assert!(m.pending(14), "busy clipboard should be retried before ack");
    m.ack(14);
    assert!(!m.pending(14));
    assert!(
        m.pending(15),
        "copying identical content again is a new user action"
    );
}
#[test]
fn no_capture_during_pause_or_after_rearming_same_clipboard() {
    let mut m = CaptureMonitor::new();
    m.set_active(true, 2);
    m.ack(3);
    m.set_active(false, 3);
    assert!(!m.pending(4));
    m.set_active(true, 4);
    assert!(!m.pending(4));
    assert!(m.pending(5));
}
#[test]
fn sequence_counter_wrap_is_a_change() {
    let mut m = CaptureMonitor::new();
    m.set_active(true, u32::MAX);
    // Even if a platform skips zero, wrapping to a smaller nonzero value
    // must work; the counter is an identity, not an ordering predicate.
    assert!(m.pending(1));
    m.ack(1);
    assert!(!m.pending(1));
}

#[test]
fn groups_by_app_and_preserves_unrelated_source_files() {
    let tmp = Scratch::new();
    let source = tmp.0.join("Original Screenshots");
    fs::create_dir(&source).unwrap();
    let old = source.join("Do not move me.png");
    let bytes = png(52);
    fs::write(&old, &bytes).unwrap();
    let vault = tmp.vault();
    let paint = vault.save_png(&bytes, "Paint").unwrap();
    let editor = vault.save_png(&png(53), "Notepad").unwrap();
    assert_eq!((paint.width, paint.height), (8, 4));
    assert_ne!(paint.path.parent(), editor.path.parent());
    assert_inside(&paint.path, &tmp.0.join("Library"));
    assert_inside(&editor.path, &tmp.0.join("Library"));
    assert_eq!(fs::read(old).unwrap(), bytes);
    let reopened = tmp.vault().records().unwrap();
    assert_eq!(reopened.len(), 2);
    assert!(reopened
        .iter()
        .any(|r| r.path == paint.path && r.app == "Paint"));
}
#[test]
fn each_intentional_save_has_a_distinct_path_and_keeps_the_previous_file() {
    let tmp = Scratch::new();
    let v = tmp.vault();
    let one = v.save_png(&png(40), "Editor").unwrap();
    let before = fs::read(&one.path).unwrap();
    let two = v.save_png(&png(41), "Editor").unwrap();
    assert_ne!(one.path, two.path);
    assert_eq!(fs::read(&one.path).unwrap(), before);
    assert_ne!(fs::read(&two.path).unwrap(), before);
}
#[test]
fn simultaneous_vault_writers_do_not_overwrite_each_other() {
    let tmp = Scratch::new();
    let count = 6;
    let barrier = Arc::new(Barrier::new(count));
    let joins: Vec<_> = (0..count)
        .map(|i| {
            let v = tmp.vault();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                let bytes = png(i as u8);
                barrier.wait();
                v.save_png(&bytes, "Editor").unwrap().path
            })
        })
        .collect();
    let paths: HashSet<_> = joins.into_iter().map(|j| j.join().unwrap()).collect();
    assert_eq!(paths.len(), count);
    let contents: HashSet<_> = paths.into_iter().map(|p| fs::read(p).unwrap()).collect();
    assert_eq!(contents.len(), count);
}
#[test]
fn unsafe_app_names_remain_inside_the_vault() {
    let tmp = Scratch::new();
    let v = tmp.vault();
    for app in ["../Outside", r"..\Outside", "CON", "bad:stream"] {
        // Rejecting the label or sanitising it safely are both acceptable.
        if let Ok(record) = v.save_png(&png(22), app) {
            assert_inside(&record.path, &tmp.0.join("Library"));
        }
    }
    assert!(!tmp.0.join("Outside").exists());
}
#[test]
fn invalid_and_truncated_pngs_never_become_records() {
    let tmp = Scratch::new();
    let v = tmp.vault();
    let valid = png(12);
    for bad in [&b""[..], &b"plain text"[..], &valid[..8], &valid[..33]] {
        assert!(v.save_png(bad, "Paint").is_err());
    }
    assert!(tmp.vault().records().unwrap().is_empty());
}
#[test]
fn rename_preserves_bytes_and_reopened_inventory() {
    let tmp = Scratch::new();
    let v = tmp.vault();
    let old = v.save_png(&png(13), "Paint").unwrap();
    let before = fs::read(&old.path).unwrap();
    let new = v.rename(&old, "Colour study").unwrap();
    assert_eq!(new.path.file_stem().unwrap(), "Colour study");
    assert!(!old.path.exists());
    assert_eq!(fs::read(&new.path).unwrap(), before);
    assert!(tmp
        .vault()
        .records()
        .unwrap()
        .iter()
        .any(|r| r.path == new.path));
}
#[test]
fn rename_collision_does_not_replace_or_damage_either_capture() {
    let tmp = Scratch::new();
    let v = tmp.vault();
    let a = v.save_png(&png(11), "Paint").unwrap();
    let b = v.save_png(&png(12), "Paint").unwrap();
    let before = (fs::read(&a.path).unwrap(), fs::read(&b.path).unwrap());
    assert!(v
        .rename(&a, b.path.file_stem().unwrap().to_str().unwrap())
        .is_err());
    assert_eq!(
        (fs::read(&a.path).unwrap(), fs::read(&b.path).unwrap()),
        before
    );
}
#[test]
fn rename_rejects_traversal_and_windows_reserved_stems() {
    let tmp = Scratch::new();
    let v = tmp.vault();
    let a = v.save_png(&png(11), "Paint").unwrap();
    let before = fs::read(&a.path).unwrap();
    for bad in [
        "../outside",
        r"..\outside",
        "NUL",
        "bad:stream",
        "bad?name",
        "",
        " ",
    ] {
        assert!(v.rename(&a, bad).is_err(), "unexpectedly accepted {bad:?}");
        assert_eq!(fs::read(&a.path).unwrap(), before);
    }
}
#[test]
fn record_from_another_vault_cannot_be_renamed_from_here() {
    let tmp1 = Scratch::new();
    let tmp2 = Scratch::new();
    let foreign = tmp2.vault().save_png(&png(7), "Paint").unwrap();
    let before = fs::read(&foreign.path).unwrap();
    assert!(tmp1.vault().rename(&foreign, "Unrelated").is_err());
    assert_eq!(fs::read(&foreign.path).unwrap(), before);
}

#[test]
fn shell_actions_reject_stale_and_foreign_records_before_dispatch() {
    use snapvault_core::controller::Controller;
    let tmp = Scratch::new();
    let other = Scratch::new();
    let vault = tmp.vault();
    let original = vault.save_png(&png(87), "Editor").unwrap();
    let foreign = other.vault().save_png(&png(91), "Editor").unwrap();
    let mut tampered = original.clone();
    tampered.path = foreign.path.clone();
    let controller = Controller::new(vault.clone(), false).unwrap();
    for record in [&foreign, &tampered] {
        assert!(controller.open_file(record).is_err());
        assert!(controller.open_folder(Some(record)).is_err());
    }
    let renamed = vault.rename(&original, "Updated capture").unwrap();
    assert!(controller.open_file(&original).is_err());
    assert!(controller.open_folder(Some(&original)).is_err());
    assert!(renamed.path.is_file());
    assert_eq!(fs::read(&foreign.path).unwrap(), png(91));
}

#[test]
fn isolated_preview_is_paused_and_cannot_turn_on_live_monitoring() {
    use snapvault_core::controller::Controller;
    let tmp = Scratch::new();
    let vault = tmp.vault();
    let mut controller = Controller::new(vault.clone(), false).unwrap();
    assert!(!controller.active());
    assert!(!controller.watch_folder());
    assert!(controller.toggle().is_err());
    assert!(!controller.active());
    assert!(controller.records().unwrap().is_empty());
}

#[test]
fn startup_capture_requires_a_valid_explicit_consent_flag() {
    use snapvault_core::startup::parse_monitor_flags;
    for flags in [0, 2, 4, 5, 6, 7, 0x8000_0001, u32::MAX] {
        assert_eq!(
            parse_monitor_flags(flags),
            (false, false),
            "unexpected monitoring consent for unknown or invalid flag {flags}"
        );
    }
    assert_eq!(parse_monitor_flags(1), (true, false));
    assert_eq!(parse_monitor_flags(3), (true, true));
}

#[test]
fn fixture_cannot_enable_or_disable_real_startup_or_monitoring() {
    use snapvault_core::controller::Controller;
    let tmp = Scratch::new();
    let mut c = Controller::new(tmp.vault(), false).unwrap();
    assert!(!c.startup_enabled().unwrap());
    assert!(!c.monitor_at_startup());
    assert!(!c.has_tray());
    assert!(!c.launch_in_background());
    for on in [true, false] {
        assert!(c.set_startup_enabled(on).is_err());
        assert!(c.set_monitor_at_startup(on).is_err());
    }
    assert!(c.set_watch_folder(true).is_ok());
    assert!(c.watch_folder());
    assert!(c.toggle().is_err(), "fixture must not access live capture source");
    assert!(!c.active());
    assert!(!c.monitor_at_startup());
}

#[test]
fn app_organization_creates_readable_separate_named_folders_and_retains_metadata() {
    let tmp = Scratch::new();
    let vault = tmp.vault();
    vault.ensure_root().unwrap();
    let manually_named_group = vault.root_dir().join("Chrome");
    fs::create_dir(&manually_named_group).unwrap();
    let untouched = manually_named_group.join("Existing manual screenshot.png");
    let original = png(44);
    fs::write(&untouched, &original).unwrap();

    for (i, app) in ["Chrome", "Discord", "Roblox"].into_iter().enumerate() {
        let capture = vault.save_png(&png(50 + i as u8), app).unwrap();
        assert_eq!(capture.app, app);
        assert_eq!(capture.path.parent().unwrap(), vault.root_dir().join(app));
        assert_eq!((capture.width, capture.height), (8, 4));
        assert_inside(&capture.path, vault.root_dir());
    }
    let reopened = tmp.vault().records().unwrap();
    assert_eq!(reopened.len(), 3, "only Nexus-managed captures should be indexed");
    for app in ["Chrome", "Discord", "Roblox"] {
        let stored = reopened.iter().find(|c| c.app == app).unwrap();
        assert_eq!(stored.path.parent().unwrap(), vault.root_dir().join(app));
    }
    assert_eq!(fs::read(&untouched).unwrap(), original);
}

#[test]
fn unlabelled_or_reserved_windows_apps_use_a_safe_unknown_folder() {
    let tmp = Scratch::new();
    let vault = tmp.vault();
    for label in ["", "   ", "...", "CON", "NUL.txt", "COM¹", "LPT²", "Unknown app"] {
        let capture = vault.save_png(&png(66), label).unwrap();
        assert_eq!(capture.app, "Unknown app", "unexpected label for {label:?}");
        assert_eq!(capture.path.parent().unwrap(), vault.root_dir().join("Unknown app"));
        assert_inside(&capture.path, vault.root_dir());
    }
    assert_eq!(tmp.vault().records().unwrap().len(), 8);
}

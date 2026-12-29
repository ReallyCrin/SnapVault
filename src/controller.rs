//! Coordinates the UI, capture worker and the local-only library.
use crate::core::{Capture, CaptureMonitor, Vault};
use crate::native::NativeSource;
use crate::shell::open_local;
use crate::tray::{Tray, TrayAction};
use std::io;
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, RecvTimeoutError, Sender},
    Arc, Mutex,
};
use std::thread::{self, JoinHandle};
use std::time::Duration;

enum Command {
    Arm(u64, bool, Sender<io::Result<()>>),
    Disarm,
    Close,
}
struct Worker {
    tx: Sender<Command>,
    join: Option<JoinHandle<()>>,
}
struct Control {
    tx: Sender<Command>,
    generation: Arc<Mutex<u64>>,
    active: Arc<AtomicBool>,
    watch_folder: AtomicBool,
    consented: AtomicBool,
    op: Mutex<()>,
}
fn unavailable() -> io::Error {
    io::Error::other("The capture worker is unavailable. Restart Nexus to try again.")
}
impl Control {
    fn change(&self, requested: Option<bool>, visible_consent: bool) -> io::Result<bool> {
        let _guard = self.op.lock().map_err(|_| unavailable())?;
        let on = requested.unwrap_or(!self.active.load(Ordering::Acquire));
        if on == self.active.load(Ordering::Acquire) {
            return Ok(on);
        }
        if on && !visible_consent && !self.consented.load(Ordering::Acquire) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Open Nexus to allow screenshot monitoring first.",
            ));
        }
        let epoch = {
            let mut n = self.generation.lock().map_err(|_| unavailable())?;
            *n = n.wrapping_add(1);
            *n
        };
        if !on {
            self.active.store(false, Ordering::Release);
            self.tx.send(Command::Disarm).map_err(|_| unavailable())?;
            return Ok(false);
        }
        let (tx, rx) = mpsc::channel();
        let arm = self
            .tx
            .send(Command::Arm(
                epoch,
                self.watch_folder.load(Ordering::Acquire),
                tx,
            ))
            .map_err(|_| unavailable())
            .and_then(|_| {
                rx.recv_timeout(Duration::from_secs(5))
                    .map_err(|_| unavailable())?
            });
        if let Err(e) = arm {
            if let Ok(mut x) = self.generation.lock() {
                *x = epoch.wrapping_add(1);
            }
            let _ = self.tx.send(Command::Disarm);
            self.active.store(false, Ordering::Release);
            return Err(e);
        }
        self.consented.store(true, Ordering::Release);
        self.active.store(true, Ordering::Release);
        Ok(true)
    }
}
pub struct Controller {
    vault: Vault,
    worker: Option<Worker>,
    updates: Receiver<String>,
    posts: Sender<String>,
    control: Option<Arc<Control>>,
    generation: Arc<Mutex<u64>>,
    tray: Option<Tray>,
    tray_actions: Receiver<TrayAction>,
    tray_posts: Sender<TrayAction>,
    background: bool,
    local_folder_choice: bool,
}
impl Controller {
    pub fn new(vault: Vault, live: bool) -> io::Result<Self> {
        let (post, updates) = mpsc::channel();
        let (tray_posts, tray_actions) = mpsc::channel();
        let generation = Arc::new(Mutex::new(0u64));
        let (worker, control) = if live {
            let (tx, commands) = mpsc::channel();
            let v = vault.clone();
            let g = generation.clone();
            let worker_post = post.clone();
            let join = thread::Builder::new()
                .name("nexus-capture".into())
                .spawn(move || capture_loop(commands, worker_post, g, v))?;
            let control = Arc::new(Control {
                tx: tx.clone(),
                generation: generation.clone(),
                active: Arc::new(AtomicBool::new(false)),
                watch_folder: AtomicBool::new(false),
                consented: AtomicBool::new(false),
                op: Mutex::new(()),
            });
            (
                Some(Worker {
                    tx,
                    join: Some(join),
                }),
                Some(control),
            )
        } else {
            (None, None)
        };
        Ok(Self {
            vault,
            updates,
            posts: post,
            generation,
            worker,
            control,
            tray: None,
            tray_actions,
            tray_posts,
            background: live && std::env::args_os().any(|a| a == "--background"),
            local_folder_choice: false,
        })
    }
    pub fn root_dir(&self) -> &Path {
        self.vault.root_dir()
    }
    pub fn records(&self) -> io::Result<Vec<Capture>> {
        self.vault.records()
    }
    pub fn active(&self) -> bool {
        self.control
            .as_ref()
            .is_some_and(|c| c.active.load(Ordering::Acquire))
    }
    pub fn watch_folder(&self) -> bool {
        self.control
            .as_ref()
            .map(|c| c.watch_folder.load(Ordering::Acquire))
            .unwrap_or(self.local_folder_choice)
    }
    pub fn set_watch_folder(&mut self, enabled: bool) -> io::Result<()> {
        if let Some(c) = self.control.as_ref() {
            let _guard = c.op.lock().map_err(|_| unavailable())?;
            if c.active.load(Ordering::Acquire) {
                return Err(io::Error::other(
                    "Pause monitoring before changing sources.",
                ));
            }
            if let Ok(flags) = crate::startup::monitor_flags() {
                let (auto, folder) = crate::startup::parse_monitor_flags(flags);
                if auto && folder != enabled {
                    crate::startup::set_monitor_flags(0)?;
                }
            }
            c.watch_folder.store(enabled, Ordering::Release);
            // A newly chosen source needs fresh consent, even within this run.
            c.consented.store(false, Ordering::Release);
        }
        self.local_folder_choice = enabled;
        Ok(())
    }
    pub fn toggle(&mut self) -> io::Result<bool> {
        self.control
            .as_ref()
            .ok_or_else(|| io::Error::other("Monitoring is disabled in preview mode."))?
            .change(None, true)
    }
    pub fn startup_enabled(&self) -> io::Result<bool> {
        if self.control.is_none() {
            return Ok(false);
        }
        crate::startup::enabled()
    }
    pub fn set_startup_enabled(&self, enabled: bool) -> io::Result<()> {
        if self.control.is_none() {
            return Err(io::Error::other(
                "Startup settings are unavailable in preview mode.",
            ));
        }
        if !enabled {
            crate::startup::set_monitor_flags(0)?;
        }
        crate::startup::set_enabled(enabled, &std::env::current_exe()?)
    }
    pub fn monitor_at_startup(&self) -> bool {
        self.control.is_some()
            && crate::startup::monitor_flags()
                .map(crate::startup::parse_monitor_flags)
                .is_ok_and(|x| x.0)
    }
    pub fn set_monitor_at_startup(&self, enabled: bool) -> io::Result<()> {
        let c = self
            .control
            .as_ref()
            .ok_or_else(|| io::Error::other("Startup settings are unavailable in preview mode."))?;
        let _guard = c.op.lock().map_err(|_| unavailable())?;
        if enabled && !c.consented.load(Ordering::Acquire) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Start monitoring and approve the capture sources first.",
            ));
        }
        let flags = if enabled {
            1 | if c.watch_folder.load(Ordering::Acquire) {
                2
            } else {
                0
            }
        } else {
            0
        };
        crate::startup::set_monitor_flags(flags)
    }
    pub fn has_tray(&self) -> bool {
        self.tray.is_some()
    }
    pub fn launch_in_background(&self) -> bool {
        self.background && self.has_tray()
    }
    pub fn tray_action(&self) -> Option<TrayAction> {
        self.tray_actions.try_recv().ok()
    }
    pub fn tray(&mut self, cc: &eframe::CreationContext<'_>) -> io::Result<()> {
        let result = self.init_tray(cc);
        // Optional diagnostic for the isolated synthetic fixture only.
        // Never logs paths or capture data, and never runs for normal startup.
        if std::env::args_os().skip(1).eq(["--tray-demo"]) {
            if let Some(log) =
                std::env::var_os("NEXUS_TRAY_SMOKE_LOG").map(std::path::PathBuf::from)
            {
                let temp = std::fs::canonicalize(std::env::temp_dir()).ok();
                let parent = log.parent().and_then(|p| std::fs::canonicalize(p).ok());
                if log.is_absolute()
                    && parent.zip(temp).is_some_and(|(p, t)| p.starts_with(t))
                    && log
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("txt"))
                {
                    use std::io::Write;
                    if let Ok(mut file) = std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&log)
                    {
                        let _ = writeln!(file, "tray initialization result: {:?}", result);
                    }
                }
            }
        }
        result
    }
    fn init_tray(&mut self, cc: &eframe::CreationContext<'_>) -> io::Result<()> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let control_live = self.control.clone();
        let fixture = control_live.is_none() && std::env::args_os().any(|a| a == "--tray-demo");
        if control_live.is_none() && !fixture {
            return Ok(());
        }
        if self.tray.is_some() {
            return Ok(());
        }
        let hwnd = match cc.window_handle().map_err(io::Error::other)?.as_raw() {
            RawWindowHandle::Win32(w) => w.hwnd.get(),
            _ => return Err(io::Error::other("Nexus could not access the Windows tray.")),
        };
        let sender = self.tray_posts.clone();
        if fixture {
            let posts = self.posts.clone();
            self.tray = Some(Tray::new(
                hwnd,
                cc.egui_ctx.clone(),
                Arc::new(AtomicBool::new(false)),
                Box::new(move |action| {
                    let visible_action = if matches!(action, TrayAction::Toggle) {
                        let _ =
                            posts.send("Monitoring is disabled in synthetic tray preview.".into());
                        TrayAction::Show
                    } else {
                        action
                    };
                    let _ = sender.send(visible_action);
                    true
                }),
            )?);
            return Ok(());
        }
        let c = control_live.expect("live controller");
        let posts = self.posts.clone();
        let control = c.clone();
        self.tray = Some(Tray::new(
            hwnd,
            cc.egui_ctx.clone(),
            c.active.clone(),
            Box::new(move |action| match action {
                TrayAction::Show => {
                    let _ = sender.send(TrayAction::Show);
                    true
                }
                TrayAction::Quit => {
                    let _ = control.change(Some(false), false);
                    let _ = sender.send(TrayAction::Quit);
                    true
                }
                TrayAction::Toggle => {
                    if !control.active.load(Ordering::Acquire)
                        && !control.consented.load(Ordering::Acquire)
                    {
                        let _ = sender.send(TrayAction::Toggle);
                        return true;
                    }
                    match control.change(None, false) {
                        Ok(on) => {
                            let _ = posts.send(
                                if on {
                                    "Monitoring resumed."
                                } else {
                                    "Monitoring paused."
                                }
                                .into(),
                            );
                            false
                        }
                        Err(e) => {
                            let _ = posts.send(format!("Could not change monitoring: {e}"));
                            let _ = sender.send(TrayAction::Show);
                            true
                        }
                    }
                }
            }),
        )?);
        // A normal launch always begins paused. Sign-in can restore only a
        // separate, explicitly consented source preference.
        if self.background {
            if let Ok(flags) = crate::startup::monitor_flags() {
                let (enabled, folder) = crate::startup::parse_monitor_flags(flags);
                if enabled {
                    c.watch_folder.store(folder, Ordering::Release);
                    c.consented.store(true, Ordering::Release);
                    match c.change(Some(true), false) {
                        Ok(_) => {
                            let _ = self
                                .posts
                                .send("Monitoring started at sign-in, as requested.".into());
                        }
                        Err(e) => {
                            let _ = self
                                .posts
                                .send(format!("Startup monitoring could not start: {e}"));
                        }
                    }
                }
            }
        }
        Ok(())
    }
    pub fn rename(&self, c: &Capture, name: &str) -> io::Result<Capture> {
        self.vault.rename(c, name)
    }
    pub fn open_file(&self, c: &Capture) -> io::Result<()> {
        open_local(&self.vault.verify(c)?.path)
    }
    pub fn open_folder(&self, c: Option<&Capture>) -> io::Result<()> {
        if let Some(c) = c {
            let actual = self.vault.verify(c)?;
            return open_local(
                actual
                    .path
                    .parent()
                    .ok_or_else(|| io::Error::other("Missing folder."))?,
            );
        }
        self.vault.ensure_root()?;
        open_local(self.root_dir())
    }
    pub fn open_licenses(&self) -> io::Result<()> {
        open_licenses()
    }
    pub fn poll_updates(&self) -> Vec<String> {
        self.updates.try_iter().collect()
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        self.tray.take();
        if let Ok(mut x) = self.generation.lock() {
            *x = 0;
        }
        if let Some(w) = self.worker.as_mut() {
            let _ = w.tx.send(Command::Close);
            if let Some(j) = w.join.take() {
                let _ = j.join();
            }
        }
    }
}
// An app process can be opened more than once, but only one monitoring worker
// per Windows logon session can hold the named capture lock.
#[cfg(windows)]
struct MonitorLock(*mut std::ffi::c_void);
#[cfg(windows)]
impl MonitorLock {
    fn acquire() -> io::Result<Self> {
        use std::ffi::c_void;
        #[link(name = "kernel32")]
        extern "system" {
            fn CreateMutexW(attrs: *mut c_void, owner: i32, name: *const u16) -> *mut c_void;
            fn GetLastError() -> u32;
            fn CloseHandle(h: *mut c_void) -> i32;
        }
        let name: Vec<u16> = "Local\\Nexus.Capture.8C2BB82A"
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let (h, e) = unsafe {
            let h = CreateMutexW(std::ptr::null_mut(), 0, name.as_ptr());
            (h, GetLastError())
        };
        if h.is_null() {
            return Err(io::Error::from_raw_os_error(e as i32));
        }
        if e == 183 {
            unsafe {
                CloseHandle(h);
            }
            return Err(io::Error::other(
                "Another Nexus window is already monitoring. Pause it first.",
            ));
        }
        Ok(Self(h))
    }
}
#[cfg(windows)]
impl Drop for MonitorLock {
    fn drop(&mut self) {
        #[link(name = "kernel32")]
        extern "system" {
            fn CloseHandle(h: *mut std::ffi::c_void) -> i32;
        }
        unsafe {
            CloseHandle(self.0);
        }
    }
}
#[cfg(not(windows))]
struct MonitorLock;
#[cfg(not(windows))]
impl MonitorLock {
    fn acquire() -> io::Result<Self> {
        Ok(Self)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    Clipboard,
    Folder,
}
#[derive(Default)]
struct CrossSourceHistory(std::collections::VecDeque<(u64, Origin, std::time::Instant)>);
impl CrossSourceHistory {
    fn paired(&mut self, key: u64, source: Origin, now: std::time::Instant) -> bool {
        self.0
            .retain(|(_, _, when)| now.duration_since(*when) <= Duration::from_secs(12));
        if let Some(i) = self
            .0
            .iter()
            .position(|(k, o, _)| *k == key && *o != source)
        {
            self.0.remove(i);
            true
        } else {
            false
        }
    }
    fn remember(&mut self, key: u64, source: Origin, now: std::time::Instant) {
        if self.0.len() >= 32 {
            self.0.pop_front();
        }
        self.0.push_back((key, source, now));
    }
}
struct Session {
    source: NativeSource,
    watcher: Option<crate::file_source::FileSource>,
    last_scan: std::time::Instant,
    monitor: CaptureMonitor,
    history: CrossSourceHistory,
    epoch: u64,
    _lock: MonitorLock,
}
impl Session {
    fn arm(v: &Vault, epoch: u64, folder: bool) -> io::Result<Self> {
        let lock = MonitorLock::acquire()?;
        let mut source = NativeSource::new()?;
        source.reset_attribution();
        let watcher = if folder {
            let pictures = v
                .root_dir()
                .parent()
                .ok_or_else(|| io::Error::other("No Pictures folder is available."))?;
            Some(crate::file_source::FileSource::new(
                pictures.join("Screenshots"),
            )?)
        } else {
            None
        };
        let mut monitor = CaptureMonitor::new();
        monitor.set_active(true, source.sequence());
        Ok(Self {
            source,
            watcher,
            monitor,
            history: CrossSourceHistory::default(),
            epoch,
            _lock: lock,
            last_scan: std::time::Instant::now(),
        })
    }
    fn process(
        &mut self,
        v: &Vault,
        gen: &Mutex<u64>,
        bytes: &[u8],
        app: &str,
        origin: Origin,
    ) -> io::Result<Option<Capture>> {
        let item = crate::core::validate(bytes, self.watcher.is_some())?;
        let g = gen.lock().map_err(|_| unavailable())?;
        if *g != self.epoch {
            return Ok(None);
        }
        let now = std::time::Instant::now();
        let key = item.fingerprint;
        if key.is_some_and(|k| self.history.paired(k, origin, now)) {
            return Ok(None);
        }
        let c = v.save_validated(item, app)?;
        if let Some(k) = key {
            self.history.remember(k, origin, now);
        }
        Ok(Some(c))
    }
    fn tick(&mut self, v: &Vault, g: &Mutex<u64>, post: &Sender<String>) {
        if g.lock().map(|n| *n != self.epoch).unwrap_or(true) {
            return;
        }
        let app = self.source.foreground_app();
        let seq = self.source.sequence();
        if self.monitor.pending(seq) {
            let read = self.source.read_png();
            if self.source.sequence() == seq {
                match read {
                    Ok(Some(png)) => {
                        let source_app = self.source.clipboard_app(&app);
                        // Clipboard owner lookup happens after the image read.
                        // Don't cross-label bytes with a newer clipboard event.
                        if self.source.sequence() == seq {
                            self.monitor.ack(seq);
                            report(
                                self.process(v, g, &png, &source_app, Origin::Clipboard),
                                post,
                            );
                        }
                    }
                    Ok(None) => self.monitor.ack(seq),
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                    Err(e) => {
                        self.monitor.ack(seq);
                        let _ = post.send(format!("Image skipped: {e}"));
                    }
                }
            }
        }
        if self.last_scan.elapsed() >= Duration::from_millis(750) {
            self.last_scan = std::time::Instant::now();
            if let Some(watcher) = &mut self.watcher {
                match watcher.poll() {
                    Ok(Some(png)) => report(self.process(v, g, &png, &app, Origin::Folder), post),
                    Ok(None) => {}
                    Err(e) => {
                        self.watcher = None;
                        let _ = post.send(format!(
                            "Folder import stopped: {e}. Clipboard monitoring is still on."
                        ));
                    }
                }
            }
        }
    }
}
fn report(outcome: io::Result<Option<Capture>>, post: &Sender<String>) {
    match outcome {
        Ok(Some(c)) => {
            let _ = post.send(format!("Saved a capture from {}.", c.app));
        }
        Ok(None) => {}
        Err(e) => {
            let _ = post.send(format!("Couldn't save this capture: {e}"));
        }
    }
}
fn capture_loop(
    rx: Receiver<Command>,
    post: Sender<String>,
    generation: Arc<Mutex<u64>>,
    v: Vault,
) {
    let mut session: Option<Session> = None;
    loop {
        let command = if session.is_some() {
            rx.recv_timeout(Duration::from_millis(260))
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match command {
            Ok(Command::Close) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(Command::Disarm) => session = None,
            Ok(Command::Arm(epoch, watch, reply)) => {
                let result = Session::arm(&v, epoch, watch).map(|s| session = Some(s));
                let _ = reply.send(result);
            }
            Err(RecvTimeoutError::Timeout) => {
                if let Some(s) = session.as_mut() {
                    s.tick(&v, &generation, &post);
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicate_source_pair_is_removed_but_same_source_repeats_are_saved() {
        let now = std::time::Instant::now();
        let mut h = CrossSourceHistory::default();
        h.remember(42, Origin::Clipboard, now);
        assert!(!h.paired(42, Origin::Clipboard, now));
        assert!(h.paired(42, Origin::Folder, now));
        assert!(!h.paired(42, Origin::Folder, now));
        h.remember(43, Origin::Folder, now);
        assert!(!h.paired(43, Origin::Clipboard, now + Duration::from_secs(16)));
    }
}
pub fn open_licenses() -> io::Result<()> {
    let path = std::env::temp_dir().join(format!("Nexus-Licenses-{}.txt", uuid::Uuid::new_v4()));
    let mut f = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)?;
    use std::io::Write;
    f.write_all(include_bytes!("../LICENSE"))?;
    f.write_all(b"\r\n\r\n")?;
    f.write_all(include_bytes!("../docs/THIRD-PARTY-NOTICES.txt"))?;
    drop(f);
    open_local(&path)
}

#[cfg(test)]
mod consent_lifecycle_qa {
    //! These tests use a fake command receiver, never NativeSource or the registry.
    use super::*;

    fn control() -> (Control, Receiver<Command>) {
        let (tx, rx) = mpsc::channel();
        (
            Control {
                tx,
                generation: Arc::new(Mutex::new(0)),
                active: Arc::new(AtomicBool::new(false)),
                watch_folder: AtomicBool::new(false),
                consented: AtomicBool::new(false),
                op: Mutex::new(()),
            },
            rx,
        )
    }

    #[test]
    fn unconsented_tray_request_never_arms_a_capture_worker() {
        let (c, rx) = control();
        let err = c.change(Some(true), false).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        assert!(!c.active.load(Ordering::Acquire));
        assert!(!c.consented.load(Ordering::Acquire));
        assert_eq!(*c.generation.lock().unwrap(), 0);
        assert!(matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
    }

    #[test]
    fn consented_arm_pause_resume_and_quit_have_distinct_worker_epochs() {
        let (c, rx) = control();
        let mock = thread::spawn(move || {
            for expected_epoch in [1, 3] {
                match rx.recv_timeout(Duration::from_secs(2)).unwrap() {
                    Command::Arm(epoch, folder, reply) => {
                        assert_eq!(epoch, expected_epoch);
                        assert!(!folder);
                        reply.send(Ok(())).unwrap();
                    }
                    _ => panic!("expected one new monitoring epoch"),
                }
                assert!(matches!(
                    rx.recv_timeout(Duration::from_secs(2)).unwrap(),
                    Command::Disarm
                ));
            }
            assert!(matches!(
                rx.recv_timeout(Duration::from_secs(2)),
                Err(RecvTimeoutError::Disconnected)
            ));
        });

        assert!(c.change(None, true).unwrap());
        assert!(c.active.load(Ordering::Acquire));
        assert!(c.consented.load(Ordering::Acquire));
        assert_eq!(*c.generation.lock().unwrap(), 1);
        assert!(!c.change(Some(false), false).unwrap());
        assert!(!c.active.load(Ordering::Acquire));
        assert_eq!(*c.generation.lock().unwrap(), 2);
        assert!(c.change(None, false).unwrap());
        assert_eq!(*c.generation.lock().unwrap(), 3);
        assert!(!c.change(Some(false), false).unwrap());
        assert!(!c.active.load(Ordering::Acquire));
        assert_eq!(*c.generation.lock().unwrap(), 4);
        assert!(!c.change(Some(false), false).unwrap()); // already paused: no duplicate command
        drop(c);
        mock.join().unwrap();
    }

    #[test]
    fn failed_arm_never_grants_consent_or_leaves_active_state() {
        let (c, rx) = control();
        let mock = thread::spawn(move || {
            match rx.recv_timeout(Duration::from_secs(2)).unwrap() {
                Command::Arm(1, false, reply) => {
                    reply
                        .send(Err(io::Error::other("synthetic arm failed")))
                        .unwrap();
                }
                _ => panic!("expected attempted monitoring"),
            }
            assert!(matches!(
                rx.recv_timeout(Duration::from_secs(2)).unwrap(),
                Command::Disarm
            ));
            assert!(matches!(
                rx.recv_timeout(Duration::from_secs(2)),
                Err(RecvTimeoutError::Disconnected)
            ));
        });
        assert!(c.change(None, true).is_err());
        assert!(!c.active.load(Ordering::Acquire));
        assert!(!c.consented.load(Ordering::Acquire));
        assert_eq!(*c.generation.lock().unwrap(), 2);
        assert_eq!(
            c.change(None, false).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        drop(c);
        mock.join().unwrap();
    }
}

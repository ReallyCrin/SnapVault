//! Coordinates the UI, capture worker and the local-only library.
use crate::core::{Capture, CaptureMonitor, Vault};
use crate::native::NativeSource;
use std::io;
use std::path::Path;
use std::sync::{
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
pub struct Controller {
    watch_folder: bool,
    vault: Vault,
    worker: Option<Worker>,
    updates: Receiver<String>,
    generation: Arc<Mutex<u64>>,
}
fn unavailable() -> io::Error {
    io::Error::other("The capture worker is unavailable. Restart Nexus to try again.")
}
impl Controller {
    pub fn new(vault: Vault, live: bool) -> io::Result<Self> {
        let (post, updates) = mpsc::channel();
        let generation = Arc::new(Mutex::new(0u64));
        let worker = if live {
            let (tx, commands) = mpsc::channel();
            let v = vault.clone();
            let g = generation.clone();
            let join = thread::Builder::new()
                .name("nexus-capture".into())
                .spawn(move || capture_loop(commands, post, g, v))?;
            Some(Worker {
                tx,
                join: Some(join),
            })
        } else {
            None
        };
        Ok(Self {
            watch_folder: false,
            vault,
            updates,
            generation,
            worker,
        })
    }
    pub fn root_dir(&self) -> &Path {
        self.vault.root_dir()
    }
    pub fn records(&self) -> io::Result<Vec<Capture>> {
        self.vault.records()
    }
    pub fn active(&self) -> bool {
        self.generation.lock().map(|v| *v % 2 != 0).unwrap_or(false)
    }
    pub fn watch_folder(&self) -> bool {
        self.watch_folder
    }
    pub fn set_watch_folder(&mut self, enabled: bool) -> io::Result<()> {
        if self.active() {
            return Err(io::Error::other(
                "Pause monitoring before changing sources.",
            ));
        }
        self.watch_folder = enabled;
        Ok(())
    }
    pub fn toggle(&mut self) -> io::Result<bool> {
        let worker = self
            .worker
            .as_ref()
            .ok_or_else(|| io::Error::other("Monitoring is disabled in preview mode."))?;
        let epoch = {
            let mut n = self.generation.lock().map_err(|_| unavailable())?;
            *n = n.wrapping_add(1);
            *n
        };
        if epoch % 2 == 0 {
            worker.tx.send(Command::Disarm).map_err(|_| unavailable())?;
            return Ok(false);
        }
        let (tx, rx) = mpsc::channel();
        let arm = worker
            .tx
            .send(Command::Arm(epoch, self.watch_folder, tx))
            .map_err(|_| unavailable())
            .and_then(|_| {
                rx.recv_timeout(Duration::from_secs(5))
                    .map_err(|_| unavailable())?
            });
        if let Err(e) = arm {
            if let Ok(mut x) = self.generation.lock() {
                *x = epoch.wrapping_add(1);
            }
            let _ = worker.tx.send(Command::Disarm);
            return Err(e);
        }
        Ok(true)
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
                        self.monitor.ack(seq);
                        report(self.process(v, g, &png, &app, Origin::Clipboard), post);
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
#[cfg(windows)]
fn open_local(path: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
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
    }
    let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let verb: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
    let rc = unsafe {
        ShellExecuteW(
            0,
            verb.as_ptr(),
            path.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    if rc <= 32 {
        return Err(io::Error::other(
            "Windows could not open the file or folder.",
        ));
    }
    Ok(())
}
#[cfg(not(windows))]
fn open_local(_: &Path) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Windows only."))
}

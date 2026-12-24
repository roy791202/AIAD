//! Windows FS notify → [`crate::SourceEvent`] (PD-LISTEN-02).
//!
//! Real OS watcher is `#[cfg(windows)]` + feature `os-notify`. Fake path uses
//! [`crate::FakeFsSource`] via [`FsNotifySource`] so unit tests never need OS.

use std::path::Path;

use crate::fake::FakeFsSource;
use crate::source::SourceEvent;

/// Drainable FS notify source (fake or OS).
pub trait FsNotifySource: Send {
    /// Project root being watched (canonical display path).
    fn root(&self) -> &Path;

    /// Whether the watcher is still active.
    fn is_running(&self) -> bool;

    /// Drain pending notifications as listen [`SourceEvent`]s.
    fn drain(&mut self) -> Vec<SourceEvent>;

    /// Stop watching. After this, [`drain`] returns empty for new OS events;
    /// dropping the adapter must not leave a live OS watch handle.
    fn stop(&mut self);
}

/// Adapter／notify errors (path missing, OS watch failed, unsupported platform).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotifyError {
    pub message: String,
}

impl NotifyError {
    pub fn new(msg: impl Into<String>) -> Self {
        Self {
            message: msg.into(),
        }
    }
}

impl std::fmt::Display for NotifyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for NotifyError {}

impl FsNotifySource for FakeFsSource {
    fn root(&self) -> &Path {
        Path::new("(fake)")
    }

    fn is_running(&self) -> bool {
        true
    }

    fn drain(&mut self) -> Vec<SourceEvent> {
        FakeFsSource::drain(self)
    }

    fn stop(&mut self) {
        let _ = FakeFsSource::drain(self);
    }
}

/// Push all drained source events into an [`crate::EventBridge`].
pub fn pump_into_bridge(
    source: &mut dyn FsNotifySource,
    bridge: &mut crate::EventBridge,
) -> usize {
    let events = source.drain();
    let n = events.len();
    for ev in events {
        bridge.push(ev);
    }
    n
}

#[cfg(all(windows, feature = "os-notify"))]
mod win {
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{self, Receiver, TryRecvError};

    use notify::event::ModifyKind;
    use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

    use super::{FsNotifySource, NotifyError};
    use crate::source::{FsChangeKind, SourceEvent};

    /// Windows FS watcher (ReadDirectoryChanges via `notify`) scoped to a project root.
    pub struct WinFsNotify {
        root: PathBuf,
        watcher: Option<RecommendedWatcher>,
        rx: Receiver<notify::Result<Event>>,
        running: bool,
    }

    impl WinFsNotify {
        /// Start a recursive watch on `root` (must exist and be a directory).
        pub fn watch(root: impl AsRef<Path>) -> Result<Self, NotifyError> {
            let root = root
                .as_ref()
                .canonicalize()
                .map_err(|e| NotifyError::new(format!("canonicalize root: {e}")))?;
            if !root.is_dir() {
                return Err(NotifyError::new(format!(
                    "root is not a directory: {}",
                    root.display()
                )));
            }

            let (tx, rx) = mpsc::channel();
            let mut watcher = RecommendedWatcher::new(
                move |res| {
                    let _ = tx.send(res);
                },
                Config::default(),
            )
            .map_err(|e| NotifyError::new(format!("create watcher: {e}")))?;

            watcher
                .watch(&root, RecursiveMode::Recursive)
                .map_err(|e| NotifyError::new(format!("watch {}: {e}", root.display())))?;

            Ok(Self {
                root,
                watcher: Some(watcher),
                rx,
                running: true,
            })
        }

        fn discard_pending(&self) {
            while self.rx.try_recv().is_ok() {}
        }
    }

    impl FsNotifySource for WinFsNotify {
        fn root(&self) -> &Path {
            &self.root
        }

        fn is_running(&self) -> bool {
            self.running
        }

        fn drain(&mut self) -> Vec<SourceEvent> {
            if !self.running {
                self.discard_pending();
                return Vec::new();
            }
            let mut out = Vec::new();
            loop {
                match self.rx.try_recv() {
                    Ok(Ok(event)) => {
                        for ev in map_event(&self.root, event) {
                            out.push(ev);
                        }
                    }
                    Ok(Err(_)) => {
                        // OS notify error — skip; host may stop.
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        self.running = false;
                        break;
                    }
                }
            }
            out
        }

        /// `notify` only passes the request on to its own thread, so the OS watch may
        /// still be open for a moment when this returns, and changes made in that moment
        /// may still arrive here. `drain` throws them away; `watch` starts with a queue
        /// of its own.
        fn stop(&mut self) {
            if let Some(mut w) = self.watcher.take() {
                let _ = w.unwatch(&self.root);
            }
            self.running = false;
            // Drop any pending events so stop is a hard cut for new observation.
            self.discard_pending();
        }
    }

    impl Drop for WinFsNotify {
        fn drop(&mut self) {
            self.stop();
        }
    }

    fn map_event(root: &Path, event: Event) -> Vec<SourceEvent> {
        let kind = map_kind(event.kind);
        let mut out = Vec::new();
        for path in event.paths {
            if !is_under_root(root, &path) {
                continue;
            }
            let display = path_to_string(&path);
            out.push(SourceEvent::fs(display, kind));
        }
        out
    }

    fn map_kind(kind: EventKind) -> FsChangeKind {
        match kind {
            EventKind::Create(_) => FsChangeKind::Create,
            EventKind::Modify(ModifyKind::Name(_)) => FsChangeKind::Rename,
            EventKind::Modify(_) => FsChangeKind::Modify,
            EventKind::Remove(_) => FsChangeKind::Remove,
            EventKind::Any | EventKind::Access(_) | EventKind::Other => FsChangeKind::Any,
        }
    }

    fn is_under_root(root: &Path, path: &Path) -> bool {
        if path.starts_with(root) {
            return true;
        }
        let root_s = root.to_string_lossy().replace('\\', "/").to_lowercase();
        let path_s = path.to_string_lossy().replace('\\', "/").to_lowercase();
        path_s.starts_with(&root_s)
    }

    fn path_to_string(path: &Path) -> String {
        path.to_string_lossy().replace('\\', "/")
    }

    #[cfg(test)]
    mod tests {
        use std::fs;
        use std::sync::mpsc::Sender;
        use std::time::{Duration, Instant};

        use notify::event::CreateKind;

        use super::*;

        struct Root(PathBuf);

        impl Root {
            fn new(name: &str) -> Self {
                let dir = format!("eluslot-fs-stop-{name}-{}", std::process::id());
                let dir = std::env::temp_dir().join(dir);
                let _ = fs::remove_dir_all(&dir);
                fs::create_dir(&dir).expect("temp root");
                Self(dir)
            }
        }

        impl Drop for Root {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        /// Puts the test in the place of the watch thread of `notify`, which goes on
        /// for a moment after `stop` has returned.
        fn as_watch_thread(watcher: &mut WinFsNotify) -> Sender<notify::Result<Event>> {
            let (tx, rx) = mpsc::channel();
            watcher.rx = rx;
            tx
        }

        fn created(watcher: &WinFsNotify, name: &str) -> notify::Result<Event> {
            let kind = EventKind::Create(CreateKind::Any);
            Ok(Event::new(kind).add_path(watcher.root.join(name)))
        }

        #[test]
        fn test_should_drain_nothing_when_an_event_arrives_after_stop() {
            let root = Root::new("late");
            let mut watcher = WinFsNotify::watch(&root.0).expect("watch");
            let thread = as_watch_thread(&mut watcher);
            thread.send(created(&watcher, "running")).unwrap();
            assert_eq!(watcher.drain().len(), 1, "a running watch passes it on");

            thread.send(created(&watcher, "before-stop")).unwrap();
            watcher.stop();
            for name in ["late-1", "late-2"] {
                let _ = thread.send(created(&watcher, name));
                assert_eq!(watcher.drain(), Vec::new(), "{name}");
                assert!(!watcher.is_running());
            }
        }

        #[test]
        fn test_should_stay_stopped_when_stop_is_called_again() {
            let root = Root::new("again");
            let mut watcher = WinFsNotify::watch(&root.0).expect("watch");
            let thread = as_watch_thread(&mut watcher);
            for name in ["first", "second", "third"] {
                watcher.stop();
                let _ = thread.send(created(&watcher, name));
                assert!(!watcher.is_running(), "{name}");
                assert_eq!(watcher.drain(), Vec::new(), "{name}");
            }
        }

        #[test]
        fn test_should_see_only_new_changes_when_watching_again_after_stop() {
            let root = Root::new("rewatch");
            let mut old = WinFsNotify::watch(&root.0).expect("watch");
            let thread = as_watch_thread(&mut old);
            old.stop();

            let mut new = WinFsNotify::watch(&root.0).expect("watch again");
            assert!(new.is_running());
            let _ = thread.send(created(&old, "left-over"));
            fs::write(root.0.join("fresh"), b"x").expect("write");

            let deadline = Instant::now() + Duration::from_secs(20);
            let mut seen = Vec::new();
            let is = |e: &SourceEvent, name: &str| format!("{e:?}").contains(name);
            while !seen.iter().any(|e| is(e, "fresh")) {
                assert!(Instant::now() < deadline, "no event for the file: {seen:?}");
                seen.extend(new.drain());
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(!seen.iter().any(|e| is(e, "left-over")), "{seen:?}");
            assert_eq!(old.drain(), Vec::new(), "the stopped one stays silent");
        }
    }
}

#[cfg(all(windows, feature = "os-notify"))]
pub use win::WinFsNotify;

/// Placeholder when OS notify is unavailable (non-Windows or feature off).
#[cfg(not(all(windows, feature = "os-notify")))]
pub struct WinFsNotify;

#[cfg(not(all(windows, feature = "os-notify")))]
impl WinFsNotify {
    /// Real Windows watcher is out of scope / feature-gated on this build.
    pub fn watch(_root: impl AsRef<Path>) -> Result<Self, NotifyError> {
        Err(NotifyError::new(
            "WinFsNotify requires Windows + feature os-notify (macOS/Linux watcher out of scope)",
        ))
    }
}

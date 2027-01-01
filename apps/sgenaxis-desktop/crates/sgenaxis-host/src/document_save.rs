//! PD-UNSAVED-CLOSE-01: the one way in which the documents of a project are saved.
//!
//! A save says which text it replaces. The file is read again right before it is written, so
//! what somebody else saved in the meantime, also while the user was asked, is never lost.
//! The saves of this program wait for each other. Another program can still write between the
//! last comparison and the replacement, which are two operations of the system.

use std::sync::{Mutex, PoisonError};

use eluslot_ports::{FileSystemPort, PortError};

use crate::error::HostError;
use crate::uidesign_doc::join_project_rel;

/// In every refusal because of another content; the UI asks again when it sees it.
pub const DOCUMENT_CHANGED: &str = "檔案已變更";

/// Held from the comparison to the end of the write.
static SAVING: Mutex<()> = Mutex::new(());

/// What a save replaces.
#[derive(Debug, Clone, Copy, Default)]
pub struct Replaces<'a> {
    /// The text the file has; `None`: there is no file.
    pub expected: Option<&'a str>,
    /// Keep the replaced file under another name.
    pub backup: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedDocument {
    pub path: String,
    /// The copy of the replaced file, relative to the project.
    pub backup: Option<String>,
}

/// Writes `contents` to `rel_path` if the file is still what `replaces` says; else nothing
/// is written.
pub fn save_document(
    fs: &dyn FileSystemPort,
    project_root: &str,
    rel_path: &str,
    replaces: Replaces,
    contents: &str,
) -> Result<SavedDocument, HostError> {
    let path = join_project_rel(project_root, rel_path)?;
    let _saving = SAVING.lock().unwrap_or_else(PoisonError::into_inner);

    let found = read_now(fs, &path)?;
    if found.as_deref() != replaces.expected.map(str::as_bytes) {
        return Err(changed());
    }
    if let Some(folder) = std::path::Path::new(&path).parent() {
        fs.create_dir_all(&folder.to_string_lossy())
            .map_err(|e| HostError::Settings(format!("mkdir for save: {e}")))?;
    }
    let mut backup = None;
    if let (true, Some(original)) = (replaces.backup, &found) {
        backup = Some(write_backup(fs, project_root, rel_path, original)?);
        if read_now(fs, &path)? != found {
            return Err(changed());
        }
    }
    fs.write_atomic(&path, contents.as_bytes())
        .map_err(|e| HostError::Settings(format!("write file: {e}")))?;
    Ok(SavedDocument { path, backup })
}

fn changed() -> HostError {
    HostError::Settings(format!("{DOCUMENT_CHANGED}，沒有寫入。"))
}

fn read_now(fs: &dyn FileSystemPort, path: &str) -> Result<Option<Vec<u8>>, HostError> {
    match fs.read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(PortError::NotFound(_)) => Ok(None),
        Err(e) => Err(HostError::Settings(format!("read before save: {e}"))),
    }
}

/// Copies `original` next to `rel_path` under a name that no file has yet.
fn write_backup(
    fs: &dyn FileSystemPort,
    project_root: &str,
    rel_path: &str,
    original: &[u8],
) -> Result<String, HostError> {
    let (stem, extension) = rel_path.rsplit_once('.').unwrap_or((rel_path, "bak"));
    for number in 1..10_000 {
        let rel = format!("{stem}.backup-{number}.{extension}");
        let path = join_project_rel(project_root, &rel)?;
        // Also a folder; a file that appears after this is refused below.
        if matches!(fs.exists(&path), Ok(true)) {
            continue;
        }
        match fs.create_new(&path, original) {
            Ok(()) => return Ok(rel),
            Err(PortError::AlreadyExists(_)) => {}
            Err(e) => return Err(HostError::Settings(format!("無法備份原檔，沒有覆蓋：{e}"))),
        }
    }
    Err(HostError::Settings(
        "備份檔太多，沒有覆蓋。請先整理備份檔。".into(),
    ))
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use eluslot_adapters::fake::FakeFileSystem;

    use super::*;

    const ROOT: &str = "/work/project";
    const REL: &str = "scene/default.ess";

    fn at(rel: &str) -> String {
        join_project_rel(ROOT, rel).unwrap()
    }

    fn save(
        fs: &dyn FileSystemPort,
        expected: Option<&str>,
        backup: bool,
        text: &str,
    ) -> Result<Option<String>, String> {
        save_document(fs, ROOT, REL, Replaces { expected, backup }, text)
            .map(|saved| saved.backup)
            .map_err(|e| e.to_string())
    }

    type Hook = Box<dyn Fn(&FakeFileSystem) -> Result<(), PortError> + Send + Sync>;

    /// Something happens right before an operation.
    #[derive(Default)]
    struct Hooked {
        files: FakeFileSystem,
        read: Option<Hook>,
        create: Option<Hook>,
        write: Option<Hook>,
    }

    impl Hooked {
        fn run(&self, hook: &Option<Hook>) -> Result<(), PortError> {
            hook.as_ref().map_or(Ok(()), |hook| hook(&self.files))
        }
    }

    impl FileSystemPort for Hooked {
        fn exists(&self, path: &str) -> Result<bool, PortError> {
            self.files.exists(path)
        }
        fn read_to_string(&self, path: &str) -> Result<String, PortError> {
            self.files.read_to_string(path)
        }
        fn read(&self, path: &str) -> Result<Vec<u8>, PortError> {
            let found = self.files.read(path);
            self.run(&self.read)?;
            found
        }
        fn write_atomic(&self, path: &str, contents: &[u8]) -> Result<(), PortError> {
            self.run(&self.write)?;
            self.files.write_atomic(path, contents)
        }
        fn create_new(&self, path: &str, contents: &[u8]) -> Result<(), PortError> {
            self.files.create_new(path, contents)?;
            self.run(&self.create)
        }
        fn create_dir_all(&self, path: &str) -> Result<(), PortError> {
            self.files.create_dir_all(path)
        }
        fn is_file(&self, path: &str) -> Result<bool, PortError> {
            self.files.is_file(path)
        }
        fn remove_file(&self, path: &str) -> Result<(), PortError> {
            self.files.remove_file(path)
        }
    }

    #[test]
    fn only_the_expected_content_is_replaced() {
        let fs = FakeFileSystem::new();
        assert!(save(&fs, Some("a"), true, "b")
            .unwrap_err()
            .contains(DOCUMENT_CHANGED));
        assert!(!fs.exists(&at("scene")).unwrap(), "nothing is written");
        assert_eq!(save(&fs, None, true, "a").unwrap(), None, "nothing to copy");
        for expected in [None, Some(""), Some("b"), Some("a\n")] {
            let error = save(&fs, expected, true, "b").unwrap_err();
            assert!(error.contains(DOCUMENT_CHANGED), "{error}");
            assert_eq!(fs.read(&at(REL)).unwrap(), b"a");
        }
        fs.seed(&at(REL), [0xff, 0xfe]);
        assert!(save(&fs, Some("\u{fffd}\u{fffd}"), true, "b").is_err());
        assert_eq!(fs.read(&at(REL)).unwrap(), [0xff, 0xfe]);
        assert!(!fs.exists(&at("scene/default.backup-1.ess")).unwrap());
    }

    #[test]
    fn a_backup_has_the_bytes_of_the_original_and_its_own_name() {
        let fs = FakeFileSystem::new();
        let odd = "\u{feff}{ \"b\" : 1,\r\n\t\"a\":2 }\r\n\r\n";
        fs.seed(&at(REL), odd);
        fs.seed(&at("scene/default.backup-1.ess"), "earlier");
        let second = save(&fs, Some(odd), true, "new").unwrap().unwrap();
        assert_eq!(second, "scene/default.backup-2.ess");
        let third = save(&fs, Some("new"), true, "newer").unwrap().unwrap();
        for (rel, text) in [
            (REL, "newer"),
            ("scene/default.backup-1.ess", "earlier"),
            (&second, odd),
            (&third, "new"),
        ] {
            assert_eq!(fs.read(&at(rel)).unwrap(), text.as_bytes(), "{rel}");
        }
        assert_eq!(save(&fs, Some("newer"), false, "last").unwrap(), None);
        assert!(!fs.exists(&at("scene/default.backup-4.ess")).unwrap());
    }

    #[test]
    fn without_the_backup_nothing_is_replaced() {
        let fs = Hooked {
            create: Some(Box::new(|_| Err(PortError::Other("full".into())))),
            ..Hooked::default()
        };
        fs.files.seed(&at(REL), "a");
        assert!(save(&fs, Some("a"), true, "b")
            .unwrap_err()
            .contains("full"));
        assert_eq!(fs.files.read(&at(REL)).unwrap(), b"a");
    }

    #[test]
    fn a_change_while_the_backup_is_written_is_kept() {
        let fs = Hooked {
            create: Some(Box::new(|files| {
                files.seed(&at(REL), "theirs");
                Ok(())
            })),
            ..Hooked::default()
        };
        fs.files.seed(&at(REL), "a");
        let error = save(&fs, Some("a"), true, "b").unwrap_err();
        assert!(error.contains(DOCUMENT_CHANGED), "{error}");
        assert_eq!(fs.files.read(&at(REL)).unwrap(), b"theirs");
    }

    #[test]
    fn a_failed_write_leaves_the_original_and_its_backup() {
        let fs = Hooked {
            write: Some(Box::new(|_| Err(PortError::Other("full".into())))),
            ..Hooked::default()
        };
        fs.files.seed(&at(REL), "a");
        assert!(save(&fs, Some("a"), true, "b")
            .unwrap_err()
            .contains("full"));
        for rel in [REL, "scene/default.backup-1.ess"] {
            assert_eq!(fs.files.read(&at(rel)).unwrap(), b"a", "{rel}");
        }
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_replaced() {
        let fs = Hooked {
            read: Some(Box::new(|_| Err(PortError::PermissionDenied("x".into())))),
            ..Hooked::default()
        };
        for expected in [None, Some("a")] {
            assert!(save(&fs, expected, true, "b").is_err());
            assert_eq!(fs.files.write_count(), 0);
        }
    }

    /// Two windows save at the same time: one after the other has compared.
    #[test]
    fn a_save_waits_until_another_one_is_done() {
        for backup in [false, true] {
            let files = FakeFileSystem::new();
            files.seed(&at(REL), "old");
            let (tell, told) = mpsc::channel();
            let told = std::sync::Arc::new(Mutex::new(told));
            let told_first = told.clone();
            let started = Mutex::new(false);
            let first = Hooked {
                files: files.clone(),
                read: Some(Box::new(move |files| {
                    if !std::mem::replace(&mut *started.lock().unwrap(), true) {
                        let (files, tell) = (files.clone(), tell.clone());
                        std::thread::spawn(move || {
                            tell.send(save(&files, Some("old"), false, "second"))
                        });
                        // Without the queue the second one is done long before this ends.
                        let early = told_first
                            .lock()
                            .unwrap()
                            .recv_timeout(Duration::from_millis(500));
                        assert!(early.is_err(), "the second save did not wait: {early:?}");
                    }
                    Ok(())
                })),
                ..Hooked::default()
            };
            save(&first, Some("old"), backup, "first").unwrap();
            // Now the second one runs, and what it expected is gone.
            let error = told
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(30))
                .unwrap()
                .unwrap_err();
            assert!(error.contains(DOCUMENT_CHANGED), "{error}");
            assert_eq!(files.read(&at(REL)).unwrap(), b"first");
        }
    }

    #[test]
    fn many_saves_at_once_lose_nothing() {
        let fs = FakeFileSystem::new();
        fs.seed(&at(REL), "");
        std::thread::scope(|threads| {
            for name in 'a'..='h' {
                let fs = &fs;
                threads.spawn(move || {
                    let mut left = 20;
                    while left > 0 {
                        let now = fs.read_to_string(&at(REL)).unwrap();
                        match save(fs, Some(&now), false, &format!("{now}{name}")) {
                            Ok(_) => left -= 1,
                            Err(e) => assert!(e.contains(DOCUMENT_CHANGED), "{e}"),
                        }
                    }
                });
            }
        });
        assert_eq!(fs.read(&at(REL)).unwrap().len(), 160);
    }
}

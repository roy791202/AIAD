//! Writes the design files of the current project.

use eluslot_host::{build_preview_file, save_design_file, save_scene_text, DesignDoc};
use eluslot_ports::FileSystemPort;

/// Writes `design/build/<name>.preview.html` and gives its path.
pub(crate) fn write_preview(
    fs: &dyn FileSystemPort,
    _current_root: Option<&str>,
    requested_root: &str,
    doc: &DesignDoc,
    name: &str,
) -> Result<String, String> {
    build_preview_file(fs, requested_root, doc, name).map_err(|e| e.to_string())
}

/// Writes the design document `rel` and gives its path.
pub(crate) fn write_design(
    fs: &dyn FileSystemPort,
    _current_root: Option<&str>,
    requested_root: &str,
    rel: &str,
    doc: &DesignDoc,
) -> Result<String, String> {
    save_design_file(fs, requested_root, rel, doc).map_err(|e| e.to_string())
}

/// Writes the scene `rel` and gives its path.
pub(crate) fn write_scene(
    fs: &dyn FileSystemPort,
    _current_root: Option<&str>,
    requested_root: &str,
    rel: &str,
    text: &str,
) -> Result<String, String> {
    save_scene_text(fs, requested_root, rel, text).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    use eluslot_adapters::StdFileSystem;
    use eluslot_ports::PortError;

    use super::*;

    const PREVIEW: &str = "design/build/main.preview.html";
    const DESIGN: &str = "design/main.sgendesign";
    const SCENE: &str = "scene/main.sgs";

    struct TempFolder(PathBuf);
    impl TempFolder {
        fn new() -> Self {
            let id = uuid::Uuid::new_v4();
            let path = std::env::temp_dir().join(format!("eluslot-project-output-{id}"));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn folder(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(&path).unwrap();
            path
        }
    }
    impl Drop for TempFolder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Every entry below `folder` with the content of the files; links are not followed.
    fn entries(folder: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
        let mut found = BTreeMap::new();
        for entry in fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            let kind = entry.file_type().unwrap();
            let content = kind.is_file().then(|| fs::read(entry.path()).unwrap());
            found.insert(entry.path(), content);
            if kind.is_dir() {
                found.extend(entries(&entry.path()));
            }
        }
        found
    }

    #[cfg(windows)]
    fn link_folder(link: &Path, target: &Path) {
        let done = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([link, target])
            .output()
            .unwrap();
        assert!(done.status.success(), "{done:?}");
    }
    #[cfg(unix)]
    fn link_folder(link: &Path, target: &Path) {
        std::os::unix::fs::symlink(target, link).unwrap();
    }

    type Write = fn(&dyn FileSystemPort, Option<&str>, &str) -> Result<String, String>;
    /// Each kind of output with its place in the project.
    const WRITES: [(&str, Write); 3] = [
        (PREVIEW, |fs, current, root| {
            write_preview(fs, current, root, &DesignDoc::new_blank(), "main")
        }),
        (DESIGN, |fs, current, root| {
            write_design(fs, current, root, DESIGN, &DesignDoc::new_blank())
        }),
        (SCENE, |fs, current, root| {
            write_scene(fs, current, root, SCENE, "<eluslotScene/>\n")
        }),
    ];

    /// The write is refused for `reason` and nothing changes anywhere below `temp`.
    fn refused(temp: &TempFolder, current: Option<&Path>, root: &Path, write: Write, reason: &str) {
        let before = entries(&temp.0);
        let current = current.map(|c| c.to_str().unwrap());
        let error = write(&StdFileSystem, current, root.to_str().unwrap()).unwrap_err();
        assert!(error.contains(reason), "{error}");
        assert_eq!(entries(&temp.0), before, "nothing is written: {error}");
    }

    #[test]
    fn output_goes_into_the_current_project() {
        let temp = TempFolder::new();
        for name in ["plain", "R&D", "100%", "a^b wow!", "one, (2)", "中文 專案"] {
            let root = temp.folder(name);
            let text = root.to_str().unwrap();
            for (rel, write) in WRITES {
                // Once into a missing folder, once over the earlier file.
                for _ in 0..2 {
                    let path = write(&StdFileSystem, Some(text), text).unwrap();
                    assert_eq!(
                        Path::new(&path),
                        rel.split('/').fold(root.clone(), |p, s| p.join(s))
                    );
                    assert!(!fs::read(&path).unwrap().is_empty());
                }
            }
            let files = entries(&root).into_values().flatten().count();
            assert_eq!(files, WRITES.len(), "{name}: no other file is left");
        }
    }

    #[test]
    fn output_for_another_folder_is_refused() {
        let temp = TempFolder::new();
        let (one, two) = (temp.folder("one"), temp.folder("two"));
        for (_, write) in WRITES {
            refused(&temp, Some(&one), &two, write, "不是目前開啟的專案");
            refused(&temp, None, &two, write, "尚未開啟專案");
            refused(
                &temp,
                Some(&one),
                &temp.0.join("missing"),
                write,
                "無法讀取專案資料夾",
            );
        }
    }

    #[test]
    fn output_through_a_linked_folder_stays_in_the_project() {
        for (rel, write) in WRITES {
            let parts: Vec<&str> = rel.split('/').collect();
            // Each folder on the way, and then the file itself, is a link once.
            for depth in 1..=parts.len() {
                let temp = TempFolder::new();
                let (root, other) = (temp.folder("project"), temp.folder("other"));
                fs::write(other.join("notes.txt"), "mine").unwrap();
                let link = parts[..depth].iter().fold(root.clone(), |p, s| p.join(s));
                fs::create_dir_all(link.parent().unwrap()).unwrap();
                link_folder(&link, &other);
                let reason = if depth == parts.len() {
                    "是連結"
                } else {
                    "不在目前專案內"
                };
                refused(&temp, Some(&root), &root, write, reason);
                // The same link when its target is gone.
                fs::remove_dir_all(&other).unwrap();
                refused(&temp, Some(&root), &root, write, "");
            }
        }
    }

    #[test]
    fn output_through_a_link_inside_the_project_is_written() {
        let temp = TempFolder::new();
        let root = temp.folder("project");
        let shared = root.join("shared");
        fs::create_dir(&shared).unwrap();
        link_folder(&root.join("design"), &shared);
        let text = root.to_str().unwrap();
        write_preview(
            &StdFileSystem,
            Some(text),
            text,
            &DesignDoc::new_blank(),
            "main",
        )
        .unwrap();
        assert!(shared.join("build").join("main.preview.html").is_file());
    }

    #[test]
    fn output_file_that_is_a_link_or_a_folder_is_refused() {
        for (rel, write) in WRITES {
            let temp = TempFolder::new();
            let root = temp.folder("project");
            let file = rel.split('/').fold(root.clone(), |p, s| p.join(s));
            fs::create_dir_all(&file).unwrap();
            refused(&temp, Some(&root), &root, write, "不是檔案");
            fs::remove_dir(&file).unwrap();

            let other = temp.0.join("other.txt");
            fs::write(&other, "mine").unwrap();
            #[cfg(windows)]
            let linked = std::os::windows::fs::symlink_file(&other, &file);
            #[cfg(unix)]
            let linked = std::os::unix::fs::symlink(&other, &file);
            match linked {
                Ok(()) => refused(&temp, Some(&root), &root, write, "是連結"),
                // Windows asks for a right to make file links; folder links are tested above.
                Err(e) => assert_eq!(e.raw_os_error(), Some(1314), "{e}"),
            }
        }
    }

    /// The output folder is a different one after it was made.
    struct FolderReplaced {
        other: PathBuf,
        done: Mutex<Cell<bool>>,
    }
    impl FileSystemPort for FolderReplaced {
        fn exists(&self, path: &str) -> Result<bool, PortError> {
            StdFileSystem.exists(path)
        }
        fn read_to_string(&self, path: &str) -> Result<String, PortError> {
            StdFileSystem.read_to_string(path)
        }
        fn read(&self, path: &str) -> Result<Vec<u8>, PortError> {
            StdFileSystem.read(path)
        }
        fn write_atomic(&self, path: &str, contents: &[u8]) -> Result<(), PortError> {
            StdFileSystem.write_atomic(path, contents)
        }
        fn create_dir_all(&self, path: &str) -> Result<(), PortError> {
            StdFileSystem.create_dir_all(path)?;
            fs::remove_dir(path).unwrap();
            link_folder(Path::new(path), &self.other);
            self.done.lock().unwrap().set(true);
            Ok(())
        }
        fn is_file(&self, path: &str) -> Result<bool, PortError> {
            StdFileSystem.is_file(path)
        }
        fn remove_file(&self, path: &str) -> Result<(), PortError> {
            StdFileSystem.remove_file(path)
        }
    }

    #[test]
    fn the_place_is_confirmed_again_right_before_the_file_is_written() {
        for (_, write) in WRITES {
            let temp = TempFolder::new();
            let (root, other) = (temp.folder("project"), temp.folder("other"));
            let system = FolderReplaced {
                other: other.clone(),
                done: Mutex::default(),
            };
            let text = root.to_str().unwrap();
            let error = write(&system, Some(text), text).unwrap_err();
            assert!(system.done.lock().unwrap().get());
            assert!(error.contains("不在目前專案內"), "{error}");
            assert!(entries(&other).is_empty(), "nothing is written: {error}");
        }
    }
}

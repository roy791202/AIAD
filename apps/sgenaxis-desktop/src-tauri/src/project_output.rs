//! Writes the design files of the current project.
//!
//! The place of the output is confirmed first, and once more right before the file is
//! written. The confirmation and the write stay two operations of the system.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use eluslot_host::{
    build_preview_file, replace_scene_text, save_design_file, scene_path, DesignDoc,
};
use eluslot_ports::{FileSystemPort, PortError};

use crate::project_file_open::current_project;

/// A file system that makes folders and files only inside the current project.
struct ProjectOutput<'a> {
    fs: &'a dyn FileSystemPort,
    /// The resolved project folder.
    root: PathBuf,
}

impl<'a> ProjectOutput<'a> {
    fn new(
        fs: &'a dyn FileSystemPort,
        current_root: Option<&str>,
        requested_root: &str,
    ) -> Result<Self, String> {
        let root = current_project(current_root, requested_root)
            .map_err(|reason| format!("無法寫入檔案：{reason}"))?;
        Ok(Self { fs, root })
    }

    /// The nearest folder that exists on the way to `folder` is inside the project. The
    /// folders below it do not exist yet, so none of them is a link.
    fn confirm_folder(&self, folder: &Path) -> Result<(), PortError> {
        for existing in folder.ancestors() {
            match existing.symlink_metadata() {
                Err(e) if e.kind() == ErrorKind::NotFound => continue,
                Err(e) => return refuse(&format!("無法讀取輸出資料夾（{e}）。")),
                Ok(_) => {}
            }
            return match existing.canonicalize() {
                Err(e) => refuse(&format!("無法讀取輸出資料夾（{e}）。")),
                Ok(place) if !place.starts_with(&self.root) => refuse("輸出位置不在目前專案內。"),
                Ok(place) if !place.is_dir() => refuse("輸出位置不是資料夾。"),
                Ok(_) => Ok(()),
            };
        }
        refuse("找不到輸出資料夾。")
    }

    fn confirm_file(&self, file: &Path) -> Result<(), PortError> {
        let Some(folder) = file.parent() else {
            return refuse("輸出位置不是檔案。");
        };
        self.confirm_folder(folder)?;
        match file.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => refuse(&format!("無法讀取輸出檔（{e}）。")),
            Ok(found) if found.file_type().is_symlink() => refuse("輸出檔是連結。"),
            Ok(found) if !found.is_file() => refuse("輸出位置不是檔案。"),
            Ok(_) => Ok(()),
        }
    }
}

fn refuse(reason: &str) -> Result<(), PortError> {
    Err(PortError::Other(format!("無法寫入檔案：{reason}")))
}

impl FileSystemPort for ProjectOutput<'_> {
    fn exists(&self, path: &str) -> Result<bool, PortError> {
        self.fs.exists(path)
    }

    fn read_to_string(&self, path: &str) -> Result<String, PortError> {
        self.fs.read_to_string(path)
    }

    fn read(&self, path: &str) -> Result<Vec<u8>, PortError> {
        self.fs.read(path)
    }

    fn write_atomic(&self, path: &str, contents: &[u8]) -> Result<(), PortError> {
        self.confirm_file(Path::new(path))?;
        self.fs.write_atomic(path, contents)
    }

    fn create_dir_all(&self, path: &str) -> Result<(), PortError> {
        self.confirm_folder(Path::new(path))?;
        self.fs.create_dir_all(path)
    }

    fn is_file(&self, path: &str) -> Result<bool, PortError> {
        self.fs.is_file(path)
    }

    fn remove_file(&self, path: &str) -> Result<(), PortError> {
        self.confirm_file(Path::new(path))?;
        self.fs.remove_file(path)
    }
}

/// Writes `design/build/<name>.preview.html` and gives its path.
pub(crate) fn write_preview(
    fs: &dyn FileSystemPort,
    current_root: Option<&str>,
    requested_root: &str,
    doc: &DesignDoc,
    name: &str,
) -> Result<String, String> {
    let fs = ProjectOutput::new(fs, current_root, requested_root)?;
    build_preview_file(&fs, requested_root, doc, name).map_err(|e| e.to_string())
}

/// Writes the design document `rel` and gives its path.
pub(crate) fn write_design(
    fs: &dyn FileSystemPort,
    current_root: Option<&str>,
    requested_root: &str,
    rel: &str,
    doc: &DesignDoc,
) -> Result<String, String> {
    let fs = ProjectOutput::new(fs, current_root, requested_root)?;
    save_design_file(&fs, requested_root, rel, doc).map_err(|e| e.to_string())
}

/// Writes the scene `rel` and gives its path, if the file still has the text `expected`; `None`:
/// if there is no file.
pub(crate) fn write_scene(
    fs: &dyn FileSystemPort,
    current_root: Option<&str>,
    requested_root: &str,
    rel: &str,
    expected: Option<&str>,
    text: &str,
) -> Result<String, String> {
    let fs = ProjectOutput::new(fs, current_root, requested_root)?;
    // Before the file is read to compare it.
    let path = scene_path(requested_root, rel).map_err(|e| e.to_string())?;
    fs.confirm_file(Path::new(&path))
        .map_err(|e| e.to_string())?;
    replace_scene_text(&fs, requested_root, rel, expected, text).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::BTreeMap;
    use std::fs;
    use std::sync::Mutex;

    use eluslot_adapters::StdFileSystem;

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
            let now = fs::read_to_string(Path::new(root).join(SCENE)).ok();
            write_scene(
                fs,
                current,
                root,
                SCENE,
                now.as_deref(),
                "<eluslotScene/>\n",
            )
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
    fn a_scene_that_somebody_else_wrote_stays() {
        let temp = TempFolder::new();
        let root = temp.folder("project");
        let text = root.to_str().unwrap();
        let save =
            |expected, new| write_scene(&StdFileSystem, Some(text), text, SCENE, expected, new);
        let path = save(None, "one").unwrap();
        for expected in [None, Some("other")] {
            assert!(save(expected, "two").is_err());
            assert_eq!(fs::read(&path).unwrap(), b"one");
        }
        save(Some("one"), "two").unwrap();
        fs::write(&path, [0xff, 0xfe]).unwrap();
        for expected in [None, Some("two")] {
            assert!(save(expected, "three").is_err());
            assert_eq!(fs::read(&path).unwrap(), [0xff, 0xfe], "not a text");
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

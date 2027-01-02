//! Writes the files that the user makes in the current project.
//!
//! The place of the output is confirmed first, and once more right before the file is
//! written. The confirmation and the write stay two operations of the system. When nothing
//! is written, the folders that were made for it are taken away again.

use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use eluslot_host::{
    build_preview_file, join_project_rel, save_design_file, save_scene_text, DesignDoc, Replaces,
    SavedDocument, DESIGN_DIR,
};
use eluslot_ports::{FileSystemPort, PortError};

use crate::dispatch::DispatchHost;
use crate::dto::DocumentAdoptErrorDto;
use crate::project_file_open::current_project;

/// A file system that makes folders and files only inside the current project.
pub(crate) struct ProjectOutput<'a> {
    fs: &'a dyn FileSystemPort,
    /// The resolved project folder.
    root: PathBuf,
    /// The design folder as the paths name it, and the resolved one when the work began. What
    /// is below the first must be inside the second.
    design: Option<(PathBuf, PathBuf)>,
    /// The folders that did not exist before.
    made: Mutex<Vec<PathBuf>>,
}

impl<'a> ProjectOutput<'a> {
    pub(crate) fn new(
        fs: &'a dyn FileSystemPort,
        current_root: Option<&str>,
        requested_root: &str,
    ) -> Result<Self, String> {
        let root = current_project(current_root, requested_root)
            .map_err(|reason| format!("無法寫入檔案：{reason}"))?;
        Ok(Self {
            fs,
            root,
            design: None,
            made: Mutex::default(),
        })
    }

    /// For designs and previews.
    fn for_design(
        fs: &'a dyn FileSystemPort,
        current_root: Option<&str>,
        requested_root: &str,
    ) -> Result<Self, String> {
        let mut output = Self::new(fs, current_root, requested_root)?;
        let named = Path::new(requested_root.trim()).join(DESIGN_DIR);
        // If it does not exist yet, it will be made here.
        let place = named
            .canonicalize()
            .unwrap_or_else(|_| output.root.join(DESIGN_DIR));
        output.design = Some((named, place));
        Ok(output)
    }

    fn leaves_design(&self, folder: &Path, place: &Path) -> bool {
        let design = self.design.as_ref();
        design.is_some_and(|(named, own)| folder.starts_with(named) && !place.starts_with(own))
    }

    /// Runs `write`, and takes its new folders away when it fails.
    pub(crate) fn run<T, E>(self, write: impl FnOnce(&Self) -> Result<T, E>) -> Result<T, E> {
        let result = write(&self);
        if result.is_err() {
            let mut made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
            // The deepest first. A folder that is not empty is not removed.
            made.sort();
            for folder in made.iter().rev() {
                let is_folder = folder.symlink_metadata().is_ok_and(|found| found.is_dir());
                if is_folder && self.confirm_folder(folder).is_ok() {
                    let _ = std::fs::remove_dir(folder);
                }
            }
        }
        result
    }

    /// `place` is resolved and exists; `below` it does not.
    fn confirm_place(&self, place: &Path, below: &Path) -> Result<(), PortError> {
        let Ok(inside) = place.strip_prefix(&self.root) else {
            return refuse("輸出位置不在目前專案內。");
        };
        if inside.iter().chain(below).any(is_version_control) {
            return refuse("輸出位置在版本控制的資料夾內。");
        }
        if below.components().any(|part| part == Component::ParentDir) {
            return refuse("輸出位置含有「..」。");
        }
        Ok(())
    }

    /// The nearest folder that exists on the way to `folder` is inside the project. The
    /// folders below it do not exist yet, so none of them is a link.
    fn confirm_folder(&self, folder: &Path) -> Result<(), PortError> {
        let is_name = |part: &Component| matches!(part, Component::Normal(_));
        let mut names = folder.components().filter(is_name);
        // Windows takes what follows a `:` for a part of the folder, not of its name.
        if cfg!(windows) && names.any(|name| name.as_os_str().to_string_lossy().contains(':')) {
            return refuse("輸出位置含有「:」。");
        }
        for existing in folder.ancestors() {
            match existing.symlink_metadata() {
                Err(e) if e.kind() == ErrorKind::NotFound => continue,
                Err(e) => return refuse(&format!("無法讀取輸出資料夾（{e}）。")),
                Ok(_) => {}
            }
            return match existing.canonicalize() {
                Err(e) => refuse(&format!("無法讀取輸出資料夾（{e}）。")),
                Ok(place) => {
                    let below = folder.strip_prefix(existing).unwrap_or(Path::new(""));
                    self.confirm_place(&place, below)?;
                    if self.leaves_design(existing, &place) {
                        return refuse("輸出位置不在 design 資料夾內。");
                    }
                    if !place.is_dir() {
                        return refuse("輸出位置不是資料夾。");
                    }
                    Ok(())
                }
            };
        }
        refuse("找不到輸出資料夾。")
    }

    fn confirm_file(&self, file: &Path) -> Result<(), PortError> {
        let Some(folder) = file.parent() else {
            return refuse("輸出位置不是檔案。");
        };
        self.confirm_folder(folder)?;
        if file.file_name().is_some_and(is_version_control) {
            return refuse("輸出位置在版本控制的資料夾內。");
        }
        match file.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => refuse(&format!("無法讀取輸出檔（{e}）。")),
            Ok(found) if found.file_type().is_symlink() => refuse("輸出檔是連結。"),
            Ok(found) if !found.is_file() => refuse("輸出位置不是檔案。"),
            Ok(_) => Ok(()),
        }
    }
}

/// Windows leaves out dots and spaces at the end of a new name.
fn is_version_control(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy();
    name.trim_end_matches(['.', ' '])
        .eq_ignore_ascii_case(".git")
}

fn refuse(reason: &str) -> Result<(), PortError> {
    Err(PortError::Other(format!("無法寫入檔案：{reason}")))
}

impl FileSystemPort for ProjectOutput<'_> {
    fn exists(&self, path: &str) -> Result<bool, PortError> {
        self.fs.exists(path)
    }

    fn read_to_string(&self, path: &str) -> Result<String, PortError> {
        self.confirm_file(Path::new(path))?;
        self.fs.read_to_string(path)
    }

    fn read(&self, path: &str) -> Result<Vec<u8>, PortError> {
        self.confirm_file(Path::new(path))?;
        self.fs.read(path)
    }

    fn write_atomic(&self, path: &str, contents: &[u8]) -> Result<(), PortError> {
        self.confirm_file(Path::new(path))?;
        self.fs.write_atomic(path, contents)
    }

    fn create_new(&self, path: &str, contents: &[u8]) -> Result<(), PortError> {
        self.confirm_file(Path::new(path))?;
        self.fs.create_new(path, contents)
    }

    fn create_dir_all(&self, path: &str) -> Result<(), PortError> {
        let folder = Path::new(path);
        self.confirm_folder(folder)?;
        let is_missing = |folder: &&Path| {
            let found = folder.symlink_metadata();
            found.is_err_and(|e| e.kind() == ErrorKind::NotFound)
        };
        let missing = folder.ancestors().take_while(is_missing);
        self.made
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend(missing.map(Path::to_path_buf));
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
    ProjectOutput::for_design(fs, current_root, requested_root)?
        .run(|fs| build_preview_file(fs, requested_root, doc, name).map_err(|e| e.to_string()))
}

/// Writes the design document `rel` over what `replaces` says; also gives its text.
pub(crate) fn write_design(
    fs: &dyn FileSystemPort,
    current_root: Option<&str>,
    requested_root: &str,
    rel: &str,
    replaces: Replaces,
    doc: &DesignDoc,
) -> Result<(SavedDocument, String), String> {
    ProjectOutput::for_design(fs, current_root, requested_root)?.run(|fs| {
        save_design_file(fs, requested_root, rel, replaces, doc).map_err(|e| e.to_string())
    })
}

/// Writes the scene `rel` over what `replaces` says.
pub(crate) fn write_scene(
    fs: &dyn FileSystemPort,
    current_root: Option<&str>,
    requested_root: &str,
    rel: &str,
    replaces: Replaces,
    text: &str,
) -> Result<SavedDocument, String> {
    ProjectOutput::new(fs, current_root, requested_root)?.run(|fs| {
        save_scene_text(fs, requested_root, rel, replaces, text).map_err(|e| e.to_string())
    })
}

/// Writes the preferences of the project.
pub(crate) fn write_preferences(
    fs: &dyn FileSystemPort,
    current_root: Option<&str>,
    requested_root: &str,
    digest: Option<&str>,
    draft: &[u8],
) -> Result<serde_json::Value, String> {
    let current = current_root.unwrap_or_default();
    // The window knows this answer; the place would be refused in other words.
    if current != requested_root {
        return DispatchHost::project_policy_save(fs, current, requested_root, digest, draft);
    }
    ProjectOutput::new(fs, current_root, requested_root)?
        .run(|fs| DispatchHost::project_policy_save(fs, current, requested_root, digest, draft))
}

/// The files of a report can be written into `folder`, which is relative to the project.
pub(crate) fn confirm_report<const N: usize>(
    fs: &dyn FileSystemPort,
    root: &str,
    folder: &str,
    names: [&str; N],
) -> Result<(), String> {
    let output = ProjectOutput::new(fs, Some(root), root)?;
    let folder = join_project_rel(root, folder)
        .map_err(|_| "無法寫入檔案：輸出位置不是專案內的相對路徑。")?;
    names.iter().try_for_each(|name| {
        let file = Path::new(&folder).join(name);
        output.confirm_file(&file).map_err(|e| e.to_string())
    })
}

/// Writes the files of a report into `folder`, which is relative to the project, and gives
/// their paths.
pub(crate) fn write_report<const N: usize>(
    fs: &dyn FileSystemPort,
    current_root: Option<&str>,
    requested_root: &str,
    folder: &str,
    files: [(&str, &[u8]); N],
) -> Result<[String; N], String> {
    ProjectOutput::new(fs, current_root, requested_root)?.run(|fs| {
        let folder = join_project_rel(requested_root, folder).map_err(|e| e.to_string())?;
        fs.create_dir_all(&folder).map_err(|e| e.to_string())?;
        let paths =
            files.map(|(name, _)| Path::new(&folder).join(name).to_string_lossy().into_owned());
        for (path, (_, contents)) in paths.iter().zip(files) {
            fs.write_atomic(path, contents).map_err(|e| e.to_string())?;
        }
        Ok(paths)
    })
}

/// Runs `adopt`, which writes the list of the documents of the current project.
pub(crate) fn write_document_list<T>(
    fs: &dyn FileSystemPort,
    current_root: &str,
    adopt: impl FnOnce(&dyn FileSystemPort) -> Result<T, DocumentAdoptErrorDto>,
) -> Result<T, DocumentAdoptErrorDto> {
    if current_root.trim().is_empty() {
        return Err(DocumentAdoptErrorDto::ProjectNotBound);
    }
    ProjectOutput::new(fs, Some(current_root), current_root)
        .map_err(|_| DocumentAdoptErrorDto::InvalidProjectRoot)?
        .run(|fs| adopt(fs))
}

#[cfg(test)]
#[path = "project_output_places_tests.rs"]
mod places_tests;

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
    pub(super) fn link_folder(link: &Path, target: &Path) {
        let done = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([link, target])
            .output()
            .unwrap();
        assert!(done.status.success(), "{done:?}");
    }
    #[cfg(unix)]
    pub(super) fn link_folder(link: &Path, target: &Path) {
        std::os::unix::fs::symlink(target, link).unwrap();
    }

    fn now(root: &str, rel: &str) -> Option<String> {
        fs::read_to_string(Path::new(root).join(rel)).ok()
    }

    fn replaces(expected: Option<&str>) -> Replaces<'_> {
        let backup = false;
        Replaces { expected, backup }
    }

    type Write = fn(&dyn FileSystemPort, Option<&str>, &str) -> Result<String, String>;
    /// Each kind of output with its place in the project.
    const WRITES: [(&str, Write); 3] = [
        (PREVIEW, |fs, current, root| {
            write_preview(fs, current, root, &DesignDoc::new_blank(), "main")
        }),
        (DESIGN, |fs, current, root| {
            let now = now(root, DESIGN);
            let replaces = replaces(now.as_deref());
            write_design(fs, current, root, DESIGN, replaces, &DesignDoc::new_blank())
                .map(|(saved, _)| saved.path)
        }),
        (SCENE, |fs, current, root| {
            let now = now(root, SCENE);
            let replaces = replaces(now.as_deref());
            write_scene(fs, current, root, SCENE, replaces, "<eluslotScene/>\n")
                .map(|saved| saved.path)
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
        let save = |expected, new| {
            let replaces = replaces(expected);
            write_scene(&StdFileSystem, Some(text), text, SCENE, replaces, new)
        };
        let path = save(None, "one").unwrap().path;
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

    /// Main asks, the editor saves, main goes on with the answer.
    #[test]
    fn two_windows_never_lose_a_design() {
        let temp = TempFolder::new();
        let root = temp.folder("project");
        let text = root.to_str().unwrap();
        let file = root.join("design").join("main.sgendesign");
        let design = |title: &str| {
            let mut doc = DesignDoc::new_blank();
            doc.meta.title = title.into();
            doc
        };
        let save = |expected: Option<&str>, backup, title: &str| {
            let replaces = Replaces { expected, backup };
            write_design(
                &StdFileSystem,
                Some(text),
                text,
                DESIGN,
                replaces,
                &design(title),
            )
        };
        fs::create_dir(root.join("design")).unwrap();
        // Not the form in which this program writes it.
        let old = serde_json::to_string(&design("four")).unwrap() + "\r\n \n";
        fs::write(&file, &old).unwrap();
        fs::write(root.join("design/main.backup-1.sgendesign"), "earlier").unwrap();

        let (editor, five) = save(Some(&old), true, "five").unwrap();
        let error = save(Some(&old), true, "two").unwrap_err();
        assert!(error.contains("檔案已變更"), "{error}");
        assert!(save(None, false, "two").is_err(), "without the arguments");
        assert_eq!(fs::read_to_string(&file).unwrap(), five);
        let (main, two) = save(Some(&five), true, "two").unwrap();

        let copies = [
            ("design/main.backup-1.sgendesign", "earlier"),
            (editor.backup.as_deref().unwrap(), old.as_str()),
            (main.backup.as_deref().unwrap(), five.as_str()),
            (DESIGN, two.as_str()),
        ];
        for (rel, content) in copies {
            assert_eq!(
                fs::read_to_string(root.join(rel)).unwrap(),
                content,
                "{rel}"
            );
        }
        assert_eq!(entries(&root).into_values().flatten().count(), copies.len());
    }

    #[test]
    fn a_folder_with_the_name_of_the_copy_is_passed_over() {
        let temp = TempFolder::new();
        let root = temp.folder("project");
        let text = root.to_str().unwrap();
        fs::create_dir_all(root.join("scene/main.backup-1.sgs/mine")).unwrap();
        fs::write(root.join(SCENE), "one").unwrap();
        let replaces = Replaces {
            expected: Some("one"),
            backup: true,
        };
        let saved = write_scene(&StdFileSystem, Some(text), text, SCENE, replaces, "two").unwrap();
        assert_eq!(saved.backup.as_deref(), Some("scene/main.backup-2.sgs"));
        assert_eq!(
            fs::read(root.join("scene/main.backup-2.sgs")).unwrap(),
            b"one"
        );
        assert!(root.join("scene/main.backup-1.sgs/mine").is_dir());
    }

    /// Another program holds the file so that it can be read but not replaced.
    #[cfg(windows)]
    #[test]
    fn a_file_that_cannot_be_replaced_stays_as_it_is() {
        use std::os::windows::fs::OpenOptionsExt;
        let temp = TempFolder::new();
        let root = temp.folder("project");
        let text = root.to_str().unwrap();
        fs::create_dir(root.join("scene")).unwrap();
        let file = root.join("scene").join("main.sgs");
        fs::write(&file, "one").unwrap();
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&file)
            .unwrap();
        let replaces = Replaces {
            expected: Some("one"),
            backup: true,
        };
        write_scene(&StdFileSystem, Some(text), text, SCENE, replaces, "two").unwrap_err();
        drop(held);
        let files: Vec<_> = entries(&root).into_values().flatten().collect();
        assert_eq!(
            files,
            [b"one", b"one"],
            "the file and its copy, nothing else"
        );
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

    /// A folder below `design/` is a link to another place in the project.
    #[test]
    fn a_design_or_preview_never_leaves_the_design_folder() {
        for target in ["", "src", "designs"] {
            let temp = TempFolder::new();
            let root = temp.folder("project");
            let target = root.join(target);
            fs::create_dir_all(&target).unwrap();
            fs::create_dir(root.join("design")).unwrap();
            link_folder(&root.join("design").join("build"), &target);
            let reason = "不在 design 資料夾內";
            refused(&temp, Some(&root), &root, WRITES[0].1, reason);
            let save: Write = |fs, current, root| {
                let rel = "design/build/main.sgendesign";
                let none = replaces(None);
                write_design(fs, current, root, rel, none, &DesignDoc::new_blank())
                    .map(|(saved, _)| saved.path)
            };
            refused(&temp, Some(&root), &root, save, reason);
        }
    }

    /// The same when the folder becomes a link while the file is saved.
    #[test]
    fn a_design_stays_in_its_folder_until_it_is_written() {
        for (_, write) in &WRITES[..2] {
            let temp = TempFolder::new();
            let root = temp.folder("project");
            let other = root.join("src");
            fs::create_dir(&other).unwrap();
            let system = FolderReplaced {
                other: other.clone(),
                done: Mutex::default(),
            };
            let text = root.to_str().unwrap();
            let error = write(&system, Some(text), text).unwrap_err();
            assert!(system.done.lock().unwrap().get());
            assert!(error.contains("不在 design 資料夾內"), "{error}");
            assert!(entries(&other).is_empty(), "nothing is written: {error}");
        }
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
        fn create_new(&self, path: &str, contents: &[u8]) -> Result<(), PortError> {
            StdFileSystem.create_new(path, contents)
        }
        fn create_dir_all(&self, path: &str) -> Result<(), PortError> {
            StdFileSystem.create_dir_all(path)?;
            fs::rename(path, format!("{path}-before")).unwrap();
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

    #[test]
    fn the_place_is_confirmed_again_right_before_the_copy_is_made() {
        let temp = TempFolder::new();
        let (root, other) = (temp.folder("project"), temp.folder("other"));
        fs::create_dir(root.join("scene")).unwrap();
        fs::write(root.join("scene").join("main.sgs"), "one").unwrap();
        let system = FolderReplaced {
            other: other.clone(),
            done: Mutex::default(),
        };
        let text = root.to_str().unwrap();
        let replaces = Replaces {
            expected: Some("one"),
            backup: true,
        };
        let error = write_scene(&system, Some(text), text, SCENE, replaces, "two").unwrap_err();
        assert!(error.contains("不在目前專案內"), "{error}");
        assert!(entries(&other).is_empty(), "nothing is written: {error}");
    }
}

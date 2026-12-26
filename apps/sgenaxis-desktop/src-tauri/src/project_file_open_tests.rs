use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use eluslot_ports::{FileOpenPort, PortError};

use super::{open_design_file, preview_outcome, DesignFile};

#[derive(Default)]
struct FakeOpen {
    opened: RefCell<Vec<PathBuf>>,
    error: Option<&'static str>,
}
impl FileOpenPort for FakeOpen {
    fn open_file(&self, path: &str) -> Result<(), PortError> {
        self.opened.borrow_mut().push(path.into());
        match self.error {
            Some(reason) => Err(PortError::Other(reason.into())),
            None => Ok(()),
        }
    }
}

struct TempFolder(PathBuf);
impl TempFolder {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "eluslot-project-open-{label}-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
    fn file(&self, rel: &str) -> PathBuf {
        let path = rel.split('/').fold(self.0.clone(), |p, part| p.join(part));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "<!doctype html>").unwrap();
        path
    }
}
impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The path as the settings and the UI write it.
fn plain(path: &Path) -> String {
    let text = path.to_str().unwrap();
    text.strip_prefix(r"\\?\").unwrap_or(text).to_string()
}

const PACKAGE: &str = "docs/ui-design/index.html";
const PREVIEW: &str = "design/build/main.preview.html";

fn refused(root: &str, current: Option<&str>, path: &Path, kind: DesignFile) -> String {
    let opener = FakeOpen::default();
    let error = open_design_file(&opener, current, root, path, kind).unwrap_err();
    assert!(
        opener.opened.borrow().is_empty(),
        "nothing is opened: {error}"
    );
    error
}

#[test]
fn project_folders_with_special_characters_open_their_own_file() {
    let temp = TempFolder::new("names");
    let long = ["長資料夾 long name"; 20].join("/");
    for name in [
        "plain",
        "R&D",
        "100%",
        "%TEMP%",
        "a^b",
        "wow!",
        "one, two",
        "copy (2)",
        "中文 專案",
        &long,
    ] {
        for (rel, kind) in [
            (PACKAGE, DesignFile::Package),
            (PREVIEW, DesignFile::Preview),
        ] {
            let file = temp.file(&format!("{name}/{rel}"));
            let root = plain(&name.split('/').fold(temp.0.clone(), |p, part| p.join(part)));
            let asked = PathBuf::from(plain(&file));
            let opener = FakeOpen::default();
            open_design_file(&opener, Some(&root), &root, &asked, kind)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(
                *opener.opened.borrow(),
                [file.canonicalize().unwrap()],
                "{name}"
            );
        }
    }
    assert!(long.encode_utf16().count() > 260);
}

#[test]
fn a_missing_file_or_a_folder_is_refused() {
    let temp = TempFolder::new("missing");
    let root = plain(&temp.0);
    let file = temp.0.join("docs").join("ui-design").join("index.html");
    let error = refused(&root, Some(&root), &file, DesignFile::Package);
    assert!(error.contains("找不到檔案"), "{error}");
    fs::create_dir_all(&file).unwrap();
    let error = refused(&root, Some(&root), &file, DesignFile::Package);
    assert!(error.contains("不是檔案"), "{error}");
}

#[test]
fn another_file_type_or_folder_is_refused() {
    let temp = TempFolder::new("type");
    let root = plain(&temp.0);
    for (rel, kind) in [
        ("docs/ui-design/index.txt", DesignFile::Package),
        ("docs/ui-design/other.html", DesignFile::Package),
        ("docs/index.html", DesignFile::Package),
        (PREVIEW, DesignFile::Package),
        ("design/build/main.preview.txt", DesignFile::Preview),
        ("design/build/main.html", DesignFile::Preview),
        ("design/main.preview.html", DesignFile::Preview),
        (PACKAGE, DesignFile::Preview),
    ] {
        let error = refused(&root, Some(&root), &temp.file(rel), kind);
        assert!(error.contains("不是預期的設計檔案"), "{rel}: {error}");
    }
}

#[test]
fn a_file_of_another_folder_is_refused() {
    let temp = TempFolder::new("outside");
    let root = temp.0.join("project");
    fs::create_dir(&root).unwrap();
    let other = temp.file("project-2/docs/ui-design/index.html");
    let around = root
        .join("..")
        .join("project-2")
        .join("docs")
        .join("ui-design")
        .join("index.html");
    let root = plain(&root);
    for path in [PathBuf::from(plain(&other)), PathBuf::from(plain(&around))] {
        let error = refused(&root, Some(&root), &path, DesignFile::Package);
        assert!(error.contains("不在目前專案內"), "{error}");
    }
}

#[test]
fn a_project_folder_that_is_not_the_current_project_is_refused() {
    let temp = TempFolder::new("root");
    let file = temp.file(&format!("two/{PACKAGE}"));
    let one = temp.0.join("one");
    fs::create_dir(&one).unwrap();
    let (one, two) = (plain(&one), plain(&temp.0.join("two")));
    let error = refused(&two, Some(&one), &file, DesignFile::Package);
    assert!(error.contains("不是目前開啟的專案"), "{error}");
    let error = refused(&two, None, &file, DesignFile::Package);
    assert!(error.contains("尚未開啟專案"), "{error}");
    let error = refused("two", Some("two"), &file, DesignFile::Package);
    assert!(error.contains("完整路徑"), "{error}");
}

#[test]
fn the_reason_of_the_system_reaches_the_user() {
    let temp = TempFolder::new("reason");
    let root = plain(&temp.0);
    let file = temp.file(PACKAGE);
    let opener = FakeOpen {
        error: Some("no application is registered"),
        ..FakeOpen::default()
    };
    let error =
        open_design_file(&opener, Some(&root), &root, &file, DesignFile::Package).unwrap_err();
    assert!(error.contains("無法開啟檔案"), "{error}");
    assert!(error.contains("no application is registered"), "{error}");
}

#[test]
fn a_built_preview_tells_whether_it_opened() {
    let built = "built interactive preview HTML（溝通用 · 非產品／非正式 PASS）";
    assert_eq!(preview_outcome(None), (false, built.to_string()));
    assert_eq!(preview_outcome(Some(Ok(()))), (true, built.to_string()));
    let (opened, message) = preview_outcome(Some(Err("無法開啟檔案：原因".into())));
    assert!(!opened);
    assert_eq!(message, "預覽已建立，但無法開啟檔案：原因");
}

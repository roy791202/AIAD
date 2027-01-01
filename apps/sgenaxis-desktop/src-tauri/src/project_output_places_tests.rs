//! PD-WRITE-PLACES-01: where the preferences, the report and the design files of a project
//! may go, what a refused write leaves behind, and the preview through its command.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use eluslot_adapters::{boxed_deploy_fake, BoxedPorts, FakeFileSystem, StdFileSystem};
use eluslot_host::{CompositionRoot, DesignDoc, Replaces};
use eluslot_ports::{FileOpenPort, FileSystemPort, PortError};

use super::{write_design, write_document_list, write_preferences, write_preview, write_scene};
use crate::commands::{build_preview, HostState, UiDesignBuildArgs};
use crate::dispatch::DispatchHost;
use crate::dto::{DocumentAdoptArgs, DocumentAdoptErrorDto, DocumentAdoptResultDto};
use crate::pd_report_call::{
    project_pd_report, project_pd_report_with, ProjectPdReportArgs, ProjectPdReportDto,
};

const PREFERENCES: &str = ".sgenaxis/preferences.json";

struct TempFolder(PathBuf);

impl TempFolder {
    fn new() -> Self {
        let id = uuid::Uuid::new_v4();
        let path = std::env::temp_dir().join(format!("eluslot-write-places-{id}"));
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

/// `mklink` takes what follows a `/` for an option.
fn link_folder(link: &Path, target: &Path) {
    let native = |path: &Path| path.components().collect::<PathBuf>();
    super::tests::link_folder(&native(link), &native(target));
}

fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// `write` is refused for `reason`, and nothing changes anywhere below `temp`.
fn refused<T: std::fmt::Debug>(
    temp: &TempFolder,
    reason: &str,
    write: impl FnOnce() -> Result<T, String>,
) {
    let before = entries(&temp.0);
    let error = write().unwrap_err();
    assert!(error.contains(reason), "{error}");
    assert_eq!(entries(&temp.0), before, "nothing is written: {error}");
}

fn draft(preset: &str) -> Vec<u8> {
    serde_json::to_vec(&eluslot_spec::project_preferences::preset(preset).unwrap()).unwrap()
}

fn save_preferences(root: &Path, digest: Option<&str>) -> Result<serde_json::Value, String> {
    let root = text(root);
    write_preferences(&StdFileSystem, Some(root), root, digest, &draft("balanced"))
}

fn save_design(root: &Path, rel: &str) -> Result<(), String> {
    let (doc, now) = (DesignDoc::new_blank(), Replaces::default());
    write_design(&StdFileSystem, Some(text(root)), text(root), rel, now, &doc).map(|_| ())
}

fn report(current: Option<&Path>, out_dir: &str) -> Result<ProjectPdReportDto, String> {
    let args = ProjectPdReportArgs {
        spec_path: None,
        evid_path: None,
        out_dir: Some(out_dir.to_owned()),
        fixture: Some("happy".to_owned()),
    };
    project_pd_report(&StdFileSystem, current.map(text), &args)
}

// --- Preferences ---------------------------------------------------------------------------

#[test]
fn preferences_go_into_the_current_project() {
    let temp = TempFolder::new();
    let root = temp.folder("中文 R&D");
    let first = save_preferences(&root, None).unwrap();
    // A stale draft is still told apart from a refused place.
    refused(&temp, "Conflict", || save_preferences(&root, None));
    save_preferences(&root, first["digest"].as_str()).unwrap();
    let files: Vec<PathBuf> = entries(&root).into_keys().collect();
    assert_eq!(
        files,
        [
            root.join(".sgenaxis"),
            root.join(".sgenaxis/preferences.json")
        ]
    );
}

#[test]
fn preferences_through_a_link_stay_in_the_project() {
    for linked in [".sgenaxis", PREFERENCES] {
        let temp = TempFolder::new();
        let (root, other) = (temp.folder("project"), temp.folder("other"));
        fs::write(other.join("notes.txt"), "mine").unwrap();
        fs::create_dir_all(root.join(linked).parent().unwrap()).unwrap();
        link_folder(&root.join(linked), &other);
        refused(&temp, "無法寫入檔案", || {
            save_preferences(&root, None)
        });
        // The same link when its target is gone.
        fs::remove_dir_all(&other).unwrap();
        refused(&temp, "無法寫入檔案", || {
            save_preferences(&root, None)
        });
    }
}

#[test]
fn preferences_of_another_or_no_project_are_refused() {
    let temp = TempFolder::new();
    let (one, two) = (temp.folder("one"), temp.folder("two"));
    for current in [Some(text(&one)), None] {
        refused(&temp, "PROJECT_CHANGED_OR_UNBOUND", || {
            write_preferences(
                &StdFileSystem,
                current,
                text(&two),
                None,
                &draft("balanced"),
            )
        });
    }
}

// --- Report --------------------------------------------------------------------------------

#[test]
fn report_goes_into_a_folder_of_the_current_project() {
    let temp = TempFolder::new();
    let root = temp.folder("project");
    let full = root.join("reports").join("今天");
    // Once into a missing folder, once over the earlier files, and by a relative path.
    for out in [text(&full), text(&full), "reports/今天"] {
        let made = report(Some(&root), out).unwrap();
        assert_eq!(Path::new(&made.html_path), full.join("report.html"));
        assert_eq!(Path::new(&made.md_path), full.join("report.md"));
        for (path, body) in [
            (&made.html_path, made.html_body),
            (&made.md_path, made.md_body),
        ] {
            assert_eq!(Some(fs::read_to_string(path).unwrap()), body);
        }
        assert_eq!(entries(&root).into_values().flatten().count(), 2);
    }
}

#[test]
fn report_outside_the_current_project_is_refused() {
    let temp = TempFolder::new();
    let (root, other) = (temp.folder("project"), temp.folder("other"));
    let up = format!("{}/new/../../other/x", text(&root));
    for out in [text(&other), text(&other.join("new")), "../other", &up] {
        refused(&temp, "無法寫入檔案", || report(Some(&root), out));
    }
    refused(&temp, "尚未開啟專案", || report(None, text(&other)));
    // Neither does a link lead there: the folder, one on the way, and a file of the report.
    link_folder(&root.join("link"), &other);
    refused(&temp, "不在目前專案內", || {
        report(Some(&root), "link")
    });
    refused(&temp, "不在目前專案內", || {
        report(Some(&root), "link/new")
    });
    for name in ["report.html", "report.md"] {
        let out = temp.folder(&format!("project/{name}-is-a-link"));
        link_folder(&out.join(name), &other);
        refused(&temp, "是連結", || report(Some(&root), text(&out)));
    }
}

#[test]
fn report_leaves_nothing_of_its_own_behind() {
    let temp = TempFolder::new();
    let (root, own) = (temp.folder("project"), temp.folder("own"));
    let args = |out: Option<&str>, spec: Option<&Path>| ProjectPdReportArgs {
        spec_path: spec.map(|spec| text(spec).to_owned()),
        evid_path: spec.map(|spec| text(spec).to_owned()),
        out_dir: out.map(str::to_owned),
        fixture: Some("happy".to_owned()),
    };
    let make =
        |fs: &dyn FileSystemPort, args| project_pd_report_with(&own, fs, Some(text(&root)), &args);
    make(&StdFileSystem, args(Some("reports"), None)).unwrap();
    assert!(entries(&own).is_empty(), "the report is in the project");
    make(&NoFile(|_: &Path| ()), args(Some("reports"), None)).unwrap_err();
    assert!(entries(&own).is_empty(), "the report could not be written");
    let broken = temp.0.join("broken.json");
    fs::write(&broken, "{").unwrap();
    make(&StdFileSystem, args(None, Some(&broken))).unwrap_err();
    assert!(entries(&own).is_empty(), "there is no report");
    // Without a folder this is where the report stays.
    let made = make(&StdFileSystem, args(None, None)).unwrap();
    assert!(Path::new(&made.html_path).starts_with(&own));
    assert_eq!(entries(&own).into_values().flatten().count(), 2);
}

/// Once any folder could be named.
#[test]
fn report_for_another_folder_is_refused_with_what_to_do() {
    let temp = TempFolder::new();
    let (root, other) = (temp.folder("project"), temp.folder("other"));
    for current in [Some(root.as_path()), None] {
        refused(
            &temp,
            "報告只能存到目前專案內的資料夾",
            || report(current, text(&other)),
        );
    }
}

// --- List of the documents -----------------------------------------------------------------

const DOCUMENT: &str = "main.sgendesign";

fn project_with_document(temp: &TempFolder) -> PathBuf {
    let root = temp.folder("project");
    fs::write(root.join(DOCUMENT), "x").unwrap();
    root
}

/// Adopts [`DOCUMENT`] of the project `root`, which is open.
fn adopt(
    fs: &dyn FileSystemPort,
    root: &Path,
) -> Result<DocumentAdoptResultDto, DocumentAdoptErrorDto> {
    let mut dispatch = DispatchHost::new();
    let args = DocumentAdoptArgs {
        expected_project_id: dispatch.document_test_register(text(root)),
        reference: DOCUMENT.to_owned(),
    };
    let id = "550e8400-e29b-41d4-a716-446655440000";
    write_document_list(fs, text(root), |fs| {
        dispatch.project_document_adopt(fs, text(root), &args, id, "main", true)
    })
}

#[test]
fn document_list_goes_into_the_current_project() {
    let temp = TempFolder::new();
    let root = project_with_document(&temp);
    let list = root.join(".sgenaxis/project-manifest.json");
    assert_eq!(adopt(&StdFileSystem, &root).unwrap().outcome, "Adopted");
    let written = fs::read(&list).unwrap();
    assert_eq!(
        adopt(&StdFileSystem, &root).unwrap().outcome,
        "AlreadyAdopted"
    );
    assert_eq!(fs::read(&list).unwrap(), written);
}

#[test]
fn document_list_through_a_link_stays_in_the_project() {
    let temp = TempFolder::new();
    let (root, other) = (project_with_document(&temp), temp.folder("other"));
    link_folder(&root.join(".sgenaxis"), &other);
    refused(&temp, "不在目前專案內", || {
        adopt(&StdFileSystem, &root).map_err(|e| format!("{e:?}"))
    });
}

#[test]
fn document_list_needs_a_project() {
    let adopt = |root: &str| {
        write_document_list::<()>(&StdFileSystem, root, |_| {
            panic!("there is no project to write to")
        })
    };
    let temp = TempFolder::new();
    for none in ["", " "] {
        assert_eq!(adopt(none), Err(DocumentAdoptErrorDto::ProjectNotBound));
    }
    let missing = adopt(text(&temp.0.join("missing")));
    assert_eq!(missing, Err(DocumentAdoptErrorDto::InvalidProjectRoot));
}

// --- Design files --------------------------------------------------------------------------

#[test]
fn design_files_go_below_the_design_folder_only() {
    let temp = TempFolder::new();
    let root = temp.folder("project");
    for folder in ["src", "scene"] {
        temp.folder(&format!("project/{folder}"));
    }
    let outside = [
        "main.sgendesign",
        "src/main.rs",
        "scene/main.sgs",
        ".sgenaxis/preferences.json",
        ".git/config",
        "./src/design/x.sgendesign",
        "design",
        "design/",
        "design/../src/x.sgendesign",
        "designs/x.sgendesign",
        "design2/x.sgendesign",
        "design/.git",
        "design/.git/x.sgendesign",
    ];
    // Before there is a design folder, and with one.
    for _ in 0..2 {
        for rel in outside {
            refused(&temp, "", || save_design(&root, rel));
        }
        temp.folder("project/design");
    }
    for rel in [
        "design/main.sgendesign",
        "design/new/a.sgendesign",
        r"design\b.sgendesign",
    ] {
        save_design(&root, rel).unwrap();
    }
    assert!(root.join("design/new/a.sgendesign").is_file());
    assert!(root.join("design/b.sgendesign").is_file());
}

#[test]
fn design_folder_that_leads_elsewhere_is_refused() {
    for (target, reason) in [
        ("other", "不在目前專案內"),
        ("project/.git", "版本控制"),
        ("project/.git/hooks", "版本控制"),
    ] {
        let temp = TempFolder::new();
        let root = temp.folder("project");
        link_folder(&root.join("design"), &temp.folder(target));
        for rel in ["design/main.sgendesign", "design/new/main.sgendesign"] {
            refused(&temp, reason, || save_design(&root, rel));
        }
    }
    // A folder below it that leads out of it, though not out of the project.
    let temp = TempFolder::new();
    let root = temp.folder("project");
    temp.folder("project/design");
    link_folder(&root.join("design/sub"), &temp.folder("project/src"));
    refused(&temp, "design 資料夾", || {
        save_design(&root, "design/sub/main.sgendesign")
    });
}

/// What is in the place is not compared before the place is confirmed.
#[test]
fn design_file_that_a_link_leads_to_is_not_looked_at() {
    let temp = TempFolder::new();
    let (root, other) = (temp.folder("project"), temp.folder("other"));
    fs::write(other.join("main.sgendesign"), "mine").unwrap();
    link_folder(&root.join("design"), &other);
    refused(&temp, "不在目前專案內", || {
        save_design(&root, "design/main.sgendesign")
    });
    link_folder(&root.join("scene"), &other);
    fs::write(other.join("main.sgs"), "mine").unwrap();
    refused(&temp, "不在目前專案內", || {
        let (root, now) = (text(&root), Replaces::default());
        write_scene(&StdFileSystem, Some(root), root, "scene/main.sgs", now, "x")
    });
}

/// The copy of the replaced file goes where the file may go.
#[test]
fn copy_of_the_replaced_design_is_confirmed_too() {
    let temp = TempFolder::new();
    let (root, other) = (temp.folder("project"), temp.folder("other"));
    let design = temp.folder("project/design");
    fs::write(design.join("main.sgendesign"), "one").unwrap();
    // A link without a target: nothing seems to be there yet.
    link_folder(&design.join("main.backup-1.sgendesign"), &other);
    fs::remove_dir(&other).unwrap();
    let (root, doc) = (text(&root), DesignDoc::new_blank());
    refused(&temp, "是連結", || {
        let replaces = Replaces {
            expected: Some("one"),
            backup: true,
        };
        let rel = "design/main.sgendesign";
        write_design(&StdFileSystem, Some(root), root, rel, replaces, &doc)
    });
}

/// All outputs go through the same check.
#[test]
fn no_output_goes_into_the_version_control_folder() {
    type Write = fn(&Path) -> Result<(), String>;
    let writes: [(&str, Write); 5] = [
        ("design", |root| {
            let doc = DesignDoc::new_blank();
            write_preview(&StdFileSystem, Some(text(root)), text(root), &doc, "x").map(|_| ())
        }),
        ("scene", |root| {
            let (rel, content) = ("scene/x.sgs", "<eluslotScene/>\n");
            let (root, now) = (text(root), Replaces::default());
            write_scene(&StdFileSystem, Some(root), root, rel, now, content).map(|_| ())
        }),
        (".sgenaxis", |root| save_preferences(root, None).map(|_| ())),
        (".sgenaxis", |root| {
            let made = adopt(&StdFileSystem, root).map(|_| ());
            made.map_err(|e| format!("{e:?}"))
        }),
        ("reports", |root| report(Some(root), "reports").map(|_| ())),
    ];
    for (folder, write) in writes {
        for target in ["project/.git", "project/nested/.git/objects"] {
            let temp = TempFolder::new();
            let root = project_with_document(&temp);
            link_folder(&root.join(folder), &temp.folder(target));
            refused(&temp, "版本控制", || write(&root));
        }
    }
    #[cfg(windows)]
    for out in [
        ".git::$INDEX_ALLOCATION",
        "x/.git::$INDEX_ALLOCATION/y",
        "x/a:b",
    ] {
        let temp = TempFolder::new();
        let root = temp.folder("project");
        temp.folder("project/.git");
        refused(&temp, "「:」", || report(Some(&root), out));
    }
    // Not even when there is none yet.
    for out in [".git", ".GIT/x", "x/.git", ".git./x"] {
        let temp = TempFolder::new();
        let root = temp.folder("project");
        refused(&temp, "無法寫入檔案", || report(Some(&root), out));
    }
}

// --- What a refused write leaves -----------------------------------------------------------

/// Writes no file; calls `then` in the folder where it should have gone.
struct NoFile<F>(F);

impl<F: Fn(&Path) + Send + Sync> FileSystemPort for NoFile<F> {
    fn exists(&self, path: &str) -> Result<bool, PortError> {
        StdFileSystem.exists(path)
    }
    fn read_to_string(&self, path: &str) -> Result<String, PortError> {
        StdFileSystem.read_to_string(path)
    }
    fn read(&self, path: &str) -> Result<Vec<u8>, PortError> {
        StdFileSystem.read(path)
    }
    fn write_atomic(&self, path: &str, _: &[u8]) -> Result<(), PortError> {
        (self.0)(Path::new(path).parent().unwrap());
        Err(PortError::Io("disk full".into()))
    }
    fn create_dir_all(&self, path: &str) -> Result<(), PortError> {
        StdFileSystem.create_dir_all(path)
    }
    fn is_file(&self, path: &str) -> Result<bool, PortError> {
        StdFileSystem.is_file(path)
    }
    fn remove_file(&self, path: &str) -> Result<(), PortError> {
        StdFileSystem.remove_file(path)
    }
}

type FailingWrite = fn(&dyn FileSystemPort, &Path) -> Result<(), String>;
const FAILING: [FailingWrite; 6] = [
    |fs, root| {
        let (rel, doc) = ("design/a/b/x.sgendesign", DesignDoc::new_blank());
        let (root, now) = (text(root), Replaces::default());
        write_design(fs, Some(root), root, rel, now, &doc).map(|_| ())
    },
    |fs, root| {
        let made = adopt(fs, root).map(|_| ());
        made.map_err(|e| format!("{e:?}"))
    },
    |fs, root| {
        let doc = DesignDoc::new_blank();
        write_preview(fs, Some(text(root)), text(root), &doc, "x").map(|_| ())
    },
    |fs, root| {
        let (rel, content) = ("scene/a/x.sgs", "<eluslotScene/>\n");
        let (root, now) = (text(root), Replaces::default());
        write_scene(fs, Some(root), root, rel, now, content).map(|_| ())
    },
    |fs, root| {
        let draft = draft("balanced");
        write_preferences(fs, Some(text(root)), text(root), None, &draft).map(|_| ())
    },
    |fs, root| {
        let args = ProjectPdReportArgs {
            spec_path: None,
            evid_path: None,
            out_dir: Some("reports/a".into()),
            fixture: Some("happy".into()),
        };
        project_pd_report(fs, Some(text(root)), &args).map(|_| ())
    },
];

#[test]
fn a_write_that_fails_leaves_no_empty_folder() {
    for write in FAILING {
        let temp = TempFolder::new();
        let root = project_with_document(&temp);
        refused(&temp, "disk full", || write(&NoFile(|_: &Path| ()), &root));
    }
}

#[test]
fn a_write_that_fails_leaves_the_folders_of_others() {
    for write in FAILING {
        let temp = TempFolder::new();
        let root = project_with_document(&temp);
        // Folders that were there before, also when they are empty.
        for folder in ["design", "scene", "reports", ".sgenaxis"] {
            temp.folder(&format!("project/{folder}"));
        }
        refused(&temp, "disk full", || write(&NoFile(|_: &Path| ()), &root));

        // Somebody puts a file into the new folder in the meantime.
        let temp = TempFolder::new();
        let root = project_with_document(&temp);
        let put = |folder: &Path| fs::write(folder.join("notes.txt"), "mine").unwrap();
        write(&NoFile(put), &root).unwrap_err();
        fs::remove_file(root.join(DOCUMENT)).unwrap();
        let kept: Vec<Vec<u8>> = entries(&root).into_values().flatten().collect();
        assert_eq!(kept, [b"mine"]);
    }
}

// --- `uidesign_build_preview` --------------------------------------------------------------

/// The settings of the product stay in memory, only the project is on the disk.
struct OnlyProjectOnDisk {
    project: PathBuf,
    memory: FakeFileSystem,
}

impl OnlyProjectOnDisk {
    fn of(&self, path: &str) -> &dyn FileSystemPort {
        if Path::new(path).starts_with(&self.project) {
            &StdFileSystem
        } else {
            &self.memory
        }
    }
}

impl FileSystemPort for OnlyProjectOnDisk {
    fn exists(&self, path: &str) -> Result<bool, PortError> {
        self.of(path).exists(path)
    }
    fn read_to_string(&self, path: &str) -> Result<String, PortError> {
        self.of(path).read_to_string(path)
    }
    fn read(&self, path: &str) -> Result<Vec<u8>, PortError> {
        self.of(path).read(path)
    }
    fn write_atomic(&self, path: &str, contents: &[u8]) -> Result<(), PortError> {
        self.of(path).write_atomic(path, contents)
    }
    fn create_dir_all(&self, path: &str) -> Result<(), PortError> {
        self.of(path).create_dir_all(path)
    }
    fn is_file(&self, path: &str) -> Result<bool, PortError> {
        self.of(path).is_file(path)
    }
    fn remove_file(&self, path: &str) -> Result<(), PortError> {
        self.of(path).remove_file(path)
    }
}

#[derive(Default)]
struct Opener {
    opened: Mutex<Vec<String>>,
    fails: bool,
}

impl FileOpenPort for Opener {
    fn open_file(&self, path: &str) -> Result<(), PortError> {
        self.opened.lock().unwrap().push(path.to_owned());
        if self.fails {
            return Err(PortError::Other("沒有可用的程式".into()));
        }
        Ok(())
    }
}

/// The product with this project open.
fn product(project: Option<&Path>) -> HostState {
    let ports = BoxedPorts {
        fs: Box::new(OnlyProjectOnDisk {
            project: project.map_or_else(|| "/no/project".into(), Path::to_path_buf),
            memory: FakeFileSystem::new(),
        }),
        ..BoxedPorts::fake()
    };
    let mut root =
        CompositionRoot::boot_with_ports_and_deploy(ports, boxed_deploy_fake(), false).unwrap();
    let mut settings = root.host_settings().clone();
    settings.project_root = project.map_or("", text).to_owned();
    root.set_host_settings(settings).unwrap();
    HostState {
        inner: Mutex::new(root),
        wizard: Mutex::new(eluslot_host::project_wizard::WizardSessionStore::new()),
    }
}

/// The arguments as the window sends them.
fn asked(more: serde_json::Value) -> UiDesignBuildArgs {
    let mut args = serde_json::json!({"doc": DesignDoc::new_blank()});
    args.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    serde_json::from_value(args).unwrap()
}

#[test]
fn preview_command_writes_into_the_open_project() {
    let temp = TempFolder::new();
    let root = temp.folder("project");
    let (host, opener) = (product(Some(&root)), Opener::default());
    for (more, name) in [
        (serde_json::json!({}), "main"),
        (serde_json::json!({"name": "two"}), "two"),
        // Not a way out of the folder.
        (serde_json::json!({"name": "../up"}), "___up"),
        (serde_json::json!({"project_root": text(&root)}), "main"),
    ] {
        let built = build_preview(&host, &opener, asked(more)).unwrap();
        let file = root.join(format!("design/build/{name}.preview.html"));
        assert_eq!(Path::new(&built.path), file);
        assert!(!fs::read(&file).unwrap().is_empty());
        assert!(!built.opened && !built.product_pass);
    }
    // Nobody asked to open it, and the files of the product are not in the project.
    assert!(opener.opened.lock().unwrap().is_empty());
    assert_eq!(entries(&root).into_values().flatten().count(), 3);
}

#[test]
fn preview_command_opens_what_it_built() {
    let temp = TempFolder::new();
    let root = temp.folder("project");
    let open = || asked(serde_json::json!({"open_after": true}));
    for fails in [false, true] {
        let opener = Opener {
            fails,
            ..Default::default()
        };
        // The answer of the system does not decide whether the preview is there.
        let built = build_preview(&product(Some(&root)), &opener, open()).unwrap();
        assert_eq!(built.opened, !fails);
        assert_eq!(built.message.unwrap().contains("沒有可用的程式"), fails);
        let file = Path::new(&built.path).canonicalize().unwrap();
        assert_eq!(*opener.opened.lock().unwrap(), [text(&file)]);
    }
}

#[test]
fn preview_command_refuses_another_place() {
    let temp = TempFolder::new();
    let (root, other) = (temp.folder("project"), temp.folder("other"));
    let opener = Opener::default();
    let build =
        |project: Option<&Path>, more| build_preview(&product(project), &opener, asked(more));
    let open = serde_json::json!({"open_after": true});
    refused(&temp, "project_root not bound", || {
        build(None, open.clone())
    });
    let elsewhere = serde_json::json!({"open_after": true, "project_root": text(&other)});
    refused(&temp, "不是目前開啟的專案", || {
        build(Some(&root), elsewhere)
    });
    link_folder(&root.join("design"), &other);
    refused(&temp, "不在目前專案內", || build(Some(&root), open));
    assert!(opener.opened.lock().unwrap().is_empty());
}

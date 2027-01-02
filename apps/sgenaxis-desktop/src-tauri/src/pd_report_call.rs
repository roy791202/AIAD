//! PD-REPORT-UI-01 — call boundary into `tools/pd_report` (read-only).
//!
//! Spawns a **fixed** `python -m pd_report … --json` argv (not arbitrary shell).
//! Never writes SPEC／EVID. Empty evidence → `NOT RUN`.

use std::path::{Path, PathBuf};
use std::process::Command;

use eluslot_ports::FileSystemPort;
use serde::{Deserialize, Serialize};

use crate::project_output::{confirm_report, write_report};

/// Args from Vanilla UI → `project_pd_report`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectPdReportArgs {
    /// Absolute／relative SPEC JSON. Omit with [`Self::fixture`].
    pub spec_path: Option<String>,
    /// Absolute／relative EVID JSON. Omit with [`Self::fixture`].
    pub evid_path: Option<String>,
    /// Optional folder relative to the current project, used by [`project_pd_report_in`];
    /// default: a reserved per-call directory under system temp.
    pub out_dir: Option<String>,
    /// Built-in fixture under `tools/pd_report/fixtures/{name}` (`not_run`｜`happy`｜`xss`).
    pub fixture: Option<String>,
}

/// Read-only projection DTO for the report panel.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectPdReportDto {
    pub html_path: String,
    pub md_path: String,
    pub fingerprint: String,
    pub evidence_status: String,
    /// Always false — pd_report must not write back specs.
    pub write_back: bool,
    pub html_body: Option<String>,
    pub md_body: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SlimJson {
    html_path: String,
    md_path: String,
    fingerprint: String,
    evidence_status: String,
    write_back: bool,
}

/// Resolve repo `tools/` from the Tauri crate manifest (…/src-tauri → repo root).
pub fn tools_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
        .join("tools")
}

pub fn default_fixture_paths(kind: &str) -> (PathBuf, PathBuf) {
    let base = tools_dir().join("pd_report").join("fixtures").join(kind);
    (base.join("spec.json"), base.join("evid.json"))
}

fn python_candidates() -> &'static [&'static str] {
    &["python", "python3", "py"]
}

fn resolve_spec_evid(args: &ProjectPdReportArgs) -> Result<(PathBuf, PathBuf), String> {
    let spec_o = args
        .spec_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let evid_o = args
        .evid_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let (Some(s), Some(e)) = (spec_o, evid_o) {
        return Ok((PathBuf::from(s), PathBuf::from(e)));
    }
    let kind = args
        .fixture
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("not_run");
    if !matches!(kind, "not_run" | "happy" | "xss") {
        return Err(format!("unknown fixture {kind:?} (use not_run|happy|xss)"));
    }
    Ok(default_fixture_paths(kind))
}

/// Invoke `python -m pd_report --spec … --evid … --out … --json` (call boundary).
/// The report is always made in a folder of its own, not in `args.out_dir`.
pub fn project_pd_report(args: &ProjectPdReportArgs) -> Result<ProjectPdReportDto, String> {
    make_report(&std::env::temp_dir().join("sgenaxis-pd-report"), args)
}

/// Makes the report in a new folder below `temp`. Without a report there is no folder either.
pub(crate) fn make_report(
    temp: &Path,
    args: &ProjectPdReportArgs,
) -> Result<ProjectPdReportDto, String> {
    let (spec, evid) = resolve_spec_evid(args)?;
    if !spec.is_file() {
        return Err(format!("spec not found: {}", spec.display()));
    }
    if !evid.is_file() {
        return Err(format!("evid not found: {}", evid.display()));
    }

    let out_dir = reserve_output_dir(temp)?;
    let made = run_pd_report(&spec, &evid, &out_dir);
    if made.is_err() {
        let _ = std::fs::remove_dir_all(&out_dir);
    }
    made
}

fn run_pd_report(spec: &Path, evid: &Path, out_dir: &Path) -> Result<ProjectPdReportDto, String> {
    let spec_before = std::fs::read(spec).map_err(|e| e.to_string())?;
    let evid_before = std::fs::read(evid).map_err(|e| e.to_string())?;

    let tools = tools_dir();
    if !tools.join("pd_report").is_dir() {
        return Err(format!(
            "pd_report package missing under {}",
            tools.display()
        ));
    }

    let mut last_err = String::from("no python interpreter found");
    let mut stdout = None;
    for prog in python_candidates() {
        let mut cmd = Command::new(prog);
        if *prog == "py" {
            cmd.arg("-3");
        }
        cmd.args([
            "-m",
            "pd_report",
            "--spec",
            spec.to_str().ok_or("spec path not utf-8")?,
            "--evid",
            evid.to_str().ok_or("evid path not utf-8")?,
            "--out",
            out_dir.to_str().ok_or("out path not utf-8")?,
            "--json",
        ])
        .current_dir(&tools)
        .env("PYTHONPATH", &tools);

        match cmd.output() {
            Ok(out) if out.status.success() => {
                stdout = Some(String::from_utf8_lossy(&out.stdout).into_owned());
                break;
            }
            Ok(out) => {
                last_err = format!(
                    "{} -m pd_report failed ({}): {}",
                    prog,
                    out.status,
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Err(e) => {
                last_err = format!("spawn {prog}: {e}");
            }
        }
    }

    let raw = stdout.ok_or(last_err)?;
    let line = raw
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with('{'))
        .ok_or_else(|| format!("pd_report --json produced no JSON object: {raw}"))?;
    let slim: SlimJson =
        serde_json::from_str(line).map_err(|e| format!("parse pd_report JSON: {e}; line={line}"))?;

    if slim.write_back {
        return Err("contract violation: write_back must be false".into());
    }

    let spec_after = std::fs::read(spec).map_err(|e| e.to_string())?;
    let evid_after = std::fs::read(evid).map_err(|e| e.to_string())?;
    if spec_after != spec_before || evid_after != evid_before {
        return Err("pd_report mutated SPEC/EVID (forbidden)".into());
    }

    let html_body = read_optional(Path::new(&slim.html_path));
    let md_body = read_optional(Path::new(&slim.md_path));

    Ok(ProjectPdReportDto {
        html_path: slim.html_path,
        md_path: slim.md_path,
        fingerprint: slim.fingerprint,
        evidence_status: slim.evidence_status,
        write_back: false,
        html_body,
        md_body,
    })
}

/// The report as `pd_report` names its files.
const HTML: &str = "report.html";
const MARKDOWN: &str = "report.md";

/// The same, with the report in `args.out_dir` if there is one. `current_root` gives the
/// project that is open when it is called.
pub(crate) fn project_pd_report_in(
    fs: &dyn FileSystemPort,
    current_root: &dyn Fn() -> Result<Option<String>, String>,
    args: &ProjectPdReportArgs,
) -> Result<ProjectPdReportDto, String> {
    let out_dir = args.out_dir.as_deref().map(str::trim);
    let Some(out_dir) = out_dir.filter(|folder| !folder.is_empty()) else {
        return project_pd_report(args);
    };
    let root = current_root()?.ok_or("無法寫入檔案：尚未開啟專案。")?;
    confirm_report(fs, &root, out_dir, [HTML, MARKDOWN]).map_err(|reason| {
        format!(
            "{reason}報告只能存到目前專案內的資料夾。請改用專案內的相對路徑，例如 docs/report；\
             不指定位置時，報告會放在系統的暫存資料夾。"
        )
    })?;
    let mut report = project_pd_report(args)?;
    let (html, md) = take_report(&report)?;
    let current = current_root()?;
    let files = [(HTML, &html[..]), (MARKDOWN, &md[..])];
    let paths = write_report(fs, current.as_deref(), &root, out_dir, files)?;
    [report.html_path, report.md_path] = paths;
    Ok(report)
}

/// The two files of `made`, which are then gone together with their folder.
fn take_report(made: &ProjectPdReportDto) -> Result<(Vec<u8>, Vec<u8>), String> {
    let read = |path: &str| std::fs::read(path).map_err(|e| e.to_string());
    let files = (read(&made.html_path)?, read(&made.md_path)?);
    // What cannot be removed is only a report in the temporary folder.
    let _ = std::fs::remove_file(&made.html_path);
    let _ = std::fs::remove_file(&made.md_path);
    if let Some(folder) = Path::new(&made.html_path).parent() {
        let _ = std::fs::remove_dir(folder);
    }
    Ok(files)
}

// Reserve with create_dir (not an exists check) so concurrent processes and
// PID reuse cannot select an existing report directory.
fn reserve_output_dir(root: &Path) -> Result<PathBuf, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT_REPORT: AtomicU64 = AtomicU64::new(0);
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    loop {
        let id = NEXT_REPORT.fetch_add(1, Ordering::Relaxed);
        let candidate = root.join(format!("{}-{id}", std::process::id()));
        match std::fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("reserve report output directory: {e}")),
        }
    }
}

fn read_optional(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_fixture_projects_not_run_via_pd_report() {
        let (spec, evid) = default_fixture_paths("not_run");
        assert!(spec.is_file(), "required not_run fixture missing");
        let dto = project_pd_report(&ProjectPdReportArgs {
            spec_path: None,
            evid_path: None,
            out_dir: None,
            fixture: Some("not_run".into()),
        }).expect("required pd_report invocation failed");
        assert_eq!(dto.evidence_status, "NOT RUN");
        assert!(!dto.write_back);
        let body = dto.html_body.unwrap_or_default();
        assert!(body.contains("NOT RUN"));
        assert!(!body.contains("PASS"));
        let _ = (spec, evid);
    }

    #[test]
    fn happy_fixture_projects_pass() {
        let dto = project_pd_report(&ProjectPdReportArgs {
            spec_path: None,
            evid_path: None,
            out_dir: None,
            fixture: Some("happy".into()),
        }).expect("required pd_report invocation failed");
        assert_eq!(dto.evidence_status, "PASS");
        assert!(!dto.write_back);
    }

    #[test]
    fn concurrent_default_reports_keep_independent_artifacts() {
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let handles: Vec<_> = ["not_run", "happy"].into_iter().map(|fixture| {
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                project_pd_report(&ProjectPdReportArgs {
                    spec_path: None, evid_path: None, out_dir: None,
                    fixture: Some(fixture.into()),
                }).expect("required concurrent report invocation failed")
            })
        }).collect();
        let reports: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        assert_ne!(reports[0].html_path, reports[1].html_path,
            "default calls must not overwrite the same artifact");
        assert_ne!(reports[0].md_path, reports[1].md_path);
        for (dto, expected) in reports.iter().zip(["NOT RUN", "PASS"]) {
            assert_eq!(dto.evidence_status, expected);
            assert!(!dto.write_back);
            let html = std::fs::read_to_string(&dto.html_path).unwrap();
            let md = std::fs::read_to_string(&dto.md_path).unwrap();
            assert_eq!(dto.html_body.as_deref(), Some(html.as_str()));
            assert_eq!(dto.md_body.as_deref(), Some(md.as_str()));
            assert!(html.contains(expected));
            assert!(html.contains(&dto.fingerprint));
            assert!(md.contains(&dto.fingerprint));
        }
        for dto in reports {
            std::fs::remove_dir_all(Path::new(&dto.html_path).parent().unwrap()).unwrap();
        }
    }

    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            let id = uuid::Uuid::new_v4();
            let path = std::env::temp_dir().join(format!("eluslot-report-{id}"));
            std::fs::create_dir_all(path.join("project")).unwrap();
            std::fs::create_dir_all(path.join("other")).unwrap();
            Self(path)
        }
        fn project(&self) -> PathBuf {
            self.0.join("project")
        }
        fn files(&self) -> Vec<String> {
            let mut found = Vec::new();
            let mut left = vec![self.0.clone()];
            while let Some(folder) = left.pop() {
                for entry in std::fs::read_dir(folder).unwrap() {
                    let entry = entry.unwrap();
                    if entry.file_type().unwrap().is_dir() {
                        left.push(entry.path());
                    } else if entry.file_type().unwrap().is_file() {
                        found.push(entry.file_name().to_string_lossy().into_owned());
                    }
                }
            }
            found.sort();
            found
        }
        fn report(&self, out_dir: &str) -> Result<ProjectPdReportDto, String> {
            let root = self.project().to_str().unwrap().to_string();
            report(&|| Ok(Some(root.clone())), out_dir)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn report(
        current: &dyn Fn() -> Result<Option<String>, String>,
        out_dir: &str,
    ) -> Result<ProjectPdReportDto, String> {
        let args = ProjectPdReportArgs {
            spec_path: None,
            evid_path: None,
            out_dir: Some(out_dir.into()),
            fixture: Some("happy".into()),
        };
        project_pd_report_in(&eluslot_adapters::StdFileSystem, current, &args)
    }

    #[test]
    fn a_report_goes_into_a_folder_of_the_project() {
        let temp = Folder::new();
        // Once into a missing folder, once over the earlier report.
        for _ in 0..2 {
            let dto = temp.report("docs/report").unwrap();
            assert_eq!(dto.evidence_status, "PASS");
            let folder = temp.project().join("docs").join("report");
            assert_eq!(Path::new(&dto.html_path), folder.join("report.html"));
            assert_eq!(Path::new(&dto.md_path), folder.join("report.md"));
            let html = std::fs::read_to_string(&dto.html_path).unwrap();
            assert!(html.contains(&dto.fingerprint));
            assert_eq!(dto.html_body, Some(html));
            let md = std::fs::read_to_string(&dto.md_path).unwrap();
            assert!(md.contains(&dto.fingerprint));
            assert_eq!(dto.md_body, Some(md));
        }
        assert_eq!(temp.files(), ["report.html", "report.md"]);
    }

    #[test]
    fn a_report_outside_the_project_is_refused() {
        let temp = Folder::new();
        let other = temp.0.join("other");
        let whole = temp.project().join("docs");
        for out_dir in [
            other.to_str().unwrap(),
            "../other",
            "docs/../../other",
            "docs/../report",
            whole.to_str().unwrap(),
        ] {
            assert!(temp.report(out_dir).is_err(), "{out_dir}");
            assert_eq!(temp.files(), [""; 0], "{out_dir}");
        }
        #[cfg(windows)]
        let linked = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&temp.project().join("docs"), &other])
            .output()
            .unwrap()
            .status
            .success();
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&other, temp.project().join("docs")).is_ok();
        assert!(linked);
        for out_dir in ["docs", "docs/report"] {
            let error = temp.report(out_dir).unwrap_err();
            assert!(error.contains("不在目前專案內"), "{error}");
            assert_eq!(temp.files(), [""; 0], "{out_dir}");
        }
    }

    #[test]
    fn a_report_needs_the_same_project_until_it_is_written() {
        let temp = Folder::new();
        let calls = std::cell::Cell::new(0);
        let none = || {
            calls.set(calls.get() + 1);
            Ok(None)
        };
        let error = report(&none, "docs").unwrap_err();
        assert!(error.contains("尚未開啟專案"), "{error}");
        assert_eq!(calls.get(), 1, "no report is made");
        // Another project is opened while the report is made.
        calls.set(0);
        let current = || {
            calls.set(calls.get() + 1);
            let name = if calls.get() == 1 { "project" } else { "other" };
            Ok(Some(temp.0.join(name).to_str().unwrap().to_string()))
        };
        let error = report(&current, "docs").unwrap_err();
        assert!(error.contains("不是目前開啟的專案"), "{error}");
        assert_eq!(temp.files(), [""; 0]);
    }

    #[test]
    fn the_report_is_taken_out_of_the_temporary_folder() {
        let made = project_pd_report(&ProjectPdReportArgs {
            spec_path: None,
            evid_path: None,
            out_dir: None,
            fixture: Some("happy".into()),
        })
        .unwrap();
        let (html, md) = take_report(&made).unwrap();
        assert_eq!(made.html_body, String::from_utf8(html).ok());
        assert_eq!(made.md_body, String::from_utf8(md).ok());
        assert!(!Path::new(&made.html_path).parent().unwrap().exists());
    }
}

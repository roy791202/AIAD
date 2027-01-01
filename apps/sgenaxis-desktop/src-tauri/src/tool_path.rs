//! PD-SETTINGS-AGENT-PATHS-01: which file may be saved as the program of a tool.
//! PD-AGENT-LAUNCH-CHECK-01: the same check again right before every start.

use std::path::{Component, Path};

use eluslot_ports::{PortError, ProcessId, ProcessOutput, ProcessPort};

/// Starts only what [`check_tool_path`] accepts at that moment.
pub(crate) struct CheckedStart<P>(pub P);

impl<P: ProcessPort> ProcessPort for CheckedStart<P> {
    fn start(
        &mut self,
        program: &str,
        args: &[&str],
        cwd: Option<&str>,
    ) -> Result<ProcessId, PortError> {
        check_tool_path(program)
            .map_err(|reason| PortError::Other(format!("沒有啟動工具：{reason}")))?;
        self.0.start(program, args, cwd)
    }

    fn try_wait(&mut self, id: ProcessId) -> Result<Option<i32>, PortError> {
        self.0.try_wait(id)
    }

    fn cancel(&mut self, id: ProcessId) -> Result<(), PortError> {
        self.0.cancel(id)
    }

    fn try_read(&mut self, id: ProcessId) -> Result<ProcessOutput, PortError> {
        self.0.try_read(id)
    }
}

/// The reason, to show to the user, why `path` cannot be the program of a tool.
pub(crate) fn check_tool_path(path: &str) -> Result<(), String> {
    let file = Path::new(path);
    if !file.is_absolute() || !on_a_local_drive(file) {
        return Err("請填這台電腦上的完整路徑，不要只填名稱，也不要加引號".into());
    }
    if !plain_names(file) {
        return Err("路徑的寫法不正確，請填檔案的實際路徑".into());
    }
    // The file and every folder on the way to it.
    for part in file.ancestors() {
        let found = part.symlink_metadata().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => "找不到這個檔案".to_string(),
            _ => format!("無法讀取這個檔案（{e}）"),
        })?;
        if found.file_type().is_symlink() {
            return Err("這個路徑是連結，或經過連結，請填檔案的實際路徑".into());
        }
        if part == file && !found.is_file() {
            return Err("這個路徑不是檔案".into());
        }
    }
    if is_program(file)? {
        Ok(())
    } else {
        Err(NOT_A_PROGRAM.into())
    }
}

#[cfg(windows)]
const NOT_A_PROGRAM: &str = "這個檔案不是執行檔，需要 .exe、.cmd 或 .bat 檔";
#[cfg(not(windows))]
const NOT_A_PROGRAM: &str = "這個檔案不是執行檔，或沒有執行權限";

/// Not a network folder or a device.
fn on_a_local_drive(file: &Path) -> bool {
    match file.components().next() {
        Some(Component::Prefix(prefix)) => {
            matches!(prefix.kind(), std::path::Prefix::Disk(_))
        }
        _ => cfg!(not(windows)),
    }
}

/// No `..`, and no name with which the system opens something else than that name.
fn plain_names(file: &Path) -> bool {
    file.components().all(|part| match part {
        Component::ParentDir => false,
        Component::Normal(name) if cfg!(windows) => {
            let name = name.to_string_lossy();
            !name.contains(':') && !name.ends_with(['.', ' '])
        }
        _ => true,
    })
}

#[cfg(windows)]
fn is_program(file: &Path) -> Result<bool, String> {
    use std::io::Read;
    let kind = file.extension().unwrap_or_default().to_ascii_lowercase();
    // Some of the tools are installed as such a file.
    if kind == "cmd" || kind == "bat" {
        // The command line, which reads such a file, gives this sign a meaning of its own.
        if file.to_string_lossy().contains('%') {
            return Err(".cmd 和 .bat 檔的路徑不能有 % 符號，請換一個檔名或資料夾".into());
        }
        return Ok(true);
    }
    if kind != "exe" {
        return Ok(false);
    }
    // Every program for Windows starts with these two letters.
    let mut start = Vec::new();
    std::fs::File::open(file)
        .and_then(|opened| opened.take(2).read_to_end(&mut start))
        .map_err(|e| format!("無法讀取這個檔案（{e}）"))?;
    Ok(start == b"MZ")
}

#[cfg(not(windows))]
fn is_program(file: &Path) -> Result<bool, String> {
    use std::os::unix::fs::PermissionsExt;
    let found = file
        .metadata()
        .map_err(|e| format!("無法讀取這個檔案（{e}）"))?;
    Ok(found.permissions().mode() & 0o111 != 0)
}

#[cfg(test)]
pub(crate) mod test_folder {
    use std::fs;
    use std::path::PathBuf;

    pub(crate) struct TempFolder(pub PathBuf);
    impl TempFolder {
        pub fn new() -> Self {
            let name = format!("eluslot-tool-path-{}", uuid::Uuid::new_v4());
            let base = std::env::temp_dir();
            // The folder for temporary files may be behind a link itself (macOS).
            #[cfg(not(windows))]
            let base = base.canonicalize().unwrap();
            let path = base.join(name);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        /// A file that counts as a program.
        pub fn program(&self, name: &str) -> String {
            self.file(
                &format!("{name}{}", std::env::consts::EXE_SUFFIX),
                b"MZ rest",
            )
        }
        pub fn file(&self, name: &str, content: &[u8]) -> String {
            let path = self.0.join(name);
            fs::write(&path, content).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            }
            path.to_str().unwrap().to_owned()
        }
    }
    impl Drop for TempFolder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

// The tests in `tests/` read this file without the module that uses it.
#[cfg(test)]
#[allow(unused_imports)]
pub(crate) use tests::link_folder;

#[cfg(test)]
mod tests {
    use std::fs;

    use super::test_folder::TempFolder;
    use super::*;

    /// A folder link with the name `link`, to `real`.
    pub(crate) fn link_folder(link: &Path, real: &Path) {
        #[cfg(windows)]
        {
            let done = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .args([link, real])
                .output()
                .unwrap();
            assert!(done.status.success(), "{done:?}");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(real, link).unwrap();
    }

    fn refused(path: &str, reason: &str) {
        let error = check_tool_path(path).unwrap_err();
        assert!(error.contains(reason), "{path}: {error}");
    }

    #[test]
    fn a_program_with_its_full_path_is_accepted() {
        let temp = TempFolder::new();
        for name in ["claude", "my tool", "工具", "tool.v1.2"] {
            assert_eq!(check_tool_path(&temp.program(name)), Ok(()), "{name}");
        }
    }

    #[test]
    fn a_name_or_a_part_of_a_path_is_refused() {
        let temp = TempFolder::new();
        let program = temp.program("claude");
        for path in [
            "",
            " ",
            "claude",
            "claude.exe",
            "./claude",
            "../claude",
            "tools/claude.exe",
        ] {
            refused(path, "完整路徑");
        }
        refused(&format!("\"{program}\""), "完整路徑");
        refused(&format!(" {program}"), "完整路徑");
        #[cfg(windows)]
        for path in [
            r"\tools\claude.exe",
            "C:claude.exe",
            r"\\server\share\claude.exe",
        ] {
            refused(path, "完整路徑");
        }
        #[cfg(windows)]
        for prefix in [r"\\?\", r"\\.\"] {
            refused(&format!("{prefix}{program}"), "完整路徑");
        }
    }

    #[test]
    fn a_path_that_is_not_its_own_name_is_refused() {
        let temp = TempFolder::new();
        let program = temp.program("claude");
        fs::create_dir(temp.0.join("in")).unwrap();
        let name = Path::new(&program).file_name().unwrap();
        let around = temp.0.join("in").join("..").join(name);
        refused(around.to_str().unwrap(), "寫法不正確");
        #[cfg(windows)]
        {
            fs::write(format!("{program}:other.exe"), "MZ").unwrap();
            refused(&format!("{program}:other.exe"), "寫法不正確");
            refused(&format!("{program}."), "寫法不正確");
            refused(&format!("{program} "), "寫法不正確");
        }
    }

    #[test]
    fn a_missing_file_or_a_folder_is_refused() {
        let temp = TempFolder::new();
        let missing = temp.0.join("claude.exe");
        refused(missing.to_str().unwrap(), "找不到這個檔案");
        refused(
            missing.join("claude.exe").to_str().unwrap(),
            "找不到這個檔案",
        );
        fs::create_dir(&missing).unwrap();
        refused(missing.to_str().unwrap(), "不是檔案");
    }

    #[cfg(windows)]
    #[test]
    fn another_kind_of_file_is_refused() {
        let temp = TempFolder::new();
        for name in [
            "claude",
            "claude.ps1",
            "claude.js",
            "claude.lnk",
            "claude.exe.txt",
            "exe",
        ] {
            refused(&temp.file(name, b"MZ"), "不是執行檔");
        }
        for content in ["", "M", "ZM", "@echo off"] {
            refused(&temp.file("text.exe", content.as_bytes()), "不是執行檔");
        }
        assert_eq!(check_tool_path(&temp.file("TOOL.EXE", b"MZ")), Ok(()));
        for name in ["tool.cmd", "TOOL.BAT"] {
            assert_eq!(
                check_tool_path(&temp.file(name, b"@echo off")),
                Ok(()),
                "{name}"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_script_has_no_percent_sign_in_its_path() {
        let temp = TempFolder::new();
        let folder = temp.0.join("50%");
        fs::create_dir(&folder).unwrap();
        for name in [
            "a%b.cmd",
            "%.BAT",
            "%a%.Cmd",
            "50%/tool.cmd",
            "50%/tool.bat",
        ] {
            refused(
                &temp.file(name, b"@echo off"),
                "不能有 % 符號，請換一個檔名或資料夾",
            );
        }
        // A program is not read by the command line.
        for name in ["a%b.exe", "50%/tool.exe"] {
            assert_eq!(check_tool_path(&temp.file(name, b"MZ")), Ok(()), "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_file_without_the_right_to_run_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let temp = TempFolder::new();
        let file = temp.program("claude");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        refused(&file, "不是執行檔");
    }

    #[test]
    fn a_link_is_refused_also_on_the_way_to_the_file() {
        let temp = TempFolder::new();
        let real = temp.0.join("real");
        fs::create_dir(&real).unwrap();
        let program = temp.program("claude");
        let name = Path::new(&program).file_name().unwrap();
        fs::copy(&program, real.join(name)).unwrap();
        let folder = temp.0.join("folder");
        link_folder(&folder, &real);
        assert!(folder.join(name).is_file());
        refused(
            folder.join(name).to_str().unwrap(),
            "經過連結，請填檔案的實際路徑",
        );

        let link = temp.0.join("link.exe");
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_file(&program, &link);
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&program, &link);
        match linked {
            Ok(()) => refused(link.to_str().unwrap(), "連結"),
            // Windows asks for a right to make file links; the folder link is tested above.
            Err(e) => assert_eq!(e.raw_os_error(), Some(1314), "{e}"),
        }
    }
}

/// Every start goes through the check, with harmless files in the place of the tools.
#[cfg(test)]
mod start_tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use eluslot_exec::{CliAgentSettings, CliToolKind};

    use super::test_folder::TempFolder;
    use super::tests::link_folder;
    use crate::dispatch::DispatchHost;
    use crate::dto::{ChunkDto, ProviderDto, StartRunArgs};

    const TOOLS: [CliToolKind; 4] = [
        CliToolKind::Claude,
        CliToolKind::CursorAgent,
        CliToolKind::Codex,
        CliToolKind::Antigravity,
    ];

    /// A project, and a stand-in that adds a line to a file in it.
    struct Place {
        temp: TempFolder,
        project: PathBuf,
    }

    impl Place {
        fn new() -> Self {
            let temp = TempFolder::new();
            let project = temp.0.join("project");
            fs::create_dir(&project).unwrap();
            fs::create_dir(temp.0.join("tools")).unwrap();
            Self { temp, project }
        }
        fn stand_in(&self, name: &str) -> String {
            if cfg!(windows) {
                let script = b"@echo started>>started.txt\r\n";
                self.temp.file(&format!("{name}.cmd"), script)
            } else {
                let script = b"#!/bin/sh\necho started >> started.txt\n";
                self.temp.file(name, script)
            }
        }
        fn starts(&self) -> usize {
            fs::read_to_string(self.project.join("started.txt"))
                .map_or(0, |text| text.lines().count())
        }
        fn args(&self, dry_run: bool) -> StartRunArgs {
            StartRunArgs {
                provider: ProviderDto::Cli,
                dry_run,
                work_item_id: Some("w-start-check".into()),
                project_root: Some(self.project.to_str().unwrap().into()),
                worktree_fingerprint: Some("fp:start-check".into()),
                guard: None,
            }
        }
    }

    fn wired(tool: CliToolKind, path: &str) -> DispatchHost {
        let mut settings = CliAgentSettings::defaults();
        settings.live_approved = true;
        settings.selected = tool;
        settings.config_mut(tool).path = path.into();
        let mut host = DispatchHost::new();
        host.wire_cli_live(settings).unwrap();
        host
    }

    fn finish(host: &mut DispatchHost, run: u64) {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            let chunks = host.poll_chunks(run).unwrap().chunks;
            if chunks.iter().any(|c| matches!(c, ChunkDto::Exited { .. })) {
                return;
            }
            assert!(Instant::now() < end, "still running");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Nothing starts, the reason is given, and the next run is possible.
    fn refused(host: &mut DispatchHost, place: &Place, starts: usize, reason: &str) {
        let error = match host.start_run(place.args(false)) {
            Ok(run) => {
                finish(host, run.run_id);
                panic!("started: {reason}");
            }
            Err(error) => error,
        };
        assert!(
            error.contains(&format!("沒有啟動工具：{reason}")),
            "{error}"
        );
        assert_eq!(place.starts(), starts);
        let next = host.start_run(place.args(true)).unwrap();
        finish(host, next.run_id);
    }

    #[test]
    fn each_tool_starts_if_its_path_is_right() {
        for tool in TOOLS {
            let place = Place::new();
            let mut host = wired(tool, &place.stand_in("tools/stand-in"));
            for count in 1..=2 {
                let run = host.start_run(place.args(false)).unwrap();
                finish(&mut host, run.run_id);
                assert_eq!(place.starts(), count, "{tool:?}");
            }
        }
    }

    #[test]
    fn a_path_that_is_not_right_starts_nothing() {
        for tool in TOOLS {
            let place = Place::new();
            let missing = place.temp.0.join("tools").join("missing.exe");
            let text = place.temp.file("tools/readme.txt", b"text");
            let short = "eluslot-stand-in-that-is-not-there";
            for (path, reason) in [
                (short, "請填這台電腦上的完整路徑"),
                (missing.to_str().unwrap(), "找不到這個檔案"),
                (place.project.to_str().unwrap(), "這個路徑不是檔案"),
                #[cfg(windows)]
                (&text, "這個檔案不是執行檔"),
            ] {
                refused(&mut wired(tool, path), &place, 0, reason);
            }
            let _ = &text;
            #[cfg(windows)]
            {
                let path = place.stand_in("tools/a%b");
                refused(&mut wired(tool, &path), &place, 0, ".cmd 和 .bat 檔的路徑");
            }
        }
    }

    /// The same settings, and another file than at the start before.
    #[test]
    fn the_path_is_checked_again_at_every_start() {
        for tool in TOOLS {
            let place = Place::new();
            let path = place.stand_in("tools/stand-in");
            let mut host = wired(tool, &path);
            let run = host.start_run(place.args(false)).unwrap();
            finish(&mut host, run.run_id);

            let (tools, moved) = (place.temp.0.join("tools"), place.temp.0.join("moved"));
            fs::rename(&tools, &moved).unwrap();
            refused(&mut host, &place, 1, "找不到這個檔案");
            link_folder(&tools, &moved);
            assert!(Path::new(&path).is_file());
            refused(&mut host, &place, 1, "這個路徑是連結，或經過連結");
        }
    }
}

//! Persistent host settings store — config only; no WORK／FLOW business state.
//!
//! PD-SET-01: embeds CLI／MCP [`AgentSettingsDocument`]; invalid paths cannot be
//! stored as active; projections omit secrets.

use serde::{Deserialize, Serialize};
use eluslot_exec::{
    is_cli_path_activatable, is_mcp_endpoint_activatable, probe_live_cli_targets,
    AgentSettingsDocument, AgentSettingsProjection, CliAgentAdapter, CliAgentSettings,
    LiveTargetProbeResult, LiveTargetSettingsProjection,
};
use eluslot_ports::{FileSystemPort, PortError, ProcessPort};

use crate::error::HostError;
use crate::settings_start::{live_problem, read_settings, tool_problem, StoredSettings};

/// Schema version for forward-compatible migrations.
pub const HOST_SETTINGS_VERSION: u32 = 4;

/// Default relative filename under the app config dir.
pub const HOST_SETTINGS_FILE: &str = "host-settings.json";

/// Default relative board path suggestion (repo-root relative; not an HTTP URL).
pub const DEFAULT_BOARD_PATH_HINT: &str = "docs/board.json";

/// Retired default board path (repo-root relative), recognised only to switch it.
const OLD_DEFAULT_BOARD_PATH: &str = "docs/PROJECT-BOARD.html";

/// Normalise a path string for old-default comparison: trim, `\` → `/`,
/// drop trailing `/`, ASCII lower-case. String-only (no `Path::is_absolute`)
/// so Windows-style paths compare the same on every OS.
fn normalize_board_path(p: &str) -> String {
    p.trim()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_ascii_lowercase()
}

/// S-BOARD-LIVE-JSON-02 (Q3 = A) — board path actually used for a load.
///
/// - blank `saved` → [`DEFAULT_BOARD_PATH_HINT`];
/// - the retired default (`docs/PROJECT-BOARD.html`, either relative or under
///   `project_root`; compared trimmed, slash- and case-insensitively)
///   → [`DEFAULT_BOARD_PATH_HINT`];
/// - a full `<folder>/docs/board.json` the app itself saved (rule 3, 02-14 /
///   03-1) — this project's own default, or one not under `project_root` at
///   all — → [`DEFAULT_BOARD_PATH_HINT`]. Compared by whole-segment path keys
///   (03 §4 "規則 3 的路徑比對鍵"), so a custom path under the root is kept however
///   the root or the path is written; a saved path with an empty, `.` or `..`
///   segment is always custom;
/// - rule 4: any other value (a custom path) is returned unchanged.
///
/// Pure function: no I/O.
pub fn effective_board_path(saved: &str, project_root: &str) -> String {
    let norm = normalize_board_path(saved);
    if norm.is_empty() {
        return DEFAULT_BOARD_PATH_HINT.to_string();
    }
    let old_rel = OLD_DEFAULT_BOARD_PATH.to_ascii_lowercase();
    if norm == old_rel {
        return DEFAULT_BOARD_PATH_HINT.to_string();
    }
    let root = normalize_board_path(project_root);
    if !root.is_empty() && norm == format!("{root}/{old_rel}") {
        return DEFAULT_BOARD_PATH_HINT.to_string();
    }
    if is_saved_full_default(saved, project_root) {
        return DEFAULT_BOARD_PATH_HINT.to_string();
    }
    saved.to_string()
}

/// 03 §4 "規則 3 的路徑比對鍵": trim, `\` → `/`, Unicode lower-case, drop the
/// `//?/unc/` (→ `//`), `//?/` and `//./` prefixes, then split into the lead
/// (`//`, `/` or none) and the raw `/`-separated segments. String-only.
fn rule3_path_key(p: &str) -> (&'static str, Vec<String>) {
    let mut key = p.trim().replace('\\', "/").to_lowercase();
    if let Some(rest) = key.strip_prefix("//?/unc/") {
        key = format!("//{rest}");
    } else if let Some(rest) = key.strip_prefix("//?/").or_else(|| key.strip_prefix("//./")) {
        key = rest.to_string();
    }
    let (lead, rest) = if let Some(rest) = key.strip_prefix("//") {
        ("//", rest)
    } else if let Some(rest) = key.strip_prefix('/') {
        ("/", rest)
    } else {
        ("", key.as_str())
    };
    (lead, rest.split('/').map(str::to_string).collect())
}

/// A path key is a full path: it has a lead, or its first segment is a drive
/// (one ASCII letter followed by `:`).
fn is_full_path_key(lead: &str, segs: &[String]) -> bool {
    if !lead.is_empty() {
        return true;
    }
    let first = segs.first().map(|s| s.as_bytes()).unwrap_or_default();
    first.len() == 2 && first[0].is_ascii_alphabetic() && first[1] == b':'
}

/// 03 §4 rule 3 (S-BOARD-LIVE-JSON-02-14, 03-1): a full `<some root>/docs/board.json`
/// the app itself saved (#144), either this project's own or one that is not
/// under `project_root` at all (left over from another project). Compared by
/// [`rule3_path_key`] segments; a saved path with an empty, `.` or `..` segment
/// was written by hand, so it is custom (rule 4). String-only, like the rest of Q3.
fn is_saved_full_default(saved: &str, project_root: &str) -> bool {
    let (lead, segs) = rule3_path_key(saved);
    if !is_full_path_key(lead, &segs)
        || segs.len() < 2
        || segs[segs.len() - 2..] != ["docs", "board.json"]
        || segs.iter().any(|s| s.is_empty() || s == "." || s == "..")
    {
        return false;
    }
    if project_root.trim().is_empty() {
        return true;
    }
    let (root_lead, root_raw) = rule3_path_key(project_root);
    if !is_full_path_key(root_lead, &root_raw) {
        return true;
    }
    let root: Vec<&str> = root_raw
        .iter()
        .map(String::as_str)
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    if lead != root_lead {
        return true;
    }
    let own_default = segs.len() == root.len() + 2 && segs[..root.len()] == root[..];
    let under_root = segs.len() > root.len() && segs[..root.len()] == root[..];
    own_default || !under_root
}

/// Host-level preferences (PD-HOST-01 + PD-SET-01 + PD-BOARD-LIVE-01 + PD-WIRE-ROOT-01).
/// Not project／task／run state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostSettings {
    pub version: u32,
    /// `system`｜`light`｜`dark`
    pub ui_theme: String,
    pub locale: String,
    /// Bound project root directory (PD-WIRE-OPEN-01／PD-WIRE-ROOT-01).
    /// Empty = unbound. Never a success default of `/demo/root`.
    #[serde(default)]
    pub project_root: String,
    /// Local PROJECT-BOARD.html (or JSON) path for read-only lamp projection.
    /// Empty = not configured. Never a `:8788`／`:28789` URL.
    /// Relative paths resolve under [`Self::project_root`] when bound.
    #[serde(default)]
    pub board_path: String,
    /// CLI＋MCP partitions (PD-SET-01). May hold draft paths; see [`Self::agent_active`].
    #[serde(default)]
    pub agent: AgentSettingsDocument,
    /// When true, selected CLI path + MCP endpoint must be activatable to persist.
    #[serde(default)]
    pub agent_active: bool,
    /// PD-SETTINGS-LIVE-SWITCH-01: the project folder for which the user turned Live on, as
    /// [`FileSystemPort::folder_identity`] tells it from others. Only [`SettingsStore`] sets it;
    /// empty without Live.
    #[serde(default)]
    pub live_folder: String,
}

impl Default for HostSettings {
    fn default() -> Self {
        Self::defaults()
    }
}

impl HostSettings {
    pub fn defaults() -> Self {
        Self {
            version: HOST_SETTINGS_VERSION,
            ui_theme: "system".into(),
            locale: "en".into(),
            project_root: String::new(),
            board_path: String::new(),
            agent: AgentSettingsDocument::defaults(),
            agent_active: false,
            live_folder: String::new(),
        }
    }

    /// Trimmed bound root, or `None` when unbound (PD-WIRE-ROOT-01).
    pub fn bound_project_root(&self) -> Option<&str> {
        let r = self.project_root.trim();
        if r.is_empty() {
            None
        } else {
            Some(r)
        }
    }

    pub fn validate(&self) -> Result<(), HostError> {
        match self.ui_theme.as_str() {
            "system" | "light" | "dark" => {}
            other => {
                return Err(HostError::Settings(format!("invalid ui_theme: {other}")));
            }
        }
        if self.locale.trim().is_empty() {
            return Err(HostError::Settings("locale must not be empty".into()));
        }
        // board_path may be empty (not configured). Reject URL／mailbox schemes.
        let bp = self.board_path.trim();
        if bp.starts_with("http://")
            || bp.starts_with("https://")
            || bp.contains(":8788")
            || bp.contains(":8787")
        {
            return Err(HostError::Settings(
                "board_path must be a local file path (not http / :8788 / :8787)".into(),
            ));
        }
        // project_root may be empty (未綁定). Reject URL／mailbox／cloud schemes.
        let pr = self.project_root.trim();
        if pr.starts_with("http://")
            || pr.starts_with("https://")
            || pr.contains("://")
            || pr.contains(":8788")
            || pr.contains(":8787")
        {
            return Err(HostError::Settings(
                "project_root must be a local directory path (not URL / cloud)".into(),
            ));
        }
        Ok(())
    }

    /// Theme／locale always; when `agent_active`, CLI path + MCP endpoint must be activatable.
    pub fn validate_with_fs(&self, fs: &dyn FileSystemPort) -> Result<(), HostError> {
        self.validate()?;
        if self.agent_active {
            let path = &self.agent.cli.selected_config().path;
            if !is_cli_path_activatable(path, fs) {
                return Err(HostError::Settings(format!(
                    "invalid path not activatable: {path}"
                )));
            }
            if !is_mcp_endpoint_activatable(&self.agent.mcp.endpoint) {
                return Err(HostError::Settings(format!(
                    "invalid path not activatable: {}",
                    self.agent.mcp.endpoint
                )));
            }
        }
        Ok(())
    }

    /// Activate agent settings only when paths／endpoints are valid (BDD-PD-SET-01).
    /// Also mirrors `agent_active` → CLI `live_approved` for PD-EXEC-LIVE-01.
    pub fn try_activate_agent(&mut self, fs: &dyn FileSystemPort) -> Result<(), HostError> {
        let path = &self.agent.cli.selected_config().path;
        if !is_cli_path_activatable(path, fs) {
            return Err(HostError::Settings(format!(
                "invalid path not activatable: {path}"
            )));
        }
        if !is_mcp_endpoint_activatable(&self.agent.mcp.endpoint) {
            return Err(HostError::Settings(format!(
                "invalid path not activatable: {}",
                self.agent.mcp.endpoint
            )));
        }
        self.agent_active = true;
        self.agent.cli.live_approved = true;
        Ok(())
    }

    /// Revoke live Agent approval — DryRun remains available (PD-EXEC-LIVE-01).
    pub fn revoke_agent_live(&mut self) {
        self.agent_active = false;
        self.agent.cli.live_approved = false;
        self.live_folder.clear();
    }

    /// CLI settings for EXEC with `live_approved` mirrored from `agent_active`.
    pub fn cli_settings_for_exec(&self) -> CliAgentSettings {
        let mut cli = self.agent.cli.clone();
        cli.live_approved = self.agent_active;
        cli
    }

    /// Compose [`CliAgentAdapter`] from host settings + ProcessPort (live gate wired).
    pub fn make_cli_adapter(&self, process: Box<dyn ProcessPort>) -> CliAgentAdapter {
        CliAgentAdapter::new(self.cli_settings_for_exec(), process)
    }

    /// UI／Dirty projection — **never** includes secret token values.
    pub fn agent_projection(&self) -> AgentSettingsProjection {
        self.agent.projection()
    }

    /// PD-LIVE-TARGET-01: probe PATH＋configured CLI paths; no spawn.
    /// Empty → `status=NOT RUN`. Projection omits secrets for PD-LIVE-CLI-SMOKE-01.
    pub fn probe_live_cli_targets(
        &self,
        fs: &dyn FileSystemPort,
        path_env: &str,
        path_sep: char,
        windows_exts: bool,
    ) -> LiveTargetProbeResult {
        let proj = LiveTargetSettingsProjection::from_agent(&self.agent_projection());
        probe_live_cli_targets(fs, &self.agent.cli, path_env, path_sep, windows_exts, proj)
    }
}

/// Load／save [`HostSettings`] through [`FileSystemPort`] (Fake or Std).
#[derive(Debug, Clone)]
pub struct SettingsStore {
    path: String,
    settings: HostSettings,
    /// The app could not use the file as it is. Only the user replaces it.
    differs_from_file: bool,
    /// Keep a copy of the file before it is replaced.
    copy_first: bool,
    /// The file could not be read, so nothing may replace it until the next start.
    unread: bool,
    file_notice: Option<String>,
    live_notice: Option<String>,
}

/// Whether both are the same project folder, only written in another way. Nothing is looked up; if
/// it is not certain, they are two.
pub fn same_project(one: &str, other: &str) -> bool {
    fn plain(path: &str) -> String {
        let path = path.trim();
        let path = match cfg!(windows) {
            true => path.replace('\\', "/").to_ascii_lowercase(),
            false => path.to_owned(),
        };
        let folder = path.trim_end_matches('/');
        // `/` and `C:/` are folders of their own; `C:` is something else.
        match folder.is_empty() || folder.ends_with(':') {
            true => path,
            false => folder.to_owned(),
        }
    }
    plain(one) == plain(other)
}

fn live_ended(why: &str) -> String {
    format!("Live 已關閉，因為{why}。要再使用，請確認專案與工具後，到設定重新開啟 Live。")
}

fn unknown_folder(error: &PortError) -> &'static str {
    match error {
        PortError::NotFound(_) => "找不到專案資料夾",
        _ => "無法確認專案資料夾",
    }
}

/// Why the project folder is not the one for which the user turned Live on. Without Live or a
/// project there is nothing to ask: no tool is started then.
fn live_folder_problem(fs: &dyn FileSystemPort, settings: &HostSettings) -> Option<&'static str> {
    let project = settings.bound_project_root().filter(|_| settings.agent_active)?;
    if settings.live_folder.is_empty() {
        return Some("還沒有確認過這個專案資料夾");
    }
    match fs.folder_identity(project) {
        Ok(folder) if folder == settings.live_folder => None,
        Ok(_) => Some("專案資料夾已經不是開啟 Live 時的那一個"),
        Err(e) => Some(unknown_folder(&e)),
    }
}

impl SettingsStore {
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn settings(&self) -> &HostSettings {
        &self.settings
    }

    pub fn settings_mut(&mut self) -> &mut HostSettings {
        &mut self.settings
    }

    /// Load from disk／fake FS, or create defaults if missing. Always gives settings that
    /// the app can start with; a file that exists is not changed. See [`Self::start_notice`].
    pub fn load_or_default(fs: &dyn FileSystemPort, path: impl Into<String>) -> Self {
        let mut store = Self {
            path: path.into(),
            settings: HostSettings::defaults(),
            differs_from_file: false,
            copy_first: false,
            unread: false,
            file_notice: None,
            live_notice: None,
        };
        match read_settings(fs, &store.path) {
            StoredSettings::Missing => {
                store.file_notice = store.write(fs, &store.settings).err().map(|e| {
                    format!(
                        "無法建立設定檔，這次先用預設的設定。位置：{}。原因：{e}",
                        store.path
                    )
                });
            }
            StoredSettings::Good(settings) => store.settings = settings,
            StoredSettings::Partly(settings, notice) => {
                store.settings = settings;
                store.differs_from_file = true;
                store.copy_first = true;
                store.file_notice = Some(notice);
            }
            StoredSettings::Unreadable(notice) => {
                store.differs_from_file = true;
                store.unread = true;
                store.file_notice = Some(notice);
            }
        }
        if store.settings.agent_active {
            if let Some(problem) = live_problem(fs, &store.settings) {
                store.turn_live_off(&problem);
            } else if let Some(why) = live_folder_problem(fs, &store.settings) {
                store.settings.revoke_agent_live();
                store.differs_from_file = true;
                store.live_notice = Some(live_ended(why));
            }
        }
        store
    }

    /// Live is off until the user turns it on again; the file keeps what it has.
    fn turn_live_off(&mut self, problem: &str) {
        self.settings.revoke_agent_live();
        self.differs_from_file = true;
        self.live_notice = Some(format!(
            "Live 已先關閉。{problem}。其他設定沒有變，請到設定修正後再開啟 Live。"
        ));
    }

    /// A further check of the program that Live would start.
    pub fn check_live_tool(&mut self, check: &dyn Fn(&str) -> Result<(), String>) {
        if !self.settings.agent_active {
            return;
        }
        if let Err(reason) = check(&self.settings.agent.cli.selected_config().path) {
            self.turn_live_off(&tool_problem(&self.settings, &reason));
        }
    }

    /// What the user has to know about the settings that the app started with, and why Live is off.
    pub fn start_notice(&self) -> Option<String> {
        let notices: Vec<&str> = [&self.file_notice, &self.live_notice]
            .into_iter()
            .filter_map(Option::as_deref)
            .collect();
        (!notices.is_empty()).then(|| notices.join("\n"))
    }

    fn write(&self, fs: &dyn FileSystemPort, settings: &HostSettings) -> Result<(), HostError> {
        if self.path.is_empty() {
            return Err(HostError::Settings("找不到存放設定的資料夾".into()));
        }
        if let Some((dir, _)) = split_parent(&self.path) {
            fs.create_dir_all(dir)?;
        }
        let json = serde_json::to_vec_pretty(settings)
            .map_err(|e| HostError::Settings(format!("serialize: {e}")))?;
        fs.write_atomic(&self.path, &json)?;
        Ok(())
    }

    /// Keeps the file as it is now under a name that is free.
    fn copy_file(&self, fs: &dyn FileSystemPort) -> Result<(), HostError> {
        let bytes = match fs.read(&self.path) {
            Ok(bytes) => bytes,
            Err(PortError::NotFound(_)) => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        let mut number = 1;
        loop {
            match fs.create_new(&format!("{}.old-{number}", self.path), &bytes) {
                Err(PortError::AlreadyExists(_)) if number < 1000 => number += 1,
                done => return Ok(done?),
            }
        }
    }

    /// PD-SETTINGS-LIVE-SWITCH-01: the user turns Live on for one project folder and one tool.
    /// With another one it is off, in the same change; gives the notice that says so.
    fn settle_live(
        &self,
        fs: &dyn FileSystemPort,
        next: &mut HostSettings,
    ) -> Result<Option<String>, HostError> {
        next.live_folder.clear();
        if !next.agent_active {
            return Ok(None);
        }
        if !self.settings.agent_active {
            if let Some(project) = next.bound_project_root() {
                let folder = fs.folder_identity(project);
                next.live_folder = folder.map_err(|e| HostError::LiveFolder(unknown_folder(&e).into()))?;
            }
            return Ok(None);
        }
        next.live_folder.clone_from(&self.settings.live_folder);
        let (before, after) = (&self.settings.agent.cli, &next.agent.cli);
        let why = if !same_project(&self.settings.project_root, &next.project_root) {
            "換了專案"
        } else if before.selected != after.selected
            || before.selected_config() != after.selected_config()
        {
            "換了工具或它的執行檔"
        } else if let Some(why) = live_folder_problem(fs, next) {
            why
        } else {
            return Ok(None);
        };
        next.revoke_agent_live();
        Ok(Some(live_ended(why)))
    }

    /// PD-SETTINGS-LIVE-SWITCH-01: before a tool is started. If the project folder is not the one
    /// for which the user turned Live on, Live ends; gives the notice that says so.
    pub fn check_live_folder(&mut self, fs: &dyn FileSystemPort) -> Result<(), String> {
        let Some(why) = live_folder_problem(fs, &self.settings) else {
            return Ok(());
        };
        let mut next = self.settings.clone();
        next.revoke_agent_live();
        // Off in any case. What could not be stored is found again at the next start.
        if self.update_unasked(fs, next).is_err() {
            self.end_live_now();
        }
        self.live_notice = Some(live_ended(why));
        Err(live_ended(why))
    }

    /// PD-SETTINGS-LIVE-SWITCH-01: Live is off at once for this session, without the file. The
    /// next save stores it. Gives whether it was on.
    pub fn end_live_now(&mut self) -> bool {
        let was_on = self.settings.agent_active;
        self.settings.revoke_agent_live();
        was_on
    }

    /// Nothing may be stored over a file that the app does not know.
    pub fn check_file_known(&self) -> Result<(), HostError> {
        if self.unread {
            return Err(HostError::SettingsUnread);
        }
        Ok(())
    }

    pub fn update_and_save(
        &mut self,
        fs: &dyn FileSystemPort,
        mut next: HostSettings,
    ) -> Result<(), HostError> {
        self.check_file_known()?;
        let live_ended = self.settle_live(fs, &mut next)?;
        // The settings in memory change only when they are on the disk.
        next.validate_with_fs(fs)?;
        if self.copy_first {
            self.copy_file(fs)?;
            self.copy_first = false;
        }
        self.write(fs, &next)?;
        self.differs_from_file = false;
        self.file_notice = None;
        if next.agent != self.settings.agent || next.agent_active != self.settings.agent_active {
            self.live_notice = live_ended;
        }
        self.settings = next;
        Ok(())
    }

    /// For a change that the user did not ask for. It stays in memory while the file holds
    /// something else than the app started with.
    pub fn update_unasked(
        &mut self,
        fs: &dyn FileSystemPort,
        mut next: HostSettings,
    ) -> Result<(), HostError> {
        if !self.differs_from_file {
            return self.update_and_save(fs, next);
        }
        let live_ended = self.settle_live(fs, &mut next)?;
        next.validate_with_fs(fs)?;
        self.settings = next;
        self.live_notice = live_ended.or(self.live_notice.take());
        Ok(())
    }
}

fn split_parent(path: &str) -> Option<(&str, &str)> {
    let normalized = path.replace('\\', "/");
    let idx = normalized.rfind('/')?;
    if idx == 0 {
        return None;
    }
    // Use original slice bounds carefully — for Fake FS paths with `/` this is fine.
    let parent = &path[..idx];
    let name = &path[idx + 1..];
    if parent.is_empty() {
        None
    } else {
        Some((parent, name))
    }
}

#[cfg(test)]
mod tests {
    use eluslot_adapters::FakeFileSystem;
    use eluslot_exec::CliToolKind;

    use super::*;

    #[test]
    fn load_or_default_creates_and_persists() {
        let fs = FakeFileSystem::new();
        let path = "/fake/config/sgenaxis/host-settings.json";
        let store = SettingsStore::load_or_default(&fs, path);
        assert_eq!(store.settings().ui_theme, "system");
        assert!(fs.exists(path).unwrap());
        assert!(!store.settings().agent_active);
        assert_eq!(store.settings().agent.cli.selected, CliToolKind::Claude);
    }

    #[test]
    fn roundtrip_persists_theme_change() {
        let fs = FakeFileSystem::new();
        let path = "/fake/config/sgenaxis/host-settings.json";
        let mut store = SettingsStore::load_or_default(&fs, path);
        let mut next = store.settings().clone();
        next.ui_theme = "dark".into();
        next.locale = "zh-TW".into();
        store.update_and_save(&fs, next).unwrap();

        let reloaded = SettingsStore::load_or_default(&fs, path);
        assert_eq!(reloaded.settings().ui_theme, "dark");
        assert_eq!(reloaded.settings().locale, "zh-TW");
    }

    #[test]
    fn rejects_invalid_theme() {
        let bad = HostSettings {
            version: 4,
            ui_theme: "neon".into(),
            locale: "en".into(),
            project_root: String::new(),
            board_path: String::new(),
            agent: AgentSettingsDocument::defaults(),
            agent_active: false,
            live_folder: String::new(),
        };
        assert!(bad.validate().is_err());
    }

    #[test]
    fn project_root_roundtrips_via_host_settings() {
        let fs = FakeFileSystem::new();
        let path = "/fake/config/sgenaxis/host-settings.json";
        let mut store = SettingsStore::load_or_default(&fs, path);
        let mut next = store.settings().clone();
        next.project_root = "/work/real-repo".into();
        next.board_path = "docs/PROJECT-BOARD.html".into();
        store.update_and_save(&fs, next).unwrap();

        let reloaded = SettingsStore::load_or_default(&fs, path);
        assert_eq!(
            reloaded.settings().bound_project_root(),
            Some("/work/real-repo")
        );
        assert_eq!(reloaded.settings().board_path, "docs/PROJECT-BOARD.html");
    }

    #[test]
    fn rejects_board_path_http_or_mailbox() {
        let mut s = HostSettings::defaults();
        s.board_path = "http://127.0.0.1:8788/".into();
        assert!(s.validate().is_err());
        s.board_path = "docs/PROJECT-BOARD.html".into();
        assert!(s.validate().is_ok());
    }

    #[test]
    fn cli_mcp_partitions_persist_via_host_settings() {
        let fs = FakeFileSystem::new();
        let path = "/fake/config/sgenaxis/host-settings.json";
        let mut store = SettingsStore::load_or_default(&fs, path);
        let mut next = store.settings().clone();
        next.agent.cli.claude.path = "/tools/claude.exe".into();
        next.agent.mcp.server_name = "local-x".into();
        next.agent.mcp.endpoint = "http://127.0.0.1:3920/sse".into();
        next.agent.mcp.approved_tools = vec!["a".into(), "b".into()];
        next.agent.mcp.secret_token = Some("host-secret".into());
        next.agent_active = false; // draft ok
        store.update_and_save(&fs, next).unwrap();

        let reloaded = SettingsStore::load_or_default(&fs, path);
        assert_eq!(
            reloaded.settings().agent.cli.claude.path,
            "/tools/claude.exe"
        );
        assert_eq!(reloaded.settings().agent.mcp.server_name, "local-x");
        assert_eq!(reloaded.settings().agent.mcp.approved_tools, vec!["a", "b"]);
        assert_eq!(
            reloaded.settings().agent.mcp.secret_token.as_deref(),
            Some("host-secret")
        );
    }

    #[test]
    fn invalid_path_not_persisted_as_active() {
        let fs = FakeFileSystem::new();
        let path = "/fake/config/sgenaxis/host-settings.json";
        let mut store = SettingsStore::load_or_default(&fs, path);
        let mut next = store.settings().clone();
        next.agent.cli.claude.path = "/missing/bin".into();
        next.agent_active = true;
        let err = store.update_and_save(&fs, next).expect_err("must refuse");
        assert!(err.to_string().contains("not activatable"));
    }

    #[test]
    fn valid_path_persisted_as_active() {
        let fs = FakeFileSystem::new();
        fs.seed("/tools/claude.exe", b"");
        let path = "/fake/config/sgenaxis/host-settings.json";
        let mut store = SettingsStore::load_or_default(&fs, path);
        let mut next = store.settings().clone();
        next.agent.cli.claude.path = "/tools/claude.exe".into();
        next.agent.mcp.endpoint = "stdio://local-agent".into();
        next.try_activate_agent(&fs).unwrap();
        store.update_and_save(&fs, next).unwrap();
        assert!(store.settings().agent_active);
        assert!(store.settings().agent.cli.live_approved);
    }

    #[test]
    fn activate_wires_cli_live_approved_and_dry_run_revocable() {
        use eluslot_adapters::FakeProcess;
        use eluslot_exec::{AgentPort, StartRunRequest};

        let fs = FakeFileSystem::new();
        fs.seed("/tools/claude.exe", b"");
        let mut host = HostSettings::defaults();
        host.agent.cli.claude.path = "/tools/claude.exe".into();
        host.agent.mcp.endpoint = "stdio://local-agent".into();
        host.try_activate_agent(&fs).expect("activate");

        let cli = host.cli_settings_for_exec();
        assert!(cli.live_approved);

        let adapter = host.make_cli_adapter(Box::new(FakeProcess::new()));
        assert!(adapter.settings().live_approved);

        // DryRun still available under approved live settings.
        let mut adapter = host.make_cli_adapter(Box::new(FakeProcess::new()));
        let run = adapter
            .start_run(StartRunRequest::cli_dry_run())
            .expect("dry");
        let ev = adapter.poll_chunks(run).expect("poll");
        assert!(matches!(
            &ev[0],
            eluslot_exec::AgentChunk::Started { dry_run: true, .. }
        ));

        host.revoke_agent_live();
        assert!(!host.cli_settings_for_exec().live_approved);
    }

    #[test]
    fn agent_projection_omits_secret() {
        let mut s = HostSettings::defaults();
        s.agent.mcp.secret_token = Some("never-in-projection".into());
        let p = s.agent_projection();
        assert!(p.mcp.has_secret);
        let debug = format!("{p:?}");
        assert!(!debug.contains("never-in-projection"));
        // Partitions present
        assert_eq!(p.cli.selected, CliToolKind::Claude);
        assert_eq!(p.mcp.server_name, "local-agent");
    }

    #[test]
    fn probe_live_cli_targets_not_run_when_empty() {
        let fs = FakeFileSystem::new();
        let host = HostSettings::defaults();
        let r = host.probe_live_cli_targets(&fs, "", ':', false);
        assert_eq!(r.status, eluslot_exec::LIVE_TARGET_STATUS_NOT_RUN);
        assert!(r.targets.is_empty());
    }

    #[test]
    fn probe_live_cli_targets_from_settings_omits_secret() {
        let fs = FakeFileSystem::new();
        fs.seed("/tools/claude.exe", b"");
        let mut host = HostSettings::defaults();
        host.agent.cli.claude.path = "/tools/claude.exe".into();
        host.agent.mcp.secret_token = Some("host-live-secret".into());
        let r = host.probe_live_cli_targets(&fs, "", ':', false);
        assert_eq!(r.status, eluslot_exec::LIVE_TARGET_STATUS_PASS);
        assert_eq!(r.targets[0].tool, "claude");
        assert!(r.settings.mcp_has_secret);
        let json = r.to_json_pretty().expect("json");
        assert!(!json.contains("host-live-secret"));
        assert!(!json.contains("secret_token"));
    }

    #[test]
    fn reserved_mcp_port_not_activatable() {
        let fs = FakeFileSystem::new();
        fs.seed("/tools/claude.exe", b"");
        let mut s = HostSettings::defaults();
        s.agent.cli.claude.path = "/tools/claude.exe".into();
        s.agent.mcp.endpoint = "http://127.0.0.1:8788/sse".into();
        assert!(s.try_activate_agent(&fs).is_err());
    }
}

/// S-BOARD-LIVE-JSON-02 — effective_board_path (TDD packet 06-tdd.md §3).
#[cfg(test)]
mod board_path_tests {
    use super::*;

    #[test]
    fn s_board_live_json_02_1_empty_saved_path_uses_board_json() {
        for saved in ["", "   "] {
            assert_eq!(effective_board_path(saved, "/work/repo"), "docs/board.json", "{saved:?}");
        }
    }

    #[test]
    fn s_board_live_json_02_2_old_default_switches_to_board_json() {
        let cases = [
            ("docs/PROJECT-BOARD.html", "/work/repo"),
            ("  docs/PROJECT-BOARD.html  ", "/work/repo"),
            (r"docs\PROJECT-BOARD.html", "/work/repo"),
            ("DOCS/project-board.HTML", "/work/repo"),
            ("/work/repo/docs/PROJECT-BOARD.html", "/work/repo"),
            (r"C:\work\repo\docs\PROJECT-BOARD.html", r"C:\work\repo"),
            ("C:/work/repo/docs/PROJECT-BOARD.html", r"C:\work\repo"),
        ];
        for (saved, root) in cases {
            assert_eq!(effective_board_path(saved, root), "docs/board.json", "{saved:?} under {root:?}");
        }
    }

    #[test]
    fn s_board_live_json_02_4_custom_path_is_kept() {
        let cases = [
            "boards/team.json",
            "docs/PROJECT-BOARD.json",
            "other/docs/PROJECT-BOARD.html",
            "/other_root/docs/PROJECT-BOARD.html",
            r"D:\other_root\docs\PROJECT-BOARD.html",
        ];
        for saved in cases {
            assert_eq!(effective_board_path(saved, "/work/repo"), saved, "{saved:?}");
        }
    }

    #[test]
    fn s_board_live_json_02_7_network_board_path_rejected() {
        for path in ["http://127.0.0.1:8788/", "https://example.com/b.json"] {
            let mut s = HostSettings::defaults();
            s.board_path = path.into();
            let err = s.validate().expect_err(path);
            assert!(err.to_string().contains("local file path"), "{path}: {err}");
        }
    }

    #[test]
    fn s_board_live_json_02_8_host_default_hint_is_board_json() {
        assert_eq!(DEFAULT_BOARD_PATH_HINT, "docs/board.json");
    }

    // ── PD-BOARD-LIVE-JSON-FIX-02 (06-tdd.md §3.1, PREPROD-04) ─────────────────

    /// 02-14: a full path ending in `/docs/board.json` is the app's own saved
    /// default (written by #144), not a custom path. Outside the bound root, or
    /// exactly `<root>/docs/board.json`, it becomes `docs/board.json`.
    #[test]
    fn s_board_live_json_02_14_saved_default_of_any_project_uses_board_json() {
        let cases = [
            ("/work/repo_a/docs/board.json", "/work/repo"),
            ("  /work/repo_a/docs/board.json  ", "/work/repo"),
            (r"C:\work\repo_a\docs\board.json", r"C:\work\repo"),
            (r"C:\work\repo_a\docs/board.json", "C:/work/repo"),
            ("D:/Other/DOCS/Board.JSON", "/work/repo"),
            ("/work/repo/docs/board.json", "/work/repo"),
            (r"C:\work\repo\docs\board.json", r"C:\work\repo"),
            ("c:/WORK/Repo/docs/board.json", r"C:\work\repo"),
        ];
        for (saved, root) in cases {
            assert_eq!(effective_board_path(saved, root), "docs/board.json", "{saved:?} under {root:?}");
        }
    }

    /// 02-14 guard (02-4 still holds): every other path is returned unchanged.
    #[test]
    fn s_board_live_json_02_14_other_paths_still_kept() {
        let cases = [
            ("docs/board.json", "/work/repo"),
            ("sub/docs/board.json", "/work/repo"),
            ("/work/repo/sub/docs/board.json", "/work/repo"),
            (r"C:\work\repo\sub\docs\board.json", r"C:\work\repo"),
            ("/other_root/boards/board.json", "/work/repo"),
            ("/other_root/mydocs/board.json", "/work/repo"),
            ("/other_root/docs/board.json.bak", "/work/repo"),
            ("/other_root/docs/PROJECT-BOARD.html", "/work/repo"),
        ];
        for (saved, root) in cases {
            assert_eq!(effective_board_path(saved, root), saved, "{saved:?} under {root:?}");
        }
    }

    // ── PD-BOARD-LIVE-JSON-FIX-04 (06-tdd.md §3.2, PREPROD-06; #156 review N-1, N-2) ──

    /// 03-1: a custom full path under the project root is kept, however the root
    /// or the path is written (03 §4 rule 3 compares path keys by whole segments).
    #[test]
    fn s_board_live_json_03_1_custom_path_under_root_kept_however_written() {
        // (saved, project_root)
        let cases = [
            // non-ASCII case (N-1, reproduced by the #156 reviewer)
            (r"C:\w\ä\sub\docs\board.json", r"C:\w\Ä"),
            (r"C:\w\Ä\sub\docs\board.json", r"C:\w\ä"),
            // `\\?\` on one side only (N-1, reproduced by the #156 reviewer)
            (r"C:\w\repo\sub\docs\board.json", r"\\?\C:\w\repo"),
            (r"\\?\C:\w\repo\sub\docs\board.json", r"C:\w\repo"),
            (r"\\?\UNC\srv\share\repo\sub\docs\board.json", r"\\srv\share\repo"),
            (r"\\.\C:\w\repo\sub\docs\board.json", r"C:\w\repo"),
            // `.` segments
            (r"C:\w\repo\sub\docs\board.json", r"C:\w\.\repo"),
            (r"C:\w\.\repo\sub\docs\board.json", r"C:\w\repo"),
            ("/w/repo/sub/docs/board.json", "/w/./repo"),
            // doubled separators
            (r"C:\w\\repo\sub\docs\board.json", r"C:\w\repo"),
            (r"C:\w\repo\sub\docs\board.json", r"C:\w\\repo"),
            // a `.`, `..` or empty segment in the saved path: the app never saved
            // such a default, so it is custom even when it ends in /docs/board.json
            (r"C:\w\repo\.\docs\board.json", r"C:\w\repo"),
            (r"C:\w\\repo\docs\board.json", r"C:\w\repo"),
            (r"C:\w\x\..\repo\sub\docs\board.json", r"C:\w\repo"),
            (r"C:\w\a\..\other\docs\board.json", r"C:\w\b"),
            // root `/` (N-2)
            ("/sub/docs/board.json", "/"),
            // protective: already kept on main
            (r"d:\work\repo\sub\docs\board.json", r"D:\Work\Repo"),
            (r"D:\work\repo\sub\docs\board.json", r"D:\work\repo\"),
            (r"D:\work\repo/sub\docs/board.json", "D:/work/repo"),
            (r"C:\sub\docs\board.json", r"C:\"),
            (r"\\srv\share\repo\sub\docs\board.json", r"\\srv\share\repo"),
        ];
        for (saved, root) in cases {
            assert_eq!(
                effective_board_path(saved, root),
                saved,
                "{saved:?} 在 {root:?} 底下，是自訂路徑，要原樣保留"
            );
        }
    }

    /// 03-1 (protective, Green on main): a saved full `<folder>/docs/board.json`
    /// that is this project's own default or is not under the root is still
    /// switched (02-14), whichever spelling the root or the path uses.
    #[test]
    fn s_board_live_json_03_1_saved_default_still_switches() {
        // (saved, project_root)
        let cases = [
            (r"C:\w\a\docs\board.json", r"C:\w\b"),
            (r"\\?\C:\w\a\docs\board.json", r"C:\w\b"),
            (r"C:\w\repo2\docs\board.json", r"C:\w\repo"),
            (r"\\srv\share\a\docs\board.json", r"\\srv\share\b"),
            ("/w/a/docs/board.json", "/w/b"),
            (r"C:\w\ä\docs\board.json", r"C:\w\Ä"),
            (r"\\?\C:\w\repo\docs\board.json", r"C:\w\repo"),
            (r"C:\w\repo\docs\board.json", r"C:\w\repo\\"),
            (r"C:\docs\board.json", r"C:\"),
            ("/docs/board.json", "/"),
            // a root that is not a full path has nothing under it (#171 review N-4)
            (r"C:\w\a\docs\board.json", "."),
        ];
        for (saved, root) in cases {
            assert_eq!(
                effective_board_path(saved, root),
                DEFAULT_BOARD_PATH_HINT,
                "{saved:?}（根目錄 {root:?}）是 App 存的預設，要換成 docs/board.json"
            );
        }
    }

    /// PD-SETTINGS-AGENT-PATHS-01: what could not be written is not used either.
    #[test]
    fn a_failed_write_keeps_the_settings_in_memory_as_they_are_on_disk() {
        use eluslot_adapters::FakeFileSystem;
        use eluslot_ports::PortError;
        struct FullDisk<'a>(&'a FakeFileSystem);
        impl FileSystemPort for FullDisk<'_> {
            fn exists(&self, path: &str) -> Result<bool, PortError> {
                self.0.exists(path)
            }
            fn read_to_string(&self, path: &str) -> Result<String, PortError> {
                self.0.read_to_string(path)
            }
            fn read(&self, path: &str) -> Result<Vec<u8>, PortError> {
                self.0.read(path)
            }
            fn write_atomic(&self, _: &str, _: &[u8]) -> Result<(), PortError> {
                Err(PortError::Io("disk full".into()))
            }
            fn create_dir_all(&self, path: &str) -> Result<(), PortError> {
                self.0.create_dir_all(path)
            }
            fn is_file(&self, path: &str) -> Result<bool, PortError> {
                self.0.is_file(path)
            }
            fn remove_file(&self, path: &str) -> Result<(), PortError> {
                self.0.remove_file(path)
            }
        }
        let fs = FakeFileSystem::new();
        let mut store = SettingsStore::load_or_default(&fs, "/cfg/host-settings.json");
        let before = store.settings().clone();
        let mut next = before.clone();
        next.agent.cli.codex.path = "C:/new/codex.exe".into();
        assert!(store.update_and_save(&FullDisk(&fs), next.clone()).is_err());
        assert_eq!(store.settings(), &before);
        store.update_and_save(&fs, next.clone()).unwrap();
        assert_eq!(store.settings(), &next);
    }
}

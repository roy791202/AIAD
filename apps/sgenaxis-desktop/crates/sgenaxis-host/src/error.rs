//! Host-layer errors (lifecycle / settings / IPC). No OS types.

use eluslot_ports::PortError;

/// Failures at the HOST boundary (not business-domain errors).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostError {
    Lifecycle(String),
    Settings(String),
    Ipc(String),
    /// PD-BOARD-LIVE-01: board-related failures outside the board.json loader.
    Board(String),
    /// PD-BOARD-LIVE-JSON-HOST-01: classified `docs/board.json` load failure.
    /// Display is the user-facing message (02-ui-ux §3 S4–S6), with no prefix.
    BoardLoad(BoardLoadError),
    /// PD-START-INVALID-TOOL-01: the settings file could not be read at the start, so a save
    /// would replace settings that the app does not know. Display is the user-facing message.
    SettingsUnread,
    /// PD-SETTINGS-LIVE-SWITCH-01: Live cannot be turned on for the project folder. Display is
    /// the user-facing message.
    LiveFolder(String),
    Port(PortError),
}

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HostError::Lifecycle(m) => write!(f, "lifecycle: {m}"),
            HostError::Settings(m) => write!(f, "settings: {m}"),
            HostError::Ipc(m) => write!(f, "ipc: {m}"),
            HostError::Board(m) => write!(f, "board: {m}"),
            HostError::BoardLoad(e) => write!(f, "{e}"),
            HostError::SettingsUnread => f.write_str(
                "啟動時讀不到設定檔。為了不蓋掉原本的設定，請重新啟動程式再儲存",
            ),
            HostError::LiveFolder(m) => f.write_str(m),
            HostError::Port(e) => write!(f, "port: {e}"),
        }
    }
}

impl std::error::Error for HostError {}

/// Why loading `docs/board.json` failed (03-architecture §3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoardLoadErrorKind {
    /// Board path is blank.
    PathNotSet,
    /// No file at the path (S4).
    NotFound,
    /// Not valid JSON; 1-based position from `serde_json` (S5).
    InvalidJson { line: usize, column: usize },
    /// Valid JSON but not the board.json format: top level is not an object,
    /// or `items` is missing／not an array (S6).
    WrongFormat,
}

/// Classified board load failure: kind, resolved path, and technical detail.
///
/// `detail` is for logs and diagnostics; it is not part of [`std::fmt::Display`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardLoadError {
    pub kind: BoardLoadErrorKind,
    pub path: String,
    pub detail: String,
}

impl std::fmt::Display for BoardLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.kind {
            BoardLoadErrorKind::PathNotSet => {
                return f.write_str("board path not set (configure host board_path)");
            }
            BoardLoadErrorKind::NotFound => f.write_str("找不到看板檔案")?,
            BoardLoadErrorKind::InvalidJson { line, column } => {
                write!(f, "看板檔案不是有效的 JSON（第 {line} 行第 {column} 欄）")?
            }
            BoardLoadErrorKind::WrongFormat => {
                f.write_str("看板檔案格式不符（需要 docs/board.json 格式，缺少 items）")?
            }
        }
        if self.path.is_empty() {
            Ok(())
        } else {
            write!(f, "：{}", self.path)
        }
    }
}

impl std::error::Error for BoardLoadError {}

impl From<PortError> for HostError {
    fn from(value: PortError) -> Self {
        HostError::Port(value)
    }
}

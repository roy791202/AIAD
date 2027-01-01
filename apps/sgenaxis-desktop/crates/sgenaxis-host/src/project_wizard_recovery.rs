//! When the wizard cannot create the project: say why in plain words, take back what this
//! attempt created, and leave everything else alone.
//!
//! The store itself never cleans up. Here every folder and file is written down as it is
//! created, so that only those are removed, and only while they are still as they were.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use eluslot_ports::{
    CommitError, CommitReceipt, CreatedDirectory, CreatedFile, CreationCleanupPort, FileCommitPort,
    FileSystemPort, FileWriteLease, KeptItem, KeptReason,
};
use eluslot_work::project_definition::{validate_definition, DefinitionDraft};
use serde::Serialize;

use crate::project_definition::{CreationFailureCause, DefinitionStoreError};
use crate::project_wizard::{
    commit_session, empty_draft, pending, CommitFailure, WizardBridgeError, WizardCommitReceipt,
    WizardSessionStore, WizardToken, REQUIREMENT_INTENT,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum WizardFailureCode {
    /// Nothing of this attempt is left.
    Failed,
    /// The folder was there before.
    FolderTaken,
    /// Something is still there; the message lists it.
    LeftOver,
    /// The host does not know this wizard (any more); its project may exist.
    SessionEnded,
}

/// What the UI shows as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WizardFailure {
    pub code: WizardFailureCode,
    pub message: String,
}

impl WizardFailure {
    fn new(code: WizardFailureCode, message: impl Into<String>) -> Self {
        let message = message.into();
        WizardFailure { code, message }
    }

    /// The host did not even begin with what was asked for.
    pub fn refused() -> Self {
        let message = "程式目前不接受這個動作，沒有建立任何東西。請重新啟動程式後再試。";
        Self::new(WizardFailureCode::Failed, message)
    }

    /// The wizard only creates projects on Windows.
    pub fn unsupported_system() -> Self {
        let message = "目前只有 Windows 能用精靈建立專案。沒有建立任何東西。";
        Self::new(WizardFailureCode::Failed, message)
    }
}

/// Acceptance criteria alone would be lost: a requirement is its intent.
pub(crate) const INTENT_PROBLEM: &str =
    "已填驗收標準，但沒有填需求意圖。請在第 4 步填寫需求意圖，或清空驗收標準。";
const CHANGE_PLACE: &str = "請回到第 1 步改名稱，或按「另選位置」。";
const TRY_AGAIN: &str = "排除問題後，可以再按一次「建立專案」。";
const LISTED: usize = 10;

pub fn explain(error: &WizardBridgeError) -> WizardFailure {
    use WizardBridgeError as E;
    let message = match error {
        E::UnknownToken => {
            let message = "這次的精靈已經結束，不能再使用。請關閉精靈，需要時重新新增專案。";
            return WizardFailure::new(WizardFailureCode::SessionEnded, message);
        }
        E::PlaceUnavailable => "選取的位置已經失效。請重新選擇資料夾。",
        E::TooManySessions => "同時開啟的精靈太多。請先完成或取消其他精靈，再重新新增專案。",
        E::Unauthorized => "無法確認是哪個視窗要建立專案。請關閉精靈，再重新新增專案。",
        E::InvalidInput { field } if field == REQUIREMENT_INTENT => {
            let message = format!("{INTENT_PROBLEM}沒有建立任何東西。");
            return WizardFailure::new(WizardFailureCode::Failed, message);
        }
        E::InvalidInput { .. } => "填寫的內容或偏好設定無法使用。請檢查後再試。",
        E::IdentityUnavailable { .. } => {
            "系統無法產生專案的識別碼，所以沒有建立任何東西。請重新啟動電腦後再試。"
        }
        E::Commit { .. } | E::NotImplemented { .. } => "無法建立專案。請重新新增專案。",
    };
    WizardFailure::new(WizardFailureCode::Failed, message)
}

/// Why `name` cannot be the name of a new project and of its folder.
pub(crate) fn name_problem(name: &str) -> Option<String> {
    let name = name.trim();
    let count = name.chars().count();
    let mut illegal = String::new();
    for c in name.chars().filter(|c| "<>:\"/\\|?*".contains(*c)) {
        if !illegal.contains(c) {
            illegal.push(c);
            illegal.push(' ');
        }
    }
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let draft: DefinitionDraft = empty_draft(name, "");
    Some(if name.is_empty() {
        "專案名稱不可空白。請輸入名稱。".into()
    } else if count > 120 {
        format!("專案名稱有 {count} 個字，最多 120 個字。請縮短名稱。")
    } else if !illegal.is_empty() {
        format!(
            "專案名稱不能有這些字元：{}。請刪除後再繼續。",
            illegal.trim_end()
        )
    } else if name.chars().any(|c| c.is_control() || c == '\u{feff}') {
        "專案名稱裡有看不見的特殊字元。請刪除名稱，重新輸入。".into()
    } else if name.ends_with('.') {
        "專案名稱不能以句點結尾。請刪除最後的句點。".into()
    } else if validate_definition(&draft).is_err() || matches!(&*stem, "CONIN$" | "CONOUT$") {
        format!("「{name}」是 Windows 保留的名稱。請換一個名稱。")
    } else {
        return None;
    })
}

/// Commits the wizard's project for the product. After a failure the session stays, so
/// that the user can change something and try again.
pub fn commit_or_clean_up(
    fs: &dyn FileSystemPort,
    commit: &dyn FileCommitPort,
    cleanup: &dyn CreationCleanupPort,
    store: &mut WizardSessionStore,
    token: &WizardToken,
) -> Result<WizardCommitReceipt, WizardFailure> {
    let project = pending(store, token).map_err(|e| explain(&e))?;
    if let Some(problem) = name_problem(&project.name) {
        let message = format!("{problem}沒有建立任何東西。");
        return Err(WizardFailure::new(WizardFailureCode::Failed, message));
    }
    let recorder = Recorder {
        commit,
        cleanup,
        created: Arc::default(),
    };
    let error = match commit_session(fs, &recorder, store, token) {
        Ok(receipt) => return Ok(receipt),
        Err(CommitFailure::Bridge(error)) => return Err(explain(&error)),
        Err(CommitFailure::Store(error)) => *error,
    };
    let created = lock(&recorder.created);
    let root = match project.location_preview.as_str() {
        "" => "選取的位置".to_owned(),
        path => shown(path),
    };
    if is_uncertain(&error) {
        let message = format!(
            "寫入途中出錯，無法確認磁碟上的內容是否完整，所以沒有清除任何東西。\
             「{root}」可能還留著，請先查看裡面的內容，再決定是否刪除。要再建立，{CHANGE_PLACE}"
        );
        return Err(WizardFailure::new(WizardFailureCode::LeftOver, message));
    }
    if created.directories.is_empty() {
        return Err(nothing_created(&error, &root));
    }
    let kept = cleanup.remove_created(&created.directories, &created.files);
    let why = reason(&error, &root);
    Err(if kept.is_empty() {
        let message = format!("{why}這次建立的檔案和資料夾都已清除。{TRY_AGAIN}");
        WizardFailure::new(WizardFailureCode::Failed, message)
    } else {
        let message = format!(
            "{why}「{root}」沒有完全清除，還留著：\n{}\n{CHANGE_PLACE}留下的項目請自行確認後處理。",
            list(&kept)
        );
        WizardFailure::new(WizardFailureCode::LeftOver, message)
    })
}

/// What the disk holds is unknown, so even our own files must stay.
fn is_uncertain(error: &DefinitionStoreError) -> bool {
    matches!(
        error,
        DefinitionStoreError::RecoveryRequired { .. }
            | DefinitionStoreError::CommitEvidenceMismatch { .. }
    )
}

fn nothing_created(error: &DefinitionStoreError, root: &str) -> WizardFailure {
    if matches!(error, DefinitionStoreError::ExistingTarget { .. }) {
        let message = format!("「{root}」已經存在，精靈沒有動它。{CHANGE_PLACE}");
        return WizardFailure::new(WizardFailureCode::FolderTaken, message);
    }
    let message = format!("{}沒有建立任何東西。{TRY_AGAIN}", reason(error, root));
    WizardFailure::new(WizardFailureCode::Failed, message)
}

fn reason(error: &DefinitionStoreError, root: &str) -> String {
    use CreationFailureCause as C;
    use DefinitionStoreError as E;
    match error {
        E::StorageFailure { fault, .. } => system_reason(&fault.reason),
        E::Busy { .. } => system_reason("(os error 32)"),
        E::InvalidLocation { .. } => place_reason(root),
        E::PartialProjectCreated { cause, .. } => match cause {
            C::Storage { fault } => system_reason(&fault.reason),
            C::Busy { .. } => system_reason("(os error 32)"),
            C::InvalidLocation { .. } => place_reason(root),
            C::ExistingTarget { .. } | C::Conflict { .. } => {
                "建立途中，資料夾裡出現了不是精靈寫入的東西。".into()
            }
        },
        _ => "填寫的內容無法存成專案。請檢查各步驟的內容。".into(),
    }
}

fn place_reason(root: &str) -> String {
    format!(
        "這個位置不能建立專案：「{root}」。請按「另選位置」，選本機磁碟上的一般資料夾，\
         不要選網路位置或連結。"
    )
}

/// The adapters hand on the text of the system, which ends in "(os error N)".
fn system_code(reason: &str) -> Option<u32> {
    let (_, code) = reason.rsplit_once("(os error ")?;
    code.split(')').next()?.parse().ok()
}

fn system_reason(reason: &str) -> String {
    let known = match system_code(reason) {
        Some(5) => "沒有寫入這個位置的權限。請按「另選位置」，或調整資料夾的權限。",
        Some(19) => "磁碟是唯讀的。請按「另選位置」。",
        Some(2 | 3 | 15 | 21 | 1167) => {
            "找不到上層資料夾，可能已被移動，或磁碟已移除。請按「另選位置」。"
        }
        Some(32 | 33) => "檔案正被其他程式使用。請關閉使用中的程式後再試。",
        Some(39 | 112) => "磁碟空間不足。請清出空間，或按「另選位置」。",
        Some(123 | 206) => "完整路徑太長，或含有不能用的字元。請縮短名稱，或按「另選位置」。",
        Some(code) => {
            return format!(
                "寫入磁碟時失敗（Windows 錯誤碼 {code}）。請檢查磁碟，或按「另選位置」。"
            )
        }
        None => "寫入磁碟時失敗。請檢查磁碟，或按「另選位置」。",
    };
    known.into()
}

fn list(kept: &[KeptItem]) -> String {
    let line = |item: &KeptItem| {
        let why = match &item.reason {
            KeptReason::NotOurs => "不是這次建立的，或之後有變動",
            KeptReason::Failed { reason } => match system_code(reason) {
                Some(5) => "沒有刪除的權限",
                Some(32 | 33) => "正被其他程式使用",
                _ => "無法刪除",
            },
        };
        format!("・{}（{why}）", shown(&item.path))
    };
    let mut lines: Vec<_> = kept.iter().take(LISTED).map(line).collect();
    if kept.len() > LISTED {
        lines.push(format!("・另外 {} 項", kept.len() - LISTED));
    }
    lines.join("\n")
}

fn shown(path: &str) -> String {
    path.strip_prefix(r"\\?\").unwrap_or(path).to_owned()
}

#[derive(Default)]
struct Created {
    directories: Vec<CreatedDirectory>,
    files: Vec<CreatedFile>,
}

fn lock(created: &Mutex<Created>) -> MutexGuard<'_, Created> {
    created.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Passes everything on and writes down what gets created.
struct Recorder<'a> {
    commit: &'a dyn FileCommitPort,
    cleanup: &'a dyn CreationCleanupPort,
    created: Arc<Mutex<Created>>,
}

struct RecordedLease {
    lease: Box<dyn FileWriteLease>,
    created: Arc<Mutex<Created>>,
    path: String,
}

impl FileCommitPort for Recorder<'_> {
    fn create_directory_exclusive(
        &self,
        parent: &str,
        single_name: &str,
    ) -> Result<String, CommitError> {
        let path = self
            .commit
            .create_directory_exclusive(parent, single_name)?;
        lock(&self.created).directories.push(CreatedDirectory {
            identity: self.cleanup.directory_identity(&path).ok(),
            path: path.clone(),
        });
        Ok(path)
    }

    fn acquire_write(&self, path: &str) -> Result<Box<dyn FileWriteLease>, CommitError> {
        // Even an attempt that fails can leave its lock file behind.
        lock(&self.created).files.push(CreatedFile {
            path: path.to_owned(),
            digest: None,
        });
        Ok(Box::new(RecordedLease {
            lease: self.commit.acquire_write(path)?,
            created: self.created.clone(),
            path: path.to_owned(),
        }))
    }
}

impl FileWriteLease for RecordedLease {
    fn read_current(&self) -> Result<Option<Vec<u8>>, CommitError> {
        self.lease.read_current()
    }

    fn replace_checked(
        &mut self,
        expected_digest: Option<&str>,
        bytes: &[u8],
    ) -> Result<CommitReceipt, CommitError> {
        let digest = format!("sha256:{}", eluslot_spec::packet::source_sha256(bytes));
        for file in &mut lock(&self.created).files {
            if file.path == self.path {
                file.digest = Some(digest.clone());
            }
        }
        self.lease.replace_checked(expected_digest, bytes)
    }
}

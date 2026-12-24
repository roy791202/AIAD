//! Monitor configuration file (PD-ALERT-RUNTICK-M2-01): repository and thresholds.
//! There are no defaults: anything missing or unusable is reported by name.
//! See `alert-monitor.example.json` for the shape.
use crate::core::snapshot::{CardStatus, Thresholds};
use crate::ports::{PortError, ThresholdConfigPort, MIN_GITHUB_BUDGET_SECONDS};
use serde_json::Value;
use std::path::Path;

fn invalid(what: &str) -> PortError {
    PortError::Rejected(format!("config: {what}"))
}

fn is_repo(text: &str) -> bool {
    let part = |p: &str| {
        !p.is_empty()
            && p.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    };
    text.split_once('/')
        .is_some_and(|(owner, name)| part(owner) && part(name))
}

/// `thresholds.<group>`: two whole numbers of minutes with `0 < warn < severe`.
fn pair(root: &Value, group: &str) -> Result<Thresholds, PortError> {
    let minutes = |key: &str| {
        root.get("thresholds")
            .and_then(|t| t.get(group))
            .and_then(|g| g.get(key))
            .and_then(Value::as_u64)
            .filter(|n| *n > 0)
            .ok_or_else(|| {
                invalid(&format!(
                    "thresholds.{group}.{key} must be a whole number above 0"
                ))
            })
    };
    let (warn_minutes, severe_minutes) = (minutes("warn_minutes")?, minutes("severe_minutes")?);
    if warn_minutes >= severe_minutes {
        return Err(invalid(&format!(
            "thresholds.{group}: warn_minutes must be below severe_minutes"
        )));
    }
    Ok(Thresholds {
        warn_minutes,
        severe_minutes,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigFile {
    repo: String,
    in_progress: Thresholds,
    review_qa: Thresholds,
    github_budget_seconds: u64,
}

impl ConfigFile {
    pub fn load(path: &Path) -> Result<Self, PortError> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| invalid(&format!("cannot read file: {:?}", e.kind())))?;
        let root: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|e| invalid(&format!("not valid JSON (line {})", e.line())))?;
        let repo = root
            .get("repo")
            .and_then(Value::as_str)
            .filter(|r| is_repo(r))
            .ok_or_else(|| invalid("repo must be \"owner/name\""))?;
        let budget = root
            .get("github_tick_budget_seconds")
            .and_then(Value::as_u64)
            .filter(|s| *s >= MIN_GITHUB_BUDGET_SECONDS)
            .ok_or_else(|| {
                invalid(&format!(
                    "github_tick_budget_seconds must be a whole number of at least \
                     {MIN_GITHUB_BUDGET_SECONDS}"
                ))
            })?;
        Ok(Self {
            github_budget_seconds: budget,
            repo: repo.to_string(),
            in_progress: pair(&root, "in_progress")?,
            review_qa: pair(&root, "review_qa")?,
        })
    }

    pub fn repo(&self) -> &str {
        &self.repo
    }
}

impl ThresholdConfigPort for ConfigFile {
    fn thresholds(&self, status: CardStatus) -> Thresholds {
        match status {
            CardStatus::InReview | CardStatus::InQA => self.review_qa,
            _ => self.in_progress,
        }
    }
    fn github_budget_seconds(&self) -> u64 {
        self.github_budget_seconds
    }
}

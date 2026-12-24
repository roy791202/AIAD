//! Output of one monitor tick: decisions only, no side effects.

/// Light the monitor may set. Deliberately has no Blue/Green: monitor never closes cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Light {
    Yellow,
    Red,
}

/// One decision about one card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Set the card light; `reason` is monitor-authored text for the by:monitor note/history.
    SetLight {
        card_id: String,
        light: Light,
        reason: String,
    },
}

/// Level of a FIX card. A FIX card is always a Task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixCardLevel {
    Task,
}

/// Light of a new FIX card. Deliberately only Red: never Blue or Done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixCardLight {
    Red,
}

/// Branch owner of a FIX card. `Unresolved` means leave `owner` unset and flag it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnerInference {
    Known(String),
    Unresolved,
}

/// Decision to open one FIX card for a gate-red leakage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixCardVerdict {
    pub pr_number: u64,
    pub level: FixCardLevel,
    pub light: FixCardLight,
    pub owner: OwnerInference,
    pub reason: String,
    /// Links the offending PR and CI run; flags an unresolved owner.
    pub note: String,
}

/// Identity of one escalation event, used to push at most once: the card and the
/// moment it entered Red. A changed cause within the same stretch is the same event.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EscalationKey {
    pub card_id: String,
    pub red_entered_at_epoch_secs: i64,
}

impl std::fmt::Display for EscalationKey {
    /// Stable text form for storing in the monitor state.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}@{}", self.card_id, self.red_entered_at_epoch_secs)
    }
}

/// Why a Red card cannot be retried and needs a person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoRetryCause {
    ResliceRequired,
    ReturnedRepeatedly,
    Zombie,
}

/// Decision to notify a person about one card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Escalation {
    pub key: EscalationKey,
    pub causes: Vec<NoRetryCause>,
    /// Monitor-authored, human-readable explanation for the message.
    pub reason: String,
}

/// A fact that was needed to decide but is not known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissingData {
    RedThreshold,
    RedStart,
    CiStatus,
    Rebasability,
    IdleTime,
}

/// A card that could not be decided. Not the same as "no need to escalate".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EscalationGap {
    pub card_id: String,
    pub missing: MissingData,
}

/// Verdicts of a tick.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TickVerdicts {
    pub verdicts: Vec<Verdict>,
    pub fix_cards: Vec<FixCardVerdict>,
    pub escalations: Vec<Escalation>,
    pub escalation_gaps: Vec<EscalationGap>,
}

impl TickVerdicts {
    pub fn is_empty(&self) -> bool {
        self.verdicts.is_empty()
            && self.fix_cards.is_empty()
            && self.escalations.is_empty()
            && self.escalation_gaps.is_empty()
    }
}

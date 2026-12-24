//! Convergence rule: whether a stall verdict still changes anything. Decision only;
//! comparing against stored state and writing belong to the app layer.
use crate::core::verdict::Light;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Convergence {
    /// Set the light and append one note and one history entry.
    Write,
    /// Leave the card alone.
    Unchanged,
}

/// Only a level crossing writes. `current` is the card's light now, `None` for anything
/// other than Yellow or Red. A Red card stays as it is, whoever set it.
pub fn converge(current: Option<Light>, next: Light) -> Convergence {
    if current == Some(Light::Red) || current == Some(next) {
        Convergence::Unchanged
    } else {
        Convergence::Write
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Convergence::{Unchanged, Write};
    use Light::{Red, Yellow};

    #[test]
    fn s_alert_02_6_converge_persisting_stall_is_unchanged() {
        assert_eq!(converge(Some(Red), Red), Unchanged);
        assert_eq!(converge(Some(Yellow), Yellow), Unchanged);
    }

    #[test]
    fn s_alert_02_7_converge_level_change_writes() {
        assert_eq!(converge(Some(Yellow), Red), Write);
        assert_eq!(converge(None, Yellow), Write);
        assert_eq!(converge(None, Red), Write);
    }

    #[test]
    fn s_alert_02_converge_never_softens_red() {
        assert_eq!(converge(Some(Red), Yellow), Unchanged);
    }

    #[test]
    fn s_alert_02_converge_flapping_verdict_writes_once() {
        let mut card = None;
        let mut writes = 0;
        for next in [Red, Yellow, Red, Yellow, Red] {
            if converge(card, next) == Write {
                writes += 1;
                card = Some(next);
            }
        }
        assert_eq!(writes, 1);
        assert_eq!(card, Some(Red));
    }
}

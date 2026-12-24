//! Convergence rule: whether a stall verdict still changes anything. Decision only;
//! comparing against stored state and writing belong to the app layer.
use crate::core::verdict::Light;

/// What is already known about one card before this tick's verdict is applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PriorLight {
    /// The card's light now; `None` for anything other than Yellow or Red.
    pub card: Option<Light>,
    /// The level the monitor itself last noted for this card, if any.
    pub monitor: Option<Light>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Convergence {
    /// Set the light and append one note and one history entry.
    Write,
    /// Leave the card alone.
    Unchanged,
}

/// A level change writes; the same level does not. A Red the monitor did not set is kept.
pub fn converge(prior: PriorLight, next: Light) -> Convergence {
    let foreign_red = prior.card == Some(Light::Red) && prior.monitor != Some(Light::Red);
    if foreign_red || prior.card == Some(next) {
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

    fn decide(card: Option<Light>, monitor: Option<Light>, next: Light) -> Convergence {
        converge(PriorLight { card, monitor }, next)
    }

    #[test]
    fn s_alert_02_6_converge_persisting_stall_is_unchanged() {
        assert_eq!(decide(Some(Red), Some(Red), Red), Unchanged);
        assert_eq!(decide(Some(Yellow), Some(Yellow), Yellow), Unchanged);
    }

    #[test]
    fn s_alert_02_7_converge_level_change_writes() {
        assert_eq!(decide(Some(Yellow), Some(Yellow), Red), Write);
        assert_eq!(decide(None, None, Yellow), Write);
        assert_eq!(decide(None, None, Red), Write);
        // The monitor's own Red may step down once CI is running again.
        assert_eq!(decide(Some(Red), Some(Red), Yellow), Write);
    }

    #[test]
    fn s_alert_02_converge_keeps_lights_the_monitor_did_not_set() {
        // Someone else's Red is neither softened nor re-explained.
        assert_eq!(decide(Some(Red), None, Yellow), Unchanged);
        assert_eq!(decide(Some(Red), Some(Yellow), Yellow), Unchanged);
        assert_eq!(decide(Some(Red), None, Red), Unchanged);
        // A light already at the verdict level needs no write.
        assert_eq!(decide(Some(Yellow), None, Yellow), Unchanged);
    }
}

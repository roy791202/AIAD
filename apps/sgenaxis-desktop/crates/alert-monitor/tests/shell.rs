//! Shell compile tests: Port traits exist, are object-safe, and BoardWrite is narrow.
use eluslot_alert_monitor::core::snapshot::{CardStatus, Thresholds};
use eluslot_alert_monitor::core::{judge, SignalSnapshot, TickVerdicts};
use eluslot_alert_monitor::ports::*;

#[derive(Default)]
struct RecordingBoardWrite {
    lights: Vec<(String, WritableLight)>,
}

impl BoardWritePort for RecordingBoardWrite {
    fn set_light(
        &mut self,
        card_id: &str,
        light: WritableLight,
        _reason: &str,
    ) -> Result<(), PortError> {
        self.lights.push((card_id.to_string(), light));
        Ok(())
    }
    fn append_note(&mut self, _card_id: &str, _text: &str) -> Result<(), PortError> {
        Ok(())
    }
    fn append_history(&mut self, _card_id: &str, _note: &str) -> Result<(), PortError> {
        Ok(())
    }
    fn create_fix_card(&mut self, _fix: &FixCardSpec) -> Result<String, PortError> {
        Ok("FIX-1".into())
    }
    fn commit(&mut self) -> CommitReport {
        CommitReport::default()
    }
}

#[test]
fn should_accept_board_write_as_trait_object() {
    let mut w: Box<dyn BoardWritePort> = Box::new(RecordingBoardWrite::default());
    w.set_light("X", WritableLight::Red, "r").unwrap();
    w.set_light("X", WritableLight::Yellow, "r").unwrap();
}

#[test]
fn should_expose_only_yellow_and_red_as_writable_lights() {
    // Exhaustive match: adding Blue/Done-like variants would break compilation here.
    for l in [WritableLight::Yellow, WritableLight::Red] {
        match l {
            WritableLight::Yellow | WritableLight::Red => {}
        }
    }
}

#[test]
fn should_declare_all_other_ports_object_safe() {
    fn _assert(
        _: Option<&dyn BoardReadPort>,
        _: Option<&dyn GitHubStatusPort>,
        _: Option<&dyn ClockPort>,
        _: Option<&dyn NotifierPort>,
        _: Option<&dyn MonitorStatePort>,
        _: Option<&dyn ThresholdConfigPort>,
        _: Option<&dyn TickTriggerPort>,
    ) {
    }
}

#[test]
fn should_declare_thresholds_by_card_status() {
    let _: fn(&dyn ThresholdConfigPort, CardStatus) -> Thresholds = |p, s| p.thresholds(s);
}

#[test]
fn should_return_empty_verdicts_from_shell_judge() {
    let v: TickVerdicts = judge(&SignalSnapshot::default());
    assert!(v.is_empty());
}

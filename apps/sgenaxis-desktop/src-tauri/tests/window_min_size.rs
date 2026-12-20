//! PD-UIALIGN-WINSIZE-01: main window min size must match ui-spec R-UI-15 (1024x720).
use serde_json::Value;

fn main_window() -> Value {
    let conf: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    conf["app"]["windows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["label"] == "main")
        .cloned()
        .expect("main window configured")
}

#[test]
fn should_set_min_window_1024x720_per_r_ui_15() {
    let w = main_window();
    assert_eq!(w["minWidth"], 1024);
    assert_eq!(w["minHeight"], 720);
}

#[test]
fn should_keep_default_window_1280x800() {
    let w = main_window();
    assert_eq!(w["width"], 1280);
    assert_eq!(w["height"], 800);
}

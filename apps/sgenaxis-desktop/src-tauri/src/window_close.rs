//! Closing a window (PD-WINDOW-RELOAD-CLOSE-01). The page asks about unsaved work, the host
//! closes: it knows also a page that was loaded again, hangs or has lost its listener.

use std::collections::HashMap;
use std::sync::Mutex;

/// What the page of a window makes of a close.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Told {
    Heard,
    Go,
    Failed,
}

/// What the host does when somebody wants to close a window.
#[derive(Debug, PartialEq, Eq)]
pub enum Wanted {
    Close,
    Wait(u64),
    Nothing,
}

#[derive(Default)]
pub struct CloseRequests(Mutex<HashMap<String, u64>>);

impl CloseRequests {
    pub fn wanted(&self, _window: &str) -> Wanted {
        Wanted::Nothing
    }
    pub fn told(&self, _window: &str, _told: Told) -> Option<u64> {
        None
    }
    pub fn late(&self, _window: &str, _number: u64) -> bool {
        false
    }
    pub fn answered(&self, _window: &str, _number: u64, _close: bool) -> bool {
        false
    }
    pub fn loaded(&self, _window: &str) {}
    pub fn gone(&self, window: &str) {
        self.0.lock().unwrap().remove(window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: &str = "ui-editor";

    fn waiting(requests: &CloseRequests) -> u64 {
        match requests.wanted(W) {
            Wanted::Wait(number) => number,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_page_that_answers_is_left_to_ask_and_the_window_closes_on_its_word() {
        let r = CloseRequests::default();
        for _ in 0..2 {
            let n = waiting(&r);
            assert_eq!(r.told(W, Told::Heard), None);
            assert!(!r.late(W, n));
        }
        assert_eq!(r.told(W, Told::Go), None);
        assert_eq!(r.wanted(W), Wanted::Close);
    }

    #[test]
    fn the_word_of_one_window_is_not_for_another() {
        let r = CloseRequests::default();
        r.told("main", Told::Go);
        let n = waiting(&r);
        r.told("main", Told::Heard);
        assert!(r.late(W, n));
    }

    #[test]
    fn a_silent_page_is_asked_about_once_and_closes_on_the_answer() {
        let r = CloseRequests::default();
        let n = waiting(&r);
        assert_eq!(r.wanted(W), Wanted::Nothing);
        assert!(r.late(W, n));
        assert!(!r.late(W, n));
        assert_eq!(r.wanted(W), Wanted::Nothing);
        assert!(r.answered(W, n, true));
    }

    #[test]
    fn to_go_on_waiting_keeps_the_window_and_the_next_close_asks_again() {
        let r = CloseRequests::default();
        let n = waiting(&r);
        assert!(r.late(W, n));
        assert!(!r.answered(W, n, false));
        let next = waiting(&r);
        assert_ne!(n, next);
        assert!(!r.late(W, n), "the time of the first close");
        assert!(r.late(W, next));
    }

    #[test]
    fn a_page_that_answers_while_the_host_asks_is_not_closed_over_its_question() {
        let r = CloseRequests::default();
        let n = waiting(&r);
        assert!(r.late(W, n));
        assert_eq!(r.told(W, Told::Heard), None);
        assert!(!r.answered(W, n, true));
        waiting(&r);
    }

    #[test]
    fn a_page_that_could_not_ask_or_close_is_asked_about_at_once() {
        for before in [Told::Heard, Told::Go] {
            let r = CloseRequests::default();
            waiting(&r);
            r.told(W, before);
            let n = r.told(W, Told::Failed).expect("asks");
            assert_eq!(r.wanted(W), Wanted::Nothing);
            assert_eq!(r.told(W, Told::Failed), None, "one question at a time");
            assert!(r.answered(W, n, true));
        }
    }

    #[test]
    fn a_new_page_has_not_agreed_to_what_the_one_before_said() {
        let r = CloseRequests::default();
        r.told(W, Told::Go);
        r.loaded(W);
        let n = waiting(&r);
        r.loaded(W);
        assert!(r.late(W, n), "the page that was asked is gone");
        assert!(r.answered(W, n, true));
    }

    #[test]
    fn a_closed_window_leaves_nothing_for_the_next_one_of_its_name() {
        let r = CloseRequests::default();
        let n = waiting(&r);
        r.gone(W);
        assert!(!r.late(W, n));
        r.told(W, Told::Go);
        r.gone(W);
        waiting(&r);
    }
}

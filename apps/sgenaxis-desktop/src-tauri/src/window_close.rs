//! Closing a window (PD-WINDOW-RELOAD-CLOSE-01). The page asks about unsaved work, the host
//! closes: it knows also a page that was loaded again, hangs or has lost its listener.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use rfd::{AsyncMessageDialog, MessageButtons, MessageDialogResult, MessageLevel};
use tauri::{AppHandle, CloseRequestApi, Listener, Manager, Window};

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

/// How far the close of a window is. Without an entry nobody wants to close it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// The page has not answered yet.
    Waiting(u64),
    /// The host asks; `heard`: meanwhile the page has answered after all.
    Asking { number: u64, heard: bool },
    /// The page has nothing to ask any more.
    Go,
}

#[derive(Default)]
struct Requests {
    last: u64,
    windows: HashMap<String, State>,
}

#[derive(Default)]
pub struct CloseRequests(Mutex<Requests>);

impl CloseRequests {
    fn lock(&self) -> MutexGuard<'_, Requests> {
        // No state is left half written, so a panic elsewhere must not keep a window open.
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Somebody wants to close the window.
    pub fn wanted(&self, window: &str) -> Wanted {
        let mut r = self.lock();
        match r.windows.get(window) {
            Some(State::Go) => Wanted::Close,
            Some(_) => Wanted::Nothing,
            None => {
                r.last += 1;
                let number = r.last;
                r.windows.insert(window.to_owned(), State::Waiting(number));
                Wanted::Wait(number)
            }
        }
    }

    /// The page says what it makes of it. With a number the host has to ask now.
    pub fn told(&self, window: &str, told: Told) -> Option<u64> {
        let mut r = self.lock();
        let asking = match r.windows.get(window) {
            Some(State::Asking { number, .. }) => Some(*number),
            _ => None,
        };
        match (told, asking) {
            (Told::Go, _) => {
                r.windows.insert(window.to_owned(), State::Go);
            }
            (Told::Heard, Some(number)) => {
                let state = State::Asking {
                    number,
                    heard: true,
                };
                r.windows.insert(window.to_owned(), state);
            }
            (Told::Heard, None) => {
                r.windows.remove(window);
            }
            (Told::Failed, asking) => {
                let number = asking.unwrap_or(r.last + 1);
                r.last = r.last.max(number);
                let state = State::Asking {
                    number,
                    heard: false,
                };
                r.windows.insert(window.to_owned(), state);
                return asking.is_none().then_some(number);
            }
        }
        None
    }

    /// The time for an answer is over: whether the host has to ask.
    pub fn late(&self, window: &str, number: u64) -> bool {
        let mut r = self.lock();
        if r.windows.get(window) != Some(&State::Waiting(number)) {
            return false;
        }
        let state = State::Asking {
            number,
            heard: false,
        };
        r.windows.insert(window.to_owned(), state);
        true
    }

    /// The answer to the question of the host: whether the window closes now.
    pub fn answered(&self, window: &str, number: u64, close: bool) -> bool {
        let mut r = self.lock();
        let Some(State::Asking { number: n, heard }) = r.windows.get(window).copied() else {
            return false;
        };
        if n != number {
            return false;
        }
        r.windows.remove(window);
        close && !heard
    }

    /// The window loads a page: what the one before agreed to does not count any more.
    pub fn loaded(&self, window: &str) {
        let mut r = self.lock();
        if r.windows.get(window) == Some(&State::Go) {
            r.windows.remove(window);
        }
    }

    pub fn gone(&self, window: &str) {
        self.lock().windows.remove(window);
    }
}

// ── The windows of the program ───────────────────────────────────────────────

/// Payload `{ window, state }`, from `unsaved-changes-ui.js`.
const EVENT: &str = "eluslot-window-close";
const PAGE_ANSWERS_WITHIN: Duration = Duration::from_secs(5);
const MAIN: &str = "main";

#[derive(serde::Deserialize)]
struct Message {
    window: String,
    state: Told,
}

pub fn listen(app: &AppHandle) {
    let handle = app.clone();
    app.listen_any(EVENT, move |event| {
        let Ok(message) = serde_json::from_str::<Message>(event.payload()) else {
            return;
        };
        let requests = handle.state::<CloseRequests>();
        if let Some(number) = requests.told(&message.window, message.state) {
            ask(handle.clone(), message.window, number);
        }
    });
}

pub fn requested(window: &Window, api: &CloseRequestApi) {
    let label = window.label().to_owned();
    match window.state::<CloseRequests>().wanted(&label) {
        Wanted::Nothing => {}
        Wanted::Close => {
            api.prevent_close();
            let _ = window.destroy();
        }
        Wanted::Wait(number) => {
            let app = window.app_handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(PAGE_ANSWERS_WITHIN);
                if app.state::<CloseRequests>().late(&label, number) {
                    ask(app, label, number);
                }
            });
        }
    }
}

/// 「是」 is the button that Enter takes, so it is the one that loses nothing.
fn question(window: &str, others: bool) -> String {
    let (name, closes) = match window {
        "ui-editor" => ("UI 編輯視窗", "關閉這個視窗"),
        "ui-viewer" => ("UI 預覽視窗", "關閉這個視窗"),
        _ if others => ("主視窗", "結束程式，其他視窗也會關閉"),
        _ => ("主視窗", "結束程式"),
    };
    format!(
        "{name}沒有回應或無法自行關閉，不能確認是否有未存檔的內容。\n\n要保留視窗嗎？\n\n\
         是：保留，什麼都不變。\n否：{closes}，未存檔的內容會消失。"
    )
}

fn ask(app: AppHandle, label: String, number: u64) {
    let Some(window) = app.get_webview_window(&label) else {
        app.state::<CloseRequests>().gone(&label);
        return;
    };
    tauri::async_runtime::spawn(async move {
        let others = app.webview_windows().len() > 1;
        let answer = AsyncMessageDialog::new()
            .set_parent(&window)
            .set_level(MessageLevel::Warning)
            .set_title("EluSlot")
            .set_description(question(&label, others))
            .set_buttons(MessageButtons::YesNo)
            .show()
            .await;
        let close = answer == MessageDialogResult::No;
        if !app.state::<CloseRequests>().answered(&label, number, close) {
            return;
        }
        if label == MAIN {
            crate::commands::end_program(&app);
        } else {
            let _ = window.destroy();
        }
    });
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

    #[test]
    fn the_question_says_which_window_and_what_is_lost() {
        for (window, others, name, closes) in [
            (
                "ui-editor",
                true,
                "UI 編輯視窗沒有回應",
                "否：關閉這個視窗，未存檔",
            ),
            (
                "ui-viewer",
                true,
                "UI 預覽視窗沒有回應",
                "否：關閉這個視窗，未存檔",
            ),
            ("main", false, "主視窗沒有回應", "否：結束程式，未存檔"),
            (
                "main",
                true,
                "主視窗沒有回應",
                "否：結束程式，其他視窗也會關閉，未存檔",
            ),
        ] {
            let text = question(window, others);
            assert!(text.contains(name) && text.contains(closes), "{text}");
        }
    }
}

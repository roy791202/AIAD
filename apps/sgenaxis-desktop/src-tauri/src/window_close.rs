//! Closing a window (PD-WINDOW-RELOAD-CLOSE-01). The page asks about unsaved work, the host
//! closes: it knows also a page that was loaded again or hangs.
//!
//! Each window has at most one request at a time, with a number. Whatever comes for another
//! number is about a request that is over, and changes nothing.

use std::collections::HashMap;
use std::sync::{mpsc, Mutex, MutexGuard};
use std::time::Duration;

use rfd::{AsyncMessageDialog, MessageButtons, MessageDialogResult, MessageLevel};
use tauri::webview::PlatformWebview;
use tauri::{
    AppHandle, CloseRequestApi, Emitter, EventTarget, Manager, State, Webview, WebviewWindow,
    Window,
};

/// What a page says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Told {
    /// It can be asked from now on.
    Ready,
    /// It looks after the close.
    Heard,
    /// Its question is on screen, or it saves.
    Busy,
    /// That is over, and it goes on.
    Free,
    /// The window may close.
    Go,
    /// The window stays.
    Stay,
    /// It cannot ask, or cannot close.
    Failed,
    /// The browser stops it for a question or a message.
    Blocked,
    Unblocked,
}

/// What is to be done for a window now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    Nothing,
    /// A new request: count its time.
    Watch(u64),
    /// The page has to look after the close (again).
    AskPage,
    /// The question of the system.
    Ask(u64),
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// The page has been asked.
    Asked,
    /// The page looks after it.
    Heard,
    /// The page asks or saves, which takes as long as it takes. `again`: the window was closed
    /// once more, and a page that is there says so.
    Busy { again: bool },
    /// The question of the system is open; only its answer counts. `back`: the page has
    /// answered meanwhile.
    System { back: bool },
    /// The window closes.
    Decided,
}

struct Request {
    number: u64,
    stage: Stage,
    waited: u32,
}

#[derive(Default)]
struct Page {
    ready: bool,
    /// Questions and messages of the browser that stop it.
    blocked: u32,
    /// Its renderer is gone.
    ended: bool,
    /// The program hears when that happens.
    followed: bool,
    request: Option<Request>,
}

#[derive(Default)]
struct Windows {
    last: u64,
    pages: HashMap<String, Page>,
}

/// Half a second each, in which the program itself was able to work.
const TICK: Duration = Duration::from_millis(500);
const ANSWER_TICKS: u32 = 10;
/// For a page that loads, or that the browser stops: somebody may be reading.
const SLOW_TICKS: u32 = 30;

#[derive(Default)]
pub struct CloseRequests(Mutex<Windows>);

impl CloseRequests {
    fn with<T>(&self, window: &str, work: impl FnOnce(&mut Page, &mut u64) -> T) -> T {
        // No state is left half written, so a panic elsewhere must not keep a window open.
        let mut all: MutexGuard<'_, Windows> = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let Windows { last, pages } = &mut *all;
        work(pages.entry(window.to_owned()).or_default(), last)
    }

    /// Somebody wants to close the window. The page hears of it by itself.
    pub fn wanted(&self, window: &str) -> Do {
        self.with(window, |page, last| match &mut page.request {
            None => {
                *last += 1;
                page.request = Some(Request {
                    number: *last,
                    stage: Stage::Asked,
                    waited: 0,
                });
                Do::Watch(*last)
            }
            Some(r) => match r.stage {
                Stage::Decided => Do::Close,
                Stage::Busy { again: false } => {
                    r.stage = Stage::Busy { again: true };
                    r.waited = 0;
                    Do::Nothing
                }
                _ => Do::Nothing,
            },
        })
    }

    /// The page of the window says something. Gives the number of the request if that counts.
    pub fn told(&self, window: &str, told: Told, number: Option<u64>) -> (Option<u64>, Do) {
        self.with(window, |page, _| {
            match told {
                Told::Ready => page.ready = true,
                Told::Blocked => page.blocked += 1,
                Told::Unblocked => page.blocked = page.blocked.saturating_sub(1),
                _ => {}
            }
            let Some(r) = &mut page.request else {
                return (None, Do::Nothing);
            };
            if matches!(told, Told::Blocked | Told::Unblocked) {
                r.waited = 0;
                // What the page is told while it is stopped may be lost.
                let again = page.blocked == 0 && r.stage == Stage::Asked;
                return (None, if again { Do::AskPage } else { Do::Nothing });
            }
            // These two ask for the number.
            let asks = matches!(told, Told::Ready | Told::Heard);
            if !asks && number != Some(r.number) {
                return (None, Do::Nothing);
            }
            if let Stage::System { back } = &mut r.stage {
                *back = told != Told::Failed;
                return (None, Do::Nothing);
            }
            let (number, mut act) = (r.number, Do::Nothing);
            r.waited = 0;
            r.stage = match (told, r.stage) {
                (Told::Busy, _) | (Told::Heard, Stage::Busy { .. }) => Stage::Busy { again: false },
                (Told::Go, _) | (Told::Heard, Stage::Decided) => Stage::Decided,
                (Told::Failed, _) => {
                    act = Do::Ask(number);
                    Stage::System { back: false }
                }
                (Told::Stay, _) => {
                    page.request = None;
                    return (Some(number), act);
                }
                _ => Stage::Heard,
            };
            (Some(number), act)
        })
    }

    /// Another [`TICK`] is over. `None`: this request is over.
    pub fn tick(&self, window: &str, number: u64) -> Option<Do> {
        self.with(window, |page, _| {
            let limit = match page {
                Page { ended: true, .. } => 0,
                Page {
                    ready: true,
                    blocked: 0,
                    ..
                } => ANSWER_TICKS,
                _ => SLOW_TICKS,
            };
            let r = page.request.as_mut().filter(|r| r.number == number)?;
            let counts = match r.stage {
                Stage::Asked | Stage::Heard | Stage::Busy { again: true } => true,
                Stage::Busy { again: false } => page.ended,
                Stage::System { .. } => false,
                Stage::Decided if page.ended => return Some(Do::Close),
                // A page that is loaded now has not agreed to anything.
                Stage::Decided => false,
            };
            if counts {
                r.waited += 1;
                if r.waited >= limit {
                    r.stage = Stage::System { back: false };
                    return Some(Do::Ask(number));
                }
            }
            Some(Do::Nothing)
        })
    }

    /// The answer to the question of the system. It was asked without knowing what is unsaved: a
    /// page that is back now says it before the window closes.
    pub fn answered(&self, window: &str, number: u64, close: bool) -> Do {
        self.with(window, |page, _| {
            let Some(r) = page.request.as_mut().filter(|r| r.number == number) else {
                return Do::Nothing;
            };
            let Stage::System { back } = r.stage else {
                return Do::Nothing;
            };
            if !close {
                page.request = None;
                return Do::Nothing;
            }
            r.waited = 0;
            r.stage = if back { Stage::Asked } else { Stage::Decided };
            if back {
                Do::AskPage
            } else {
                Do::Close
            }
        })
    }

    /// The window loads a page. It is asked when it is ready, whatever the one before was asking
    /// or had agreed to.
    pub fn loaded(&self, window: &str) {
        self.with(window, |page, _| {
            page.ready = false;
            page.blocked = 0;
            page.ended = false;
            let Some(r) = &mut page.request else { return };
            r.waited = 0;
            r.stage = match r.stage {
                Stage::System { .. } => Stage::System { back: false },
                _ => Stage::Asked,
            };
        });
    }

    /// The renderer of the page is gone, and with it everything that the page had open.
    pub fn ended(&self, window: &str) {
        self.with(window, |page, _| {
            page.ended = true;
            page.blocked = 0;
            if let Some(Request {
                stage: Stage::System { back },
                ..
            }) = &mut page.request
            {
                *back = false;
            }
        });
    }

    /// True once for each window.
    fn to_follow(&self, window: &str) -> bool {
        self.with(window, |page, _| {
            !std::mem::replace(&mut page.followed, true)
        })
    }

    pub fn gone(&self, window: &str) {
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        all.pages.remove(window);
    }
}

// ── The windows of the program ───────────────────────────────────────────────

const MAIN: &str = "main";

#[derive(serde::Deserialize)]
pub struct WindowCloseToldArgs {
    state: Told,
    number: Option<u64>,
}

/// A page can only speak for the window that it is in.
#[tauri::command]
pub fn window_close_told(
    window: WebviewWindow,
    requests: State<'_, CloseRequests>,
    args: WindowCloseToldArgs,
) -> Option<u64> {
    let (number, act) = requests.told(window.label(), args.state, args.number);
    perform(window.app_handle(), window.label(), act);
    number
}

pub fn requested(window: &Window, api: &CloseRequestApi) {
    // Also without a listener in the page: it may still be loading.
    api.prevent_close();
    let act = window.state::<CloseRequests>().wanted(window.label());
    perform(window.app_handle(), window.label(), act);
}

/// The window loads a page.
pub fn loads(webview: &Webview) {
    let requests = webview.state::<CloseRequests>();
    requests.loaded(webview.label());
    if requests.to_follow(webview.label()) {
        let (app, label) = (webview.app_handle().clone(), webview.label().to_owned());
        // Without this the window can still be closed, only later.
        let _ = webview.with_webview(move |view| {
            when_ended(&view, move || app.state::<CloseRequests>().ended(&label));
        });
    }
}

#[cfg(windows)]
fn when_ended(view: &PlatformWebview, then: impl Fn() + 'static) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
    };
    let handler = webview2_com::ProcessFailedEventHandler::create(Box::new(move |_, args| {
        let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
        if let Some(args) = args {
            // SAFETY: the arguments of this event, in the thread of the window.
            unsafe { args.ProcessFailedKind(&mut kind)? };
        }
        let ends = [
            COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
            COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
        ];
        if ends.contains(&kind) {
            then();
        }
        Ok(())
    }));
    // SAFETY: `with_webview` runs this in the thread of the window. The webview keeps the handler.
    unsafe {
        if let Ok(core) = view.controller().CoreWebView2() {
            let _ = core.add_ProcessFailed(&handler, &mut 0);
        }
    }
}

/// Elsewhere such a page counts as one that does not answer.
#[cfg(not(windows))]
fn when_ended(_: &PlatformWebview, _: impl Fn() + 'static) {}

fn perform(app: &AppHandle, label: &str, act: Do) {
    match act {
        Do::Nothing => {}
        Do::Watch(number) => watch(app.clone(), label.to_owned(), number),
        Do::AskPage => {
            let _ = app.emit_filter("tauri://close-requested", (), |target| {
                matches!(target, EventTarget::Window { label: l } | EventTarget::WebviewWindow { label: l } if l == label)
            });
        }
        Do::Ask(number) => ask(app.clone(), label.to_owned(), number),
        // The user agreed to end the program; the page would do it if it was there.
        Do::Close if label == MAIN && app.webview_windows().len() > 1 => {
            crate::commands::end_program(app);
        }
        Do::Close => {
            if let Some(window) = app.get_webview_window(label) {
                let _ = window.destroy();
            }
        }
    }
}

/// The time is counted where the messages of the pages arrive: while the program itself is
/// busy, no page is late.
fn watch(app: AppHandle, label: String, number: u64) {
    std::thread::spawn(move || loop {
        std::thread::sleep(TICK);
        let (sender, answer) = mpsc::channel();
        let (handle, window) = (app.clone(), label.clone());
        let sent = app.run_on_main_thread(move || {
            let act = handle.state::<CloseRequests>().tick(&window, number);
            if let Some(act) = act {
                perform(&handle, &window, act);
            }
            let _ = sender.send(act.is_some());
        });
        if sent.is_err() || !answer.recv().unwrap_or(false) {
            return;
        }
    });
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
         是：保留，什麼都不變。\n否：{closes}，未存檔的內容會消失。\
         如果視窗已恢復回應，會先詢問是否存檔。"
    )
}

/// Only the button 「否」 closes.
fn closes(answer: &MessageDialogResult) -> bool {
    *answer == MessageDialogResult::No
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
        let requests = app.state::<CloseRequests>();
        match requests.answered(&label, number, closes(&answer)) {
            // The page does not answer, so nobody else ends the program.
            Do::Close if label == MAIN => crate::commands::end_program(&app),
            act => perform(&app, &label, act),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: &str = "ui-editor";

    /// A window whose page is ready.
    fn open() -> CloseRequests {
        let r = CloseRequests::default();
        assert_eq!(r.told(W, Told::Ready, None), (None, Do::Nothing));
        r
    }

    fn press(r: &CloseRequests) -> u64 {
        match r.wanted(W) {
            Do::Watch(number) => number,
            other => panic!("{other:?}"),
        }
    }

    /// Ticks until the system asks, at most 100.
    fn time(r: &CloseRequests, n: u64) -> Option<u32> {
        (1..=100).find(|_| r.tick(W, n) == Some(Do::Ask(n)))
    }

    fn says(r: &CloseRequests, told: Told, n: u64) -> bool {
        r.told(W, told, Some(n)).0 == Some(n)
    }

    /// A page that does not answer, and the system asks.
    fn asking() -> (CloseRequests, u64) {
        let r = open();
        let n = press(&r);
        assert_eq!(time(&r, n), Some(ANSWER_TICKS));
        (r, n)
    }

    #[test]
    fn a_page_without_unsaved_work_lets_the_window_go() {
        let r = open();
        let n = press(&r);
        assert_eq!(r.told(W, Told::Heard, None), (Some(n), Do::Nothing));
        assert!(says(&r, Told::Go, n));
        assert_eq!(time(&r, n), None);
        assert_eq!(r.wanted(W), Do::Close);
        assert_eq!(r.wanted(W), Do::Close, "if it did not work the first time");
    }

    #[test]
    fn a_page_that_keeps_the_window_ends_the_request_and_the_next_has_another_number() {
        let r = open();
        let n = press(&r);
        r.told(W, Told::Heard, None);
        assert!(says(&r, Told::Busy, n) && says(&r, Told::Free, n) && says(&r, Told::Stay, n));
        assert_eq!(r.tick(W, n), None);
        let next = press(&r);
        assert_ne!(n, next);
        assert_eq!(r.tick(W, n), None, "the time of the first one");
    }

    #[test]
    fn a_silent_page_is_asked_about_once_and_closes_on_the_answer() {
        let (r, n) = asking();
        assert_eq!(r.wanted(W), Do::Nothing);
        assert_eq!(time(&r, n), None);
        assert_eq!(r.answered(W, n, true), Do::Close);
        assert_eq!(r.answered(W, n, true), Do::Nothing, "one answer");
        assert_eq!(time(&r, n), None);
    }

    #[test]
    fn to_keep_the_window_ends_the_request_and_a_late_page_closes_nothing() {
        let (r, n) = asking();
        assert_eq!(r.answered(W, n, false), Do::Nothing);
        assert_eq!(r.told(W, Told::Heard, None), (None, Do::Nothing));
        for told in [Told::Busy, Told::Free, Told::Go, Told::Stay, Told::Failed] {
            assert_eq!(r.told(W, told, Some(n)), (None, Do::Nothing), "{told:?}");
        }
        let next = press(&r);
        for told in [Told::Busy, Told::Free, Told::Go, Told::Stay, Told::Failed] {
            assert_eq!(r.told(W, told, Some(n)), (None, Do::Nothing), "{told:?}");
            assert_eq!(r.told(W, told, None), (None, Do::Nothing), "{told:?}");
        }
        assert_eq!(r.answered(W, n, true), Do::Nothing, "the answer before");
        assert_eq!(time(&r, next), Some(ANSWER_TICKS));
        assert_eq!(r.answered(W, n, true), Do::Nothing);
        assert_eq!(r.answered(W, next, true), Do::Close);
    }

    #[test]
    fn while_the_system_asks_only_its_answer_counts() {
        for told in [Told::Heard, Told::Busy, Told::Free, Told::Go, Told::Stay] {
            for close in [true, false] {
                let (r, n) = asking();
                assert_eq!(r.told(W, told, Some(n)), (None, Do::Nothing));
                assert_eq!(r.wanted(W), Do::Nothing);
                assert_eq!(time(&r, n), None);
                // To close: the page is there, so it asks about what it has first.
                let act = if close { Do::AskPage } else { Do::Nothing };
                assert_eq!(r.answered(W, n, close), act);
                if close {
                    assert_eq!(r.told(W, Told::Heard, None).0, Some(n));
                    assert!(says(&r, Told::Go, n));
                } else {
                    assert_ne!(press(&r), n);
                }
            }
        }
    }

    #[test]
    fn a_page_that_is_back_and_hangs_again_is_asked_about_again() {
        let (r, n) = asking();
        r.told(W, Told::Heard, None);
        assert_eq!(r.answered(W, n, true), Do::AskPage);
        assert_eq!(time(&r, n), Some(ANSWER_TICKS));
        assert_eq!(r.answered(W, n, true), Do::Close);
    }

    #[test]
    fn a_page_that_has_heard_and_then_hangs_is_late_too() {
        let r = open();
        let n = press(&r);
        for _ in 1..ANSWER_TICKS {
            assert_eq!(r.tick(W, n), Some(Do::Nothing));
        }
        r.told(W, Told::Heard, None);
        assert_eq!(time(&r, n), Some(ANSWER_TICKS));
    }

    #[test]
    fn a_question_or_a_save_takes_as_long_as_it_takes() {
        let r = open();
        let n = press(&r);
        r.told(W, Told::Heard, None);
        assert!(says(&r, Told::Busy, n));
        assert_eq!(time(&r, n), None);
        // Closed once more: a page that is there says so, one that hangs does not.
        assert_eq!(r.wanted(W), Do::Nothing);
        r.tick(W, n);
        assert_eq!(r.told(W, Told::Heard, None), (Some(n), Do::Nothing));
        assert_eq!(time(&r, n), None);
        assert_eq!(r.wanted(W), Do::Nothing);
        for _ in 1..ANSWER_TICKS {
            r.wanted(W);
            assert_eq!(r.tick(W, n), Some(Do::Nothing));
        }
        assert_eq!(
            time(&r, n),
            Some(1),
            "closing it on and on gives no more time"
        );
        // Afterwards the limit counts again.
        let r = open();
        let n = press(&r);
        assert!(says(&r, Told::Busy, n) && says(&r, Told::Free, n));
        assert_eq!(time(&r, n), Some(ANSWER_TICKS));
    }

    #[test]
    fn while_the_browser_asks_there_is_more_time_but_not_for_ever() {
        for (before, limit) in [(0, ANSWER_TICKS), (1, SLOW_TICKS), (2, SLOW_TICKS)] {
            let r = open();
            for _ in 0..before {
                r.told(W, Told::Blocked, None);
            }
            // To keep it is no end of that: the next close is asked about as well.
            for _ in 0..2 {
                let n = press(&r);
                assert_eq!(time(&r, n), Some(limit));
                assert_eq!(r.answered(W, n, false), Do::Nothing);
            }
            let n = press(&r);
            time(&r, n);
            assert_eq!(r.answered(W, n, true), Do::Close);
        }
        let r = open();
        r.told(W, Told::Blocked, None);
        r.told(W, Told::Blocked, None);
        let n = press(&r);
        let most = |r: &CloseRequests, n| {
            for _ in 1..SLOW_TICKS {
                assert_eq!(r.tick(W, n), Some(Do::Nothing));
            }
        };
        most(&r, n);
        r.told(W, Told::Unblocked, None);
        most(&r, n);
        let back = r.told(W, Told::Unblocked, None);
        assert_eq!(back, (None, Do::AskPage), "it may not have heard of it");
        r.told(W, Told::Unblocked, None);
        assert_eq!(time(&r, n), Some(ANSWER_TICKS));
        // It was about to ask while the time was already counting.
        let r = open();
        let n = press(&r);
        r.tick(W, n);
        r.told(W, Told::Blocked, None);
        most(&r, n);
        r.told(W, Told::Heard, None);
        let back = r.told(W, Told::Unblocked, None);
        assert_eq!(back, (None, Do::Nothing), "it has heard of it");
        assert_eq!(time(&r, n), Some(ANSWER_TICKS));
    }

    #[test]
    fn a_close_while_the_page_loads_is_for_the_page_when_it_is_ready() {
        for before in [None, Some(Told::Heard)] {
            let r = open();
            r.told(W, Told::Blocked, None);
            r.loaded(W);
            r.loaded(W);
            let n = press(&r);
            if let Some(told) = before {
                r.told(W, told, None);
                r.loaded(W);
            }
            for _ in 0..ANSWER_TICKS {
                assert_eq!(r.tick(W, n), Some(Do::Nothing));
            }
            assert_eq!(r.told(W, Told::Ready, None), (Some(n), Do::Nothing));
            assert_eq!(time(&r, n), Some(ANSWER_TICKS));
        }
    }

    #[test]
    fn a_page_that_never_gets_ready_is_asked_about_later() {
        let r = CloseRequests::default();
        let n = press(&r);
        assert_eq!(time(&r, n), Some(SLOW_TICKS));
        assert_eq!(r.answered(W, n, true), Do::Close);
    }

    #[test]
    fn a_new_page_is_not_bound_by_what_the_one_before_asked_or_agreed_to() {
        for told in [Told::Busy, Told::Go] {
            let r = open();
            let n = press(&r);
            assert!(says(&r, told, n));
            r.loaded(W);
            assert_eq!(r.wanted(W), Do::Nothing, "{told:?}");
            assert_eq!(r.told(W, Told::Ready, None).0, Some(n));
            assert_eq!(time(&r, n), Some(ANSWER_TICKS));
        }
        // The time starts again with each page.
        let r = open();
        let n = press(&r);
        r.told(W, Told::Go, Some(n));
        r.loaded(W);
        assert_eq!(time(&r, n), Some(SLOW_TICKS));
        assert_eq!(r.answered(W, n, true), Do::Close);
        // The system goes on asking; the page that had answered is gone.
        let (r, n) = asking();
        r.told(W, Told::Heard, None);
        r.loaded(W);
        assert_eq!(r.answered(W, n, true), Do::Close);
    }

    #[test]
    fn when_the_renderer_ends_nobody_waits_for_the_page() {
        for before in [
            None,
            Some(Told::Heard),
            Some(Told::Busy),
            Some(Told::Blocked),
        ] {
            for close_first in [true, false] {
                let r = open();
                let mut n = 0;
                if close_first {
                    n = press(&r);
                }
                if let Some(told) = before {
                    r.told(W, told, Some(n));
                }
                r.ended(W);
                if !close_first {
                    n = press(&r);
                }
                assert_eq!(time(&r, n), Some(1), "{before:?} {close_first}");
                assert_eq!(r.answered(W, n, false), Do::Nothing);
                let next = press(&r);
                assert_eq!(time(&r, next), Some(1));
                assert_eq!(r.answered(W, next, true), Do::Close);
            }
        }
        // It had agreed.
        let r = open();
        let n = press(&r);
        r.told(W, Told::Go, Some(n));
        r.ended(W);
        assert_eq!(r.tick(W, n), Some(Do::Close));
        // The page that had answered the system is gone.
        let (r, n) = asking();
        r.told(W, Told::Heard, None);
        r.ended(W);
        assert_eq!(r.answered(W, n, true), Do::Close);
        // A page that is loaded afterwards is one like any other.
        let r = open();
        r.ended(W);
        r.loaded(W);
        r.told(W, Told::Ready, None);
        let n = press(&r);
        assert_eq!(time(&r, n), Some(ANSWER_TICKS));
    }

    #[test]
    fn the_end_of_a_renderer_is_followed_once_for_each_window() {
        let r = open();
        assert!(r.to_follow(W) && !r.to_follow(W) && r.to_follow("main"));
        r.loaded(W);
        assert!(!r.to_follow(W));
        r.gone(W);
        assert!(r.to_follow(W), "another window of that name");
    }

    /// The tests of the page (`ui/window-close.test.cjs`) use a host written again there. It has
    /// answered the same as this one.
    #[test]
    fn the_host_in_the_tests_of_the_page_answers_like_this_one() {
        let text = include_str!("../../ui/window-close-traces.json");
        let traces: Vec<Vec<String>> = serde_json::from_str(text).unwrap();
        assert!(traces.len() >= 100);
        for (at, trace) in traces.iter().enumerate() {
            let r = CloseRequests::default();
            for (i, line) in trace.iter().enumerate() {
                let (what, expected) = line.split_once(" =").unwrap();
                let word: Vec<&str> = what.split(' ').collect();
                let number = || word[word.len() - 1].parse::<u64>().unwrap();
                let found = match word[0] {
                    "wanted" => shown(r.wanted(W)),
                    "loaded" => {
                        r.loaded(W);
                        String::new()
                    }
                    "crashed" => {
                        r.ended(W);
                        String::new()
                    }
                    "tick" => {
                        let n = word[1].parse().unwrap();
                        let acts = (0..number()).map(|_| r.tick(W, n).map_or("over".into(), shown));
                        acts.into_iter().find(|a| !a.is_empty()).unwrap_or_default()
                    }
                    "answered" => shown(r.answered(W, word[1].parse().unwrap(), word[2] == "true")),
                    _ => {
                        let told = serde_json::from_value(word[1].into()).unwrap();
                        let (n, act) = r.told(W, told, Some(number()));
                        format!("{} {}", n.map_or("-".into(), |n| n.to_string()), shown(act))
                    }
                };
                assert_eq!(found.trim(), expected.trim(), "{at}:{i} {trace:?}");
            }
        }
    }

    fn shown(act: Do) -> String {
        match act {
            Do::Nothing => String::new(),
            Do::Watch(n) => format!("watch {n}"),
            Do::AskPage => "page".into(),
            Do::Ask(n) => format!("ask {n}"),
            Do::Close => "close".into(),
        }
    }

    /// What needs a window of the system is tried in the App. Here: every close is first
    /// stopped, and a page speaks for its own window only.
    #[test]
    fn every_close_is_stopped_first_and_a_page_speaks_for_its_own_window() {
        let source = include_str!("window_close.rs").replace("\r\n", "\n");
        let body = |name: &str| {
            let text = source.split(&format!("pub fn {name}(")).nth(1).unwrap();
            text.split("\n}\n").next().unwrap().to_owned()
        };
        let lines = |body: &str| {
            let code = body.lines().map(str::trim).filter(|l| !l.starts_with("//"));
            code.map(str::to_owned).collect::<Vec<_>>()
        };
        assert_eq!(lines(&body("requested"))[1], "api.prevent_close();");
        let told = body("window_close_told");
        assert!(told.contains("window: WebviewWindow,"));
        assert!(told.contains("requests.told(window.label(), args.state, args.number)"));
        assert!(told.contains("perform(window.app_handle(), window.label(), act)"));
        assert!(!told.contains("MAIN") && !told.contains('"'));
        let app = include_str!("lib.rs");
        assert!(app.contains(
            "WindowEvent::CloseRequested { api, .. } => window_close::requested(window, api),"
        ));
    }

    #[test]
    fn a_page_that_could_not_ask_or_close_is_asked_about_at_once() {
        for before in [Told::Heard, Told::Busy, Told::Go] {
            let r = open();
            let n = press(&r);
            r.told(W, before, Some(n));
            assert_eq!(r.told(W, Told::Failed, Some(n)), (Some(n), Do::Ask(n)));
            assert_eq!(
                r.told(W, Told::Failed, Some(n)),
                (None, Do::Nothing),
                "once"
            );
            assert_eq!(r.answered(W, n, true), Do::Close);
        }
    }

    #[test]
    fn one_window_says_nothing_about_another() {
        let r = open();
        let n = press(&r);
        for told in [Told::Heard, Told::Busy, Told::Go, Told::Stay, Told::Failed] {
            assert_eq!(r.told("main", told, Some(n)), (None, Do::Nothing));
        }
        r.told("main", Told::Blocked, None);
        r.loaded("main");
        r.gone("main");
        assert_eq!(time(&r, n), Some(ANSWER_TICKS));
    }

    #[test]
    fn a_closed_window_leaves_nothing_for_the_next_one_of_its_name() {
        let (r, n) = asking();
        r.gone(W);
        assert_eq!(r.tick(W, n), None);
        assert_eq!(r.answered(W, n, true), Do::Nothing);
        assert_eq!(
            time(&r, press(&r)),
            Some(SLOW_TICKS),
            "nor that it is ready"
        );
    }

    #[test]
    fn a_panic_elsewhere_does_not_keep_a_window_open() {
        let (r, n) = asking();
        std::thread::scope(|s| {
            let broken = s.spawn(|| r.with(W, |_, _| panic!("expected by the test")));
            assert!(broken.join().is_err());
        });
        assert!(r.0.is_poisoned());
        assert_eq!(r.answered(W, n, true), Do::Close);
        r.gone(W);
        press(&r);
    }

    #[test]
    fn only_the_second_button_closes() {
        assert!(closes(&MessageDialogResult::No));
        for answer in [
            MessageDialogResult::Yes,
            MessageDialogResult::Ok,
            MessageDialogResult::Cancel,
            MessageDialogResult::Custom("否".into()),
        ] {
            assert!(!closes(&answer), "{answer:?}");
        }
    }

    #[test]
    fn the_question_says_which_window_what_each_button_does_and_what_is_lost() {
        for (window, others, name, no) in [
            ("ui-editor", true, "UI 編輯視窗", "關閉這個視窗"),
            ("ui-viewer", true, "UI 預覽視窗", "關閉這個視窗"),
            ("main", false, "主視窗", "結束程式"),
            ("main", true, "主視窗", "結束程式，其他視窗也會關閉"),
        ] {
            let text = format!(
                "{name}沒有回應或無法自行關閉，不能確認是否有未存檔的內容。\n\n要保留視窗嗎？\n\n\
                 是：保留，什麼都不變。\n否：{no}，未存檔的內容會消失。\
                 如果視窗已恢復回應，會先詢問是否存檔。"
            );
            assert_eq!(question(window, others), text);
        }
    }
}

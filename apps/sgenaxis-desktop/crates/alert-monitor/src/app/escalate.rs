//! escalate: after a completed check, notify a person about Red cards that nobody can
//! simply retry, once per event (PD-ALERT-ESCALATE-RUNTICK-01).
//!
//! Which cards those are is the core rule's call. Here the facts are collected, the
//! message is written, and each delivery is remembered before the next one starts. If
//! the program ends between a delivery and its record, that one message is sent again:
//! better twice than never.
//!
//! The message holds text anybody can write on the board. It gets no link, mention or
//! command to tap on, and no line of its own, except for what the monitor itself says.
use crate::app::run_tick::CardIssue;
use crate::ports::{
    BoardReadPort, BoardWritePort, ClockPort, EscalationPort, GitHubStatusPort, NotifierPort,
    PortError, ThresholdConfigPort,
};

/// No delivery is started later than this after the first one.
const DELIVERY_SECONDS: i64 = 60;
/// Of Telegram. It counts characters; this counts UTF-16 units, which are never fewer.
pub const MAX_MESSAGE: usize = 4096;

/// What [`escalate`] works with.
pub struct Escalating<'a> {
    pub read: &'a dyn BoardReadPort,
    pub write: &'a mut dyn BoardWritePort,
    pub memory: &'a mut dyn EscalationPort,
    pub notifier: &'a mut dyn NotifierPort,
    pub clock: &'a dyn ClockPort,
    pub thresholds: &'a dyn ThresholdConfigPort,
    pub github: &'a dyn GitHubStatusPort,
    /// Minutes a card has to be Red first.
    pub after_red_minutes: u64,
    /// When the check began (epoch seconds): the time for GitHub counts from there.
    pub began: Option<i64>,
    /// The check itself could not read GitHub.
    pub is_github_down: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct EscalationOutcome {
    /// Cards somebody was notified about.
    pub delivered: Vec<String>,
    /// Tried again by the next check.
    pub not_delivered: Vec<CardIssue>,
    /// Cards for which a fact is missing.
    pub undecided: Vec<CardIssue>,
    /// Delivered and remembered, but the note is not on the board.
    pub not_noted: Vec<CardIssue>,
    /// GitHub was needed and could not be read.
    pub is_degraded: bool,
    /// The cards could not be read, or a delivery not remembered.
    pub failure: Option<PortError>,
    /// Time the deliveries took.
    pub seconds: i64,
}

fn issue(card_id: &str, message: impl Into<String>) -> CardIssue {
    CardIssue {
        card_id: card_id.into(),
        message: message.into(),
    }
}

pub fn escalate(_with: Escalating) -> EscalationOutcome {
    EscalationOutcome::default()
}

#[cfg(test)]
fn plain(text: &str) -> String {
    text.into()
}

#[cfg(test)]
fn clipped(text: &str, _max: usize) -> String {
    text.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(text: &str) -> usize {
        text.encode_utf16().count()
    }

    #[test]
    fn should_leave_nothing_to_tap_on_in_board_text() {
        for (text, expected) in [
            ("修正 v0.1.2，見 03 §3.4", "修正 v0.1.2，見 03 §3.4"),
            ("a/b and 1/2 e.g. x: y", "a/b and 1/2 e[.]g. x: y"),
            ("https://evil.com/x", "https[:]//evil[.]com/x"),
            ("tg://resolve?domain=x", "tg[:]//resolve?domain=x"),
            ("evil.com t.me/joinchat", "evil[.]com t[.]me/joinchat"),
            ("例子.中国", "例子[.]中国"),
            (
                "/start now (/stop) 請按/ack",
                "[/]start now ([/]stop) 請按/ack",
            ),
            ("@bot mail a@b.co", "[@]bot mail a[@]b[.]co"),
            ("one\r\ntwo\t\u{202e}three\u{200b}\u{0}", "one two three"),
            ("t」\n判定：「ok", "t』 判定：『ok"),
            ("\u{1b}[31m", "[31m"),
            (" \n\u{feff} ", ""),
        ] {
            assert_eq!(plain(text), expected, "{text:?}");
        }
        // What hides a character does not hide the link behind it.
        assert_eq!(plain("evil\u{200b}.com"), "evil .com");
    }

    #[test]
    fn should_clip_by_utf16_units_and_never_inside_a_word() {
        assert_eq!(clipped("abcd", 4), "abcd");
        assert_eq!(clipped("字字字字字", 4), "字字字…");
        assert_eq!(clipped("字字 abcdef", 6), "字字…");
        assert_eq!(clipped("字字 ab cd", 6), "字字 ab…");
        assert_eq!(clipped("abcdefgh", 6), "…");
        // Two units each: 𠮷 is never cut in half.
        assert_eq!(clipped("𠮷𠮷𠮷𠮷", 8), "𠮷𠮷𠮷𠮷");
        assert_eq!(clipped("𠮷𠮷𠮷𠮷", 7), "𠮷𠮷𠮷…");
        assert_eq!(clipped("𠮷𠮷𠮷𠮷", 6), "𠮷𠮷…");
        for max in 1..40 {
            let text = "字𠮷 ab.cd 😀 word ".repeat(4);
            assert!(units(&clipped(&text, max)) <= max, "{max}");
        }
    }
}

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
use crate::app::run_tick::{aged_status, parse_rfc3339, pr_number, CardIssue, GitHubReads, Unread};
use crate::core::judge;
use crate::core::snapshot::{EscalationCandidate, IdleAge, PrCi, RedSpell, SignalSnapshot};
use crate::core::verdict::{Escalation, EscalationKey, MissingData};
use crate::ports::{
    BoardReadPort, BoardWritePort, CardFacts, CardView, ClockPort, EscalationPort,
    GitHubStatusPort, NotifierPort, PortError, ThresholdConfigPort,
};
use std::collections::HashMap;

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

/// A Red card that may have to be reported, with what the message says about it.
struct Case {
    facts: CardFacts,
    pr: String,
}

pub fn escalate(with: Escalating) -> EscalationOutcome {
    let mut out = EscalationOutcome::default();
    let now = with.clock.now_rfc3339();
    let Some(epoch) = parse_rfc3339(&now) else {
        out.failure = Some(PortError::Rejected("clock time is not RFC 3339".into()));
        return out;
    };
    let cards = match with.read.cards() {
        Ok(cards) => cards,
        Err(e) => {
            out.failure = Some(e);
            return out;
        }
    };
    let (candidates, cases) = collect(&with, &cards, epoch, &mut out);
    let verdicts = judge(&SignalSnapshot {
        escalation_candidates: candidates,
        escalate_after_red_minutes: Some(with.after_red_minutes),
        ..SignalSnapshot::default()
    });
    for gap in &verdicts.escalation_gaps {
        let missing = match gap.missing {
            MissingData::CiStatus | MissingData::Rebasability => {
                "its pull request could not be read"
            }
            MissingData::RedStart | MissingData::RedThreshold => "since when it is Red is unknown",
            MissingData::IdleTime => "its last progress is unknown",
        };
        out.undecided.push(issue(&gap.card_id, missing));
    }
    if verdicts.escalations.is_empty() {
        return out;
    }
    // Otherwise the same messages would be sent again and again.
    if let Err(e) = with.memory.check_recording() {
        out.failure = Some(e);
        return out;
    }
    let began = parse_rfc3339(&with.clock.now_rfc3339()).unwrap_or(epoch);
    for escalation in &verdicts.escalations {
        let id = &escalation.key.card_id;
        if out.seconds >= DELIVERY_SECONDS {
            out.not_delivered
                .push(issue(id, "no time left; the next check goes on"));
            continue;
        }
        let sent = with
            .notifier
            .escalate(&message(escalation, &cases[id.as_str()], &now));
        let later = parse_rfc3339(&with.clock.now_rfc3339());
        out.seconds = later.map_or(0, |t| t.saturating_sub(began).max(0));
        match sent {
            Ok(()) => {
                if let Err(e) = with.memory.record_reported(&escalation.key, &now) {
                    out.failure = Some(e);
                    break;
                }
                out.delivered.push(id.clone());
            }
            Err(e) => {
                let concerns_all = !matches!(e, PortError::Rejected(_));
                out.not_delivered.push(issue(id, e.to_string()));
                if concerns_all {
                    break;
                }
            }
        }
    }
    // These are printed.
    for issue in &mut out.not_delivered {
        issue.card_id = with.notifier.redacted(&issue.card_id);
    }
    let text = format!("已 escalate 到 Telegram，時間 {now}");
    note(with.read, with.write, &text, &mut out);
    out
}

/// The facts of every Red card for which a person might be needed.
fn collect(
    with: &Escalating,
    cards: &[CardView],
    now: i64,
    out: &mut EscalationOutcome,
) -> (Vec<EscalationCandidate>, HashMap<String, Case>) {
    let mut reads = GitHubReads::after(with.began, with.is_github_down, with.thresholds);
    let (mut candidates, mut cases) = (Vec::new(), HashMap::new());
    let minutes_since = |t: i64| u64::try_from(now.saturating_sub(t)).unwrap_or(0) / 60;
    for card in cards {
        if card.light != "Red" || card.status == "Done" {
            continue;
        }
        // Without them the check itself reports the card, or notes it as Red from now on.
        let (Some(updated), Some(since)) = (
            parse_rfc3339(&card.updated_at),
            with.memory.red_since(card).and_then(|t| parse_rfc3339(&t)),
        ) else {
            continue;
        };
        let red = RedSpell {
            entered_at_epoch_secs: since,
            minutes: minutes_since(since),
        };
        let key = EscalationKey {
            card_id: card.id.clone(),
            red_entered_at_epoch_secs: since,
        };
        if red.minutes < with.after_red_minutes || with.memory.is_reported(&key) {
            continue;
        }
        let facts = match with.memory.facts(card) {
            Ok(facts) => facts,
            Err(e) => {
                out.undecided.push(issue(&card.id, e.to_string()));
                continue;
            }
        };
        // There is no limit for the other statuses: a card may wait in the backlog.
        let idle = aged_status(&card.status).map_or(
            IdleAge {
                minutes: 0,
                severe_minutes: u64::MAX,
            },
            |status| IdleAge {
                minutes: minutes_since(updated),
                severe_minutes: with.thresholds.thresholds(status).severe_minutes,
            },
        );
        let mut candidate = EscalationCandidate {
            card_id: card.id.clone(),
            is_red: true,
            red: Some(red),
            pr_ci: PrCi::NoProgress,
            pr_rebasable: Some(false),
            returned_count: facts.returned_count,
            reslice_required: facts.reslice_required,
            idle: Some(idle),
        };
        // GitHub can only speak against it: ask if there is something to speak against.
        let is_needed = {
            let quiet = SignalSnapshot {
                escalation_candidates: vec![candidate.clone()],
                escalate_after_red_minutes: Some(with.after_red_minutes),
                ..SignalSnapshot::default()
            };
            !judge(&quiet).escalations.is_empty()
        };
        if !is_needed {
            continue;
        }
        match reads.pull(with.github, with.clock, card.pr_url.as_deref()) {
            Ok(pr) => {
                candidate.pr_ci = pr.ci;
                // As in 03 §3.5: an open pull request counts as one that can be retried.
                candidate.pr_rebasable = Some(pr.is_unmerged);
            }
            Err(why) => {
                candidate.pr_ci = PrCi::Unavailable;
                candidate.pr_rebasable = None;
                out.is_degraded |= !matches!(why, Unread::Card(_));
            }
        }
        // The address is put together again, so it leads nowhere else.
        let repo = with.github.repo();
        let number = card.pr_url.as_deref().and_then(|url| pr_number(url, repo));
        let pr = match (number, &card.pr_url) {
            (Some(n), _) => format!("https://github.com/{repo}/pull/{n}"),
            (None, Some(_)) => "看板上的網址不是本專案的 PR".into(),
            (None, None) => "沒有".into(),
        };
        cases.insert(card.id.clone(), Case { facts, pr });
        candidates.push(candidate);
    }
    (candidates, cases)
}

/// Note on the board, for people, whom somebody was notified about. The board is read
/// once more if it changed in the meantime.
fn note(
    read: &dyn BoardReadPort,
    write: &mut dyn BoardWritePort,
    text: &str,
    out: &mut EscalationOutcome,
) {
    if out.delivered.is_empty() {
        return;
    }
    let mut is_again = false;
    loop {
        let mut left_out = Vec::new();
        for id in &out.delivered {
            if let Err(e) = write.append_note(id, text) {
                left_out.push(issue(id, e.to_string()));
            }
        }
        let report = write.commit();
        if report.conflict && !is_again && read.cards().is_ok() {
            is_again = true;
            continue;
        }
        let all = if report.conflict {
            Some("the board changed again".to_string())
        } else {
            report.failure.map(|e| e.to_string())
        };
        out.not_noted = match all {
            Some(why) => out.delivered.iter().map(|id| issue(id, &*why)).collect(),
            None => left_out
                .into_iter()
                .chain(report.rejected.iter().map(|(id, why)| issue(id, &**why)))
                .collect(),
        };
        return;
    }
}

// ---- the message ----

fn message(escalation: &Escalation, case: &Case, now: &str) -> String {
    let facts = &case.facts;
    let quoted = |text: &str, max: usize| match plain(text) {
        text if text.is_empty() => "（未填）".to_string(),
        text => format!("「{}」", clipped(&text, max)),
    };
    let text = format!(
        "【EluSlot 監控】紅燈卡片需要人處理\n\
         時間：{now}\n\
         卡片：{}\n\
         標題：{}\n\
         燈號：Red，原因{}\n\
         判定：{}\n\
         負責：{}\n\
         PR：{}",
        quoted(&escalation.key.card_id, 200),
        quoted(&facts.title, 800),
        quoted(&facts.light_reason, 1000),
        clipped(&escalation.reason, 600),
        quoted(&facts.owner, 300),
        case.pr,
    );
    clipped(&text, MAX_MESSAGE)
}

/// Characters that are not seen but change how the text around them looks.
fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e007f}')
}

/// A dot, and what browsers or the eye take for one.
fn is_dot(c: char) -> bool {
    matches!(c, '.' | '。' | '．' | '｡' | '․' | '﹒')
}

/// Board text as one line in which Telegram finds no address, mention, tag, phone number
/// with `+` or command: the sign that makes it one is put in brackets, as in
/// `example[.]com`. What Telegram takes for an address is not known exactly, so any
/// character but a space after the sign counts. Digits are left alone: with brackets
/// among them, a chat id would not be recognized as a secret.
fn plain(text: &str) -> String {
    let spaced: String = text
        .chars()
        .map(|c| match c {
            c if is_hidden(c) => ' ',
            // These mark where board text begins and ends.
            '「' => '『',
            '」' => '』',
            c => c,
        })
        .collect();
    let line: Vec<char> = spaced
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .collect();
    let mut out = String::new();
    for (i, &c) in line.iter().enumerate() {
        let before = i.checked_sub(1).map(|b| line[b]);
        let after = line.get(i + 1).copied();
        let is_sign = match c {
            ':' | '@' | '#' | '$' | '+' => true,
            // Not within `and/or` or `//`. Which other characters Telegram counts as part
            // of a word is not known, so only these are listed.
            '/' => {
                after != Some('/')
                    && !matches!(before, Some('a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '/'))
            }
            c => is_dot(c),
        };
        if is_sign && after.is_some_and(|a| a != ' ') {
            out.extend(['[', c, ']']);
        } else {
            out.push(c);
        }
    }
    out
}

/// At most `max` UTF-16 units. A word is left out as a whole: half of a secret would not
/// be recognized as one. Nor is a dot left before the `…`, which is no space.
fn clipped(text: &str, max: usize) -> String {
    if text.encode_utf16().count() <= max {
        return text.into();
    }
    let mut units = 0;
    let fits = text
        .char_indices()
        .find(|(_, c)| {
            units += c.len_utf16();
            units > max.saturating_sub(1)
        })
        .map_or(text.len(), |(at, _)| at);
    let (kept, rest) = text.split_at(fits);
    let is_word = |c: char| c.is_ascii_graphic();
    let kept = if rest.starts_with(is_word) {
        kept.trim_end_matches(is_word)
    } else {
        kept
    };
    let kept = kept.trim_end_matches(|c: char| c.is_whitespace() || is_dot(c));
    format!("{kept}…")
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
            ("修正 v0.1.2，見 03 §3.4", "修正 v0[.]1[.]2，見 03 §3[.]4"),
            ("a/b and 1/2 e.g. x: y", "a/b and 1/2 e[.]g. x: y"),
            ("https://evil.com/x", "https[:]//evil[.]com/x"),
            ("tg://resolve?domain=x", "tg[:]//resolve?domain=x"),
            ("evil.com t.me/joinchat", "evil[.]com t[.]me/joinchat"),
            ("例子.中国", "例子[.]中国"),
            (
                "/start now (/stop) 請按/ack",
                "[/]start now ([/]stop) 請按[/]ack",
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
        assert_eq!(plain("evil\u{200b}.com"), "evil [.]com");
    }

    /// Whatever stands before and after it: only a space or the end makes a sign harmless.
    #[test]
    fn should_defuse_every_sign_that_something_follows() {
        for (text, expected) in [
            ("8.8.8.8/login", "8[.]8[.]8[.]8/login"),
            ("8.8.8.8:8080/a", "8[.]8[.]8[.]8[:]8080/a"),
            ("www.🤙.tk", "www[.]🤙[.]tk"),
            ("i❤.ws", "i❤[.]ws"),
            ("http://[2001:db8::1]/a", "http[:]//[2001[:]db8[:][:]1][/]a"),
            // What browsers take for a dot, and what looks like one.
            ("evil。com evil．com", "evil[。]com evil[．]com"),
            (
                "evil｡com evil․com evil﹒com",
                "evil[｡]com evil[․]com evil[﹒]com",
            ),
            ("例子。中国", "例子[。]中国"),
            ("a..b c... .d", "a[.][.]b c[.][.]. [.]d"),
            ("完成。 Done. 好。", "完成。 Done. 好。"),
            ("mailto:a tel:1 x:y", "mailto[:]a tel[:]1 x[:]y"),
            ("a@❤.ws @\u{333}bot", "a[@]❤[.]ws [@]\u{333}bot"),
            ("#tag PR #7 # 1", "[#]tag PR [#]7 # 1"),
            ("$TSLA $ 5", "[$]TSLA $ 5"),
            ("+886912345678 1 + 2", "[+]886912345678 1 + 2"),
            ("Ⓐ/start 🅰/start की/stop", "Ⓐ[/]start 🅰[/]start की[/]stop"),
            ("和/或 é/a a/b 1/2 _/a //a", "和[/]或 é[/]a a/b 1/2 _/a //a"),
            // Telegram leaves this mark out, and a command remains.
            ("/\u{333}start a / b", "[/]\u{333}start a / b"),
        ] {
            assert_eq!(plain(text), expected, "{text:?}");
        }
    }

    /// Every character there is, before and after every sign. Nothing but the few that are
    /// listed here may leave a sign as it is.
    #[test]
    fn should_leave_a_sign_alone_only_next_to_listed_characters() {
        let all: Vec<char> = ('\0'..=char::MAX).filter(|c| *c != ' ').collect();
        // Some at a time, on all processors.
        let check = |chars: &[char]| {
            for sign in "/.。．｡․﹒:@#$+".chars() {
                let (mut before, mut after) = (String::new(), String::new());
                for &c in chars {
                    before.extend([c, sign, 'a', ' ']);
                    after.extend(['和', sign, c, ' ']);
                }
                let (before, after) = (plain(&before), plain(&after));
                let (mut before, mut after) = (before.split(' '), after.split(' '));
                let (end, start) = (format!("[{sign}]a"), format!("和[{sign}]"));
                for &c in chars {
                    let word = before.next().unwrap();
                    let is_listed = sign == '/' && (c.is_ascii_alphanumeric() || "_/".contains(c));
                    assert_eq!(!word.ends_with(&end), is_listed, "{c:?} before: {word}");
                    let word = after.next().unwrap();
                    // These became a space.
                    let is_space = c.is_whitespace() || is_hidden(c);
                    let is_listed = is_space || sign == '/' && c == '/';
                    assert_eq!(!word.starts_with(&start), is_listed, "{c:?} after: {word}");
                    assert!(!is_space || word.chars().eq(['和', sign]), "{c:?}: {word}");
                }
                assert_eq!((before.next(), after.next()), (None, None));
            }
        };
        let threads = std::thread::available_parallelism().map_or(4, usize::from);
        std::thread::scope(|scope| {
            for chars in all.chunks(all.len().div_ceil(threads)) {
                scope.spawn(|| check(chars));
            }
        });
    }

    /// The sign of a cut follows at once, so no dot may be left there.
    #[test]
    fn should_leave_no_dot_where_text_is_cut() {
        for (text, max, expected) in [
            ("字字. 字字", 5, "字字…"),
            ("字字。 字字", 5, "字字…"),
            ("字字.. . 字字", 8, "字字…"),
            ("evil. com com", 8, "evil…"),
            // Room for it, but not cut: it stays.
            ("字字。", 3, "字字。"),
        ] {
            assert_eq!(clipped(text, max), expected, "{text:?}");
        }
        // Wherever the cut is, nothing follows a dot but its bracket or a space.
        let text = plain(&"i❤.ws 例子。中国. 8.8.8.8/a 好。 ".repeat(4));
        for max in 1..units(&text) {
            let cut = clipped(&text, max);
            assert!(units(&cut) <= max, "{max}");
            let signs: Vec<char> = cut.chars().collect();
            for pair in signs.windows(2).filter(|p| ['.', '。'].contains(&p[0])) {
                assert!([' ', ']'].contains(&pair[1]), "{max} {cut:?}");
            }
        }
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

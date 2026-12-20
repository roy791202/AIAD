//! PD-ALERT-TELEGRAM-01 — NotifierPort Telegram adapter + RecordingNotifier fake.
use eluslot_alert_monitor::adapters::telegram::{
    ChannelError, RecordingNotifier, TelegramChannel, TelegramNotifier,
};
use eluslot_alert_monitor::ports::{NotifierPort, PortError};

const SECRET: &str = "123456:ABC-SECRET-TOKEN";

/// Scripted channel: records plain-text sends, can fail with a secret-bearing detail.
#[derive(Default)]
struct ScriptedChannel {
    sent: Vec<String>,
    fail_with: Option<ChannelError>,
}

impl TelegramChannel for ScriptedChannel {
    fn send_text(&mut self, text: &str) -> Result<(), ChannelError> {
        if let Some(e) = self.fail_with.clone() {
            return Err(e);
        }
        self.sent.push(text.to_string());
        Ok(())
    }
}

#[test]
fn should_deliver_plain_text_message_once() {
    let mut n = TelegramNotifier::new(ScriptedChannel::default(), vec![SECRET.into()]);
    n.escalate("PD-X-01 Red: stalled, owner dev").expect("ok");
    assert_eq!(n.channel().sent, vec!["PD-X-01 Red: stalled, owner dev"]);
}

#[test]
fn should_return_unavailable_not_panic_when_channel_down() {
    let ch = ScriptedChannel {
        fail_with: Some(ChannelError::Unavailable("connect refused".into())),
        ..Default::default()
    };
    let mut n = TelegramNotifier::new(ch, vec![SECRET.into()]);
    let err = n.escalate("hello").unwrap_err();
    assert!(matches!(err, PortError::Unavailable(_)), "{err:?}");
}

#[test]
fn should_return_rejected_when_channel_rejects() {
    let ch = ScriptedChannel {
        fail_with: Some(ChannelError::Rejected("chat not allowed".into())),
        ..Default::default()
    };
    let mut n = TelegramNotifier::new(ch, vec![]);
    assert!(matches!(
        n.escalate("hi").unwrap_err(),
        PortError::Rejected(_)
    ));
}

#[test]
fn should_redact_secret_from_error_text() {
    let ch = ScriptedChannel {
        fail_with: Some(ChannelError::Unavailable(format!(
            "GET https://api.telegram.org/bot{SECRET}/sendMessage failed"
        ))),
        ..Default::default()
    };
    let mut n = TelegramNotifier::new(ch, vec![SECRET.into()]);
    let err = n.escalate("hello").unwrap_err();
    let shown = format!("{err} | {err:?}");
    assert!(!shown.contains(SECRET), "secret leaked: {shown}");
}

#[test]
fn should_refuse_to_send_message_containing_secret() {
    let mut n = TelegramNotifier::new(ScriptedChannel::default(), vec![SECRET.into()]);
    let err = n.escalate(&format!("token is {SECRET}")).unwrap_err();
    assert!(matches!(err, PortError::Rejected(_)));
    assert!(!format!("{err} {err:?}").contains(SECRET));
    assert!(n.channel().sent.is_empty(), "nothing may be sent");
}

#[test]
fn should_ignore_empty_secret_entries() {
    let mut n = TelegramNotifier::new(ScriptedChannel::default(), vec![String::new()]);
    n.escalate("plain").expect("empty secret must not block");
}

#[test]
fn should_reject_empty_message() {
    let mut n = TelegramNotifier::new(ScriptedChannel::default(), vec![]);
    assert!(matches!(
        n.escalate("  ").unwrap_err(),
        PortError::Rejected(_)
    ));
    assert!(n.channel().sent.is_empty());
}

#[test]
fn should_send_text_verbatim_without_markup_or_buttons() {
    // Message is passed through as-is: adapter adds no markup, keyboard or parse mode.
    let mut n = TelegramNotifier::new(ScriptedChannel::default(), vec![]);
    n.escalate("a <b>x</b> [btn](http://x)").expect("ok");
    assert_eq!(n.channel().sent, vec!["a <b>x</b> [btn](http://x)"]);
}

#[test]
fn recording_notifier_records_each_push() {
    let mut r = RecordingNotifier::default();
    r.escalate("one").expect("ok");
    r.escalate("two").expect("ok");
    assert_eq!(r.pushed(), ["one", "two"]);
}

#[test]
fn recording_notifier_fails_once_then_recovers_without_recording_failure() {
    let mut r = RecordingNotifier::default();
    r.fail_next();
    assert!(matches!(
        r.escalate("lost").unwrap_err(),
        PortError::Unavailable(_)
    ));
    assert!(r.pushed().is_empty());
    r.escalate("retry").expect("recovered");
    assert_eq!(r.pushed(), ["retry"]);
}

//! Sends one plain-text message through the Telegram Bot API, with the `curl.exe` that
//! comes with Windows.
//!
//! The bot token is part of the address, so address and message go to curl on its stdin
//! only. curl starts with an empty environment and without its user settings, and its own
//! error text is never read. Every error here is a fixed text, at most with a status code.
use crate::adapters::process_tree::{self, ProcessTree};
use crate::adapters::telegram::{ChannelError, TelegramChannel};
use serde_json::Value;
use std::fmt;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

pub const TOKEN_VAR: &str = "ALERT_MONITOR_TELEGRAM_TOKEN";
pub const CHAT_VAR: &str = "ALERT_MONITOR_TELEGRAM_CHAT_ID";

/// For everything: starting curl, sending, and reading the answer.
const TIME_LIMIT: Duration = Duration::from_secs(10);
/// Far more than an answer to one message needs.
const MAX_ANSWER: usize = 256 * 1024;

/// Where messages go. No setting reaches this: other than the real service there is only
/// a port on this machine, for tests.
enum Service {
    Telegram,
    ThisMachine(u16),
}

/// The Telegram transport. One call sends at most one request.
pub struct TelegramSend {
    service: Service,
    token: String,
    chat: String,
}

/// Token and chat stay out of any debug output.
impl fmt::Debug for TelegramSend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TelegramSend").finish_non_exhaustive()
    }
}

impl TelegramSend {
    /// Token and chat from [`TOKEN_VAR`] and [`CHAT_VAR`].
    pub fn from_env() -> Result<Self, ChannelError> {
        let read = |name| std::env::var_os(name).map(|v| v.to_string_lossy().into_owned());
        Self::new(read(TOKEN_VAR), read(CHAT_VAR))
    }

    /// An error names the variable that is missing or malformed, never its value.
    pub fn new(token: Option<String>, chat: Option<String>) -> Result<Self, ChannelError> {
        let mut problems = Vec::new();
        let mut check = |name: &str, value: Option<String>, is_valid: fn(&str) -> bool| {
            let value = value.unwrap_or_default();
            if value.is_empty() {
                problems.push(format!("{name} is not set"));
            } else if !is_valid(&value) {
                problems.push(format!("{name} is not in the expected format"));
            }
            value
        };
        let token = check(TOKEN_VAR, token, is_bot_token);
        let chat = check(CHAT_VAR, chat, is_chat);
        if !problems.is_empty() {
            return Err(ChannelError::Rejected(problems.join("; ")));
        }
        Ok(Self {
            service: Service::Telegram,
            token,
            chat,
        })
    }

    /// Talks to a fake service on `127.0.0.1` instead of Telegram.
    #[doc(hidden)]
    pub fn on_this_machine(mut self, port: u16) -> Self {
        self.service = Service::ThisMachine(port);
        self
    }
}

/// `<bot id>:<secret>`. Nothing that could end the address or a quoted curl setting.
fn is_bot_token(text: &str) -> bool {
    text.split_once(':').is_some_and(|(id, secret)| {
        !id.is_empty()
            && id.bytes().all(|b| b.is_ascii_digit())
            && !secret.is_empty()
            && secret
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    })
}

/// A chat number, negative for groups, or the `@name` of a channel.
fn is_chat(text: &str) -> bool {
    if let Some(name) = text.strip_prefix('@') {
        return !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    }
    let digits = text.strip_prefix('-').unwrap_or(text);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

impl TelegramChannel for TelegramSend {
    /// Without a confirmation the message counts as not delivered, although after a
    /// timeout it may have arrived: better twice than never.
    fn send_text(&mut self, text: &str) -> Result<(), ChannelError> {
        let answer = run_curl(self.settings(text).into_bytes())?;
        judge(&answer)
    }
}

impl TelegramSend {
    /// The request as a curl settings file. Redirects are not followed, because nothing
    /// here asks for it.
    fn settings(&self, text: &str) -> String {
        let (base, protocol) = match self.service {
            Service::Telegram => ("https://api.telegram.org".to_owned(), "=https"),
            Service::ThisMachine(port) => (format!("http://127.0.0.1:{port}"), "=http"),
        };
        let body = format!(
            r#"{{"chat_id":{},"text":{}}}"#,
            json_ascii(&self.chat),
            json_ascii(text)
        );
        [
            ("url", format!("{base}/bot{}/sendMessage", self.token)),
            ("proto", protocol.to_owned()),
            ("header", "Content-Type: application/json".to_owned()),
            ("data-raw", body),
            ("write-out", "%{http_code}".to_owned()),
        ]
        .iter()
        .map(|(name, value)| format!("{name} = {}\n", quoted(value)))
        .chain(["silent\n".to_owned()])
        .collect()
    }
}

/// A JSON string of printable ASCII only, so it holds no line break and does not depend
/// on a code page.
fn json_ascii(text: &str) -> String {
    let mut out = String::from("\"");
    for unit in text.encode_utf16() {
        match u8::try_from(unit) {
            Ok(b @ (b'"' | b'\\')) => out.extend(['\\', char::from(b)]),
            Ok(b @ b' '..=b'~') => out.push(char::from(b)),
            _ => out.push_str(&format!("\\u{unit:04x}")),
        }
    }
    out + "\""
}

/// A quoted value of a curl settings file. Values are printable ASCII, so only these two
/// characters mean something there.
fn quoted(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

fn unavailable(reason: impl Into<String>) -> ChannelError {
    ChannelError::Unavailable(reason.into())
}

/// `answer` is the body followed by the three digits of the HTTP status.
fn judge(answer: &[u8]) -> Result<(), ChannelError> {
    let (body, status) = answer.split_at(answer.len().saturating_sub(3));
    let status = std::str::from_utf8(status).unwrap_or_default();
    match status {
        "200" => {
            let answer: Value = serde_json::from_slice(body).unwrap_or_default();
            if answer.get("ok") == Some(&Value::Bool(true)) {
                Ok(())
            } else {
                Err(unavailable("telegram did not confirm the message"))
            }
        }
        // An unknown token is answered with 404.
        "401" | "404" => Err(ChannelError::Rejected(format!(
            "telegram refused the bot token (HTTP {status})"
        ))),
        "400" | "403" => Err(ChannelError::Rejected(format!(
            "telegram refused the message or the chat (HTTP {status})"
        ))),
        "429" => Err(unavailable("telegram asks to slow down (HTTP 429)")),
        _ => Err(unavailable(format!(
            "telegram did not accept the message (HTTP {status})"
        ))),
    }
}

/// The curl of Windows itself, so that `PATH` cannot offer another one.
fn curl_command() -> Option<Command> {
    let windows = std::env::var_os("SystemRoot").map(PathBuf::from)?;
    if !windows.is_absolute() {
        return None;
    }
    let mut cmd = Command::new(windows.join("System32").join("curl.exe"));
    // `-q` has to come first: it keeps curl from reading the user's settings file.
    cmd.args(["-q", "--config", "-"]);
    // The environment holds the token, and could name a proxy or a TLS key log.
    cmd.env_clear().env("SystemRoot", &windows);
    Some(cmd)
}

/// Run curl with `settings` on its stdin and return what it printed. All of it, with
/// everything it started, is ended at the time limit.
fn run_curl(settings: Vec<u8>) -> Result<Vec<u8>, ChannelError> {
    let deadline = Instant::now() + TIME_LIMIT;
    let not_started = || unavailable("curl.exe of Windows could not be started");
    let mut cmd = curl_command().ok_or_else(not_started)?;
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    process_tree::prepare(&mut cmd);
    let mut child = cmd.spawn().map_err(|_| not_started())?;
    let result = match ProcessTree::adopt(&child) {
        Ok(tree) => {
            let result = exchange(&mut child, settings, deadline);
            tree.kill();
            result
        }
        Err(_) => Err(not_started()),
    };
    let _ = child.kill();
    let _ = child.wait();
    result
}

/// Pipes are served by their own threads; they end once the process is gone.
fn exchange(
    child: &mut Child,
    settings: Vec<u8>,
    deadline: Instant,
) -> Result<Vec<u8>, ChannelError> {
    let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
    thread::spawn(move || stdin.map(|mut pipe| pipe.write_all(&settings)));
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(pipe) = stdout {
            let _ = pipe.take(MAX_ANSWER as u64 + 1).read_to_end(&mut bytes);
        }
        let _ = send.send(bytes);
    });
    let timed_out = || unavailable("no answer from telegram within the time limit");
    let answer = receive
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|_| timed_out())?;
    if answer.len() > MAX_ANSWER {
        return Err(unavailable("the answer from telegram is too long"));
    }
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return finished(status).map(|()| answer),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
            _ => return Err(timed_out()),
        }
    }
}

/// curl's exit code says how far it came; an HTTP error status is not a failure to it.
fn finished(status: ExitStatus) -> Result<(), ChannelError> {
    match status.code() {
        Some(0) => Ok(()),
        // Name not resolved, not connected.
        Some(6 | 7) => Err(unavailable("telegram could not be reached")),
        Some(code) => Err(unavailable(format!(
            "the connection to telegram failed (curl exit code {code})"
        ))),
        None => Err(unavailable("curl was ended")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s_alert_06_18_real_service_is_fixed_and_encrypted() {
        let sender = TelegramSend::new(Some("1:FAKE".into()), Some("2".into())).unwrap();
        let settings = sender.settings("a\"\\\n中");
        assert_eq!(
            settings.lines().collect::<Vec<_>>(),
            [
                r#"url = "https://api.telegram.org/bot1:FAKE/sendMessage""#,
                r#"proto = "=https""#,
                r#"header = "Content-Type: application/json""#,
                r#"data-raw = "{\"chat_id\":\"2\",\"text\":\"a\\\"\\\\\\u000a\\u4e2d\"}""#,
                r#"write-out = "%{http_code}""#,
                "silent",
            ]
        );
    }
}

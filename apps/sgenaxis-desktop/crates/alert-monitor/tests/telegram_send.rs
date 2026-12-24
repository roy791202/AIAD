//! PD-ALERT-TELEGRAM-SEND-01: the Telegram transport against a fake service on this
//! machine. Nothing here reaches Telegram, and every token is made up.
#![cfg(windows)]
use eluslot_alert_monitor::adapters::telegram::{ChannelError, TelegramChannel};
use eluslot_alert_monitor::adapters::telegram_send::{TelegramSend, CHAT_VAR, TOKEN_VAR};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const TOKEN: &str = "123456789:FAKE-token_for-tests_only";
const SECRET: &str = "FAKE-token_for-tests_only";
const CHAT: &str = "-1009876543210";
const CONFIRMED: &str = r#"{"ok":true,"result":{"message_id":1}}"#;
/// The limit is 10 seconds; the rest is for ending the process on a busy machine.
const IN_TIME: Duration = Duration::from_secs(14);

// --- The fake service ----------------------------------------------------------------

#[derive(Debug, Clone)]
struct Request {
    line: String,
    headers: Vec<String>,
    body: Vec<u8>,
}

#[derive(Clone)]
enum Reply {
    /// Status line, extra header lines, body.
    Answer(&'static str, String, String),
    Silence,
    HangUp,
}

fn answer(status: &'static str, body: &str) -> Reply {
    Reply::Answer(status, String::new(), body.into())
}

struct Service {
    port: u16,
    requests: Arc<Mutex<Vec<Request>>>,
}

impl Service {
    fn start(reply: Reply) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Some(stream) = done("accept", stream) else {
                    continue;
                };
                let (reply, seen) = (reply.clone(), seen.clone());
                thread::spawn(move || serve(stream, &reply, &seen));
            }
        });
        Self { port, requests }
    }

    fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }
}

/// Says what went wrong on this side: the sender only gives curl's exit code.
fn done<T>(what: &str, result: std::io::Result<T>) -> Option<T> {
    let failed = |e| eprintln!("fake service, {what}: {e}");
    result.map_err(failed).ok()
}

fn serve(mut stream: TcpStream, reply: &Reply, seen: &Mutex<Vec<Request>>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut lines = Vec::new();
    loop {
        let mut line = String::new();
        match done("request", reader.read_line(&mut line)) {
            Some(n) if n > 0 && line != "\r\n" => lines.push(line.trim_end().to_owned()),
            _ => break,
        }
    }
    if lines.is_empty() {
        return;
    }
    let line = lines.remove(0);
    let length = lines
        .iter()
        .filter_map(|h| h.split_once(": "))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map_or(0, |(_, n)| n.parse().unwrap());
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    seen.lock().unwrap().push(Request {
        line,
        headers: lines,
        body,
    });
    match reply {
        Reply::Answer(status, headers, body) => {
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n",
                body.len()
            );
            let answer = head + body;
            done("answer", stream.write_all(answer.as_bytes()));
        }
        Reply::Silence => thread::sleep(Duration::from_secs(30)),
        Reply::HangUp => {}
    }
}

/// A port on this machine where nobody listens. It is the near end of a connection, so as
/// long as that is kept, no other test can be given the port and listen there.
fn closed_port() -> (TcpStream, u16) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let held = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let port = held.local_addr().unwrap().port();
    (held, port)
}

fn sender(port: u16) -> TelegramSend {
    TelegramSend::new(Some(TOKEN.into()), Some(CHAT.into()))
        .unwrap()
        .on_this_machine(port)
}

fn reason(error: &ChannelError) -> &str {
    match error {
        ChannelError::Unavailable(m) | ChannelError::Rejected(m) => m,
    }
}

// --- 06-16 ---------------------------------------------------------------------------

/// The message, and nothing else, reaches the chat.
fn assert_arrives(text: &str) {
    let service = Service::start(answer("200 OK", CONFIRMED));
    assert_eq!(sender(service.port).send_text(text), Ok(()));
    let requests = service.requests();
    assert_eq!(requests.len(), 1, "{requests:?}");
    let expected = format!("POST /bot{TOKEN}/sendMessage HTTP/1.1");
    assert_eq!(requests[0].line, expected);
    assert!(requests[0]
        .headers
        .iter()
        .any(|h| h.eq_ignore_ascii_case("content-type: application/json")));
    // Equality also rules out formatting, buttons and any other field.
    let body: Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(body, json!({ "chat_id": CHAT, "text": text }));
}

#[test]
fn s_alert_06_16_plain_text_once() {
    let start = "*_<&\"' 停住了\n第二行\r\n\t🚨👩‍💻 ";
    let units = start.encode_utf16().count();
    let text = format!("{start}{}", "中".repeat(4096 - units));
    assert_eq!(text.encode_utf16().count(), 4096);
    assert_arrives(&text);
}

#[test]
fn s_alert_06_16_message_cannot_add_curl_settings() {
    let file = std::env::temp_dir().join(format!("alert-injected-{}", std::process::id()));
    let path = file.to_string_lossy().replace('\\', "/");
    for text in [
        format!("x\"\noutput = \"{path}\"\nurl = \"http://127.0.0.1:1/\"\n"),
        format!("x\\\"\r\noutput = \"{path}\"\r\n#"),
        format!("\\\\\"\noutput={path}"),
        format!("@{path}"),
        "ends with a backslash\\".to_owned(),
        "\\n \\u0041 \u{0} \u{1b} \u{2028} \u{7f} %{http_code}".to_owned(),
    ] {
        assert_arrives(&text);
        assert!(!file.exists(), "{text:?} wrote a file");
    }
}

// --- 06-17 ---------------------------------------------------------------------------

#[test]
fn s_alert_06_17_failures_are_reported() {
    let secret_answer = |ok: &str| format!(r#"{{"ok":{ok},"description":"ANSWER {TOKEN}"}}"#);
    let refused = secret_answer("false");
    let cases = [
        ("401", answer("401 Unauthorized", &refused), "token"),
        ("404", answer("404 Not Found", &refused), "token"),
        ("400", answer("400 Bad Request", &refused), "HTTP 400"),
        ("403", answer("403 Forbidden", &refused), "HTTP 403"),
        (
            "429",
            answer("429 Too Many Requests", &refused),
            "slow down",
        ),
        (
            "500",
            answer("500 Internal Server Error", &refused),
            "HTTP 500",
        ),
        // The status counts, whatever the answer claims. Only 200 is a success.
        ("201", answer("201 Created", CONFIRMED), "HTTP 201"),
        ("202", answer("202 Accepted", CONFIRMED), "HTTP 202"),
        ("204", answer("204 No Content", ""), "HTTP 204"),
        ("502", answer("502 Bad Gateway", CONFIRMED), "HTTP 502"),
        ("ok:false", answer("200 OK", &refused), "confirm"),
        (
            "ok as text",
            answer("200 OK", &secret_answer("\"true\"")),
            "confirm",
        ),
        (
            "not JSON",
            answer("200 OK", "<html>ANSWER</html>"),
            "confirm",
        ),
        ("empty", answer("200 OK", ""), "confirm"),
        ("hang up", Reply::HangUp, "connection"),
        ("silence", Reply::Silence, "time"),
    ];
    // One after the other: many curls at once can pass the time limit on a busy machine.
    for (name, reply, expected) in cases {
        let service = Service::start(reply);
        let started = Instant::now();
        let error = sender(service.port).send_text("hello").unwrap_err();
        let took = started.elapsed();
        assert!(took < IN_TIME, "{name}: {took:?}");
        assert!(reason(&error).contains(expected), "{name}: {error:?}");
        assert_no_secret(name, &format!("{error:?}"));
        assert_eq!(service.requests().len(), 1, "{name}");
    }
}

#[test]
fn s_alert_06_17_unreachable_service_is_reported() {
    let (_held, port) = closed_port();
    let started = Instant::now();
    let error = sender(port).send_text("hello").unwrap_err();
    assert!(started.elapsed() < IN_TIME);
    assert!(
        matches!(&error, ChannelError::Unavailable(m) if m.contains("reach")),
        "{error:?}"
    );
}

#[test]
fn s_alert_06_17_oversized_answer_is_a_failure() {
    // Valid and confirmed, but no answer to one message is this long.
    let body = format!(r#"{{"ok":true,"result":"{}"}}"#, "x".repeat(8 << 20));
    let service = Service::start(answer("200 OK", &body));
    let started = Instant::now();
    let error = sender(service.port).send_text("hello").unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(9));
    assert!(reason(&error).contains("too long"), "{error:?}");
    assert_eq!(service.requests().len(), 1);
}

#[test]
fn s_alert_06_17_redirects_are_not_followed() {
    let elsewhere = Service::start(answer("200 OK", CONFIRMED));
    let location = format!("Location: http://127.0.0.1:{}/\r\n", elsewhere.port);
    let service = Service::start(Reply::Answer(
        "307 Temporary Redirect",
        location,
        String::new(),
    ));
    let error = sender(service.port).send_text("hello").unwrap_err();
    let seen = service.requests();
    assert!(reason(&error).contains("HTTP 307"), "{error:?}, {seen:?}");
    assert_eq!(service.requests().len(), 1);
    assert_eq!(elsewhere.requests().len(), 0);
}

// --- 06-18 ---------------------------------------------------------------------------

fn assert_no_secret(context: &str, text: &str) {
    for secret in [TOKEN, SECRET, "123456789", CHAT, "9876543210", "ANSWER"] {
        assert!(!text.contains(secret), "{context}: {text}");
    }
}

#[test]
fn s_alert_06_18_malformed_token_or_chat_is_refused() {
    let new = |token: &str, chat: &str| TelegramSend::new(Some(token.into()), Some(chat.into()));
    for token in [
        "FAKE",
        ":FAKE",
        "123:",
        "12a:FAKE",
        "123:FAKE:FAKE",
        " 123:FAKE",
        "123:FAKE ",
        "123:FAKE\n",
        "123:FAKE\r",
        "123:FAKE\\",
        "123:FAKE\"\noutput = \"FAKE.txt",
        "123:FAKE/../FAKE",
        "123:FAKE?a#b",
        "123:FAKE{a,b}[1-9]",
        "123:FAKE@host",
        "123:FAKE%0a",
        "123:FAKE\0",
        "１２３:FAKE",
        "123:FAKÉ",
    ] {
        let error = new(token, CHAT).unwrap_err();
        assert!(reason(&error).contains(TOKEN_VAR), "{token:?}: {error:?}");
        assert!(!reason(&error).contains(CHAT_VAR), "{token:?}: {error:?}");
        assert!(!reason(&error).contains("FAK"), "{error:?}");
    }
    for chat in [
        "FAKE", "-", "@", "--1", "1 ", "1\n", "@FAKE\"", "@FA KE", "1.5",
    ] {
        let error = new(TOKEN, chat).unwrap_err();
        assert!(reason(&error).contains(CHAT_VAR), "{chat:?}: {error:?}");
        assert!(!reason(&error).contains(TOKEN_VAR), "{chat:?}: {error:?}");
        assert!(!reason(&error).contains("FAK"), "{error:?}");
    }
    for chat in ["1", "-1", CHAT, "@some_channel1"] {
        assert!(new(TOKEN, chat).is_ok(), "{chat}");
    }
}

/// Port of the fake service; tells [`helper_process`] to do something.
const PORT: &str = "ALERT_TEST_PORT";

/// Not a test of its own: started by [`run_helper`] as the program that sends.
#[test]
fn helper_process() {
    let Ok(port) = std::env::var(PORT) else {
        return;
    };
    // An empty port only builds the sender for the real service, and sends nothing.
    let sent = TelegramSend::from_env().and_then(|sender| {
        println!("sender: {sender:?}");
        match port.parse() {
            Ok(port) => sender.on_this_machine(port).send_text("hello"),
            Err(_) => Ok(()),
        }
    });
    eprintln!("result: {sent:?}");
}

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("alert-send-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn files(&self) -> Vec<PathBuf> {
        let entries = std::fs::read_dir(&self.0).unwrap();
        entries.map(|e| e.unwrap().path()).collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run_helper(port: &str, folder: &Folder, vars: &[(&str, &str)]) -> Output {
    let program = std::env::current_exe().unwrap();
    helper(&program, port, folder, vars).output().unwrap()
}

/// `program` is this test program or a copy of it.
fn helper(program: &Path, port: &str, folder: &Folder, vars: &[(&str, &str)]) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(["--exact", "helper_process", "--nocapture"])
        .current_dir(&folder.0)
        .env_remove(TOKEN_VAR)
        .env_remove(CHAT_VAR)
        .env("TEMP", &folder.0)
        .env("TMP", &folder.0)
        .env(PORT, port)
        .envs(vars.iter().copied());
    cmd
}

fn printed(output: &Output) -> String {
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    text(&output.stdout) + &text(&output.stderr)
}

#[test]
fn s_alert_06_18_secrets_stay_in_environment() {
    let refused = format!(r#"{{"ok":false,"description":"ANSWER {TOKEN}"}}"#);
    let cases = [
        ("success", answer("200 OK", CONFIRMED), "result: Ok"),
        ("401", answer("401 Unauthorized", &refused), "token"),
        ("time limit", Reply::Silence, "time"),
    ];
    let runs = cases.map(|(name, reply, expected)| {
        thread::spawn(move || {
            let service = Service::start(reply);
            let folder = Folder::new();
            let vars = [(TOKEN_VAR, TOKEN), (CHAT_VAR, CHAT)];
            let output = run_helper(&service.port.to_string(), &folder, &vars);
            let text = printed(&output);
            assert!(text.contains("sender: TelegramSend"), "{name}: {text}");
            assert!(text.contains(expected), "{name}: {text}");
            assert_no_secret(name, &text);
            assert_eq!(folder.files(), Vec::<PathBuf>::new(), "{name}");
            assert_eq!(service.requests().len(), 1, "{name}");
        })
    });
    for run in runs {
        run.join().unwrap();
    }
}

#[test]
fn s_alert_06_18_missing_variable_is_named() {
    let folder = Folder::new();
    let service = Service::start(answer("200 OK", CONFIRMED));
    let port = service.port.to_string();
    let (token, chat) = ((TOKEN_VAR, TOKEN), (CHAT_VAR, CHAT));
    for (vars, named, not_named) in [
        (vec![chat], vec![TOKEN_VAR], vec![CHAT_VAR]),
        (vec![token], vec![CHAT_VAR], vec![TOKEN_VAR]),
        (vec![token, (CHAT_VAR, "")], vec![CHAT_VAR], vec![TOKEN_VAR]),
        (vec![], vec![TOKEN_VAR, CHAT_VAR], vec![]),
    ] {
        let text = printed(&run_helper(&port, &folder, &vars));
        assert!(text.contains("result: Err"), "{text}");
        assert!(named.iter().all(|n| text.contains(n)), "{text}");
        assert!(!not_named.iter().any(|n| text.contains(n)), "{text}");
        assert_no_secret("missing", &text);
    }
    assert_eq!(service.requests().len(), 0);
    // With both, the sender for the real service can be built; nothing is sent.
    let text = printed(&run_helper("", &folder, &[token, chat]));
    assert!(text.contains("result: Ok"), "{text}");
}

/// Settings around the program must not send the message elsewhere or write it down.
#[test]
fn s_alert_06_18_surroundings_do_not_change_curl() {
    let elsewhere = Service::start(answer("200 OK", CONFIRMED));
    let service = Service::start(answer("200 OK", CONFIRMED));
    let (folder, home) = (Folder::new(), Folder::new());
    let trace = home.0.join("trace.txt");
    let quoted = trace.to_string_lossy().replace('\\', "/");
    let settings = format!(
        "trace-ascii = \"{quoted}\"\nproxy = \"http://127.0.0.1:{}\"\n",
        elsewhere.port
    );
    for name in [".curlrc", "_curlrc"] {
        std::fs::write(home.0.join(name), &settings).unwrap();
    }
    let home_dir = home.0.to_string_lossy().into_owned();
    let keys = home.0.join("keys.txt").to_string_lossy().into_owned();
    let proxy = format!("http://127.0.0.1:{}", elsewhere.port);
    let mut vars = vec![
        (TOKEN_VAR, TOKEN),
        (CHAT_VAR, CHAT),
        ("SSLKEYLOGFILE", &keys),
    ];
    for name in [
        "CURL_HOME",
        "HOME",
        "XDG_CONFIG_HOME",
        "USERPROFILE",
        "APPDATA",
    ] {
        vars.push((name, &home_dir));
    }
    for name in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"] {
        vars.push((name, &proxy));
    }
    let text = printed(&run_helper(&service.port.to_string(), &folder, &vars));
    assert!(text.contains("result: Ok"), "{text}");
    assert_eq!(service.requests().len(), 1);
    assert_eq!(elsewhere.requests().len(), 0);
    assert_eq!(home.files().len(), 2, "{:?}", home.files());
}

/// A `curl.exe` wherever a search could find one: next to the program, in the current
/// folder and first in `PATH`. It is no program, so using it would fail.
#[test]
fn s_alert_06_18_another_curl_is_not_used() {
    let service = Service::start(answer("200 OK", CONFIRMED));
    let folder = Folder::new();
    let program = folder.0.join("sender.exe");
    std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
    std::fs::write(folder.0.join("curl.exe"), "not a program").unwrap();
    let mut path = vec![folder.0.clone()];
    path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let path = std::env::join_paths(path).unwrap();
    let port = service.port.to_string();
    let vars = [(TOKEN_VAR, TOKEN), (CHAT_VAR, CHAT)];
    let mut cmd = helper(&program, &port, &folder, &vars);
    let text = printed(&cmd.env("PATH", path).output().unwrap());
    assert!(text.contains("result: Ok"), "{text}");
    assert_eq!(service.requests().len(), 1);
}

/// A `SystemRoot` that is no full path would point to wherever the program was started.
#[test]
fn s_alert_06_18_incomplete_windows_folder_is_refused() {
    let service = Service::start(answer("200 OK", CONFIRMED));
    let port = service.port.to_string();
    let folder = Folder::new();
    let windows = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
    let system = folder.0.join("System32");
    std::fs::create_dir(&system).unwrap();
    std::fs::copy(windows.join(r"System32\curl.exe"), system.join("curl.exe")).unwrap();
    for root in [".", "", r"\Windows", "C:"] {
        let vars = [(TOKEN_VAR, TOKEN), (CHAT_VAR, CHAT), ("SystemRoot", root)];
        let text = printed(&run_helper(&port, &folder, &vars));
        assert!(text.contains("could not be started"), "{root:?}: {text}");
    }
    assert_eq!(service.requests().len(), 0);
}

const RECORD: &str = "environment.txt";

/// Lets a copy of this program named `curl.exe` stand in for curl: it writes down the
/// names of its variables, not the values, which may be real, and ends. This has to run before `main`, which refuses curl's arguments.
extern "C" fn stand_in_for_curl() {
    let Ok(program) = std::env::current_exe() else {
        return;
    };
    if program.file_name().is_some_and(|name| name == "curl.exe") {
        let names: Vec<_> = std::env::vars_os().map(|(name, _)| name).collect();
        let _ = std::fs::write(program.with_file_name(RECORD), format!("{names:?}"));
        std::process::exit(0);
    }
}

/// Windows runs the functions listed in this section when the program starts.
#[used]
#[link_section = ".CRT$XCU"]
static BEFORE_MAIN: extern "C" fn() = stand_in_for_curl;

/// Other programs of the same user can read a process's environment, and curl could name
/// a proxy or a key log from it, so it gets the Windows folder and nothing else.
#[test]
fn s_alert_06_18_curl_gets_no_secret_in_its_environment() {
    let folder = Folder::new();
    let system = folder.0.join("System32");
    std::fs::create_dir(&system).unwrap();
    std::fs::copy(std::env::current_exe().unwrap(), system.join("curl.exe")).unwrap();
    let root = folder.0.to_string_lossy().into_owned();
    let vars = [(TOKEN_VAR, TOKEN), (CHAT_VAR, CHAT), ("SystemRoot", &root)];
    let text = printed(&run_helper("1", &folder, &vars));
    let record = std::fs::read_to_string(system.join(RECORD));
    let record = record.unwrap_or_else(|e| panic!("curl was not started: {e}; {text}"));
    assert_eq!(record, r#"["SystemRoot"]"#);
}

/// Watches the real process while it waits for an answer. The token comes from the
/// environment, as it does in use.
#[test]
fn s_alert_06_18_command_line_has_no_secret() {
    let service = Service::start(Reply::Silence);
    // The first query is slow and must not use up the time that curl is there. Windows
    // lists a process that starts or ends without its command line: that says nothing
    // about secrets, so keep looking, and fail below if there never is one.
    let script = "\
        $null = Get-CimInstance Win32_Process -Filter 'ProcessId=0'; \
        [Console]::Out.WriteLine('ready'); \
        $parent = [int][Console]::In.ReadLine(); \
        foreach ($i in 1..60) { \
          $found = @(Get-CimInstance Win32_Process -Filter \
            \"Name='curl.exe' AND ParentProcessId=$parent\" | \
            Where-Object { $_.ExecutablePath -and $_.CommandLine }); \
          if ($found) { foreach ($p in $found) { \
            [Console]::Out.WriteLine($p.ExecutablePath + ' | ' + $p.CommandLine) }; exit }; \
          Start-Sleep -Milliseconds 50 }";
    let mut watcher = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(watcher.stdout.take().unwrap()).lines();
    assert_eq!(lines.next().unwrap().unwrap(), "ready");

    let folder = Folder::new();
    let vars = [(TOKEN_VAR, TOKEN), (CHAT_VAR, CHAT)];
    let program = std::env::current_exe().unwrap();
    let sending = helper(&program, &service.port.to_string(), &folder, &vars)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(watcher.stdin.take().unwrap(), "{}", sending.id()).unwrap();
    let text = printed(&sending.wait_with_output().unwrap());
    assert!(text.contains("time limit"), "{text}");

    let seen: Vec<String> = lines.map_while(Result::ok).collect();
    let _ = watcher.wait();
    assert!(!seen.is_empty(), "no command line of curl.exe was seen");
    for line in seen {
        assert!(
            line.to_lowercase().contains(r"\system32\curl.exe | "),
            "{line}"
        );
        assert!(line.contains(" -q "), "{line}");
        assert_no_secret("command line", &line);
        assert!(!line.contains("127.0.0.1"), "{line}");
    }
}

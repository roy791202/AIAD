use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use super::*;

type Answer = Result<&'static str, PortError>;

/// A drive that answers only when the test says so.
#[derive(Default)]
struct Drive {
    answers: Mutex<Vec<Answer>>,
    given: Condvar,
    calls: AtomicUsize,
}

impl Drive {
    fn gives(&self, answer: Answer) {
        self.answers.lock().unwrap().push(answer);
        self.given.notify_one();
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn wait_for_calls(&self, count: usize) {
        let begun = Instant::now();
        while self.calls() < count {
            assert!(begun.elapsed() < Duration::from_secs(20), "no call {count}");
            thread::yield_now();
        }
    }
}

impl FolderIdentityPort for Drive {
    fn folder_identity(&self, path: &str) -> Result<String, PortError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let answers = self.answers.lock().unwrap();
        let mut answers = self.given.wait_while(answers, |a| a.is_empty()).unwrap();
        let answer = answers.remove(0);
        drop(answers);
        assert_ne!(path, "panic");
        answer.map(String::from)
    }
}

fn checks(limit: u64) -> (Arc<Drive>, Arc<FolderChecks>) {
    let drive = Arc::new(Drive::default());
    let limit = Duration::from_millis(limit);
    let checks = FolderChecks::with_limit(drive.clone(), limit);
    (drive, Arc::new(checks))
}

#[test]
fn the_limit_is_five_seconds() {
    let drive = Arc::new(Drive::default());
    assert_eq!(FolderChecks::new(drive).limit, Duration::from_secs(5));
}

#[test]
fn what_the_drive_says_is_passed_on() {
    let (drive, checks) = checks(20_000);
    for (answer, found) in [
        (Ok("one"), Ok("one".to_string())),
        (
            Err(PortError::NotFound("p".into())),
            Err("找不到專案資料夾"),
        ),
        (
            Err(PortError::PermissionDenied("p".into())),
            Err("無法確認專案資料夾"),
        ),
        (Ok("two"), Ok("two".to_string())),
    ] {
        drive.gives(answer);
        assert_eq!(checks.ask("p"), found);
    }
    drive.gives(Ok("one"));
    assert_eq!(checks.ask("panic"), Err("無法確認專案資料夾"));
    drive.gives(Ok("one"));
    assert_eq!(
        checks.ask("panic"),
        Err("無法確認專案資料夾"),
        "it can be asked again"
    );
}

#[test]
fn a_drive_that_does_not_answer_has_one_call_for_a_path() {
    let (drive, checks) = checks(1_000);
    let begun = Instant::now();
    assert_eq!(checks.ask("p"), Err("專案資料夾太久沒有回應"));
    assert!(begun.elapsed() >= Duration::from_secs(1));
    assert!(begun.elapsed() < Duration::from_secs(20));
    // All the others know it at once.
    let begun = Instant::now();
    for _ in 0..50 {
        assert_eq!(checks.ask("p"), Err("專案資料夾太久沒有回應"));
    }
    assert!(
        begun.elapsed() < Duration::from_secs(20),
        "{:?}",
        begun.elapsed()
    );
    assert_eq!(drive.calls(), 1);
    assert_eq!(
        checks.ask("q"),
        Err("專案資料夾太久沒有回應"),
        "another path"
    );
    assert_eq!(drive.calls(), 2);
    // The late answers are for nobody.
    drive.gives(Ok("late"));
    drive.gives(Ok("late"));
    let begun = Instant::now();
    while !checks.calls.since.lock().unwrap().is_empty() {
        assert!(begun.elapsed() < Duration::from_secs(20), "still waiting");
        thread::yield_now();
    }
    drive.gives(Ok("now"));
    assert_eq!(checks.ask("p"), Ok("now".into()));
}

#[test]
fn who_asks_while_a_call_is_on_its_way_gets_an_answer_of_his_own() {
    let (drive, checks) = checks(20_000);
    let ask = || {
        let checks = checks.clone();
        thread::spawn(move || checks.ask("p"))
    };
    let first = ask();
    drive.wait_for_calls(1);
    let second = ask();
    thread::sleep(Duration::from_millis(100));
    assert_eq!(drive.calls(), 1, "it waits");
    drive.gives(Ok("before"));
    assert_eq!(first.join().unwrap(), Ok("before".into()));
    drive.gives(Ok("after"));
    assert_eq!(second.join().unwrap(), Ok("after".into()));
    assert_eq!(drive.calls(), 2);
}

#[test]
fn many_that_wait_are_not_kept_longer_than_the_limit() {
    let (drive, checks) = checks(500);
    let begun = Instant::now();
    let all: Vec<_> = (0..20)
        .map(|_| {
            let checks = checks.clone();
            thread::spawn(move || checks.ask("p"))
        })
        .collect();
    for one in all {
        assert_eq!(one.join().unwrap(), Err("專案資料夾太久沒有回應"));
    }
    assert!(
        begun.elapsed() < Duration::from_secs(5),
        "{:?}",
        begun.elapsed()
    );
    assert_eq!(drive.calls(), 1);
}

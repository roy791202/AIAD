//! Turning merging on and off, and for which repositories, from the policy file to the
//! executor. Recorded answers and fakes only: nothing here connects anywhere, merges anything
//! or turns anything on.
#[path = "../../authority/tests/support/mod.rs"]
mod support;

use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::command_fake::CommandAnswer;
use eluslot_authority::adapters::idempotency_mem::InMemoryIdempotencyStore;
use eluslot_authority::adapters::identity_mock::MockIdentity;
use eluslot_authority::adapters::merge_fake::{FakeMergeExecutor, MergeAnswer};
use eluslot_authority::adapters::platform_fake::FakePlatformStatus;
use eluslot_authority::adapters::registry_mem::InMemoryRegistry;
use eluslot_authority::adapters::seam::{CommandOutput, CommandRunner, Secret};
use eluslot_authority::adapters::secret_fake::FakeSecretSource;
use eluslot_authority::app::evaluate::EvaluatePorts;
use eluslot_authority::app::execute::{execute, ExecutePorts};
use eluslot_authority::app::reconcile::{reconcile, ReconcilePorts};
use eluslot_authority::core::contracts::*;
use eluslot_authority::ports::*;
use eluslot_authority_runner::local_stop::LocalStop;
use eluslot_authority_runner::policy::{RunningPolicy, RunningProgram};
use eluslot_authority_runner::request_log::RequestLog;
use eluslot_authority_runner::trusted_file::TrustedFile;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use support::{qualified_merge_snapshot, HEAD};

const COMMIT: &str = "abcdefabcdefabcdefabcdefabcdefabcdefabcd";
const FILE: &str = "apps/sgenaxis-desktop/crates/authority/settings/merge_policy.json";
const REPOSITORY: &str = "example/repo";
/// The one that the policy file itself is in.
const OURS: &str = "roy791202/AIAD";
const NOW: &str = "2026-12-15T12:00:00Z";

// --- The policy file -------------------------------------------------------------------------

/// A file that lists these repositories, each with its mode.
fn listing(repositories: &[(&str, &str)]) -> Value {
    let entry = |(name, mode): &(&str, &str)| {
        json!({
            "name": name, "mode": mode, "max_merges_per_day": 10,
            "evidence_sources": {
                "ci": [], "ci_confirmation": [], "security": [], "security_confirmation": [],
                "post_merge": [], "acceptance": [], "review": [],
            },
        })
    };
    let entries: Vec<Value> = repositories.iter().map(entry).collect();
    json!({ "version": 1, "repositories": entries, "protected_paths": ["docs/rules/"] })
}

fn with_mode(mode: &str) -> String {
    listing(&[(REPOSITORY, mode)]).to_string()
}

/// As it is in this repository.
fn delivered() -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..");
    fs::read_to_string(root.join(FILE)).unwrap()
}

// --- The platform ----------------------------------------------------------------------------

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for part in bytes.chunks(3) {
        let at = |i: usize| u32::from(*part.get(i).unwrap_or(&0));
        let bits = at(0) << 16 | at(1) << 8 | at(2);
        for i in 0..4 {
            let letter = LETTERS[(bits >> (18 - 6 * i) & 63) as usize];
            out.push(if i <= part.len() { letter as char } else { '=' });
        }
    }
    out
}

/// GitHub, with one version of the policy file on `main` and another one everywhere else: in
/// the pull request, and in the repository to merge into.
struct Site {
    /// `None` if it cannot be read.
    trusted: Mutex<Option<String>>,
    elsewhere: String,
    asked: Mutex<Vec<String>>,
}

impl Site {
    fn new(trusted: &str) -> Self {
        Self {
            trusted: Mutex::new(Some(trusted.to_owned())),
            elsewhere: listing(&[(REPOSITORY, "on"), (OURS, "on")]).to_string(),
            asked: Mutex::default(),
        }
    }

    /// What is on `main` from now on.
    fn set(&self, trusted: Option<&str>) {
        *self.trusted.lock().unwrap() = trusted.map(str::to_owned);
    }
}

fn path_of_main() -> String {
    format!("repos/{OURS}/git/ref/heads/main")
}

fn path_of_file() -> String {
    format!("repos/{OURS}/contents/{FILE}?ref={COMMIT}")
}

impl CommandRunner for Site {
    fn run(&self, _: &str, args: &[&str], _: Option<&Secret>) -> CommandAnswer {
        let path = args[args.len() - 1];
        self.asked.lock().unwrap().push(path.to_owned());
        let answer = if path == path_of_main() {
            json!({ "ref": "refs/heads/main", "object": { "type": "commit", "sha": COMMIT } })
        } else {
            let text = if path == path_of_file() {
                let trusted = self.trusted.lock().unwrap().clone();
                trusted.ok_or_else(|| PortError::Unavailable("not there".into()))?
            } else {
                self.elsewhere.clone()
            };
            json!({
                "type": "file", "path": FILE, "encoding": "base64", "size": text.len(),
                "content": base64(text.as_bytes()),
                "url": format!("https://api.github.com/{path}"),
            })
        };
        Ok(CommandOutput {
            exit_code: Some(0),
            stdout: answer.to_string(),
            stderr: String::new(),
        })
    }
}

// --- The program -----------------------------------------------------------------------------

/// Does something after the first event: by then the request was let through, and it is
/// neither stored nor sent yet.
#[derive(Default)]
struct Audit<'a> {
    events: usize,
    after_first: Option<&'a dyn Fn()>,
}

impl AuditStorePort for Audit<'_> {
    fn next_decision_id(&mut self) -> Result<String, PortError> {
        Ok(format!("decision-{}", self.events + 1))
    }
    fn append(&mut self, _: &AuditEvent) -> Result<(), PortError> {
        self.events += 1;
        if let (1, Some(then)) = (self.events, self.after_first) {
            then();
        }
        Ok(())
    }
}

/// One running program; what it reads may change while it goes on running.
struct Program<'a> {
    site: Arc<Site>,
    folder: PathBuf,
    log: RequestLog<'a>,
    clock: &'a FixedClock,
    operations: InMemoryIdempotencyStore,
    merge: FakeMergeExecutor,
    platform: PlatformStatus,
    /// The policy file that the grant is for.
    granted_for: String,
}

enum How<'a> {
    Send(Option<&'a dyn Fn()>),
    /// Someone says that it was allowed, and has it carried out.
    Told,
    Reconcile,
}

impl<'a> Program<'a> {
    fn start(name: &str, policy: &str, clock: &'a FixedClock) -> Self {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("authority_runner_enable")
            .join(name);
        if folder.exists() {
            fs::remove_dir_all(&folder).unwrap();
        }
        fs::create_dir_all(&folder).unwrap();
        Self {
            site: Arc::new(Site::new(policy)),
            log: RequestLog::create(folder.join("requests.jsonl"), clock).unwrap(),
            folder,
            clock,
            operations: InMemoryIdempotencyStore::default(),
            merge: FakeMergeExecutor::new(HEAD),
            platform: qualified_merge_snapshot().platform.unwrap(),
            granted_for: policy.to_owned(),
        }
    }

    fn stop(&self) -> PathBuf {
        self.folder.join("STOP")
    }

    fn stored(&self) -> usize {
        let text = fs::read_to_string(self.folder.join("requests.jsonl")).unwrap();
        text.lines().count() - 1
    }

    fn run(
        &mut self,
        request: &AuthorityRequest,
        how: How<'_>,
    ) -> Result<ExecutorOutcome, Refusal> {
        let sample = qualified_merge_snapshot();
        let secrets = FakeSecretSource::with_secret("github_pat_FAKE_TEST");
        let running = RunningProgram(&self.log);
        let stop = || LocalStop::new(self.folder.join("STOP"));
        let policy = RunningPolicy::new(TrustedFile::new(&*self.site, &secrets), stop(), &running);
        let mut grant = sample.grant.unwrap();
        grant.resource = request.resource.clone();
        let approved = Site::new(&self.granted_for);
        let approved = RunningPolicy::new(TrustedFile::new(&approved, &secrets), stop(), &running);
        let status = approved.policy(request).unwrap();
        grant.policy_digest = status.policy_digest;
        grant.loop_fingerprint = status.loop_fingerprint;
        let identity = || {
            MockIdentity::default()
                .with_issuer("owner")
                .with_approval("owner", "approval-1")
        };
        let mut registry = InMemoryRegistry::new(Arc::new(identity()));
        // What is not the name of a repository gets no grant; it is refused as not listed all
        // the same.
        let _ = registry.register_verified(grant);
        let mut audit = Audit::default();
        if let How::Send(then) = how {
            audit.after_first = then;
        }
        let evidence = EvaluatePorts {
            registry: &registry,
            identity: &identity(),
            certification: &FakeCertification::new(sample.certification.unwrap()),
            clock: self.clock,
            policy: &policy,
            platform: &FakePlatformStatus::new(self.platform.clone()),
            audit: &mut audit,
        };
        if let How::Reconcile = how {
            let mut ports = ReconcilePorts {
                evidence,
                idempotency: &mut self.operations,
            };
            return reconcile(&mut ports, request);
        }
        let mut ports = ExecutePorts {
            evidence,
            idempotency: &mut self.operations,
            merge: &mut self.merge,
            publish: None,
        };
        if let How::Told = how {
            let told = Decision::Allowed(Rationale {
                reason: "says who".into(),
                evidence_refs: vec!["nothing".into()],
            });
            return execute(&mut ports, request, &told);
        }
        self.log.send(&mut ports, request)
    }

    fn send(&mut self, request: &AuthorityRequest) -> Result<ExecutorOutcome, Refusal> {
        self.run(request, How::Send(None))
    }

    /// It is handed to the executor. The platform shows no merge yet, so nothing is settled.
    fn assert_sent(&mut self, request: &AuthorityRequest, case: &str) {
        let before = self.merge.calls().len();
        let result = self.send(request);
        assert_eq!(result, Ok(ExecutorOutcome::Reconcile), "{case}");
        assert_eq!(self.merge.calls().len(), before + 1, "{case}");
    }

    /// Whichever way it is asked for, it is denied, and nothing is merged or stored.
    fn assert_denied(&mut self, request: &AuthorityRequest, why: &str, case: &str) {
        let before = (
            self.merge.calls().len(),
            self.stored(),
            self.operations.in_flight(),
        );
        for how in [How::Send(None), How::Told] {
            let result = self.run(request, how);
            let Err(Refusal::Denied(found)) = &result else {
                panic!("{case}: {result:?}");
            };
            let is_why =
                found.reason.contains(why) || found.evidence_refs.iter().any(|r| r.contains(why));
            assert!(is_why, "{case}: {found:?}");
        }
        let after = (
            self.merge.calls().len(),
            self.stored(),
            self.operations.in_flight(),
        );
        assert_eq!(after, before, "{case}");
    }
}

fn pull(repository: &str, number: u64) -> AuthorityRequest {
    AuthorityRequest {
        resource: repository.into(),
        pr_number: Some(number),
        ..qualified_merge_snapshot().request
    }
}

const OFF: &str = "dispatch is disabled";
const UNKNOWN: &str = "missing:policy";

// --- 08-1: off -------------------------------------------------------------------------------

#[test]
fn s_p3_08_1_flag_off_no_merge() {
    let clock = FixedClock::new(NOW);
    for mode in ["off", "observe"] {
        // The grant is for just this file, and all other evidence is in order.
        let mut program = Program::start("off", &with_mode(mode), &clock);
        program.assert_denied(&pull(REPOSITORY, 1), OFF, mode);
    }
    // The other side: only the mode is another one.
    let mut program = Program::start("off", &with_mode("on"), &clock);
    program.assert_sent(&pull(REPOSITORY, 1), "on");
}

/// The file of this repository lets nobody through.
#[test]
fn s_p3_08_1_off_as_delivered() {
    let clock = FixedClock::new(NOW);
    let mut program = Program::start("delivered", &delivered(), &clock);
    for repository in [REPOSITORY, OURS, "owner/test-repo"] {
        program.assert_denied(&pull(repository, 1), OFF, repository);
    }
}

/// What cannot be read, or is not complete, is off.
#[test]
fn s_p3_08_1_unclear_is_off() {
    let clock = FixedClock::new(NOW);
    let good = with_mode("on");
    let mut without_mode = listing(&[(REPOSITORY, "on")]);
    let entry = without_mode["repositories"][0].as_object_mut().unwrap();
    entry.remove("mode").unwrap();
    let mut without_list = listing(&[(REPOSITORY, "on")]);
    without_list.as_object_mut().unwrap().remove("repositories");
    for (case, file) in [
        ("cannot be read", None),
        ("empty", Some(String::new())),
        ("cut off", Some(good[..good.len() - 1].to_owned())),
        ("no mode", Some(without_mode.to_string())),
        ("no list", Some(without_list.to_string())),
        ("another word", Some(with_mode("ON"))),
        ("another type", Some(good.replace("\"on\"", "true"))),
        (
            "twice",
            Some(good.replace("\"mode\":", "\"mode\":\"on\",\"mode\":")),
        ),
    ] {
        assert_ne!(file.as_deref(), Some(&*good), "{case}");
        let mut program = Program::start("unclear", &good, &clock);
        program.assert_sent(&pull(REPOSITORY, 1), case);
        // The last good one does not live on.
        program.site.set(file.as_deref());
        program.assert_denied(&pull(REPOSITORY, 2), UNKNOWN, case);
        program.site.set(Some(&good));
        program.assert_sent(&pull(REPOSITORY, 2), case);
    }
}

// --- 08-2: turning it on ---------------------------------------------------------------------

/// The change that turns it on is one that a person has to merge, even where merging is on
/// for the repository that the file is in. What the health of the program has to be like is
/// not decided here.
#[test]
fn s_p3_08_2_turning_on_takes_a_person() {
    let clock = FixedClock::new(NOW);
    let mut program = Program::start("on", &listing(&[(OURS, "on")]).to_string(), &clock);
    let changed = |path: &str| Some(vec!["docs/notes.md".to_owned(), path.to_owned()]);
    for path in [
        FILE,
        "apps/sgenaxis-desktop/crates/authority/settings/another.json",
        "apps/sgenaxis-desktop/crates/authority/src/core/evaluator.rs",
    ] {
        program.platform.diff_paths = changed(path);
        program.assert_denied(&pull(OURS, 1), "protected path", path);
    }
    program.platform.diff_paths = changed("apps/shop/src/lib.rs");
    program.assert_sent(&pull(OURS, 1), "another file");
}

/// A grant from before does not come to life when it is turned on: it is for one version of
/// the file.
#[test]
fn s_p3_08_2_turning_on_takes_a_new_grant() {
    let clock = FixedClock::new(NOW);
    let mut program = Program::start("grant", &with_mode("off"), &clock);
    program.site.set(Some(&with_mode("on")));
    let result = program.send(&pull(REPOSITORY, 1));
    assert!(matches!(result, Err(Refusal::Blocked(_))), "{result:?}");
    assert_eq!((program.merge.calls().len(), program.stored()), (0, 0));
    program.granted_for = with_mode("on");
    program.assert_sent(&pull(REPOSITORY, 1), "a new grant");
}

// --- 08-3: turning it off --------------------------------------------------------------------

/// The program goes on running, and nothing of it is changed.
#[test]
fn s_p3_08_3_flag_off_stops_now() {
    let clock = FixedClock::new(NOW);
    let on = with_mode("on");
    let mut program = Program::start("now", &on, &clock);
    program.assert_sent(&pull(REPOSITORY, 1), "before");

    for file in [
        with_mode("off"),
        with_mode("observe"),
        listing(&[]).to_string(),
    ] {
        program.site.set(Some(&file));
        program.granted_for = on.clone();
        let result = program.send(&pull(REPOSITORY, 2));
        assert!(result.is_err(), "{file}: {result:?}");
        assert_eq!((program.merge.calls().len(), program.stored()), (1, 1));
        // Even with a grant for the new file.
        program.granted_for = file.clone();
        program.assert_denied(&pull(REPOSITORY, 2), OFF, &file);
    }
    program.site.set(Some(&on));
    program.granted_for = on;
    fs::write(program.stop(), "").unwrap();
    program.assert_denied(&pull(REPOSITORY, 2), OFF, "stop");
    fs::remove_file(program.stop()).unwrap();
    program.assert_sent(&pull(REPOSITORY, 2), "after");
}

/// Let through already, but not sent yet.
#[test]
fn s_p3_08_3_off_before_it_is_sent() {
    let clock = FixedClock::new(NOW);
    for case in ["stop", "off", "not listed", "unreadable"] {
        let mut program = Program::start("before", &with_mode("on"), &clock);
        let (stop, site) = (program.stop(), Arc::clone(&program.site));
        let meanwhile = || match case {
            "stop" => fs::write(&stop, "").unwrap(),
            "off" => site.set(Some(&with_mode("off"))),
            "not listed" => site.set(Some(&listing(&[]).to_string())),
            _ => site.set(None),
        };
        let result = program.run(&pull(REPOSITORY, 1), How::Send(Some(&meanwhile)));
        assert!(result.is_err(), "{case}: {result:?}");
        assert!(program.merge.calls().is_empty(), "{case}");
        // It was let through, so it is stored and counts.
        assert_eq!(program.stored(), 1, "{case}");
        assert_eq!(program.operations.in_flight(), Ok(Vec::new()), "{case}");
    }
}

/// What is on its way cannot be called back. It is followed up all the same, and not sent
/// once more.
#[test]
fn s_p3_08_3_what_was_sent_is_settled() {
    let clock = FixedClock::new(NOW);
    for by_stop in [false, true] {
        let mut program = Program::start("sent", &with_mode("on"), &clock);
        program.merge.set_answer(MergeAnswer::UnavailableMerged);
        let request = pull(REPOSITORY, 1);
        program.assert_sent(&request, "sent");
        if by_stop {
            fs::write(program.stop(), "").unwrap();
        } else {
            program.site.set(Some(&with_mode("off")));
        }
        program.platform.post_merge = GateState::Passed;
        program.platform.remote = RemoteState::Applied {
            result_ref: COMMIT.into(),
            target: "develop".into(),
            external_operation_id: "merge-1".into(),
        };
        let settled = program.run(&request, How::Reconcile);
        assert_eq!(settled, Ok(ExecutorOutcome::CompleteAndTrigger));
        assert_eq!(program.operations.in_flight(), Ok(Vec::new()));
        for how in [How::Send(None), How::Told] {
            let _ = program.run(&request, how);
            assert_eq!(program.merge.calls().len(), 1, "{by_stop}");
        }
    }
}

// --- 08-6: which repositories ----------------------------------------------------------------

#[test]
fn s_p3_08_6_nonallowlisted_target_refused() {
    let clock = FixedClock::new(NOW);
    let mut program = Program::start("listed", &with_mode("on"), &clock);
    for repository in [
        OURS,
        "example/other",
        "other/repo",
        "example/repo2",
        "example/rep",
        "Example/repo",
        "example/repo/",
        "example/repo.git",
        " example/repo",
        "https://github.com/example/repo",
        "example/*",
        "",
    ] {
        program.assert_denied(&pull(repository, 1), OFF, repository);
    }
    program.assert_sent(&pull(REPOSITORY, 1), REPOSITORY);
}

/// The pull request, and the repository to merge into, have a file that lists both. Nobody
/// looks at it.
#[test]
fn s_p3_08_6_only_the_trusted_list_counts() {
    let clock = FixedClock::new(NOW);
    for trusted in [delivered(), with_mode("off")] {
        let mut program = Program::start("trusted", &trusted, &clock);
        for repository in [REPOSITORY, OURS] {
            program.assert_denied(&pull(repository, 1), OFF, repository);
        }
        let asked = program.site.asked.lock().unwrap().clone();
        assert!(!asked.is_empty());
        for path in asked {
            assert!(path == path_of_main() || path == path_of_file(), "{path}");
        }
    }
}

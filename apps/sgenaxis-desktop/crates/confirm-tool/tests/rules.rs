//! Each rule of 09-open-decisions.md, section 2: it holds, it does not, it cannot be told.
//! Recorded answers only.
#[path = "support/site.rs"]
mod site;

use serde_json::{json, Value};
use site::*;

const HOLDS: &str = "holds          ";
const NOT: &str = "does not hold  ";
const UNCLEAR: &str = "cannot tell    ";

const OPEN: &str = "1: the pull request is open";
const TARGET: &str = "2: the target branch of the pull request was never changed";
const HISTORY: &str = "3: the history of the target branch was never rewritten";
const OURS: &str = "ci: 2: each run is of this head, and of a branch with no other pull request";
const LISTED: &str = "3: the workflows refer only to files in the approved folders";
const UNTOUCHED: &str = "3: the pull request changes nothing in these folders";
const AS_MAIN: &str = "3: these folders are the same in the head, the target branch and main";
const SINCE: &str = "3: no commit on the target branch touched them since the head left it";
const LOADED: &str = "3: what lies in the root, where programs look by themselves, is that of main";
const PASSED: &str = "ci: 4: every required check has ended with success";
const SAME: &str = "5: nothing changed while it was read";
const NAMED: &str = "ci: the policy file names the checks and the confirmation";
const FITS: &str = "ci: what would be written is not too long";
const BUILT: &str = "the tool was built of a known commit";

/// What the record says about the rule.
fn said(ran: &Ran, rule: &str) -> String {
    let out = &ran.ended.out;
    let found = out.lines().find_map(|line| line.strip_suffix(rule));
    found
        .unwrap_or_else(|| panic!("{rule}: {out}{}", ran.ended.err))
        .to_owned()
}

/// Only this rule is not shown to hold, and no success would be written.
fn assert_only(site: &Site, rule: &str, state: &str, case: &str) -> Ran {
    let ran = site.check();
    assert_eq!(said(&ran, rule), state, "{case}\n{}", ran.ended.out);
    let out = &ran.ended.out;
    let others = |line: &&str| line.starts_with("does not hold") || line.starts_with("cannot tell");
    // What cannot be read for the one rule about files cannot be for the last one either.
    let is_about_files = [UNTOUCHED, AS_MAIN, SINCE].contains(&rule) && state == UNCLEAR;
    let others = out.lines().filter(others);
    let others: Vec<&str> = others
        .filter(|line| !is_about_files || !line.ends_with(LOADED))
        .collect();
    assert_eq!(others.len(), 1, "{case}\n{out}");
    assert_eq!(ran.ended.code, 1, "{case}");
    let gate = rule.starts_with("ci: ");
    let written = if state == NOT {
        "failure to confirmed/ci: v1"
    } else {
        "nothing"
    };
    assert!(
        out.contains(&format!("\nci: would write {written}")),
        "{case}\n{out}"
    );
    let other = if gate {
        "success"
    } else {
        written.split(' ').next().unwrap()
    };
    assert!(
        out.contains(&format!("\nsecurity: would write {other}")),
        "{case}\n{out}"
    );
    ran
}

type Change<'c> = (&'c str, &'c dyn Fn(&mut Site));

fn cases(rule: &str, state: &str, changes: &[Change<'_>]) {
    for (case, change) in changes {
        let mut site = Site::good();
        change(&mut site);
        assert_only(&site, rule, state, case);
    }
}

// --- 01-30: everything holds ---------------------------------------------------------------

#[test]
fn s_p3_01_30_checks_only_by_default() {
    let site = Site::good();
    let ran = site.check();
    let expected = format!(
        "check of a confirmation (nothing was written)
tool: {TOOL}
time: 2026-12-15T00:00:00Z
repository: example/repo
pull request: 7
head: {HEAD}
target branch: main
runs of ci: 11 attempt 1
runs of security: 12 attempt 1

holds          {BUILT}
holds          {OPEN}
holds          {TARGET}
holds          {HISTORY}
holds          {NAMED}
holds          {OURS}
holds          {PASSED}
holds          {FITS}
holds          {}
holds          {}
holds          {}
holds          {}
holds          {LISTED}
holds          {UNTOUCHED}
holds          {AS_MAIN}
holds          {SINCE}
holds          {LOADED}
holds          {SAME}

ci: would write success to confirmed/ci: v1 pr=7 base=main runs=11.1
security: would write success to confirmed/security: v1 pr=7 base=main runs=12.1
write: not asked for
",
        NAMED.replace("ci:", "security:"),
        OURS.replace("ci:", "security:"),
        PASSED.replace("ci:", "security:"),
        FITS.replace("ci:", "security:"),
    );
    assert_eq!(ran.ended.out, expected);
    assert_eq!((ran.ended.code, &*ran.ended.err), (0, ""));
    // Nothing else is asked of the platform, and each of these is a read.
    assert!(ran.paths.len() > 20 && ran.paths.iter().all(|path| path.starts_with("repos/")));
}

/// Shared with the engine, which compares the text as a whole.
#[test]
fn s_p3_01_29_written_as_the_engine_expects() {
    let samples = include_str!("../../authority/tests/samples/confirmations.json");
    let samples: Value = serde_json::from_str(samples).unwrap();
    for sample in samples["good"].as_array().unwrap() {
        let (number, base) = (&sample["pr"], sample["base"].as_str().unwrap());
        let runs: Vec<(u64, u64)> = serde_json::from_value(sample["runs"].clone()).unwrap();
        let mut site = Site::good();
        let pull = site.pull().clone();
        let mut pull = pull;
        pull["number"] = number.clone();
        pull["base"]["ref"] = json!(base);
        let path = format!("{REPO}/pulls/{number}");
        site.answers.insert(path, pull.clone());
        *site.at(&branch_path("work")) = json!([pull]);
        let moved: Vec<(String, Value)> = site
            .answers
            .iter()
            .filter(|(path, _)| path.contains("/7/"))
            .map(|(path, answer)| (path.replace("/7/", &format!("/{number}/")), answer.clone()))
            .collect();
        site.answers.extend(moved);
        for kind in ["force_push", "branch_deletion"] {
            site.answers.insert(activity_path(base, kind), json!([]));
        }
        site.set_head(base, NOW);
        // All of them for one gate, each of another workflow.
        let mut policy = policy();
        let mut of_runs = Vec::new();
        let mut checks = Vec::new();
        for (id, attempt) in &runs {
            let file = format!(".github/workflows/w{id}.yml");
            checks.push(json!({ "check": "tests", "workflow": file, "event": "pull_request" }));
            let mut run = run_of(*id, &file);
            run["run_attempt"] = json!(attempt);
            of_runs.push(run);
            let mut job = job_of(*id, "tests");
            job["run_attempt"] = json!(attempt);
            let jobs = json!({ "total_count": 1, "jobs": [job] });
            site.answers.insert(jobs_path(*id), jobs);
            site.set_workflow(&file, WORKFLOW);
        }
        checks.reverse();
        let sources = &mut policy["repositories"][0]["evidence_sources"];
        sources["ci"] = json!(checks);
        sources["security"] = json!(checks);
        site.set_policy(&policy);
        let count = of_runs.len();
        *site.at(&runs_path()) = json!({ "total_count": count, "workflow_runs": of_runs });
        let mut args = site.args();
        args[3] = number.to_string().into();
        let ran = site.check_with(&args, TOKEN.as_bytes());
        let expected = sample["text"].as_str().unwrap();
        let line = format!("\nci: would write success to confirmed/ci: {expected}\n");
        assert!(ran.ended.out.contains(&line), "{}", ran.ended.out);
    }
}

#[test]
fn s_p3_01_29_too_long_is_not_cut() {
    for (length, state) in [(104, HOLDS), (105, UNCLEAR)] {
        let mut site = Site::good();
        // "v1 pr=7 base= runs=11.1" and "12.1" are 23 characters, the name fills up the rest.
        let base = "b".repeat(length + 13);
        site.pull()["base"]["ref"] = json!(base);
        for kind in ["force_push", "branch_deletion"] {
            site.answers.insert(activity_path(&base, kind), json!([]));
        }
        site.set_head(&base, NOW);
        let ran = site.check();
        assert_eq!(said(&ran, FITS), state, "{length}");
        let is_written = ran.ended.out.contains("ci: would write success");
        assert_eq!(is_written, state == HOLDS, "{}", ran.ended.out);
    }
}

// --- What is asked, and with which credential ------------------------------------------------

#[test]
fn s_p3_01_30_nothing_else_can_be_asked_for() {
    let site = Site::good();
    let good = site.args();
    let mut wrong: Vec<Vec<std::ffi::OsString>> = vec![vec![], good[..4].to_vec()];
    for more in [
        "--apply",
        "--write",
        "--confirm",
        "--yes",
        "--force",
        "-w",
        "write",
        "",
        "--help",
        TOKEN,
    ] {
        let mut args = good.clone();
        args.push(more.into());
        wrong.push(args.clone());
        args.push("true".into());
        wrong.push(args);
    }
    for (at, value) in [
        (0, "--Repository"),
        (1, "example"),
        (1, "example/repo/x"),
        (1, "example/re po"),
        (1, "https://github.com/example/repo"),
        (3, "0"),
        (3, "07"),
        (3, "-7"),
        (3, "7 "),
        (5, "work"),
        (5, ""),
    ] {
        let mut args = good.clone();
        args[at] = value.into();
        wrong.push(args);
    }
    for at in [0, 2, 4] {
        let mut twice = good.clone();
        twice.extend(good[at..at + 2].to_vec());
        wrong.push(twice);
    }
    for args in wrong {
        let ran = site.check_with(&args, TOKEN.as_bytes());
        assert_eq!((ran.ended.code, &*ran.ended.out), (2, ""), "{args:?}");
        assert!(ran
            .ended
            .err
            .starts_with("nothing was checked: expected: --repository"));
        assert!(ran.paths.is_empty(), "{args:?}");
    }
}

#[test]
fn s_p3_01_30_credential_only_once_from_the_input() {
    let site = Site::good();
    let long = format!("ghs_{}", "a".repeat(4092));
    let with = |end: &str| format!("{TOKEN}{end}").into_bytes();
    for input in [with(""), with("\n"), with("\r\n")] {
        assert_eq!(site.check_with(&site.args(), &input).ended.code, 0);
    }
    for input in [
        vec![],
        b"\n".to_vec(),
        with("\n\n"),
        with(" "),
        with("\nmore"),
        format!(" {TOKEN}").into_bytes(),
        // Of a person, or not a token at all.
        TOKEN.replace("ghs_", "ghp_").into_bytes(),
        TOKEN.replace("ghs_", "github_pat_").into_bytes(),
        b"-----BEGIN RSA PRIVATE KEY-----".to_vec(),
        TOKEN.as_bytes()[..39].to_vec(),
        format!("{long}a").into_bytes(),
        [TOKEN.as_bytes(), &[0xff]].concat(),
    ] {
        let ran = site.check_with(&site.args(), &input);
        let expected = "nothing was checked: no usable credential came on the standard input\n";
        assert_eq!((ran.ended.code, &*ran.ended.err), (2, expected));
        assert!(ran.paths.is_empty());
    }
}

/// What cannot be read at all is not a check, and does not look like one.
#[test]
fn s_p3_01_30_without_the_basics_nothing_is_checked() {
    let policy_file = Site::good()
        .answers
        .into_keys()
        .find(|p| p.contains("merge_policy"));
    for (case, why) in [
        (policy_file.unwrap(), "the policy file cannot be read"),
        (format!("{REPO}/pulls/7"), "the pull request cannot be read"),
    ] {
        let mut site = Site::good();
        *site.at(&case) = Value::Null;
        let ran = site.check();
        let expected = format!("nothing was checked: {why}\n");
        assert_eq!((ran.ended.code, ran.ended.err), (2, expected));
    }
    for (change, why) in [
        (("/version", json!(3)), "the policy file is not valid"),
        (
            ("/repositories", json!([])),
            "the policy file does not list the repository",
        ),
        (
            ("/repositories/0/name", json!("Example/repo")),
            "the policy file does not list the repository",
        ),
    ] {
        let mut site = Site::good();
        let mut policy = policy();
        *policy.pointer_mut(change.0).unwrap() = change.1;
        site.set_policy(&policy);
        let ran = site.check();
        let expected = format!("nothing was checked: {why}\n");
        assert_eq!((ran.ended.code, ran.ended.err), (2, expected));
    }
    for (at, value) in [
        ("/number", json!(8)),
        ("/base/repo/full_name", json!("example/other")),
        ("/base/ref", json!("a b")),
        ("/head/sha", json!("main")),
    ] {
        let mut site = Site::good();
        *site.pull().pointer_mut(at).unwrap() = value;
        assert_eq!(site.check().ended.code, 2, "{at}");
    }
}

#[test]
fn s_p3_01_29_a_tool_of_an_unknown_commit_shows_nothing() {
    for built_of in ["", "main", &TOOL[..39]] {
        let mut site = Site::good();
        site.built_of = built_of.into();
        let ran = assert_only(&site, BUILT, UNCLEAR, built_of);
        assert!(ran.ended.out.contains("tool: of an unknown commit\n"));
    }
}

// --- Step 1 and 2 ------------------------------------------------------------------------------

#[test]
fn s_p3_01_29_pull_request_is_open() {
    cases(
        OPEN,
        NOT,
        &[
            ("closed", &|s| s.pull()["state"] = json!("closed")),
            ("merged", &|s| s.pull()["merged"] = json!(true)),
        ],
    );
}

#[test]
fn s_p3_01_29_target_was_never_changed() {
    for list in ["events", "timeline"] {
        let path = list_of(&format!("issues/7/{list}"));
        for event in [
            "base_ref_changed",
            "automatic_base_change_succeeded",
            "automatic_base_change_failed",
            "base_ref_force_pushed",
            "base_ref_deleted",
        ] {
            let mut site = Site::good();
            let entry = json!({ "id": 2, "event": event });
            site.at(&path).as_array_mut().unwrap().push(entry);
            assert_only(&site, TARGET, NOT, event);
        }
        // Not read, or not to its end.
        let full = Value::Array(vec![json!({ "event": "labeled" }); 100]);
        let second = path.replace("&page=1", "&page=2");
        for (case, answer) in [
            ("missing", Value::Null),
            ("another form", json!({})),
            ("no name", json!([{ "id": 2 }])),
            ("one page of two", full.clone()),
        ] {
            let mut site = Site::good();
            *site.at(&path) = answer;
            assert_only(&site, TARGET, UNCLEAR, case);
        }
        let mut site = Site::good();
        *site.at(&path) = full;
        site.answers.insert(second.clone(), json!([]));
        assert_eq!(site.check().ended.code, 0);
        let changed = json!([{ "event": "base_ref_changed" }]);
        site.answers.insert(second, changed);
        assert_only(&site, TARGET, NOT, "on the second page");
    }
}

#[test]
fn s_p3_01_29_each_run_belongs_to_this_pull_request_alone() {
    let other = |site: &mut Site, state: &str| {
        let mut other = site.pull().clone();
        (other["number"], other["state"]) = (json!(6), json!(state));
        let pulls = site.at(&branch_path("work")).as_array_mut().unwrap();
        pulls.push(other);
    };
    for state in ["open", "closed"] {
        let mut site = Site::good();
        other(&mut site, state);
        let ran = site.check();
        assert_eq!(said(&ran, OURS), NOT, "{state}");
        assert!(ran.ended.out.contains("- run 11\n"));
        assert!(ran.ended.out.contains("\nci: would write failure"));
    }
    // Every run is asked about on its own, here one of a branch of its own.
    let of_branch = |site: &mut Site, pulls: Value| {
        site.at(&runs_path())["workflow_runs"][0]["head_branch"] = json!("other");
        site.answers.insert(branch_path("other"), pulls);
    };
    let mut pull = Site::good().pull().clone();
    pull["head"]["ref"] = json!("other");
    let mut of_another = pull.clone();
    of_another["number"] = json!(6);
    let mut elsewhere = pull.clone();
    elsewhere["base"]["repo"]["full_name"] = json!("example/other");
    let run = |site: &mut Site, field: &str, value: Value| {
        site.at(&runs_path())["workflow_runs"][0][field] = value;
    };
    cases(
        OURS,
        NOT,
        &[("another", &|s| of_branch(s, json!([of_another])))],
    );
    cases(
        OURS,
        UNCLEAR,
        &[
            ("none", &|s| of_branch(s, json!([]))),
            ("not read", &|s| of_branch(s, Value::Null)),
            ("of another repository", &|s| {
                of_branch(s, json!([elsewhere]))
            }),
            ("another branch", &|s| {
                let pulls = json!([s.pull().clone()]);
                of_branch(s, pulls);
            }),
            ("no branch", &|s| run(s, "head_branch", Value::Null)),
            ("no repository", &|s| run(s, "head_repository", Value::Null)),
            ("odd branch", &|s| {
                run(s, "head_branch", json!("a&state=open"))
            }),
        ],
    );
    let mut site = Site::good();
    of_branch(&mut site, json!([pull]));
    assert_eq!(site.check().ended.code, 0);
}

// --- Step 3 ------------------------------------------------------------------------------------

#[test]
fn s_p3_01_29_history_was_never_rewritten() {
    for kind in ["force_push", "branch_deletion"] {
        let path = activity_path("main", kind);
        let entry = |branch: &str, kind: &str| json!([{ "id": 1, "ref": format!("refs/heads/{branch}"), "activity_type": kind }]);
        cases(
            HISTORY,
            NOT,
            &[(kind, &|s| *s.at(&path) = entry("main", kind))],
        );
        cases(
            HISTORY,
            UNCLEAR,
            &[
                ("not read", &|s| *s.at(&path) = Value::Null),
                ("another form", &|s| *s.at(&path) = json!({})),
                ("another branch", &|s| *s.at(&path) = entry("other", kind)),
                ("another kind", &|s| *s.at(&path) = entry("main", "push")),
            ],
        );
    }
}

#[test]
fn s_p3_01_29_pull_request_leaves_the_sources_alone() {
    let path = list_of("pulls/7/files");
    let file = |site: &mut Site, file: Value| site.at(&path)[0] = file;
    for name in [
        "scripts/check.py",
        // The folder itself, as a file or as a link.
        "scripts",
        "scripts/not-referred-to.txt",
        "Scripts/check.py",
        "scripts/lib/new.py",
        CI,
        ".github/workflows/unrelated.yml",
        ".GitHub/Workflows/new.yml",
    ] {
        for change in [
            json!({ "filename": name, "status": "modified" }),
            json!({ "filename": name, "status": "added" }),
            json!({ "filename": name, "status": "removed" }),
            json!({ "filename": name, "status": "renamed", "previous_filename": "docs/b.md" }),
            json!({ "filename": "docs/b.md", "status": "renamed", "previous_filename": name }),
        ] {
            cases(UNTOUCHED, NOT, &[(name, &|s| file(s, change.clone()))]);
        }
    }
    for name in [
        "CHANGELOG.md",
        "docs/scripts/check.py",
        "docs/文件/說明.md",
        "apps/new/x.py",
    ] {
        let mut site = Site::good();
        file(&mut site, json!({ "filename": name, "status": "modified" }));
        assert_eq!(site.check().ended.code, 0, "{name}");
    }
    let plain = |name: &str| json!({ "filename": name, "status": "modified" });
    cases(
        UNTOUCHED,
        UNCLEAR,
        &[
            ("not read", &|s| *s.at(&path) = Value::Null),
            ("one less", &|s| s.pull()["changed_files"] = json!(3)),
            ("one more", &|s| s.pull()["changed_files"] = json!(1)),
            ("none", &|s| {
                s.pull()["changed_files"] = json!(0);
                *s.at(&path) = json!([]);
            }),
            ("twice", &|s| {
                let twice = s.at(&path)[1].clone();
                file(s, twice);
            }),
            ("no old name", &|s| {
                file(s, json!({ "filename": "docs/b.md", "status": "renamed" }));
            }),
            // Names that not every system takes for the same.
            ("quoted", &|s| file(s, plain("\"scripts/a\\303.py\""))),
            ("a dot", &|s| file(s, plain("scripts./check.py"))),
            ("a blank", &|s| file(s, plain("scripts /check.py"))),
            ("short", &|s| file(s, plain("SCRIPT~1/check.py"))),
            ("backslash", &|s| file(s, plain("scripts\\check.py"))),
        ],
    );
}

#[test]
fn s_p3_01_29_sources_are_those_of_main() {
    let changed = |path: &str| {
        let mut files = FILES.to_vec();
        match files.iter_mut().find(|(name, _)| *name == path) {
            Some(file) => file.1 = "8",
            None => files.push((Box::leak(path.to_owned().into_boxed_str()), "8")),
        }
        files
    };
    for path in [
        CI,
        "scripts/check.py",
        "scripts/lib/more.py",
        "scripts/new.py",
        "SCRIPTS/new.py",
        ".github/workflows/new.yml",
    ] {
        let files = changed(path);
        cases(
            AS_MAIN,
            NOT,
            &[(path, &|s| *s.at(&tree_path(HEAD)) = tree(HEAD, &files))],
        );
    }
    for path in [
        "apps/shop/src/lib.rs",
        "docs/board.json",
        "docs/new.md",
        "CHANGELOG.md",
    ] {
        let mut site = Site::good();
        *site.at(&tree_path(HEAD)) = tree(HEAD, &changed(path));
        assert_eq!(site.check().ended.code, 0, "{path}");
    }
    // A file is a file, and can be executed or not.
    let mode = |site: &mut Site, mode: &str| {
        let entries = site.at(&tree_path(HEAD))["tree"].as_array_mut().unwrap();
        let entry = entries.iter_mut().find(|e| e["path"] == "scripts/check.py");
        entry.unwrap()["mode"] = json!(mode);
    };
    cases(AS_MAIN, NOT, &[("executable", &|s| mode(s, "100755"))]);
    cases(
        AS_MAIN,
        UNCLEAR,
        &[
            ("link", &|s| mode(s, "120000")),
            ("submodule", &|s| mode(s, "160000")),
            ("not read", &|s| *s.at(&tree_path(HEAD)) = Value::Null),
            ("cut", &|s| {
                s.at(&tree_path(HEAD))["truncated"] = json!(true)
            }),
            ("another", &|s| s.at(&tree_path(HEAD))["sha"] = json!(NOW)),
            ("no such folder", &|s| {
                let files: Vec<_> = FILES
                    .iter()
                    .copied()
                    .filter(|f| !f.0.contains("scr"))
                    .collect();
                *s.at(&tree_path(HEAD)) = tree(HEAD, &files);
            }),
            ("a folder that is a link", &|s| {
                let files: Vec<_> = FILES
                    .iter()
                    .copied()
                    .filter(|f| !f.0.contains("scr"))
                    .collect();
                let mut answer = tree(HEAD, &files);
                let link = json!({ "path": "scripts", "mode": "120000", "sha": HEAD });
                answer["tree"].as_array_mut().unwrap().push(link);
                *s.at(&tree_path(HEAD)) = answer;
            }),
            ("a folder that is a file", &|s| {
                let mut files: Vec<_> = FILES
                    .iter()
                    .copied()
                    .filter(|f| !f.0.contains("scr"))
                    .collect();
                files.push(("scripts", "8"));
                *s.at(&tree_path(HEAD)) = tree(HEAD, &files);
            }),
        ],
    );
}

/// The target branch can be another one than `main`; both have to be the same there.
#[test]
fn s_p3_01_29_another_target_has_the_sources_of_main() {
    let main = "6666666666666666666666666666666666666666";
    let on_release = |files: &[(&str, &str)]| {
        let mut site = Site::good();
        site.pull()["base"]["ref"] = json!("release/1.2");
        for kind in ["force_push", "branch_deletion"] {
            site.answers
                .insert(activity_path("release/1.2", kind), json!([]));
        }
        site.set_head("release/1.2", NOW);
        site.set_head("main", main);
        site.answers.insert(tree_path(main), tree(main, files));
        for file in [CI, SCAN] {
            let old = format!("{REPO}/contents/{file}?ref={NOW}");
            let text = site.answers.remove(&old).unwrap().to_string();
            let text = serde_json::from_str(&text.replace(NOW, main)).unwrap();
            site.answers.insert(old.replace(NOW, main), text);
        }
        site
    };
    assert_eq!(on_release(&FILES).check().ended.code, 0);
    let mut files = FILES;
    files[3].1 = "8";
    assert_only(&on_release(&files), AS_MAIN, NOT, "main went on");
    // The head has those of `main`, and only the target branch has others.
    let mut site = on_release(&FILES);
    *site.at(&tree_path(NOW)) = tree(NOW, &files);
    assert_only(&site, AS_MAIN, NOT, "the target branch went on");
}

#[test]
fn s_p3_01_29_target_did_not_touch_the_sources_since() {
    let commit = list_of(&format!("commits/{NOW}"));
    let files = |files: Value| json!({ "sha": NOW, "files": files });
    for file in [
        json!({ "filename": "scripts/check.py", "status": "modified" }),
        json!({ "filename": "docs/b.md", "status": "renamed", "previous_filename": CI }),
    ] {
        let answer = files(json!([file]));
        cases(
            SINCE,
            NOT,
            &[("touched", &|s| *s.at(&commit) = answer.clone())],
        );
    }
    let between = compare_path(LEFT, NOW);
    let full = vec![json!({ "filename": "docs/a.md", "status": "added" }); 100];
    cases(
        SINCE,
        UNCLEAR,
        &[
            ("not read", &|s| *s.at(&commit) = Value::Null),
            ("another", &|s| s.at(&commit)["sha"] = json!(LEFT)),
            ("no files", &|s| *s.at(&commit) = json!({ "sha": NOW })),
            ("one page of two", &|s| *s.at(&commit) = files(json!(full))),
            ("no comparison", &|s| *s.at(&between) = Value::Null),
            ("more commits", &|s| {
                s.at(&between)["total_commits"] = json!(2)
            }),
            ("too many", &|s| {
                s.at(&between)["total_commits"] = json!(301)
            }),
            ("does not follow", &|s| {
                s.at(&between)["status"] = json!("diverged")
            }),
            ("behind", &|s| s.at(&between)["behind_by"] = json!(1)),
            ("another comparison", &|s| {
                s.at(&between)["url"] = json!("https://x")
            }),
            ("without its end", &|s| {
                s.at(&between)["commits"] = json!([{ "sha": HEAD }]);
            }),
            ("unknown start", &|s| {
                *s.at(&compare_path(NOW, HEAD)) = Value::Null
            }),
        ],
    );
    // Changed and changed back: the files are the same at the end, but it counts.
    let middle = "7777777777777777777777777777777777777777";
    let mut site = Site::good();
    *site.at(&between) = compared(LEFT, NOW, LEFT, &[middle, NOW]);
    let changed = json!([{ "filename": "scripts/check.py", "status": "modified" }]);
    let changed = json!({ "sha": middle, "files": changed });
    site.answers
        .insert(list_of(&format!("commits/{middle}")), changed);
    assert_only(&site, SINCE, NOT, "changed back");
    // The head has all of the target branch.
    let mut site = Site::good();
    *site.at(&compare_path(NOW, HEAD)) = compared(NOW, HEAD, NOW, &[HEAD]);
    site.answers.remove(&between);
    assert_eq!(site.check().ended.code, 0);
}

// --- Step 4 and 5 ------------------------------------------------------------------------------

#[test]
fn s_p3_01_29_every_required_check_succeeded() {
    let path = jobs_path(11);
    let ended = |site: &mut Site, status: &str, how: Value| {
        let job = &mut site.at(&jobs_path(11))["jobs"][0];
        (job["status"], job["conclusion"]) = (json!(status), how);
    };
    for how in [
        "failure",
        "cancelled",
        "timed_out",
        "startup_failure",
        "action_required",
    ] {
        cases(
            PASSED,
            NOT,
            &[(how, &|s| ended(s, "completed", json!(how)))],
        );
    }
    for how in ["skipped", "neutral", "stale", "SUCCESS", ""] {
        cases(
            PASSED,
            UNCLEAR,
            &[(how, &|s| ended(s, "completed", json!(how)))],
        );
    }
    let of_run = |site: &mut Site, field: &str, value: Value| {
        site.at(&runs_path())["workflow_runs"][0][field] = value;
    };
    cases(
        PASSED,
        UNCLEAR,
        &[
            ("running", &|s| ended(s, "in_progress", Value::Null)),
            ("not read", &|s| *s.at(&path) = Value::Null),
            ("another name", &|s| {
                s.at(&path)["jobs"][0]["name"] = json!("Tests")
            }),
            ("another run", &|s| {
                s.at(&path)["jobs"][0]["run_id"] = json!(12)
            }),
            ("another head", &|s| {
                s.at(&path)["jobs"][0]["head_sha"] = json!(NOW)
            }),
            ("an old attempt", &|s| of_run(s, "run_attempt", json!(2))),
            ("the run goes on", &|s| {
                of_run(s, "status", json!("in_progress"))
            }),
            ("twice", &|s| {
                let mut job = job_of(11, "tests");
                job["id"] = json!(5);
                *s.at(&path) = json!({ "total_count": 2, "jobs": [job_of(11, "tests"), job] });
            }),
            ("more jobs", &|s| s.at(&path)["total_count"] = json!(2)),
            ("gh failed", &|s| {
                s.exits.insert(path.clone(), 1);
            }),
        ],
    );
}

/// The engine goes by the run that started last, so this is about the same one.
#[test]
fn s_p3_01_29_the_latest_run_counts() {
    let with = |change: &dyn Fn(&mut Value)| {
        let mut site = Site::good();
        let mut later = run_of(20, CI);
        later["run_started_at"] = json!("2026-12-15T01:00:00Z");
        change(&mut later);
        let runs = site.at(&runs_path());
        runs["workflow_runs"].as_array_mut().unwrap().push(later);
        runs["total_count"] = json!(4);
        let jobs = json!({ "total_count": 1, "jobs": [job_of(20, "tests")] });
        site.answers.insert(jobs_path(20), jobs);
        site
    };
    let ran = with(&|_| {}).check();
    assert!(ran.ended.out.contains("runs=20.1\n"), "{}", ran.ended.out);
    // An old one that was run again is the last one.
    let ran = with(&|run| {
        run["run_started_at"] = json!("2026-12-14T00:00:00Z");
        run["run_number"] = json!(5);
    })
    .check();
    assert!(ran.ended.out.contains("runs=11.1\n"), "{}", ran.ended.out);
    // The order is not clear.
    let ran = with(&|run| run["run_number"] = json!(5)).check();
    assert_eq!(said(&ran, PASSED), UNCLEAR);
    assert_eq!(said(&ran, OURS), UNCLEAR);
    // One that still goes on can change it.
    let ran = with(&|run| {
        run["run_started_at"] = json!("2026-12-14T00:00:00Z");
        run["run_number"] = json!(5);
        run["status"] = json!("queued");
    })
    .check();
    assert_eq!(said(&ran, PASSED), UNCLEAR);

    for (case, answer) in [
        ("not read", Value::Null),
        ("none", json!({ "total_count": 0, "workflow_runs": [] })),
        (
            "more",
            json!({ "total_count": 2, "workflow_runs": [run_of(11, CI)] }),
        ),
        (
            "of another head",
            json!({ "total_count": 1, "workflow_runs": [{
                "id": 11, "path": CI, "event": "pull_request", "head_sha": NOW,
            }] }),
        ),
    ] {
        let mut site = Site::good();
        *site.at(&runs_path()) = answer;
        let ran = site.check();
        for rule in [PASSED, OURS, FITS] {
            assert_eq!(said(&ran, rule), UNCLEAR, "{case}");
        }
        assert!(ran.ended.out.contains("runs of ci: not known\n"));
        assert!(ran.ended.out.contains("ci: would write nothing\n"));
    }
}

#[test]
fn s_p3_01_29_a_gate_needs_its_checks_and_its_confirmation() {
    for field in ["ci", "ci_confirmation"] {
        let mut policy = policy();
        policy["repositories"][0]["evidence_sources"][field] = json!([]);
        let mut site = Site::good();
        site.set_policy(&policy);
        let ran = site.check();
        assert_eq!(said(&ran, NAMED), UNCLEAR, "{field}");
        assert_eq!(ran.ended.code, 1);
        assert!(ran.ended.out.contains("\nci: would write nothing\n"));
        assert!(ran.ended.out.contains("\nsecurity: would write success"));
    }
}

#[test]
fn s_p3_01_29_nothing_changed_meanwhile() {
    let pull = format!("{REPO}/pulls/7");
    let head = format!("{REPO}/git/ref/heads/main");
    let later = |path: &str, change: &dyn Fn(&mut Value)| {
        let mut site = Site::good();
        let mut answer = site.at(path).clone();
        change(&mut answer);
        site.later.insert(path.into(), answer);
        assert_only(&site, SAME, UNCLEAR, path);
    };
    later(&pull, &|p| p["head"]["sha"] = json!(NOW));
    later(&pull, &|p| p["base"]["ref"] = json!("develop"));
    later(&pull, &|p| p["state"] = json!("closed"));
    later(&head, &|h| h["object"]["sha"] = json!(HEAD));
    later(&runs_path(), &|r| {
        r["workflow_runs"][0]["run_attempt"] = json!(2)
    });
    later(&list_of("issues/7/events"), &|e| {
        let changed = json!({ "id": 9, "event": "base_ref_changed" });
        e.as_array_mut().unwrap().push(changed);
    });
    later(&activity_path("main", "force_push"), &|a| {
        *a = json!([{ "ref": "refs/heads/main", "activity_type": "force_push" }]);
    });
    for path in [pull, head, runs_path()] {
        later(&path, &|answer| *answer = Value::Null);
    }
}

// --- 01-31: what the workflows refer to ----------------------------------------------------

/// Which file it is and where, so that somebody can decide about it.
#[test]
fn s_p3_01_31_references_in_approved_folders() {
    for (step, path) in [
        ("python -I docs/board.json", "docs/board.json"),
        ("python setup.py", "setup.py"),
        ("python scripts/../setup.py", "setup.py"),
        ("pip install .", "the repository as a whole"),
    ] {
        let mut site = Site::good();
        let text = WORKFLOW.replace("python -I scripts/check.py", step);
        site.set_workflow(SCAN, &text);
        let ran = assert_only(&site, LISTED, NOT, step);
        let line = format!("- {SCAN} line 9: {path} is outside the list\n");
        assert!(ran.ended.out.contains(&line), "{}", ran.ended.out);
    }
    for step in [
        "make",
        "python $SCRIPT",
        "python scripts/gone.py",
        "./scripts/x.sh",
    ] {
        let mut site = Site::good();
        let text = WORKFLOW.replace("python -I scripts/check.py", step);
        site.set_workflow(CI, &text);
        let ran = assert_only(&site, LISTED, UNCLEAR, step);
        let line = format!("- {CI} line 9: it is not clear what this refers to\n");
        assert!(ran.ended.out.contains(&line), "{}", ran.ended.out);
        assert!(!ran.ended.out.contains("SCRIPT"));
    }
    // What is checked does not count.
    let mut site = Site::good();
    let text = WORKFLOW.replace("python -I scripts/check.py", "python apps/shop/src/lib.rs");
    site.set_workflow(CI, &text);
    assert_eq!(site.check().ended.code, 0);
    *site.at(&format!("{REPO}/contents/{CI}?ref={NOW}")) = Value::Null;
    let ran = assert_only(&site, LISTED, UNCLEAR, "not read");
    assert!(ran.ended.out.contains(&format!("- {CI} cannot be read\n")));
}

/// A workflow that is run by another one is looked at as well, and a loop ends.
#[test]
fn s_p3_01_31_workflows_that_are_run_by_others() {
    let called = ".github/workflows/called.yml";
    let caller = format!("jobs:\n  tests:\n    uses: ./{called}\n");
    let mut files = FILES.to_vec();
    files.push((called, "7"));
    let with = |text: &str| {
        let mut site = Site::good();
        *site.at(&tree_path(HEAD)) = tree(HEAD, &files);
        *site.at(&tree_path(NOW)) = tree(NOW, &files);
        site.set_workflow(CI, &caller);
        site.set_workflow(called, text);
        site
    };
    assert_eq!(with(WORKFLOW).check().ended.code, 0);
    assert_eq!(with(&caller).check().ended.code, 0);
    let outside = WORKFLOW.replace("scripts/check.py", "setup.py");
    let ran = assert_only(&with(&outside), LISTED, NOT, "called");
    assert!(ran
        .ended
        .out
        .contains("called.yml line 9: setup.py is outside the list"));
}

#[test]
fn s_p3_01_31_without_a_list_nothing_is_shown() {
    let mut site = Site::good();
    site.folders["repositories"][0]["name"] = json!("example/other");
    let ran = site.check();
    for rule in [LISTED, UNTOUCHED, AS_MAIN, SINCE, LOADED] {
        assert_eq!(said(&ran, rule), UNCLEAR);
    }
    let why = "- the list of folders does not have this repository\n";
    assert!(ran.ended.out.contains(why));
    assert!(!ran.ended.out.contains("would write success"));

    let listed = |folders: Value| json!([{ "name": "example/repo", "folders": folders }]);
    let mut wrong = vec![json!({}), json!([]), json!({ "version": 1 })];
    for (version, repositories) in [
        (json!(2), listed(json!(["scripts"]))),
        (json!("1"), listed(json!(["scripts"]))),
        (json!(1), json!({})),
        (json!(1), json!([{ "name": "example/repo" }])),
        (
            json!(1),
            json!([{ "name": "repo", "folders": ["scripts"] }]),
        ),
        (
            json!(1),
            json!([{ "name": "a/b", "folders": ["x"], "more": 1 }]),
        ),
        (
            json!(1),
            json!([{ "name": "a/b", "folders": ["x"] }, { "name": "A/b", "folders": ["x"] }]),
        ),
    ] {
        wrong.push(json!({ "version": version, "repositories": repositories }));
    }
    for folders in [
        json!([]),
        json!("scripts"),
        json!([1]),
        json!([""]),
        json!(["."]),
        json!(["/"]),
        json!(["./scripts"]),
        json!(["scripts/"]),
        json!(["/scripts"]),
        json!(["scripts/*"]),
        json!(["*"]),
        json!(["script?"]),
        json!(["[s]cripts"]),
        json!(["scripts/.."]),
        json!(["../scripts"]),
        json!(["scripts\\lib"]),
        json!(["C:/scripts"]),
        json!([" scripts"]),
        json!(["scripts", "scripts"]),
        json!(["scripts", "Scripts"]),
    ] {
        wrong.push(json!({ "version": 1, "repositories": listed(folders) }));
    }
    for folders in wrong {
        let mut site = Site::good();
        site.folders = folders;
        let ran = site.check();
        let expected = "nothing was checked: the list of folders has a mistake in it\n";
        assert_eq!(
            (ran.ended.code, &*ran.ended.err),
            (2, expected),
            "{}",
            site.folders
        );
        assert!(ran.paths.is_empty());
    }
}

// --- Answers that are not what was asked for -----------------------------------------------

#[test]
fn s_p3_01_29_lists_are_whole_and_say_everything_once() {
    let more = Value::Array(vec![json!({ "event": "labeled" }); 101]);
    let path = list_of("issues/7/events");
    cases(
        TARGET,
        UNCLEAR,
        &[("more than a page", &|s| *s.at(&path) = more.clone())],
    );

    let other = |field: &str, value: Value| {
        let mut run = run_of(13, ".github/workflows/other.yml");
        run[field] = value;
        json!({ "total_count": 3, "workflow_runs": [run_of(11, CI), run_of(12, SCAN), run] })
    };
    for (case, answer) in [
        (
            "more than it says",
            json!({ "total_count": 1, "workflow_runs": [run_of(11, CI), run_of(12, SCAN)] }),
        ),
        ("twice", other("id", json!(11))),
        ("another event", other("event", json!("push"))),
        ("another head", other("head_sha", json!(NOW))),
    ] {
        let mut site = Site::good();
        *site.at(&runs_path()) = answer;
        assert_eq!(said(&site.check(), PASSED), UNCLEAR, "{case}");
    }

    // A key that is there twice: each reader could take another one.
    let mut site = Site::good();
    let text = site.pull().to_string();
    let twice = text.replacen('{', "{\"state\":\"closed\",", 1);
    site.raw.insert(format!("{REPO}/pulls/7"), twice);
    assert_eq!(site.check().ended.code, 2);
}

#[test]
fn s_p3_01_29_commits_of_the_target_are_limited_and_end_there() {
    let commits = |count: usize| {
        let mut site = Site::good();
        let mut all: Vec<String> = (1..count).map(|i| format!("{i:040x}")).collect();
        all.push(NOW.into());
        for commit in &all {
            let files = json!([{ "filename": "docs/a.md", "status": "added" }]);
            let answer = json!({ "sha": commit, "files": files });
            site.answers
                .insert(list_of(&format!("commits/{commit}")), answer);
        }
        let all: Vec<&str> = all.iter().map(|commit| &**commit).collect();
        for (i, page) in all.chunks(100).enumerate() {
            let mut answer = compared(LEFT, NOW, LEFT, page);
            answer["total_commits"] = json!(count);
            let path = compare_path(LEFT, NOW).replace("&page=1", &format!("&page={}", i + 1));
            site.answers.insert(path, answer);
        }
        site
    };
    assert_eq!(commits(300).check().ended.code, 0);
    assert_only(&commits(301), SINCE, UNCLEAR, "301");

    let mut site = Site::good();
    *site.at(&compare_path(LEFT, NOW)) = compared(LEFT, NOW, LEFT, &[HEAD]);
    let answer = json!({ "sha": HEAD, "files": [] });
    site.answers
        .insert(list_of(&format!("commits/{HEAD}")), answer);
    assert_only(&site, SINCE, UNCLEAR, "another end");
}

/// Started in the same second, and one of them was run again: which was the last one?
#[test]
fn s_p3_01_29_runs_of_the_same_second() {
    for attempt in [1, 2] {
        let mut site = Site::good();
        let mut old = run_of(5, CI);
        old["run_attempt"] = json!(attempt);
        let runs = site.at(&runs_path());
        runs["workflow_runs"].as_array_mut().unwrap().push(old);
        runs["total_count"] = json!(4);
        let expected = if attempt == 1 { HOLDS } else { UNCLEAR };
        assert_eq!(said(&site.check(), PASSED), expected, "{attempt}");
    }
}

/// Also if something does not hold: a text that is cut, or too long, says nothing.
#[test]
fn s_p3_01_29_too_long_is_not_written_as_failure_either() {
    let mut site = Site::good();
    let base = "b".repeat(118);
    site.pull()["base"]["ref"] = json!(base);
    site.pull()["state"] = json!("closed");
    let out = site.check().ended.out;
    assert!(out.contains("\nci: would write nothing\n"), "{out}");
}

#[test]
fn s_p3_01_30_a_record_without_gates_shows_nothing() {
    let record = eluslot_confirm_tool::record::Record {
        asked: eluslot_confirm_tool::asked::Asked::from(Site::good().args().into_iter()).unwrap(),
        time: String::new(),
        built_of: TOOL.into(),
        found: eluslot_confirm_tool::rules::Found {
            head: HEAD.into(),
            target: "main".into(),
            gates: Vec::new(),
            items: Vec::new(),
        },
    };
    assert!(!record.is_all_shown());
}

/// Each answer counts only if `gh` says that it went well.
#[test]
fn s_p3_01_29_an_answer_of_a_failed_call_is_none() {
    let paths: Vec<String> = Site::good().answers.into_keys().collect();
    for path in paths {
        for code in [1, 4] {
            let mut site = Site::good();
            // The one that is asked only to compare it with the target branch is there too.
            site.exits.insert(path.clone(), code);
            let ended = site.check().ended;
            assert_ne!(ended.code, 0, "{path}\n{}", ended.out);
            let successes = ended.out.matches("would write success").count();
            let of_one_gate = path.contains("/jobs?");
            assert_eq!(successes, usize::from(of_one_gate), "{path}\n{}", ended.out);
        }
    }
}

#[test]
fn s_p3_01_29_jobs_on_the_next_page() {
    let (first, second) = (jobs_path(11), jobs_path(11).replace("&page=1", "&page=2"));
    let mut jobs: Vec<Value> = (0..100)
        .map(|i| {
            let mut job = job_of(11, &format!("other {i}"));
            job["id"] = json!(1000 + i);
            job
        })
        .collect();
    let with = |jobs: &[Value], last: Value| {
        let mut site = Site::good();
        *site.at(&first) = json!({ "total_count": 101, "jobs": jobs });
        site.answers.insert(second.clone(), last);
        site
    };
    let last = |job: Value| json!({ "total_count": 101, "jobs": [job] });
    assert_eq!(with(&jobs, last(job_of(11, "tests"))).check().ended.code, 0);

    let mut failed = job_of(11, "tests");
    failed["conclusion"] = json!("failure");
    assert_only(&with(&jobs, last(failed)), PASSED, NOT, "failed there");
    for (case, answer) in [
        ("not read", Value::Null),
        ("empty", json!({ "total_count": 101, "jobs": [] })),
        ("says another number", {
            json!({ "total_count": 102, "jobs": [job_of(11, "tests")] })
        }),
    ] {
        assert_only(&with(&jobs, answer), PASSED, UNCLEAR, case);
    }
    let mut site = with(&jobs, last(job_of(11, "tests")));
    site.at(&first)["total_count"] = json!(250);
    assert_only(&site, PASSED, UNCLEAR, "said another number before");
    let mut site = with(&jobs, last(job_of(11, "tests")));
    site.at(&second)["jobs"] = json!([jobs[0]]);
    assert_only(&site, PASSED, UNCLEAR, "the first page once more");
    let mut site = with(&jobs[..50], last(job_of(11, "tests")));
    assert_only(&site, PASSED, UNCLEAR, "half a page is missing");
    site.at(&second)["jobs"] = json!([]);
    assert_only(&site, PASSED, UNCLEAR, "half a page, and no more");
    for total in [json!(null), json!("101"), json!(-1), json!(0), json!(100)] {
        let mut site = with(&jobs, last(job_of(11, "tests")));
        site.at(&first)["total_count"] = total.clone();
        assert_eq!(site.check().ended.code, 1, "{total}");
    }
    // Exactly one page: no other one is asked for.
    let mut whole = jobs.clone();
    whole[99] = job_of(11, "tests");
    let mut site = with(&whole, Value::Null);
    site.at(&first)["total_count"] = json!(100);
    assert_eq!(site.check().ended.code, 0);
    // The same name on both pages: which one counts?
    jobs[0]["name"] = json!("tests");
    let site = with(&jobs, last(job_of(11, "tests")));
    assert_only(&site, PASSED, UNCLEAR, "on both");
}

/// Settings in the root and the like: nothing refers to them, and programs take them anyway.
#[test]
fn s_p3_01_31_what_programs_load_by_themselves() {
    let changed = list_of("pulls/7/files");
    let commit = list_of(&format!("commits/{NOW}"));
    for name in [
        "pytest.ini",
        "conftest.py",
        "new.py",
        "New.PY",
        "setup.py",
        "module.pyd",
        "pyproject.toml",
        "PyProject.toml",
        "tox.ini",
        "setup.cfg",
        ".cargo/config.toml",
        "Cargo.toml",
        "rust-toolchain.toml",
        "nuget.config",
        "NuGet.Config",
        "global.json",
        ".config/dotnet-tools.json",
        "package.json",
        "node_modules/x/index.js",
        ".gitattributes",
        "pluggy/__init__.py",
        // Windows starts programs by name from there, and there are more names than a list has.
        "pwsh.exe",
        "powershell.cmd",
        "wix.bat",
        "git.com",
        "python",
        "sitecustomize.py",
        "README.md",
        "LICENSE",
        "changelog.md",
        "CHANGELOG.MD",
        "CHANGELOG.md.cmd",
        "CHANGELOG.md/x",
        "APPS/x",
        "Docs/x",
        "apps",
        "docs",
        "fixtures/x.txt",
        "requirements.txt",
    ] {
        let file = json!({ "filename": name, "status": "added" });
        let told = format!("- {name} is new or changed\n");
        let mut site = Site::good();
        site.at(&changed)[0] = file.clone();
        let ran = assert_only(&site, LOADED, UNCLEAR, name);
        assert!(ran.ended.out.contains(&told), "{}", ran.ended.out);
        // Changed and changed back on the target branch.
        let mut site = Site::good();
        *site.at(&commit) = json!({ "sha": NOW, "files": [file] });
        assert_only(&site, LOADED, UNCLEAR, name);
        // There, although no list of changes says so.
        let mut files = FILES.to_vec();
        files.retain(|(path, _)| *path != name);
        files.push((name, "8"));
        let mut site = Site::good();
        *site.at(&tree_path(HEAD)) = tree(HEAD, &files);
        let ran = assert_only(&site, LOADED, UNCLEAR, name);
        assert!(ran.ended.out.contains(&told), "{}", ran.ended.out);
    }
    // One of `main` that is gone.
    let mut site = Site::good();
    *site.at(&tree_path(HEAD)) = tree(HEAD, &FILES[..6]);
    assert_only(&site, LOADED, UNCLEAR, "gone");
    // A folder of `main` with data, and one that nobody has said anything about.
    for (name, is_data) in [("fixtures/x", true), (".github/x", true), ("lib/x", false)] {
        let mut old = FILES.to_vec();
        old.push((name, "8"));
        let mut new = FILES.to_vec();
        new.push((name, "9"));
        let mut site = Site::good();
        *site.at(&tree_path(NOW)) = tree(NOW, &old);
        *site.at(&tree_path(HEAD)) = tree(HEAD, &new);
        site.at(&changed)[0] = json!({ "filename": name, "status": "modified" });
        if is_data {
            assert_eq!(site.check().ended.code, 0, "{name}");
        } else {
            assert_only(&site, LOADED, UNCLEAR, name);
        }
    }
    // Renamed, away from there or to there.
    for (new, old) in [("docs/x.py", "x.py"), ("x.py", "docs/x.py")] {
        let mut site = Site::good();
        site.at(&changed)[0] =
            json!({ "filename": new, "status": "renamed", "previous_filename": old });
        assert_only(&site, LOADED, UNCLEAR, new);
    }
    // One of the texts, as something else.
    for mode in ["100755", "120000", "160000"] {
        let mut site = Site::good();
        let link = json!({ "path": "CHANGELOG.md", "mode": mode, "sha": HEAD });
        let entries = site.at(&tree_path(HEAD))["tree"].as_array_mut().unwrap();
        entries.push(link);
        assert_only(&site, LOADED, UNCLEAR, mode);
    }
    // It can lead to a folder.
    for mode in ["120000", "160000"] {
        let mut site = Site::good();
        let link = json!({ "path": "pluggy", "mode": mode, "sha": HEAD });
        let entries = site.at(&tree_path(HEAD))["tree"].as_array_mut().unwrap();
        entries.push(link);
        assert_only(&site, LOADED, UNCLEAR, mode);
    }
    // The first document of all.
    let mut files = FILES.to_vec();
    files.retain(|(path, _)| !path.starts_with("docs/"));
    let mut site = Site::good();
    for commit in [HEAD, NOW] {
        *site.at(&tree_path(commit)) = tree(commit, &files);
    }
    assert_eq!(site.check().ended.code, 0);
    // A list that is not whole.
    for path in [&changed, &commit, &tree_path(HEAD), &tree_path(NOW)] {
        let mut site = Site::good();
        *site.at(path) = Value::Null;
        assert_eq!(said(&site.check(), LOADED), UNCLEAR, "{path}");
    }
    // Nobody looks for them there, or they are what is checked.
    for name in [
        "CHANGELOG.md",
        "docs/pytest.ini",
        "docs/new.py",
        "apps/shop/Cargo.toml",
        "apps/shop/new.py",
    ] {
        let mut files = FILES.to_vec();
        files.push((name, "8"));
        let mut site = Site::good();
        *site.at(&tree_path(HEAD)) = tree(HEAD, &files);
        site.at(&changed)[0] = json!({ "filename": name, "status": "added" });
        assert_eq!(site.check().ended.code, 0, "{name}");
    }
}

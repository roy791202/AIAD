//! What has to be on record before a repository is turned on (D-P3-23). The record is written
//! by a person, in the pull request that turns the repository on, and this only says whether
//! it is complete: the tests ask, while the running program neither asks nor reads it. The
//! approval of the Owner is the one on the platform; the record only says where it is.
use crate::policy_file::{
    each, invalid, is_repository, object, parsed, Checked, MergePolicy, Mode, MAX_BYTES,
};
use crate::settlement::{is_commit, is_number, is_time};
use serde_json::Value;

/// Each of them has to have passed, and to say by what.
const CHECKS: [&str; 7] = [
    "required_checks_green",
    "structure_tests_clean",
    "prerequisites_done",
    "s_p3_07_5_passed",
    "s_p3_07_6_passed",
    "no_open_operations",
    "verifier_conclusion",
];

/// Which repository was turned on, and the pull request that did it.
#[derive(PartialEq)]
struct Record {
    repository: String,
    approval: String,
}

/// Whether every record is complete, and every repository that is on has one. `today` is the
/// day in UTC.
pub fn check(policy: &MergePolicy, records: &[u8], today: &str) -> Checked<()> {
    if !is_date(today) {
        return invalid("today", "is not known");
    }
    let records = parse(records, today)?;
    let on = policy.repositories.iter().filter(|r| r.mode == Mode::On);
    for repository in on {
        if !records.iter().any(|r| r.repository == repository.name) {
            return invalid(&repository.name, "is on without a record");
        }
    }
    Ok(())
}

fn parse(bytes: &[u8], today: &str) -> Checked<Vec<Record>> {
    let file = "the records";
    if bytes.len() > MAX_BYTES {
        return invalid(file, "are too large");
    }
    let Some(whole) = std::str::from_utf8(bytes).ok().and_then(parsed) else {
        return invalid(file, "are not JSON, or have a field twice");
    };
    let fields = object(&whole, file, &["version", "records"])?;
    if fields["version"].as_u64() != Some(1) {
        return invalid("version", "is not known");
    }
    // Turned on again later, it gets another record, with another pull request.
    each(&fields["records"], "records", |value, at| {
        record(value, at, today)
    })
}

fn record(value: &Value, at: &str, today: &str) -> Checked<Record> {
    let names = ["repository", "date", "checks", "owner_approval"];
    let fields = object(value, at, &names)?;
    let text = |name: &str, is_valid: fn(&str) -> bool, why| {
        let text = fields[name].as_str().filter(|text| is_valid(text));
        text.map_or_else(
            || invalid(&format!("{at}.{name}"), why),
            |text| Ok(text.to_owned()),
        )
    };
    let date = text("date", is_date, "is not a day written as YYYY-MM-DD")?;
    // Days written like this sort by time.
    if date.as_str() > today {
        return invalid(&format!("{at}.date"), "is still to come");
    }
    let place = format!("{at}.checks");
    let checks = object(&fields["checks"], &place, &CHECKS)?;
    for (name, value) in checks {
        passed(value, &format!("{place}.{name}"))?;
    }
    Ok(Record {
        repository: text(
            "repository",
            is_repository,
            "is not the name of one repository",
        )?,
        approval: text("owner_approval", is_pull, "is not a pull request")?,
    })
}

fn passed(value: &Value, at: &str) -> Checked<()> {
    let fields = object(value, at, &["result", "evidence"])?;
    if fields["result"].as_str() != Some("pass") {
        return invalid(&format!("{at}.result"), "is not pass");
    }
    let at = format!("{at}.evidence");
    let evidence = each(&fields["evidence"], &at, |value, at| {
        let is_known = |text: &&str| {
            let commit = text.strip_prefix("commit/");
            is_pull(text)
                || commit.is_some_and(|commit| is_commit(commit) && commit.contains(|c| c != '0'))
        };
        let text = value.as_str().filter(is_known);
        text.map_or_else(
            || invalid(at, "is neither a pull request nor a commit"),
            |text| Ok(text.to_owned()),
        )
    })?;
    if evidence.is_empty() {
        return invalid(&at, "is empty");
    }
    Ok(())
}

fn is_pull(text: &str) -> bool {
    text.strip_prefix("pull/").is_some_and(is_number)
}

fn is_date(text: &str) -> bool {
    is_time(&format!("{text}T00:00:00Z"))
}

//! Boundary-safe branch-owner inference (LESSONS 2026-12-03 / 12-05). Pure string work.
use crate::core::snapshot::OwnerClaim;
use crate::core::verdict::OwnerInference;

/// Separator, trailing-separator and Windows verbatim (`\\?\`) spellings of one location
/// become identical. Nothing that could change which location is meant is touched.
fn canonical(path: &str) -> String {
    let mut p = path.replace('\\', "/");
    if p.get(..8)
        .is_some_and(|head| head.eq_ignore_ascii_case("//?/UNC/"))
    {
        p.replace_range(..8, "//");
    } else if p.starts_with("//?/") {
        p.replace_range(..4, "");
    }
    let trimmed = p.trim_end_matches('/');
    if trimmed.len() == p.len() {
        p
    } else if trimmed.is_empty() || trimmed.ends_with(':') {
        // The separator of a root ("/", "C:/") is part of its meaning.
        format!("{trimmed}/")
    } else {
        trimmed.to_string()
    }
}

/// Loosest reading (case folded, `.`/`..`/empty segments resolved). Only used to
/// detect ambiguity, never to assign an owner.
fn loose(canonical: &str) -> String {
    let lower = canonical.to_uppercase().to_lowercase();
    let root: String = lower.chars().take_while(|&c| c == '/').take(2).collect();
    let mut parts: Vec<&str> = Vec::new();
    for part in lower.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    root + &parts.join("/")
}

fn has_dot_segment(canonical: &str) -> bool {
    canonical.split('/').any(|s| s == "." || s == "..")
}

/// Owner of `branch` according to `claims`; `Unresolved` whenever it is not certain:
/// no exact claim, exact claims that disagree, or another owner's claim that might
/// mean the same location (case, `.`, `..`, doubled separators). Never a prefix match.
pub fn infer_owner(branch: &str, claims: &[OwnerClaim]) -> OwnerInference {
    let target = canonical(branch);
    if target.is_empty() {
        return OwnerInference::Unresolved;
    }
    let mut exact: Vec<&str> = Vec::new();
    let mut possible: Vec<&str> = Vec::new();
    for claim in claims.iter().filter(|c| !c.owner.trim().is_empty()) {
        let other = canonical(&claim.branch);
        if other == target && !has_dot_segment(&target) {
            exact.push(&claim.owner);
        } else if loose(&other) == loose(&target) {
            possible.push(&claim.owner);
        }
    }
    match exact.first() {
        Some(&owner) if exact.iter().chain(&possible).all(|&o| o == owner) => {
            OwnerInference::Known(owner.to_string())
        }
        _ => OwnerInference::Unresolved,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claim(branch: &str, owner: &str) -> OwnerClaim {
        OwnerClaim {
            branch: branch.into(),
            owner: owner.into(),
        }
    }

    #[test]
    fn s_alert_03_5_owner_inference_boundary_safe() {
        let alice = OwnerInference::Known("alice".into());
        let unresolved = OwnerInference::Unresolved;
        let one = |branch: &str, claimed: &str| infer_owner(branch, &[claim(claimed, "alice")]);

        // Same location, spelled differently in a way that is exact.
        for (branch, claimed) in [
            ("feature/x", "feature/x"),
            ("feature/x/", "feature/x"),
            ("feature/x", "feature/x//"),
            (r"C:\w\repo", "C:/w/repo/"),
            (r"\\?\C:\w\repo", r"C:\w\repo"),
            (r"\\?\UNC\srv\share\repo", r"\\srv\share\repo"),
            ("/", "/"),
        ] {
            assert_eq!(one(branch, claimed), alice, "{branch} vs {claimed}");
        }

        // May or may not be the same location: never guess.
        for (branch, claimed) in [
            ("feature/X", "feature/x"),
            ("C:/w/\u{c4}", "C:/w/\u{e4}"),
            ("/w/a/../repo", "/w/repo"),
            ("/w/repo", "/w/a/../repo"),
            ("/w/a/../repo", "/w/a/../repo"),
            ("/w/./repo", "/w/repo"),
            ("/w//repo", "/w/repo"),
        ] {
            assert_eq!(one(branch, claimed), unresolved, "{branch} vs {claimed}");
        }

        // Different locations: a string prefix is not ownership.
        for (branch, claimed) in [
            ("feature/x2", "feature/x"),
            ("feature/x", "feature/x2"),
            ("feature/x/sub", "feature/x"),
            ("feature", "feature/x"),
            (r"\\srv\share\repo", "/srv/share/repo"),
            ("w/repo", "/w/repo"),
            ("/", "/w"),
            ("", ""),
        ] {
            assert_eq!(one(branch, claimed), unresolved, "{branch} vs {claimed}");
        }

        // Conflicting evidence.
        let two =
            |a: &str, b: &str| infer_owner("feature/x", &[claim(a, "alice"), claim(b, "bob")]);
        assert_eq!(two("feature/x", "feature/x/"), unresolved);
        assert_eq!(two("feature/x", "Feature/X"), unresolved);
        assert_eq!(two("feature/x", "feature/x2"), alice);
        // A blank owner is no evidence.
        assert_eq!(
            infer_owner("feature/x", &[claim("feature/x", " ")]),
            unresolved
        );
    }
}

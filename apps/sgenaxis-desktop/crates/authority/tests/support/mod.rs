//! Shared by the test files; each of them uses only a part.
#![allow(dead_code)]

pub mod source;

use eluslot_authority::core::contracts::*;

pub const HEAD: &str = "1111111111111111111111111111111111111111";
const DIGEST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const FINGERPRINT: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn passed() -> GateEvidence {
    GateEvidence {
        state: GateState::Passed,
        head_sha: Some(HEAD.into()),
    }
}

fn grant() -> Grant {
    Grant {
        grant_id: "grant-1".into(),
        issuer: "owner".into(),
        subject: "agent-x".into(),
        action: "pr.merge".into(),
        resource: "example/repo".into(),
        target: "develop".into(),
        approval_ref: "approval-1".into(),
        version: 1,
        mode: GrantMode::A4,
        status: GrantStatus::Active,
        valid_from: "2026-12-01T00:00:00Z".into(),
        expires_at: "2026-12-31T00:00:00Z".into(),
        loop_fingerprint: FINGERPRINT.into(),
        policy_digest: DIGEST.into(),
    }
}

fn platform() -> PlatformStatus {
    PlatformStatus {
        head_sha: Some(HEAD.into()),
        target: Some("develop".into()),
        ci: passed(),
        acceptance: passed(),
        review: passed(),
        security: passed(),
        protection: passed(),
        no_conflicts: passed(),
        diff_paths: Some(vec!["apps/shop/src/lib.rs".into()]),
        post_merge: GateState::Pending,
        remote: RemoteState::NotApplied,
        asset: None,
    }
}

/// A `pr.merge` for which every piece of evidence passes; tests change one field.
pub fn qualified_merge_snapshot() -> RequestSnapshot {
    RequestSnapshot {
        request: AuthorityRequest {
            subject: "agent-x".into(),
            action: Action::PrMerge,
            resource: "example/repo".into(),
            target: "develop".into(),
            pr_number: Some(7),
            head_sha: Some(HEAD.into()),
            asset: None,
        },
        now: Some("2026-12-15T00:00:00Z".into()),
        grant: Some(grant()),
        identity: Some(IdentityStatus {
            verified_issuer: true,
            verified_approval: true,
        }),
        certification: Some(CertificationStatus {
            valid_certificate: true,
            loop_fingerprint_match: true,
            policy_digest_match: true,
        }),
        policy: Some(PolicyStatus {
            dispatch_enabled: true,
            budget_available: true,
            policy_digest: DIGEST.into(),
            loop_fingerprint: FINGERPRINT.into(),
            protected_paths: vec![".github/".into()],
        }),
        platform: Some(platform()),
    }
}

pub const ASSET_DIGEST: &str =
    "sha256:cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

/// An `asset.publish` for which every piece of evidence passes. What only a merge needs is
/// missing, as the read adapter leaves it.
pub fn qualified_publish_snapshot() -> RequestSnapshot {
    let mut snapshot = qualified_merge_snapshot();
    let nothing = || GateEvidence {
        state: GateState::Unknown,
        head_sha: None,
    };
    snapshot.request = AuthorityRequest {
        subject: "agent-x".into(),
        action: Action::AssetPublish,
        resource: "registry/lamp".into(),
        target: "preview".into(),
        pr_number: None,
        head_sha: None,
        asset: Some(AssetVersion {
            version: "1.2.0".into(),
            digest: ASSET_DIGEST.into(),
        }),
    };
    let grant = snapshot.grant.as_mut().unwrap();
    grant.action = "asset.publish".into();
    grant.resource = "registry/lamp".into();
    grant.target = "preview".into();
    snapshot.policy.as_mut().unwrap().protected_paths = Vec::new();
    snapshot.platform = Some(PlatformStatus {
        head_sha: None,
        target: None,
        ci: nothing(),
        acceptance: nothing(),
        review: nothing(),
        security: nothing(),
        protection: GateEvidence {
            state: GateState::Passed,
            head_sha: None,
        },
        no_conflicts: nothing(),
        diff_paths: None,
        post_merge: GateState::Unknown,
        remote: RemoteState::NotApplied,
        asset: Some(AssetEvidence {
            version: "1.2.0".into(),
            digest: ASSET_DIGEST.into(),
            manifest: GateState::Passed,
            required_gates: GateState::Passed,
        }),
    });
    snapshot
}

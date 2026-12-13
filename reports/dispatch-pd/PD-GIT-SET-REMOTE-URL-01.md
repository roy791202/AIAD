# PD-GIT-SET-REMOTE-URL-01 — developer dispatch (TDD_FAIL rework)

**Role:** development agent (not verifier). Not Done / not blue / not merge.  
**Agent:** `dev-agent-cursor-grok-4.6-PD-GIT-SET-REMOTE-URL-01`  
**BDD:** `docs/bdd/PD-GIT-SET-REMOTE-URL-01.feature` (unedited)  
**Scenarios:** PD-GIT-SET-REMOTE-URL-01-1, -2, -3  
**Branch:** `feature/PD-GIT-SET-REMOTE-URL-01-set-url`  
**Status token:** `READY_FOR_TDD`

Independent TDD (`bc-a3223b73-323d-53a8-b61e-ab9efa6d09df`) returned **TDD_FAIL** on `main` @ `962c0a6`: filter `pd_git_set_remote_url_01` matched **0** tests; Fake lacked `--push`; Std denied path did not assert `PermissionDenied`; granted path did not assert no prune.

## RED

Command (on `main` / this branch before packet tests):

```
cargo test --features std-adapters --manifest-path apps/sgenaxis-desktop/crates/sgenaxis-adapters/Cargo.toml pd_git_set_remote_url_01
```

Exit **0**. **0 passed**, 200 filtered out. Packet-named tests were missing (not a compile error).

Log: `reports/dispatch-pd/PD-GIT-SET-REMOTE-URL-01-red.txt`

This is valid RED for the TDD packet: the filter the verifier uses matches nothing until the scenario-ID tests exist. Product `set_remote_url` was already on `main`; no port/adapter method was added.

## GREEN

Same command after restoring Fake + Std packet tests:

**6 passed**, 0 failed, 0 ignored.

| Test | Adapter | Result |
|---|---|---|
| `pd_git_set_remote_url_01_1_denied_approval_does_not_change_url` | Fake | PASS |
| `pd_git_set_remote_url_01_2_approved_set_url_updates_without_fetch_side_effects` | Fake | PASS |
| `pd_git_set_remote_url_01_3_ghost_and_option_like_inputs_fail_honestly` | Fake | PASS |
| `pd_git_set_remote_url_01_1_denied_approval_does_not_change_url` | Std | PASS |
| `pd_git_set_remote_url_01_2_approved_set_url_updates_without_fetch_side_effects` | Std | PASS |
| `pd_git_set_remote_url_01_3_ghost_and_option_like_inputs_fail_honestly` | Std | PASS |

Filter `set_remote_url`: **8 passed** (packet 6 + existing collapsed Fake/Std tests).

Logs: `reports/dispatch-pd/PD-GIT-SET-REMOTE-URL-01-green.txt`, `PD-GIT-SET-REMOTE-URL-01-green-set-remote-url.txt`

## TDD_FAIL gaps closed (assertions not weakened)

1. Packet names restored so filter `pd_git_set_remote_url_01` matches 6 tests (Fake + Std).
2. Fake 01-3 asserts `--push` as a remote name fails without mutation.
3. Std 01-1 asserts `PortError::PermissionDenied` (and old URL unchanged).
4. Granted path asserts **no prune**, **no fetch**, **no push**:
   - Fake: `last_fetch` / `last_fetch_prune` none, `push_count == 0`, seeded `refs/remotes/origin/stale` kept.
   - Std: no `FETCH_HEAD`, seeded tracking ref kept, destination empty bare still has 0 commits.

Product adapters were not changed: existing `git remote set-url --` path already satisfied the assertions.

## Board

Task claimed In Progress then moved to **In Review**. **Not Done**.  
Story `S-GIT-WRITE-SET-REMOTE-URL-01` BDD rows remain `None` (this card only). Task `tdd` is therefore **not** set to Green (validate-board: Task TDD Green requires those scenario rows Green). Self-test of the packet is Green; independent verifier must re-run.

## Out of scope / NOT RUN

- GUI / Tauri IPC: NOT RUN (BDD is Port-level).
- Windows StdGitWrite host: NOT RUN (Linux cloud). File URL helper restored for Windows path `\` rejection.
- High-tier review: NOT RUN (next gate after independent TDD_PASS).
- No `.feature` edits, no skip, no new GitWritePort methods.

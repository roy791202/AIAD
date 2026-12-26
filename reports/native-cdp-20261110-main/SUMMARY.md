# Native preferences verification — D:\AIAD main repo @ HEAD (2026-11-10)

Method: real Tauri window + WebView2 remote-debugging (CDP), real IPC + FS, isolated
LOCALAPPDATA/WebView2/temp projects. No screen coordinates. exe built from
`D:\AIAD\apps\sgenaxis-desktop\src-tauri` with isolated CARGO_TARGET_DIR.

## Fix applied
`src-tauri/permissions/host.toml` — added permission `allow-project-preferences`
(load/save/presets/pick_import/create-with-preferences) + listed it in set `host-default`.
Applied to D:\AIAD working tree (uncommitted). 12 insertions.

## Result: 16 PASS / 3 FAIL / 1 NOT-COVERED

### The permission fix is confirmed working (the original native bug is fixed)
Before the patch, every preference command returned `not allowed. Command not found`.
After the patch, on the real main-repo build:
- SET01 preset draft, SET02 invalid rejected, SET03 save writes .sgenaxis/preferences.json
- SET05 stale-digest save rejected (Conflict), SET06 read-only save keeps original
- SET08 cross-project isolation (A/B independent, mismatched expected root rejected)
- SET09 reopen restores correct project values, SET10 unbound blocks save
All PASS.

### The 3 FAILs are NOT caused by this patch — they are a separate, in-progress migration
`host_create_project_with_preferences` now returns `WizardRequired`
(`crates/sgenaxis-host/src/project_new.rs:92`, project_preferences.rs:49 — Codex 11-04
"wizard gate"). The direct creator is deprecated in favour of a six-step wizard, but:
- No wizard command exists in `src-tauri/src/lib.rs` yet.
- The UI (`ui/app.js:1309`) still calls the deprecated `host_create_project_with_preferences`.

So the native "new project" flow currently always fails with WizardRequired. This is the
unfinished S3 UI migration, not a regression from the permission patch. SET11/SET12/SET14
assert the OLD direct-create contract and are now stale; SET13 "passes" only because
WizardRequired short-circuits before JSON validation (not a real validation pass).

## Impact on the two yellow board cards
- `PD-ELU-SET-RESOURCE-POLICY-01` (Settings preferences): native load/save/isolation now
  work — this card's native gap is addressed by the permission patch.
- `PD-ELU-PROJECT-IMPL-01` (project create + status): blocked on the unfinished wizard
  migration (new wizard command + UI rewire), independent of this patch.

## Not covered / not verified
- Native rfd file-picker dialog for `pick_import` (not automatable via CDP; import path
  exercised through IPC `importedJson` only).
- Independent review of this evidence. Board colour changes remain the owner's decision.

## Correction (2026-12-26)

Added later; the text above is unchanged. An independent verifier ran the check again on main `97f1e88d`:

- SET08, SET09 and SET10 are valid.
- SET11, SET12 and SET14 fail in `scripts/native_cdp_prefs_verify.cjs`, because it still calls the retired
  command `host_create_project_with_preferences`. SET13 does not count as verified there: it is refused before
  the imported text is looked at.
- With the current wizard commands, SET11 to SET14 all pass, and `native_cdp_wizard_verify.cjs` passes 9 of 9.
- The native file picker is still not verified.

The figure "16 PASS" above therefore does not mean that SET08 to SET14 all passed. The script is updated under
`PD-ELU-SET-NATIVE-SCRIPT-01`.

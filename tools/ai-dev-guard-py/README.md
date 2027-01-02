# AI Dev Guard — cross-platform Python core (opt-in, parallel)

A **product-agnostic, cross-platform** Python port of the core decision logic in
`.github/ai-dev-guard/`. It exists so the AI-dev governance pipeline can run off
Windows/PowerShell when needed, without forking the logic per product.

> **Pure increment. The PowerShell version stays authoritative.**
> This code is **not** wired into CI and does **not** replace `guard.ps1` /
> `validate-board.ps1`. Those remain the enforced gate (see
> `.github/workflows/ai-dev-guard.yml`). Adopt this Python core deliberately; it
> never runs on its own unless you invoke it.

## Layout (hexagonal)

| File | Role |
|------|------|
| `factory_config.py` | Thin contract (`FactoryConfig`, `default_config()`, `load_factory_config()`). Zero policy. Lazy: validates its own fields, never touches `board.source`. |
| `validate_board.py` | Faithful port of `validate-board.ps1`'s board rules. Public: `check_board`, `check_role`, `check_bookkeeping`. |
| `guard_core.py` | **Pure** decision core — `evaluate_guard(ctx, cfg)`. No I/O; reads a `FactoryConfig`. |
| `guard_cli.py` | I/O adapter: gathers env/git/files, prints `::error::` / `::warning::`, exits 1 on error. |
| `test_*.py` | Unit tests for the three modules. |
| `parity.py`, `parity_guard.py`, `test_parity.py` | Differential parity vs the **committed authoritative** PS1. |

## Faithfulness & scope

Parity is proven against the repo's live `.github/ai-dev-guard/*.ps1` (not a
vendored snapshot):

- **`validate_board`** — byte-faithful to `validate-board.ps1` for the ported
  functions (`Test-Board` / `Test-BoardRole` / `Test-BoardBookkeeping`).
- **`guard_core` / `guard_cli`** — faithful for the product-agnostic CORE:
  board-rule delegation, PR↔Task-card binding, protected-path labels, the
  test-disable gate, version consistency, and release/deploy CHANGELOG + bump.

### Intentionally NOT ported (stay in the authoritative PS1)

`guard.ps1` also implements two **governance-policy** modes that are deliberately
out of this product-agnostic core:

- **`board-closeout`** mode — `Test-BoardCloseout` (Owner-labelled close-out PRs).
- **Story-acceptance** PRs — `Test-StoryAcceptance` (Story ID in title, no Task).

These are *non-goals* here. The Python core is not a drop-in replacement for the
full `guard.ps1`; running it on a close-out or Story-acceptance PR would diverge
from the authoritative guard. Porting them is left to the owner as a follow-up.

## Running

```bash
# Unit tests (no pwsh needed)
python -m pytest tools/ai-dev-guard-py -q

# Differential parity vs the authoritative PS1 (needs pwsh / PowerShell 7)
python tools/ai-dev-guard-py/parity.py
python tools/ai-dev-guard-py/parity_guard.py
```

`test_parity.py` runs both harnesses under pytest and **skips** (does not fail)
when `pwsh` is absent — the same gating as `tests/test_ai_dev_guard_closeout.py`.

## Config (optional)

`guard_cli.py` reads `.ai-dev/factory-config.v1.json` when present; otherwise it
falls back to `default_config()`, which reproduces `guard.ps1`'s hardcoded
behaviour exactly. See `.ai-dev/factory-config.v1.json` for a documented example
filled with the current values — behaviour does **not** depend on that file.

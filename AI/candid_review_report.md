# Candid Review Report

- **Date**: 2026-12-04
- **Target Branch**: `fix/setup-funnel-version-gate`
- **Base (merge-base)**: `bda10a7bc`
- **Reviewed-Diff-Fingerprint**: `c3103a7bd7835787f4fc1fa3ed247a5da82f4777eb7246360cca70c3ba9f05d2`
- **Audited Files**: `scripts/setup.sh`, `AI/DECISIONS.md`, `Docs/REMOTE_COMPANION.md`, `AI/walkthroughs/290_setup_funnel_version_gate.md`, `tests/invariants/src/setup_user_phase_contract.rs`

Static review only.

## 1. Executive Summary

The change is correct and minimal. `bash -n scripts/setup.sh` passes. `tailscale_recent_enough` and the new `tailscale_below_floor` are defined (lines 598 and 615) above `resolve_features` (620), and the first top-level call of `resolve_features` (line 704, early option validation) comes after both. Every later call site runs from functions invoked after `TAILSCALE_VERSION` is set at line 3300. At line 704 `TAILSCALE_VERSION` is unset, and `${TAILSCALE_VERSION:-}` is `set -u` safe, so the check is skipped and not gated, as intended. The moved function is byte-identical apart from its comment ("client" became "daemon"). `tailscale_version` prints `unknown` when the daemon is unreadable, so the "no readable version" case is gated. The "not installed" case is exempt. The gate fires only when the value is true, the flag is not `on` and the file value is not `true`, which matches the owner's three choices. `camera_view_funnel` follows through its existing prerequisite. The note text goes through `FEATURE_NOTE`, so it appears in the plan, and the test asserts it. Existing tests are untouched: the diff only appends. The ADR matches the behavior. All text is English.

## 2. Findings

1. **MINOR** - A user-written config with an `[android]` table and no explicit `allow_funnel = true`, behind an old or unreadable daemon: Funnel now resolves to false, so the `[android]` preflight refuses setup (`preflight_fail`, exit). This is acceptable. `soos-remote` itself rejects `[android]` without `allow_funnel = true` (exit 78), so such a file was already unusable. A setup-managed file always writes `allow_funnel` explicitly, and an explicit `true` is kept. The message "keep Funnel on" is slightly misleading in this case, because the real fix is to upgrade Tailscale or pass `--funnel on`. No change is required.
2. **MINOR** - Interactive `ask_features` is unaffected. `allow_funnel` is not an asked key, and the gate runs inside each `resolve_features` pass, so it stays consistent.
3. **SUGGESTION** - The moved function leaves an extra blank line at its old location, before the "Guided steps" comment (two consecutive blank lines). It is cosmetic.
4. **SUGGESTION** - The first new test builds a second harness with an odd `let forced = ...; let mut forced = forced;` rebind. It works and is cosmetic only.
5. **SUGGESTION** - The end-of-setup warning at about line 3861 still tells the user to "upgrade it first". That is consistent with the new plan note, so no change is needed.

**VERDICT: APPROVED**

# Candid Review Report

- **Date**: 2026-12-04
- **Target Branch**: `fix/setup-tailscale-daemon-version`
- **Base (merge-base)**: `c105ce94e`
- **Reviewed-Diff-Fingerprint**: `8a4cfbb946145561e9c16d804f2804c7c17e148effe630d1ac00f3b236ef0568`
- **Audited Files**: `scripts/setup.sh`, `scripts/install_remote.sh`, `Docs/REMOTE_COMPANION.md`, `AI/walkthroughs/289_setup_tailscale_daemon_version.md`, `tests/invariants/src/lib.rs`, `tests/invariants/src/setup_tailscale_daemon_contract.rs`

Static review only.

## 1. Executive Summary

`tailscale_version` now runs `tailscale version --daemon` and returns the `Daemon:` value, so the 1.102.4 floor is compared with the running tailscaled (GitHub #630). The shell is sound under `set -euo pipefail`. Existing contracts still hold. Only tests are added, and `lib.rs` gains one `mod` line. No CRITICAL or MAJOR finding.

## 2. Findings

1. **SUGGESTION**: Shell correctness is fine. The here-string appends a newline, so a last line without one is still processed. `[[ -z ]] && first=...` is exempt from `set -e` and the `case` ends the loop body with status 0. The `${daemon#"${daemon%%[![:space:]]*}"}` leading-space trim is correct. `clean_value` is safe, quote-stripped and capped at 80 characters.
2. **SUGGESTION**: A tailscale that rejects `--daemon` (non-zero exit) leaves `out` empty, so the result is `unknown` and the guide warns. This is fail-safe and acceptable.
3. **SUGGESTION**: Daemon down or unreachable prints `Daemon:` with no value or no Daemon line, so the result is `unknown`. This is correct and fail-closed.
4. **SUGGESTION**: Existing contracts hold. The `setup_user_phase_contract` stub matches `$1 == version` and prints a bare version, so `version --daemon` works, and the "only `tailscale version`" checks look at the subcommand word only. The SCN scanners (`followed_by_version`, setup_contract line 2001) accept extra flags after `version`. The `remote_security_hardening_contract` test_rsh_s2 installer echo still contains `tailscale version` and the floor.
5. **MINOR**: Test `test_setbc01_setup_runs_only_tailscale_version` only asserts that the source contains `tailscale version --daemon`. Its name overstates what it checks, since the "only version" rule is enforced elsewhere. Consider renaming it to `..._setup_uses_daemon_flag`.
6. **SUGGESTION**: New test module hygiene is fine. The stub dir is per-tag and per-pid with a Drop guard cleanup. The sed range extraction of `run_bounded`, `clean_value` and `tailscale_version` is sound (`{{` in `format!` renders `{`). The stub rejects any form other than `version --daemon` (exit 9). The module has the allow and reason attributes. Stub output is single-quote-free, so shell quoting is safe.
7. **SUGGESTION**: English-only policy respected. The walkthrough, docs and installer text are in English. `bash -n` passes on `scripts/setup.sh` and `scripts/install_remote.sh`.
8. **SUGGESTION**: Re-checked after the second rebase onto the new `origin/main` (which merged #603 and #540). The three-dot diff and the direct `origin/main` vs `HEAD` diff touch the same files, so nothing from main is reverted, including the #610 and #603 sentences in `Docs/REMOTE_COMPANION.md`. The branch contains only the #630 change (the setup.sh function, the installer hint, the two version-check sentences in the docs, the new test module with its mod line, walkthrough 289), plus this report.

**VERDICT: APPROVED**

# Candid Review Report

- **Date**: 2026-12-01
- **Target Branch**: `fix/setup-remote-defaults`
- **Base (merge-base)**: `3b6f612`
- **Reviewed-Diff-Fingerprint**: `07045430c7002d4eafba28c9be64d57de812a6e64dd7af22dae3adea576b7176`
- **Audited Files**: `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/259_setup_remote_defaults.md`, `Docs/GUI_APPLICATION.md`,
  `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/REMOTE_COMPANION.md`, `README.md`,
  `android/app/src/main/res/values/strings.xml`, `crates/gui/src/onboarding.rs`,
  `crates/gui/src/onboarding_view.rs`, `crates/gui/tests/onboarding_feature_tests.rs`,
  `crates/remote/assets/app.js`, `crates/remote/tests/setup_render_tests.rs`,
  `scripts/install_remote.sh`, `scripts/setup.sh`, `tests/fixtures/setup/remote.toml`,
  `tests/fixtures/setup/remote_android.toml`, `tests/fixtures/setup/remote_carried.toml`,
  `tests/invariants/src/readme_contract.rs`, `tests/invariants/src/setup_deps_contract.rs`,
  `tests/invariants/src/setup_user_phase_contract.rs`

## 1. Executive Summary

**Rebind after rebase (2026-12-01).** The branch was rebased from merge-base `0cd12be` (approved
tip `019801c`) onto `origin/main` `3b6f612`, which adds #657 (macOS port documentation, ADR and
invariants) and #651 (security batch 2, `crates/remote` tailnet limiters and sign-out push
clean-up). Evidence that the reviewed change is unchanged:

- `git diff 0cd12be 019801c` and `git diff origin/main HEAD` are line-for-line identical once
  context, `@@`, `index` and header lines are dropped and this report and
  `AI/plan_evaluator_report.md` (excluded from the fingerprint) are ignored. The same 22 files
  are audited.
- `AI/DECISIONS.md` and `AI/VERIFICATION_MATRIX.md` gain only this branch's appended ADR and
  `SRD` component; the only pre-existing rows edited are the branch's own SET38 and RDM12. The
  rebase dropped the blank line before the `setup-remote-defaults` matrix heading; it is restored.
- Overlap with #651: both change `crates/remote/assets/app.js` and `Docs/REMOTE_COMPANION.md`, in
  disjoint places (#651: `dropPushSubscription`/`requestLogout` and sections 2, 2a revocation,
  2b limiter text, 2d, 8; this branch: the Funnel tour Off line and sections 2b/2a setup text).
  The RTI1-RTI9 needles and section headings that #651 pins are untouched by this branch;
  `setup_render_tests.rs` does not use the `common/harness.rs` that #651 changed. No code
  conflict. `cargo fmt --all --check` passes. The findings and verdict of round 2 carry over.

This is a fresh review with no prior context, run after the branch was rebased onto `origin/main`
`3f7fbf5`. The rebase voids the previous round's fingerprint. The scope is security review batch 3
(GitHub #480: #548 GUI-03, #597 RCFG-02, #625 SETB-01, #626 SETB-02, #627 SETB-03, #629
SETBB-01). The diff changes only:

- the setup and installer scripts,
- the GUI onboarding text and the web and Android tour text,
- fixtures, tests and documentation.

No PAM, FFI, daemon or protocol code changes.

- SETB-01: `allow_unlock` and `camera_view_funnel` move to `ASKED_KEYS`. `resolve_features` turns
  them on only through their `on` option, an explicit `true` in the existing file, or a `y`/`yes`
  to a dedicated interactive question (default no). An absent key resolves to `false`.
- SETB-02 / SETBB-01: `toml_scan_line` replaces the delimiter-counting heuristics (`count_of`,
  `bracket_depth`). It is a character lexer whose state carries across lines. It closes multi-line
  basic and literal strings only at their own delimiter, applies escapes in basic strings only,
  and tracks comments, single-line strings and `[`/`{` depth. It runs on every top-level line,
  dotted keys included. Any construct it cannot model, or a string or array still open at end of
  file, forces all seven feature keys to `false`.
- RCFG-02: five hardening and privacy keys are carried over under a strict grammar.
  `allowed_hosts` is written as `["<rp_id>"]`. A `credentials_path` that setup cannot carry over
  refuses the run with exit 2, before any change. The default render does not add an
  `allowed_hosts` pin; this is explicitly deferred (see MINOR-1).
- SETB-03: setup.sh and install_remote.sh print `tailscale serve status` first and state that
  Funnel publishes every port-443 handler. A warning lists what becomes reachable.
- GUI-03: the Off text no longer claims the page is reachable from the tailnet only. The tour
  shows the follow-up commands `tailscale funnel --https=443 off` and `tailscale serve --bg`. The
  GUI still runs no Tailscale command.

No CRITICAL or MAJOR finding. Four MINOR findings are recorded below.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

From `grep` over `target/candid_diff.patch`:

- **Test files touched**:
  - `crates/gui/tests/onboarding_feature_tests.rs` (additions only)
  - `crates/remote/tests/setup_render_tests.rs`
  - `tests/fixtures/setup/remote.toml`
  - `tests/fixtures/setup/remote_android.toml`
  - `tests/fixtures/setup/remote_carried.toml` (new)
  - `tests/invariants/src/readme_contract.rs`
  - `tests/invariants/src/setup_deps_contract.rs`
  - `tests/invariants/src/setup_user_phase_contract.rs`
- **Removed or changed assertion lines**:
  - `setup_render_tests.rs`: `assert!(config.allow_unlock)` becomes `assert!(!config.allow_unlock)`,
    and `assert!(!config.camera.funnel)` is added. The all-on assertions are kept. They move onto
    `fixture_all_on()`, which first asserts that both keys are `false` in the fixture, then flips
    them.
  - `setup_deps_contract.rs` SDP16: `[true; 7]` becomes `[true, false, true, true, true, true, false]`.
- **Other changed expected values**: I inspected every changed expected-value array in SDP9,
  SDP10, SDP14, SDP16, SDP18, SDP27, SET-U5, SET-U6, SET-U9, SET-U12, SET-U20 and RDM12. Each
  change does one of two things only:
  - flips index 1 (`allow_unlock`) and/or index 6 (`camera_view_funnel`) from `true` to `false`;
  - removes `allow_unlock` from the SDP9 "turned on by setup's default profile" list.

  This is exactly the owner-approved migration to the new OFF defaults of the two keys (ADR
  2026-11-20, walkthrough 259). No other key, exit code, mode, plan text or refusal expectation
  changed. RDM12 still compares an exact vector (`["allow_funnel", "camera_view"]`), so it is not
  loosened.
- **Setup-only changes (assertions untouched)**: SET-U8 and SET-U22 pass `--remote-unlock on` to
  the first run (SET-U8 also passes `--camera-view-funnel on`). The later GUI turn-off and the
  restarting second run therefore still exercise the same behavior as before.
- **New escape hatches** (`#[ignore]`, `should_panic`, tolerance): none. **Inline `mod tests`
  changes**: none.
- **New tests**: SRD1-SRD9 in `setup_deps_contract.rs`; `test_srd6_carried_render_is_accepted`,
  which runs the real soos-remote parser on the carried fixture;
  `test_obt_internet_access_off_names_the_public_listener`.

**Red check by this reviewer**: I reverted `scripts/setup.sh` to `origin/main` and ran the SRD
tests. SRD1-SRD8 fail (8 failed). SRD9 only checks that documentation exists, so it passes on the
docs alone. Each SRD4 row expects an explicit `false` (`allow_funnel` or `camera_view`) after the
line that desynchronises the base parser. The base reader loses that `false`, so every row fails
against the base reader itself, not only through the new defaults.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Upgrade path**: a managed file written by an older setup with `allow_unlock = true` keeps
  that value, because an explicit `true` is honoured. This matches the issue wording ("an absent
  key is never switched on"). The existing exposure stays until the owner turns it off
  (MINOR-3). PASS.
- **Managed file with the two lines deleted by hand**: the rewrite writes `false` (SRD2). PASS.
- **`ask_features`**:
  - It asks only when no flag and no file value decides the key, and when the key's prerequisites
    are on (`camera_view_funnel` needs `camera_view` and `allow_funnel`).
  - A conflict inside it is left to the caller's `resolve_features`, which refuses correctly.
  - It runs only when stdin and stdout are TTYs and neither `--yes` nor `--dry-run` is given.
  - `resolve_companion` calls it once, and `resolve_companion` itself runs once.
  - A failed `read` (EOF) counts as no.

  PASS.
- **`toml_scan_line`**: I traced it on these inputs:
  - a `'''` literal string that contains `"""`;
  - `"""x""""` (the content is `x"`; a run of 4 quotes closes it);
  - `\"""` inside a multi-line basic string (the escape is skipped and the string stays open);
  - `'a\'` (literal strings have no escapes, so it closes);
  - `#` inside strings;
  - the empty string `""`;
  - `"""` closed, then `[x]` on the next line (a real table header, handled correctly);
  - runs of 6 or more quotes (set the bad-construct flag);
  - inline tables.

  All match TOML 1.0. PASS.
- **Constructs the reader cannot model** set `USER_UNMODELED`. All seven `FILE_BOOL` entries are
  set to false and marked present, so no question is asked and no key is named as default-on.
  `on` flags still win, since they are explicit owner intent. PASS.
- **`classify_remote_config`** accepts the carried keys only in their exact rendered spelling,
  and `allowed_hosts` only as `["<rp_id>"]` after `rp_id` has been read. A carried render is
  therefore stable: setup reports "already done" and the SRD6 snapshot is unchanged. PASS.
- **Bounds of carried values** match soos-remote: `MAX_LOCK_SCREEN_PROGRAMS` 4,
  `MAX_LOCK_SCREEN_PROGRAM_LEN` 4096, `MAX_CREDENTIALS_PATH_LEN` 4096. The soos-remote parser
  accepts the carried fixture (`test_srd6_carried_render_is_accepted`). PASS.
- **RCFG-02** is only partly fixed: the default render never pins `allowed_hosts` (MINOR-1).

### PAM Concurrency & Deadlines

Nothing under `crates/pam` changes, and no blocking call is added to the PAM path. N/A, PASS.

### Panic Safety & Fail-Closed

- No `unwrap`, `expect` or `panic!` is added to production Rust. `onboarding.rs` and
  `onboarding_view.rs` add a `match` and an `if let`. No path to `PAM_SUCCESS` is touched.
- setup.sh runs under `set -euo pipefail`. The `[[ ... ]] && ask_features` form and the
  `|| return 0` and `|| answer=""` guards do not trigger errexit, and
  `carried="$(carried_value ...)" || carried=""` is guarded.
- Every ambiguity in the reader resolves toward features off (fail-safe), never toward on.

PASS.

### Test Integrity & Anti-Weakening

See section 2. Every changed expectation belongs to the approved OFF-default migration. The new
tests fail against the base implementation, and the soos-remote parser checks the carried
render. PASS.

### Memory, Bounds & Secrets

- `head -c` still bounds the reader by `MAX_REMOTE_CONFIG_BYTES` (16 KiB). Nothing is sourced or
  evaluated.
- Carried values are limited to paths made of `[A-Za-z0-9._/@+-]`, a fixed enum, or a boolean.
  No quote or newline can be injected into the rendered TOML.
- No value is printed. Plan notes name keys only. SRD5 and SRD6 assert that the sentinel, an
  unclosed value and the credentials path never reach the output.
- The per-character bash lexer is quadratic on very long lines. I measured about 6 s on a single
  16 KiB line (MINOR-2). It only reads a file the owner owns, and the size is bounded.

### Supply Chain & Automation

No change to `Cargo.*`, `deny.toml`, `.github/` or the hooks. The only Tailscale command setup
runs is still `tailscale version`. The removal command is referenced, not printed, so SET3 is
unchanged. SRD3 needs util-linux `script` on the test host (MINOR-4). PASS.

### English-Only Policy

All code, comments, docs, test names and commit messages are in English. There is no owner-host
data: a grep of the added lines for home paths, user names, real tailnet names and
`target/security-review` content found nothing. Examples use `pc.tail1234.ts.net` and
`example.com`. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR-1]** `scripts/setup.sh:1551` (`render_remote_config`): `allowed_hosts` is pinned only
  when the existing file already sets it. A fresh or managed render still writes no
  `allowed_hosts`. Writing it was the first half of #597's recommendation and of #480's "pins
  `allowed_hosts` to `rp_id`".
  - The deferral is documented (walkthrough 259 §9; the commit body says "partly").
  - The impact is low, because the passkey routes bind Origin to `rp_id`.
  - **Required**: do not mark #597 done when syncing. Keep it open, or close it with the owner's
    written rationale, until the owner decides on the default pin.
- **[MINOR-2]** `scripts/setup.sh` `toml_scan_line`: the per-character loop uses `${s:i:1}`,
  which is O(n^2) in a UTF-8 locale. A single 16 KiB line takes about 6 s. The input is bounded
  and owner-only, but raising `MAX_REMOTE_CONFIG_BYTES` later would make this worse. Optional
  fix: run the lexer under `LC_ALL=C`, or process the line in chunks.
- **[MINOR-3]** `scripts/setup.sh` `resolve_features`: installs created under the previous
  default keep `allow_unlock = true` and `camera_view_funnel = true` on re-run, because an
  explicit `true` is kept by design. The Funnel risk line lists them, but nothing tells the owner
  that an older default turned them on. Suggestion: print a one-line plan note when an asked key
  is `true` in a managed file.
- **[MINOR-4]** `tests/invariants/src/setup_deps_contract.rs` `run_tty`: SRD3 `expect`s util-linux
  `script` at `/usr/bin/script` or `/bin/script`. On a CI or container image without it, the test
  fails instead of skipping with a clear message. This is acceptable on the current CI images.

## 5. Final Verdict

**VERDICT: APPROVED**

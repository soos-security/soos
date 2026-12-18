# Candid Review Report

- **Date**: 2026-12-18
- **Target Branch**: `feat/setup-phone-pairing`
- **Base (merge-base)**: `56ddd0df`
- **Reviewed-Diff-Fingerprint**: `4b7874046b887262cd62ef0ce5b62e2f6ebe3779bfefdf1f2657bba4b5d80776`
- **Audited Files**:
  - `AI/DECISIONS.md`
  - `AI/VERIFICATION_MATRIX.md`
  - `AI/walkthroughs/434_setup_phone_pairing.md`
  - `Docs/PACKAGING_AND_PROVISIONING.md`
  - `Docs/REMOTE_COMPANION.md`
  - `README.md`
  - `crates/setup-tui/src/command.rs`
  - `crates/setup-tui/src/progress.rs`
  - `crates/setup-tui/tests/it/command_tests.rs`
  - `scripts/setup.sh`
  - `scripts/setup_android_app.sh` (new)
  - `scripts/setup_exposure.sh`
  - `tests/invariants/src/setup_deps_contract.rs`
  - `tests/invariants/src/setup_user_phase_contract.rs`

## 1. Executive Summary

The branch (GitHub #707 and #735, owner decisions of 2026-12-13) replaces the end-of-run
`soos-remote enroll-code` call of an interactive local-seat `setup.sh` run with
`soos-remote phone` (pairing QR code on the terminal). It adds a user-level helper,
`scripts/setup_android_app.sh`, that installs the release Android APK over USB only after a
SHA-256 check and an `apksigner` single-signer check against the pinned
`BUILT_IN_ANDROID_CERT_FINGERPRINT`. It saves a Funnel "N" answer when `remote.toml` was already
up to date, and maps setup exit 6 to `SetupOutcome::PamRolledBack` in `soos-setup`. I found no
path that installs an unverified APK, no leak of the one-time code, and no root path. The
findings are three SUGGESTIONs; the earlier MINOR is resolved by main.

Re-bound after the rebase onto `56ddd0df` (#856, CI signing of the release APK): `git range-diff`
shows commits 1–3 identical and commit 4 changed only in the context lines of
`Docs/REMOTE_COMPANION.md`. There are no duplicate ADR lines, matrix rows (SPP1–SPP6, STX24 once
each) or walkthrough numbers (433 is #856, 434 is this branch). The `.sha256` file #856 publishes
(`sha256sum` output) and the pin rules of `scripts/android_release_fingerprint.sh` match what the
helper parses. The `setup`, `stx` and `spp` filters were re-run after the rebase: 229, 25 and 2
passed.

Tests run (shared target `/home/willi363/projet/soos-wf/target`, under the build lock, sources
touched first): `cargo test --locked -p soos-invariants --all-features --lib` with the filters
`setup` (229 passed), `stx` (25 passed) and `spp` (2 passed); `cargo test --locked -p
soos-setup-tui` (61 passed). No failures.

Re-bound again after commit `5f523800` (CI clippy `type_complexity`): it only names the SPP4
skip-case tuple type (`type SkipCase<'a> = (Vec<(&'a str, &'a str)>, &'a str, bool);`). The
cases and assertions are unchanged.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:

- Test files touched: `crates/setup-tui/tests/it/command_tests.rs`,
  `tests/invariants/src/setup_deps_contract.rs`,
  `tests/invariants/src/setup_user_phase_contract.rs`.
- No new `#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance or epsilon.
- Removed or changed assertions, each tied to the owner decision of 2026-12-13 (QR code instead
  of the typed code) or to a documented follow-up:
  - **U1 (M16)**: "exactly one executed `enroll-code` in `show_enroll_code`" becomes "exactly one
    executed `"${BIN_DIR}/soos-remote" phone` in `show_phone_pairing`; `enroll-code` appears only
    quoted". The guard list (interactive, local seat, companion OK, serve running, handler ours)
    and the "no redirection, pipe or substitution" check are kept, and the call line is now
    pinned exactly. This is as strict as before, or stricter. Narrow.
  - **STX24 (`test_stx_b18_*`)**: the stub that printed `CODE-424242` on any stdout becomes a
    `phone` stub that prints a sentinel only when its stdout is a pty, run under `script`. This
    is stronger: it now proves the output reaches the terminal directly, not just that it
    appears. Every negative guard case still asserts "not called and nothing printed". Narrow.
  - **STW7**: `(Some(6), Unknown, false)` becomes `(Some(6), PamRolledBack, true)`, and the count
    of distinct summaries goes from 10 to 11. This follows directly from the new variant
    (exit 6 is the documented code of #854). The new STW7b pins the summary text and
    `failure_step`. Narrow.
  - **SDP2 and SDP3**: the list of scanned scripts gains `scripts/setup_android_app.sh`. This
    widens the checks.
- New tests: `test_spp1_setup_starts_the_helper_only_with_adb`,
  `test_spp_usb_install_only_of_a_verified_apk` (stubbed `adb`, `curl` and `apksigner` with a
  restricted `PATH`, covering the success path and every skip), the `already done` → `rewrite`
  case in STX-B17, and STW7b.

No test was weakened.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Funnel "N" follow-up: the plan (`CONFIG_ACTION`) is computed before the y/N question at line
  ~4702, so a managed file that matched the old `allow_funnel = true` was left "already done".
  Now "N" turns it into `rewrite` and clears `UNITS_CURRENT`, so the file is rewritten and the
  units are restarted. "y" leaves the plan unchanged (tested both ways). The printed plan is
  already on screen at that point, which is acceptable: the info line explains the save.
  PASS.
- `install_android_app_usb` runs before the serve/handler guard, so the USB install also works
  when the handler is not ours. This matches SPP1 and the docs. PASS.
- `soos-remote phone` exists (`crates/remote/src/main.rs`, `Command::Phone`; `phone.rs`), and
  its fallback message names `soos-remote phone` and `enroll-code`. PASS.
- `PamRolledBack` is wired into `from_exit`, `retry_makes_sense`, `summary` and
  `failure_step` (same branch as `Failed`). PASS.

### PAM Concurrency & Deadlines
- `crates/pam` is not touched. Every external call of the helper is bounded: `adb devices`
  10 s, `curl --max-time 120 --connect-timeout 15`, `apksigner` 60 s, `adb install` 180 s, each
  with `--kill-after=5`. PASS.

### Panic Safety & Fail-Closed
- Could an unverified APK be installed? `adb install` is reachable only after all of these:
  `curl` exit 0 for both files; a regular, non-symlink file of non-zero size within the cap; an
  `expected` digest matching `^[0-9a-f]{64}$`; `sha256sum` equal to it; `apksigner verify` exit
  0; exactly one `certificate SHA-256 digest:` line, which must be the `Signer #1` form; and
  that digest equal to a pin that is 64 hex digits and not all zeros. An empty `got` or
  `digest` never equals a validated 64-hex value. PASS.
- Attacks on the `apksigner` output, tried with the parsing loop under bash:
  - A DN containing the text `certificate SHA-256 digest: <pin>` on the DN line: the DN line
    counts as a non-`Signer #1` digest line, so `signers` is at least 2 → reject.
  - A DN with an embedded newline that forges a full `Signer #1 certificate SHA-256 digest:
    <pin>` line: apksigner always prints the real digest line too, so `signers` is 2 → reject.
  - Two signers, a source stamp, or v3.1 rotation lines: extra digest lines → reject. This
    fails closed; an APK with key rotation would also be refused, which is acceptable.
- Pin parsing: exactly one declaration, at most 40 lines, a strict regex for 32 byte literals,
  and the placeholder detected both as `[0; 32]` and as 64 zeros. A second declaration →
  return 2 → skip. PASS.
- The helper always exits 0 (2 for a usage error), and `setup.sh` calls it with `|| true`, so it
  can never fail setup. PASS.

### Test Integrity & Anti-Weakening
- See §2. The new helper tests use stubs on a restricted `PATH`, so the host `adb` never runs.
  They assert "no install" on every skip, so a wrong implementation that installs before
  verifying would fail them. PASS.

### Memory, Bounds & Secrets
- One-time code and QR code: `soos-remote phone` writes straight to the inherited terminal,
  with no pipe, variable, `tee` or log. `INTERACTIVE` needs `-t 0 && -t 1` and no `--yes`, and
  `soos-setup` (which pipes stdout) always passes `--yes`, so the QR code never goes through the
  wizard's pipe. PASS.
- Temp files: `umask 077` plus `mktemp -d` gives a 0700 directory owned by the user. The APK is
  verified and installed from the same path inside it, and only the same user (who is already
  running the helper) could swap it. No TOCTOU across a trust boundary. The directory is
  removed after `fetch_verify_install`. PASS, apart from SUGGESTION S2.
- `curl`: `-q` comes first, so `~/.curlrc` is not read. It uses `--proto =https`,
  `--proto-redir =https`, `--tlsv1.2`, `--max-redirs 5` and `--fail`, with stdin from
  `/dev/null` and stderr discarded. PASS, apart from SUGGESTION S1.
- Root: the helper refuses uid 0, and `setup.sh` starts it only when `IS_ROOT != true`. No root
  path or system file is touched. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml` or `.github/` change. The release URL is the same constant as
  `ANDROID_APK_URL` in `app.js` and `Docs/RELEASING.md`. The new tools (`adb`, `apksigner`,
  `sha256sum`) are declared optional in the helper's `REQUIRED_TOOLS` and checked by SDP3.
  Setup never installs `adb`. PASS.

### English-Only Policy
- Code, comments, docs, the walkthrough and the commit subjects are all in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR, RESOLVED]** `scripts/setup_android_app.sh:14` names
  `scripts/android_release_fingerprint.sh`, which was missing before the rebase. Main now has
  it (#856), and its rules match the helper's parser. The walkthrough sentence "that script is
  not on `main` yet" is now outdated (cosmetic).
- **[SUGGESTION]** (S1) `scripts/setup_android_app.sh` `download` — older curl releases (before
  8.4) apply `--max-filesize` only when the server sends `Content-Length`. Without it, the
  post-download size check comes after the write, so the disk is bounded only by
  `--max-time`. GitHub sends `Content-Length`, so the risk is low. A streaming cap, for example
  `head -c $((max+1))`, would make the bound independent of the curl version.
- **[SUGGESTION]** (S2) `install_app` — add `trap 'rm -rf -- "${work}"' EXIT INT TERM`, so a
  Ctrl-C during the download does not leave the private directory behind. It is 0700 and holds
  no secret, so this only affects tidiness.
- **[SUGGESTION]** (S3) The digest parsing takes `${line##*digest:}`, which is permissive.
  Matching the whole line against `^Signer #1 certificate SHA-256 digest: [0-9a-fA-F:]+$` would
  make the intent explicit. The current logic is already safe, because the real digest line
  always adds a count (see §3).

## 5. Final Verdict

No CRITICAL or MAJOR finding. Every assertion change is narrow and tied to the owner decision
of 2026-12-13 or to the documented #854/#855 follow-ups. The APK install is fail-closed.

**VERDICT: APPROVED**

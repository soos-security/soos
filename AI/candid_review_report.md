# Candid Review Report

- **Date**: 2026-12-18
- **Target Branch**: `chore/soos-cli-wording`
- **Base (merge-base)**: `a71fbc91` (equals `origin/main` after `git fetch`)
- **Reviewed-Diff-Fingerprint**: `80b909581550180de2030971082d7f7f15661003d13af71cf54582f0b61fe129`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/walkthroughs/446_soos_entry_point_wording.md,
  Docs/DAEMON.md, Docs/ENROLLMENT_CLI.md, Docs/GUI_APPLICATION.md, Docs/LOCKSCREEN_WIDGET.md,
  Docs/NETWORK_LOCK.md, Docs/PACKAGING_AND_PROVISIONING.md, Docs/REMOTE_COMPANION.md, README.md,
  crates/biometric-store/src/error.rs, crates/enrollment-cli/src/{error,keys,rekey}.rs,
  crates/enrollment-cli/tests/{enroll_camera_busy_tests,rekey_tests}.rs,
  crates/gui/src/{app,camera_mode,feature_control,intruder_switch,lock_eyes_switch}.rs,
  crates/gui/tests/it/{camera_source_tests,intruder_switch_tests,lock_eyes_switch_tests}.rs,
  crates/remote/assets/app.js, packaging/arch/PKGBUILD, scripts/setup.sh,
  tests/fixtures/setup/remote*.toml (6 files),
  tests/invariants/src/{companion_wording_contract,entry_point_wording_contract,lib,lock_state_contract,remote_tour_contract,setup_deps_contract,setup_user_phase_contract}.rs

## 1. Executive Summary

A wording sweep (GitHub #832 PR 4): user-facing text names the desktop app "the soos desktop app"
or its command `soos` instead of `soos-gui`; `setup.sh` gains one summary line naming `soos` and
`soos-cli`; README Quick Start gains the `soos-cli admin|enroll` forms. No control flow, constant
used as a key, or protocol string changed. Every migrated assertion is equivalent or stricter. One
MINOR side effect of the generated `remote.toml` comment change was found in the first pass
(fingerprint `d934f803…`) and is now documented by commit `490b550a` (re-review delta below). No CRITICAL or
MAJOR finding.

## 2. Test Changes (mechanical listing)

`grep` of the frozen patch: no new `#[ignore]`, `should_panic`, tolerance or `cfg(any())`; two
removed lines containing `assert`, both migrated in place:

- `enrollment-cli/tests/rekey_tests.rs` (KPR11): `contains("soos-gui")` -> `contains("the soos desktop app")`. Equivalent; production hint changed accordingly.
- `enrollment-cli/tests/enroll_camera_busy_tests.rs` (ECB1, 2 needles): `"soos-gui"` -> `"the soos desktop app (soos)"`. Stricter (longer needle).
- `gui/tests/it/intruder_switch_tests.rs` (ITA17), `lock_eyes_switch_tests.rs` (LEY5): exact `ROOT_REFUSAL` literal follows the constant. Equivalent exact-equality check.
- `gui/tests/it/camera_source_tests.rs`: negative check now rejects both "restart soos-gui" and "restart this app". Stricter.
- `invariants/lock_state_contract.rs` (RVI): needle moved to the new Docs sentence. Equivalent.
- `invariants/companion_wording_contract.rs` (CWD1/CWD3): the "every feature" detector now flags both names (stricter); CWD3 forbids three spellings instead of one (stricter); `GUI_SWITCHES` needle is longer than the old one; detector self-tests added.
- `invariants/remote_tour_contract.rs` (PTR-S5, PTR-S10): needle `soos-gui` -> `Features in the soos desktop app` (stricter, longer); new assertion that no "where" line contains `soos-gui` (stricter); PTR-S10 needle follows Docs section 2k.
- `invariants/setup_deps_contract.rs`, `setup_user_phase_contract.rs`: the byte-exact expected render of the managed `remote.toml` follows the new comment; fixtures updated identically. Byte equality kept.
- New `entry_point_wording_contract.rs` (EPW1-EPW3 + detector test), registered in `lib.rs` under `cfg(all(test, unix))`.

Every change is justified by the ADR amendment "[2026-12-18] Wording Sweep of the Entry Points"
and matrix rows EPW1-EPW3. No weakening found.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tried: is any changed message matched by string elsewhere (GUI parsing `soos-enroll` stderr, web app, Android, `tests/browser`)? `grep` of every changed literal: `KeyInUse` is matched by enum variant only; `ROOT_REFUSAL` is used by constant; `tests/browser` mentions `soos-gui` only in header comments. PASS.
- Tried: `setup.sh` logic. Only `printf`/`info`/`warn` texts and a heredoc rewrap changed plus one new `info` line in `print_summary`; the alias link check `/bin/soos-gui` untouched; `bash -n` OK. PASS.
- Tried: web-app integrity pins. `app.js` is served by `include_bytes!` (`crates/remote/src/assets.rs`), no SRI/hash in `index.html`, `sw.js` uses `cache: "no-store"` and has no cache version. Nothing to move. PASS.
- Tried: managed `remote.toml` detection after the comment change. `read_remote_config` checks only the first-line marker and skips comment lines, so an existing file stays `managed`; however `cmp -s` against `render_remote_config` (scripts/setup.sh:3407) now differs for every existing install. FINDING (MINOR, below).
- ROOT_REFUSAL wording "Run soos as your own user ..." names the real program (`soos`), correct.
- History records: AI/DECISIONS.md and AI/VERIFICATION_MATRIX.md only append; no older ADR/walkthrough edited. Docs edits are present-tense descriptions; "the soos-gui tour is PR 1" became "the soos desktop app tour is PR 1" (historical reference, harmless). PASS.
- Remaining `soos-gui` mentions in setup.sh: only full-line comments and the alias check (EPW1 enforces). PASS.

### PAM Concurrency & Deadlines
No change under `crates/pam`. N/A, PASS.

### Panic Safety & Fail-Closed
Only string literals changed in production Rust; no new `unwrap`/indexing; `format!` arguments unchanged. PASS.

### Test Integrity & Anti-Weakening
See section 2; each migrated check is equivalent or stricter. EPW1 would fail on a reintroduced `info "... soos-gui ..."` (detector self-test covers it). Ran: invariants `--lib` filters `entry_point_wording` (4), `companion_wording` (7), `remote_tour` (11), `lock_state` (11), `setup_deps` (50), `setup_user_phase` (61) all pass; `soos-enrollment-cli` `rekey_tests` (14) and `enroll_camera_busy_tests` (3) pass; `soos-gui --test it` filters `ita17 ley5 block_messages` (16) pass. PASS.

### Memory, Bounds & Secrets
No allocation, I/O or logging change. PASS.

### Supply Chain & Automation
PKGBUILD changes only optdepends descriptions (text after `:`), package names unchanged. No Cargo/deny/workflow change. PASS.

### English-Only Policy
All added text is English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR, RESOLVED in 490b550a]** `scripts/setup.sh:2114` (with `scripts/setup.sh:3407`) — changing the comment that `render_remote_config` writes makes the `cmp -s` check fail for every existing setup-managed `remote.toml`, so the first `setup.sh` re-run after this change plans "rewrite ... (backup ...)" instead of "already done" and does not take the `UNITS_CURRENT=true` shortcut (setup.sh:3439). The rewrite keeps the same keys and values (the parser skips comments), so it is a one-time, benign change, but it contradicts walkthrough 446 line 8 "Behaviour: unchanged". Suggested: note the one-time rewrite in the walkthrough/ADR amendment; no code change needed.
- **[SUGGESTION]** `Docs/PACKAGING_AND_PROVISIONING.md` "Install prefix and `soos` (GitHub #318)" reads oddly as a heading-like phrase; "the soos desktop app" would read better. Optional.

## 4b. Re-review of the Delta (commit `490b550a`)

`git diff e87b4f02 490b550a`: docs only, two lines. Walkthrough 446 line 8 and the ADR amendment
"[2026-12-18] Wording Sweep of the Entry Points" now state that the first `scripts/setup.sh` run
after this change finds an existing setup-managed `remote.toml` different (`cmp -s`), plans its
rewrite with a backup and reruns the companion unit step, keys and values unchanged. Checked against
`scripts/setup.sh:2562` (marker-only managed detection, comments skipped), `:3407` (`cmp -s`) and
`:3439` (`UNITS_CURRENT` shortcut): accurate. English only; no code, test or fixture change. The
MINOR finding above is **RESOLVED** (documented; no code change required). The SUGGESTION stays
optional.

## 5. Final Verdict

**VERDICT: APPROVED**

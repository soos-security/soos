# Candid Review Report

- **Date**: 2026-12-13
- **Target Branch**: `fix/lockstatus-mode-flags`
- **Base (merge-base)**: `ec461395`
- **Reviewed-Diff-Fingerprint**: `20fb784d21e527978b092c0b7203aa60101e3c5d57e5c7979952d9f0a52fa086`
- **Audited Files**: `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_lockstatus_mode_flags.md`,
  `AI/auditor_constraints_lockstatus_mode_flags.md`, `AI/walkthroughs/418_lockstatus_mode_flags.md`,
  `Docs/LOCKSCREEN_WIDGET.md`, `crates/lockstatus/src/args.rs`, `crates/lockstatus/src/main.rs`,
  `crates/lockstatus/tests/lockstatus_cli_tests.rs`

## 1. Executive Summary

`soos-lockstatus` now refuses `--format` outside `--once` and `--interval-ms` / `--remote-view`
outside `--watch`. `Args::try_parse_checked` parses with `try_get_matches_from`, maps
`from_arg_matches` errors through `err.format`, runs `validate` (alarm, frame paths, remote view),
then checks `value_source == Some(ValueSource::CommandLine)` for the two defaulted arguments, using
the private ids `FORMAT_ID` / `INTERVAL_MS_ID`. `main.rs` changes only the parse call; `quiet` and
`usage_error` are unchanged. The implementation matches spec revision 2 and auditor constraints
C1–C12. No CRITICAL or MAJOR finding.

## 2. Test Changes

- `crates/lockstatus/tests/lockstatus_cli_tests.rs`: +422 / -0 (only additions: `test_lmf1..5`,
  `run_bounded`, the shipped-invocation extractors). No removed or changed assertion, no `#[ignore]`,
  `should_panic`, tolerance or epsilon added.
- `git diff 38ee7ffa -- crates/lockstatus/tests` is empty: the red contract was not touched by the
  developer commits.
- No inline `mod tests` in the diff.
- Re-review of `d15815fd` (CI clippy 1.98 `question_mark` lint): in the LMF5 helper
  `invocation_of_line` (`lockstatus_cli_tests.rs:643`), the last `else if let Some(after) =
  line.strip_prefix("text = cmd[update:") {…} else { return None; }` became `else { let after =
  line.strip_prefix(…)?; … }`. A failed prefix still returns `None`, and the success path is
  unchanged byte for byte. No assertion, input, expected value or count changed, and the helper is
  equivalent, so LMF5 extracts the same 10 invocations. The red contract is changed only by this
  lint rewrite. LMF1 to LMF5 are green, and the crate's clippy
  (`--all-targets --all-features -D warnings`) is clean.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Explicit defaults (`--watch --format text`, `--once --interval-ms 500`) are refused: presence is
  decided by `CommandLine` source, not value. PASS (LMF1, and run by hand).
- `--format=label` and `--interval-ms=500` (the `=` form) are `CommandLine` as well. PASS (manual).
- Repeated flags (`--once --remote-view --remote-view`) cannot slip through: the quiet path
  still returns exit 0 with no output. PASS.
- clap ids: a wrong id panics in debug and bypasses the check in release. The consts match the field
  names, and LMF1 under the debug profile pins them. PASS.
- Order of checks: alarm, frame paths, remote view, format, interval. This matches the spec §3
  order. PASS.
- Every shipped invocation is still accepted: LMF5 extracts 10 lines from the docs, the waybar
  `exec`, the hyprlock conf and `extension.js`. The invariants still find
  `soos-lockstatus --watch --remote-view` and `pub remote_view: bool`. PASS.
- `--socket` / `--reduce-motion` stay ignored where they are unused. Spec §8 Q1 puts this out of
  scope. Not a finding.
- The docs state the behaviour change for lines users write themselves: §5 (`--once` with a flag
  of another mode prints nothing), §6 (the Options by mode table plus the exit table), §9 (the
  "hyprlock label empty" row), §13.3 (only the frame paths after `--alarm-frame`) and §13.4 (the
  "If the soos command fails" row). PASS.

### PAM Concurrency & Deadlines
- No PAM code touched. Parsing happens before any I/O, so an error path never contacts the daemon. PASS.

### Panic Safety & Fail-Closed
- `args.rs` has no `unwrap`, `expect`, `panic!`, `unreachable!` or indexing. Every step uses `?`. PASS.
- `--help` / `--version` keep priority: clap reports them inside `try_get_matches_from`, before any
  mode check. Checked by hand with `--once --format glyph --interval-ms 1 --help` (exit 0, help on
  stdout) and with `--once --remote-view --version`. PASS.
- Quiet path: `--once --interval-ms=500` and `--alarm-frame ... --format text` both give exit 0
  and empty stdout and stderr. PASS.
- Reported path: `--watch --format text` and `--alarm-svg on --frame-size 10x10 --interval-ms 300`
  both give exit 2, the constant text on stderr and empty stdout. PASS.

### Test Integrity & Anti-Weakening
- LMF1 to LMF5 would fail against plausible wrong implementations: an `is_some()` presence check
  fails the LMF2 defaults, a wrong id panics LMF1, and a missing quiet rule fails LMF4.
  `cargo test --locked -p soos-lockstatus --all-features` is all green.
- LMF3 is bounded to 5 s, and its child is always killed and reaped. PASS.

### Memory, Bounds & Secrets
- No new allocation of note, no logging, no new I/O. Every manual run used a temp `--socket` with
  `XDG_RUNTIME_DIR` unset, so the real daemon socket was never used. Nothing audible. PASS.

### Supply Chain & Automation
- No `Cargo.toml`, `Cargo.lock`, script or workflow change. `ValueSource` and `FromArgMatches` come
  from the existing `clap` dependency. PASS.

### English-Only Policy
- Code, docs, matrix and walkthrough are in English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/lockstatus/src/args.rs:130` — the doc comment already warns that an
  `env =` attribute would bypass the check. An invariant that refuses `env =` on `format` /
  `interval_ms` could guard this mechanically later. Optional.
- **[SUGGESTION]** `Docs/LOCKSCREEN_WIDGET.md` §6 "Options by mode" — `--socket` and
  `--reduce-motion` are documented as "ignored" in the frame modes. That is accurate, and spec
  §8 Q1 puts it out of scope. Refusing them could be a later follow-up.

## 5. Final Verdict

**VERDICT: APPROVED**

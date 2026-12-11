# Candid Review Report

- **Date**: 2026-12-11
- **Target Branch**: `feat/remote-phone-qr`
- **Base (merge-base)**: `eab70dc`
- **Reviewed-Diff-Fingerprint**: `9f68dbb16f52025e7fb61e0222d026190e30ae305f9cefb4aae71b12869a519e`
- **Audited Files**: `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/318_remote_phone_command.md`, `Cargo.lock`, `Cargo.toml`, `Docs/REMOTE_COMPANION.md`, `crates/remote/Cargo.toml`, `crates/remote/src/enroll.rs`, `crates/remote/src/lib.rs`, `crates/remote/src/main.rs`, `crates/remote/src/phone.rs`, `crates/remote/tests/phone_command_tests.rs`, `tests/invariants/src/android_twa_contract.rs`, `tests/invariants/src/remote_battery_contract.rs`

## 1. Executive Summary

The diff adds `soos-remote phone` (spec `AI/architect_spec_android_twa.md` §3.1 / §3.5, ADR 2026-12-11 item (5), matrix ATW6). Code issuance is factored into one `enroll::issue_code` used by both `enroll-code` and `phone` (same generator, same `enroll-code` file through `write_code_file`, `0600`, saturating `ENROLL_CODE_TTL_S` expiry). The QR is rendered by the pure, dependency-free `qrcodegen =1.8.0` (MIT, `default-features = false`) with error correction Medium and a 4-module quiet zone. Without `rp_id` the command exits 2 before any directory or file is touched. No CRITICAL or MAJOR finding; two MINOR notes on scan robustness and exit-code semantics.

## 2. Test Changes

Mechanical listing of the frozen patch: no removed or changed `assert`/`#[test]` line, no new `#[ignore]`/`should_panic`/tolerance, no inline `mod tests` change.

- New: `crates/remote/tests/phone_command_tests.rs` (15 tests), `tests/invariants/src/android_twa_contract.rs` (+2 tests ATW6).
- Migrated: `remote_battery_contract::test_rbs_s6_no_new_dependency` gains `"qrcodegen"` in its exact allowlist of `crates/remote [dependencies]`. Justification: spec §3.5 explicitly requires "a pure-Rust QR crate without default features", ADR 2026-12-11 (5) requires the command; same pattern as the `soos-ring` (#678) and `soos-intruder` (#743) entries. The test still pins the exact set (equality, not subset), so any other new dependency still fails it, and the new ATW6 invariant adds stricter pins (exact version, no default features, no dependency in the lock entry, no second QR crate, no other crate using it). Legitimate migration, not a weakening.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Alphabet vs app.js: `ENROLL_CODE_ALPHABET = 0-9A-Z` minus I/L/O/U, `ENROLL_CODE_LEN = 10`, display `XXXXX-XXXXX` = 11 chars, matches `^#enroll=[0-9A-Za-z-]{1,16}$` (`assets/app.js:1466`). Tested against the real generator output. PASS.
- Exact symbol: test decodes the half blocks back to a module matrix and compares with `QrCode::encode_text(.., Medium)` including quiet zone and the blank lower half of an odd-height last line; also for a 253-byte `rp_id`. PASS.
- Orientation: light modules drawn with full/half blocks, so on a dark-background terminal the symbol is dark-on-light with a light quiet zone (standard polarity). On a light-background terminal it is inverted (see MINOR 1).
- Version for a usual host (`pc.tail1234.ts.net`, 46 bytes, ECC M) is version 3 (29 modules) → 37 columns, 19 lines: fits 80x24. PASS.
- Failure after issuance (`phone_lines` error) removes the code file, so no invisible live code remains. `rp_id` is already validated by `validate_rp_id`, so the 512-byte bound is defensive only. PASS.
- Crate granularity: `remote` is above the 20k-line threshold, but the addition is ~105 lines of a CLI subcommand of `soos-remote` that reuses its enrollment module; a separate crate for this would add a crate boundary for a single leaf dependency with no transitive deps. Justified; does not change the tracked #671 split.

### PAM Concurrency & Deadlines
- No change to `crates/pam`. N/A.

### Panic Safety & Fail-Closed
- `phone.rs`: no unwrap/expect/indexing; all i32/usize conversions checked; `get_module` returns light outside the symbol (documented behaviour of qrcodegen). Write errors on stdout → `EXIT_RUNTIME`. No auth decision changed. PASS.

### Test Integrity & Anti-Weakening
- Tests can fail against plausible wrong implementations (inverted polarity, missing quiet zone, ECC Low/High, wrong fragment, separate generator in `main.rs`, code file written without `rp_id`, stale code reused). Ran `cargo test -p soos-remote --test phone_command_tests` (15 passed) and `soos-invariants` filtered `atw6 rbs_s6` (3 passed). PASS.

### Memory, Bounds & Secrets
- Code is never logged: every `error!` carries only value-free `IssueCodeError`/`PhoneError`/static text; the binary test asserts stderr does not contain the code. URL and output lines are `Zeroizing`. The `QrCode` internal buffer is not zeroized (it encodes the code); acceptable for a short-lived CLI process, note only.
- Permissions/expiry: unchanged, through the same `write_code_file` (`0600`, atomic) and `prepare_socket_dir` (`0700`), asserted by tests. Exit-2 path returns before `prepare_socket_dir` and `issue_code`: nothing created (asserted). PASS.

### Supply Chain & Automation
- `qrcodegen 1.8.0`: MIT (allowed in `deny.toml`), crates.io source, checksum in lock, no dependencies, exact pin. PASS.
- Local `cargo deny` (0.19.6) bans error on `crates/ring/Cargo.toml:27` (self path dev-dependency without version): the file is unchanged by this diff and identical on `origin/main` (last touched by 9af9ad9, #704), so pre-existing and out of scope; CI pins cargo-deny 0.20.2.

### English-Only Policy
- Code, docs, walkthrough, matrix: English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/remote/src/phone.rs:5-7` / `Docs/REMOTE_COMPANION.md` — on a light-background terminal the QR prints with inverted polarity and a dark quiet zone. iOS Camera and Google Lens usually decode inverted codes, but some scanner apps (ZXing-based without "try inverted") do not. Optional follow-up: force colours with ANSI SGR (e.g. white foreground on black background around each QR line) when stdout is a TTY, or add an `--invert` flag; and say in the docs to use a dark-background terminal if the scan fails.
- **[MINOR]** `crates/remote/src/phone.rs:17` — exit `2` is also clap's usage-error status, and `enroll-code` reports the same missing `rp_id` as `78`. Spec-mandated (§3.5), so no change required; worth a sentence in the docs that exit 2 can also mean a command-line error.
- **[SUGGESTION]** `crates/remote/src/phone.rs:403` — the `qrcodegen::QrCode` module buffer holding the encoded code is not zeroized; harmless for a one-shot CLI.

## 5. Final Verdict

**VERDICT: APPROVED**

# Candid Review Report

- **Date**: 2026-12-13
- **Target Branch**: `feat/lights-upower-keyboard`
- **Base (merge-base)**: `27f4ef33`
- **Reviewed-Diff-Fingerprint**: `f7e32787d34ecc79406be7003a4c5961b59a329e70e1f95461453a9f783e450c`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`,
  `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_intruder_alarm.md`, `AI/auditor_constraints_intruder_alarm_5.md`,
  `AI/walkthroughs/417_lights_upower_keyboard_backlight.md`, `Cargo.lock`, `Cargo.toml`,
  `Docs/KBD_BACKLIGHT_CRATE.md`, `Docs/LIGHTS_CRATE.md`, `Docs/NIXOS.md`, `Docs/README.md`,
  `Docs/REMOTE_COMPANION.md`, `crates/kbd-backlight/{Cargo.toml, src/client.rs, src/fake_bus.rs,
  src/lib.rs, src/sasl.rs, src/wire.rs, tests/it/*.rs, tests/proptest-regressions/k2_reader.txt}`,
  `crates/lights/{Cargo.toml, src/cli.rs, src/kbd.rs, src/kbd_record.rs, src/lib.rs,
  src/lifecycle.rs, src/overrides.rs, src/probe.rs, src/record.rs}`,
  `crates/lights/tests/{cli_tests.rs, common/mod.rs, developer_tests.rs, kbd_tests.rs,
  probe_tests.rs, review_tests.rs}`, `nix/module.nix`,
  `tests/invariants/src/{kbd_backlight_contract.rs, lib.rs, lights_contract.rs}`

## 1. Executive Summary

Part 5 of GitHub #743 adds the leaf crate `soos-kbd-backlight` (an in-house blocking D-Bus client:
SASL `EXTERNAL`, five method calls with `NO_AUTO_START`, a bounded reader, a deadline-bounded
connect, read and write) and the `soos-lights` side (QK1 decision, one driver per backlight, the
durable 0600 record `lights-kbd.json`, verified restore, replay, `probe kbd-list` and
`probe kbd-flash`, the `--keyboard-backlight` flag, the `[keyboard_backlight]` table and the NixOS
option). The diff was reviewed hunk by hunk against the spec Part 5 (revision 3), the auditor
constraints C1–C31, `AI/ARCHITECTURE.md`, `Docs/SECURITY_AND_QUALITY_GUIDELINES.md` and
`AGENTS.md`. No CRITICAL or MAJOR defect was found. Three MINOR items and two suggestions are
listed in section 4. `cargo test --locked -p soos-kbd-backlight -p soos-lights --all-features`
was re-run by the reviewer (dev shell, shared target): 23 test binaries, all green, 0 failures.
Nothing was run against the real system bus and nothing played sound.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Test files touched: `crates/kbd-backlight/tests/it/*` (new), `crates/lights/tests/kbd_tests.rs`
  (new), `tests/invariants/src/kbd_backlight_contract.rs` (new), and additive migrations in
  `crates/lights/tests/{cli_tests.rs, common/mod.rs, developer_tests.rs, probe_tests.rs,
  review_tests.rs}`, `tests/invariants/src/{lib.rs, lights_contract.rs}`.
- Removed or changed assertions (`^-` with `assert`/`#[test]`/`proptest!`/`should_panic`): **none**
  in code (the one grep hit is prose in `Docs/NIXOS.md`).
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance): **none** in tests
  (the one hit is the auditor's T4 ruling text on the 5 ms gap tolerance).
- Inline `mod tests` changes: none.
- Migrations: `keyboard_backlight: None` in the `RunArgs` default literal, `kbd:
  KbdOptions::default()` in `Options` literals, `--keyboard-backlight off` on binary runs (L10,
  never reach the real bus), and `soos-kbd-backlight` added to the exact lights dependency set
  (ITA61). All are additive and justified by spec §5.10.
- Post-contract integrity: `git diff 29a29f54 HEAD -- crates/kbd-backlight/tests crates/lights/tests
  tests/invariants` shows only `tests/invariants/src/intruder_alarm_contract.rs`, which arrived
  through the `origin/main` merge (`27f4ef33`, #831) and is absent from the merge-base diff. No
  Part 5 test changed after the red contract `29a29f54`.

## 3. Deep Reasoning Audit

### Logic & Architecture
- QK1: `Activation::laptop_driven` is computed from `driven_types`, pushed only after a driver
  thread was spawned for a non-skipped plan (`lifecycle.rs`), and `drives_laptop` matches type 19
  only. Type 5 keyboards blink beside UPower. `probe kbd-list` uses `choose_plan != Skip` for the
  same verdict. PASS.
- Loop (C15/C16): the keyboard start runs after the OpenRGB attempt of the same tick, before the
  `continue`, once per live period (`kbd_tried` reset when not live). Hand-over in `auto` when a
  laptop device appears. Live to not-live, stop and the panic path call `request_stop` on both
  first, then the OpenRGB restore, then the keyboard restore (panic path: each in its own
  `catch_unwind`). PASS.
- Restore guarantees: disarm/unlock/stale (not-live branch), SIGTERM (stop branch), panic
  (`run` panic path), crash and reboot (durable record + startup replay + idle-tick replay with
  back-off, never while a keyboard activation exists, whatever the mode). Tried: a driver stuck
  inside a call at the join deadline. The restore thread waits for it up to the restore deadline
  and never writes over it; otherwise the entry stays in the record. A dropped or denied driver
  is still restored. The record is written before any driver thread exists (C17), so a keyboard
  is never changed without a way back. PASS.
- Never stuck at 0 or max: the replay table follows §5.5 exactly (max changed / equal / user level
  dropped, 0 or max replayed and verified). The carry keeps a crash-time level only when the fresh
  level is 0 or max. PASS.
- Developer choice 1, the oldest `written_unix_ms` kept on carry or kept entries
  (`kbd.rs:494-498`): it keeps the seven-day bound a real bound on how long a pre-crash level can
  be carried, instead of refreshing it at every alarm. That is the safer reading of the spec. Side
  effect: fresh entries written in the same file inherit the older date (MINOR 1, documentation).
- Developer choice 2, `PROBE_UNREADABLE` (`kbd.rs:93`, `:875`): a fixed text with the validated
  suffix only, no level and no bus error, exit 0 because UPower answered. It fits §5.7 and K7.
  Accepted; not documented (MINOR 2).

### PAM Concurrency & Deadlines
- No PAM code touched. `soos-lights` and `soos-kbd-backlight` stay Tokio-free (dependency sets
  pinned by invariants).
- Connect: `SO_SNDTIMEO` set before `connect`, the remainder rounded up to at least 1 µs
  (`client.rs:54-66`), `EINTR` retried on a fresh socket while time remains, `EAGAIN` /
  `EINPROGRESS` / `ETIMEDOUT` → `Timeout`. Reads go through `DeadlineReader` (remaining time
  recomputed before each read; zero → `TimedOut` without a syscall; `Interrupted` retried) and
  writes through `write_all_until`. The SASL line is read byte by byte under the connect deadline,
  so nothing of the binary stream is over-read. Every call has `min(CALL_TIMEOUT_MS, deadline)`.
  Start, replay and restore set an absolute deadline. PASS.

### Panic Safety & Fail-Closed
- No `unwrap`/`expect`/`panic!`/indexing in the new production code; slices go through `get`,
  `checked_*`, `try_from`. Driver threads run under `catch_unwind`; `probe kbd-flash` wraps
  `flash_one`; a panicked driver counts as ended and its backlight is still restored. Every bus
  failure leaves the keyboard untouched or restored, never "success". PASS.

### Test Integrity & Anti-Weakening
- See section 2. The contract tests exercise hostile wire input with proptests (truncation,
  inflation, never panic), the skip cap, the deadlines, the gap, the slow-EC switch, the carry,
  the replay table and the QK1 rule. A plausible wrong implementation (a strobe that never
  switches, a driver that sleeps whole steps, a reader that allocates before checking) fails
  them (auditor A-6, A-7, A-8). Binary tests never run `probe kbd-list`, nor `kbd-flash` with
  valid arguments, and keep `--keyboard-backlight off` with a temporary state directory
  (verified with grep). PASS.

### Memory, Bounds & Secrets
- Hostile input from any local uid (cross-uid unicast signals): the type is classified from the
  16-byte fixed header on the stack; any type other than 2 and 3 is discarded unparsed through a
  4 KiB stack buffer, and `skipped + total > MAX_SKIPPED_BYTES` (1 MiB) is `Protocol` before any
  read (`wire.rs:647-655`). `total` is computed in `u64` with `checked_*` (i686-safe). Replies:
  version 1, fields ≤ 4096 bytes into a stack buffer, `UNIX_FDS` refused, known codes
  type-checked, unknown ones skipped only for one basic type, `REPLY_SERIAL` mandatory. Matched
  reply: `total > MAX_MESSAGE_BYTES` refused before the body allocation. Exact signature match,
  exact body consumption, at most 8 `ao` elements, path syntax checked. Error names map by exact
  compare and never leave the crate. Tried: a declared 4 GiB signal body (→ `Protocol` without
  allocation), a 9-element `ao` (→ `Protocol`), a stray reply serial (discarded and counted).
  PASS.
- File I/O: the record reuses `record.rs` (`O_EXCL | O_NOFOLLOW | O_CLOEXEC` 0600 temp, `rename`,
  directory sync; read `O_NOFOLLOW | O_NONBLOCK`, owner, mode and size checked, length re-checked
  after `take(max + 1)`). The existing `RestoreRecord` functions call the new byte helpers with
  unchanged behaviour. A refused record is unlinked (the name only), never followed. PASS.
- Logs: fixed `pub const` texts plus a `usize` index only. `probe kbd-list` prints only the
  validated `[A-Za-z0-9_]` LED suffix to stdout. Thread bound: ≤ 8 drivers and ≤ 8 restore threads,
  each with its own connection; start, replay, listing and hand-over run on the calling thread.
  PASS.

### Supply Chain & Automation
- `Cargo.lock` gains only the workspace edges (`soos-kbd-backlight` and the lights edge). No new
  third-party package; `nix`, `thiserror` and `proptest` were already locked. `fake-bus` is enabled
  only from `[dev-dependencies]`; no production source names `fake_bus`. `nix/module.nix` adds an
  enum option, appended to `ExecStart` only when not `auto`; no other interpolation and the unit
  hardening is unchanged. `kbd-backlight` is in the forbid list (37 crates) and in the
  `AGENTS.md` / `ARCHITECTURE.md` trees, with `Docs/KBD_BACKLIGHT_CRATE.md` and the ADR. No
  `.github/` or `scripts/` change. PASS.

### English-Only Policy
- Code, comments, docs, ADR, walkthrough 417 and commit subjects are English. The only non-ASCII
  characters are typographic (§, —, →, ≤, µ). PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/lights/src/kbd.rs:494-498` — the oldest-date carry is sound, but fresh
  entries written beside a carried or kept entry inherit the older `written_unix_ms`. After a
  crash, the whole file, fresh entries included, can be dropped earlier than seven days after
  their capture. The rule is not in `Docs/LIGHTS_CRATE.md` ("Carry", around line 518) or in the
  ADR. Document it; per-entry dates could be considered later.
- **[MINOR]** `crates/lights/src/kbd.rs:875` — the `kbd K: unreadable (<suffix>)` line of
  `probe kbd-list` goes beyond spec §5.7 and is missing from `Docs/LIGHTS_CRATE.md:389-397`.
  Document it.
- **[MINOR]** `crates/lights/src/kbd.rs:996` — `flash_one` restores over the probe's listing
  connection, which may have sat idle for up to 600 s. The service restore uses a fresh
  connection (C22). A connection closed or flooded in the meantime makes the probe restore fail
  without a reconnect. Safe, because the record is kept and the service replays it, but the probe
  exits 1 with the keyboard possibly at 0 or max until the service starts. Consider one fresh
  connection for the probe restore.
- **[SUGGESTION]** `crates/lights/src/kbd.rs:180-181` — `KbdDriverOutcome::Denied` says "on the
  first write", but `run_kbd_driver` returns it for a `Denied` on any write. Behaviour is fine
  (the restore still runs); align the doc comment.
- **[SUGGESTION]** `crates/lights/src/lifecycle.rs:1620` — the idle-tick replay may also run in a
  live period where `auto` left the keyboard to an OpenRGB laptop controller, so two writers can
  briefly overlap. This is within the bounded K8 overlap; consider skipping the replay while the
  signal is live.

## 5. Final Verdict

**VERDICT: APPROVED**

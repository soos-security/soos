# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `fix/lights-onboard-restore`
- **Base (merge-base)**: `3e826dbd`
- **Reviewed-Diff-Fingerprint**: `8954a61fee54f17e32c5d3924a632caacf3ce9f3aa0701928e3148ae0b5282b5`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_intruder_alarm.md`, `AI/auditor_constraints_intruder_alarm_3b.md`,
  `AI/walkthroughs/411_lights_clean_strobe_and_unreadable_devices.md`, `Docs/INTRUDER_CRATE.md`,
  `Docs/LIGHTS_CRATE.md`, `Docs/NIXOS.md`, `Docs/REMOTE_COMPANION.md`,
  `crates/lights/src/{after,base,cli,driver,lib,lifecycle,overrides,probe,record}.rs`,
  `crates/lights/tests/{after_tests,base_copy_tests,base_tests,cli_tests,developer_tests,driver_tests,host_capture_tests,lifecycle_tests,overrides_tests,probe_tests}.rs`,
  `crates/lights/tests/common/{fake_server,fixtures,mod}.rs`,
  `crates/lights/tests/fixtures/openrgb-1.0rc3/controller-{0,1,2,3}-v4.bin`, `nix/module.nix`

## 1. Executive Summary

This is Part 3b of the intruder-alarm lights. It adds:

- the lights-only strobe table (`LIGHTS_STROBE_STEPS`, 150/150 x3 then 750 ms);
- a one-time base-off of auto-saving bases, guarded by a durable base copy
  (`$XDG_STATE_HOME/soos/lights-base.json`);
- transitions-only drivers;
- the white after-state of devices OpenRGB cannot read;
- `probe flash` honouring `lights.toml`;
- `DRIVER_START_LEAD_MS`.

The safety-critical order holds: the runtime record is written, then a synced base copy, then the
base-off. Nothing returns early between the first base-off packet and `Ok(Activation)`. File I/O
follows C3b-8/9/10. No test has changed since the red contract `f3af4540`. `cargo test --locked -p
soos-lights --all-features` passed (every binary green) and `cargo clippy --locked -p soos-lights
--all-targets --all-features -- -D warnings` is clean. The review found three MINOR findings and
one SUGGESTION, and no CRITICAL or MAJOR finding.

## 2. Test Changes

Mechanical listing (`target/candid_diff.patch`):

- **Test files touched**: every `crates/lights/tests/*` file listed above, plus four new binary
  captures. `git diff f3af4540 -- crates/lights/tests` is **empty**: every test change belongs to
  the red contract commit and none came after it (C3b-23).
- **Removed or changed assertions** (patch lines 3846, 3963, 3966, 3984, 4069, 4809, 4844): all are
  the owner-authorized §3b.8 migrations. They cover the pattern table, the injected-clock deadlines
  (1520 → 3000), the intervals (`[60..460]` → `[150..750]`), `&60` → `&150`, the stalled device
  (`>= 1400` → `>= 1500`), the Legion (`strobe_frames < 100` → `driver_frames < 400`) and the
  heartbeat (`max_gap < 600` → `< 900`). Each change matches a row of the §3b.8 table and is
  recomputed from the new rhythm.
- **Fake server** (`common/fake_server.rs`): `delay_protocol_reply_ms` now delays only the
  negotiation reply. This is tester deviation 1, which the auditor accepted. The old fake also
  stalled every confirm, so the no-catch-up loop checked nothing. I agree this is not a
  weakening.
- **Grid** `boundaries(.., 3301)`: tester deviation 2, which the auditor accepted. It admits only
  the real 3300 ms boundary.
- **New escape hatches**: none. A grep of the added lines for `#[ignore]`, `should_panic`,
  `tolerance` and `epsilon` finds nothing, and no inline `mod tests` changed.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Order (C3b-1).** I traced `activate_with`: list → `snapshot_for_restore` → carry → kept runtime
  record → `write_record` (an error returns `RecordWrite` before any change packet) → `write_copy`
  → base-off. Base-offs are queued only on `CopyWrite::Written`. **PASS.**
- **No copy, no black base (C3b-2).** Cases tried:
  - `state_dir: None`: `NoStateDir`, no WARN, no base-off.
  - A refused copy, another port or protocol, a non-absolute path or `..`, a failed
    `write_record_file`, a failed directory fsync: each gives `Failed`, a WARN, and no base-off
    for any device.
  - A rename that succeeds followed by a failed directory fsync reports `Failed`. This is
    fail-safe: the file stays on disk.

  **PASS.**
- **No early exit (C3b-3).** There is no `?` or `return` from the first base-off send to
  `Ok(Activation{..})`. A send failure is logged at INFO. A confirm failure skips the settle. The
  custom-mode path maps its errors to `Skip`. **PASS.**
- **Stale index (C3b-5).** `take_list_updated()` is checked before any base-off. **PASS.**
- **Settle (C3b-6).** There is one confirm and one `sleep_until_ms` on the injected clock, only
  when a packet was written. `origin_ms` is taken after the settle, plus `DRIVER_START_LEAD_MS`.
  **PASS.**
- **`base_off` / `after_state`.** Rejected cases: NONE and RANDOM colour modes, an already-black
  base, a plan on the active mode, a missing active mode, more than `MAX_LEDS` LEDs. The white
  mode comes from `pick_among(.., &[false])`, so it is never a saving mode. Unreadable and
  base-off are disjoint: one needs all-black colours, the other needs a colour that is not black.
  **PASS.**
- **Carry and replay (C3b-13/14).** `in_base_off_state` checks the index, auto-save, the mode name
  and black colours. Replay runs only while idle, at most once per failed entry per process. An
  entry whose device state differs is dropped without a write. **PASS.**
- **Scoped matching in `probe flash`.** Tried: twin devices (same name and vendor, empty serial)
  where the copy holds only twin B's entry and the owner runs `probe flash --device <A>`.
  **FINDING 1.**
- **Replay retry bound.** Tried: OpenRGB stopped while an entry remains. **FINDING 2.**
- **Strobe documentation arithmetic.** **FINDING 3.**

### PAM Concurrency & Deadlines

`crates/pam` is not in the diff. The replay and the activation use the existing deadline-bounded
transport (`later(.., RESTORE_DEADLINE_MS)`). **PASS.**

### Panic Safety & Fail-Closed

The new `src` code has no `unwrap`, `expect`, `panic!` or direct indexing. Lookups use `.get()`,
conversions use `try_from`, and time arithmetic uses `saturating_add`. Clippy with the workspace
lints is clean. Drivers stay under `catch_unwind`. No path turns a copy or base-off error into a
black base without a copy. **PASS.**

### Test Integrity & Anti-Weakening

See section 2. The new tests fail against plausible wrong implementations: the auditor recorded
the red state, 37 failures on the stubs. **PASS.**

### Memory, Bounds & Secrets

- **`write_record_file`**:
  - `plain_name` check;
  - the record is encoded (bounded) first;
  - `check_owned_dir`: `symlink_metadata`, uid, `& 0o022`;
  - temp file `create_new`, 0600, `O_NOFOLLOW`, `O_CLOEXEC`;
  - `write_all`, `sync_all`, `rename`;
  - directory fsync with `O_DIRECTORY | O_NOFOLLOW`;
  - temp file removed on error.
- **Reads**: `O_NOFOLLOW | O_NONBLOCK`, regular file, owner, `& 0o077`, `MAX_RECORD_BYTES`,
  `deny_unknown_fields`.
- **`ensure_state_dir`**: creates one component at a time with mode 0700 (never
  `create_dir_all`) and refuses links and `..`.
- **Refused copy**: never deleted or rewritten. `Refused` stops `write_copy`, `forget_restored`
  and the replay.
- **Logs**: fixed `pub const` texts plus a device index; no path, name, serial or colour.
- **Fixtures**: `strings` on the four captures shows only product, zone, LED and mode names and
  `MPM 39.0.00022`; no serial, location or user path. Test paths are synthetic (`/home/u`).

**PASS.**

### Supply Chain & Automation

The diff does not change `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/`, and adds
no dependency. In `nix/module.nix` only description text changes. **PASS.**

### English-Only Policy

The added lines contain no French text. Code, comments and docs are in English. **PASS.**

## 4. Detailed Findings & Action Items

1. **[MINOR]** `crates/lights/src/lifecycle.rs:1022` (the scope filter), together with
   `crates/lights/src/lifecycle.rs:618` and `:1055` (`match_record` against the scoped `usable`).
   - **Defect**: for `probe flash`, `usable` holds only the selected device. Suppose the copy no
     longer holds device A's entry but still holds an entry for its twin B (same name, vendor and
     serial; the captures show the serial is often empty). The unique-`id_stable` fallback of
     `match_record` can then bind B's entry to A.
   - **Effect**: `write_copy` drops B's entry, which holds B's only real saving base, and the carry
     can restore B's base onto A. This contradicts C3b-12 ("entries outside `Scope::One` kept
     verbatim").
   - **Reach**: it needs twins, one failed restore and a manual `probe flash`. The result is lost
     lighting, not a security breach.
   - **Fix**: run `match_record` against the full listing (as `stable_ids` and
     `resolve_overrides` already do, §3b.6), and only then filter to the scoped device.
2. **[MINOR]** `crates/lights/src/lifecycle.rs:735` (`recover_base_copy`).
   - **Defect**: while any entry remains (an absent device, another port or protocol, or OpenRGB
     stopped), the idle tick runs again every `RESTORE_RETRY_MS` (5 s), with no age limit.
   - **Effect**: `owner_ok` logs `WARN_SERVER_NOT_LISTENING` every 5 s indefinitely, and an
     absent device costs a connect and a full enumeration every 5 s. The runtime record is bounded
     by `RESTORE_MAX_AGE_S`; the copy is not.
   - **Note**: this complies with C3b-14 as written, but the journal noise has no bound.
   - **Fix (suggested)**: a back-off, or one WARN per unchanged failure, as `read_copy` already
     does for refusals.
3. **[MINOR]** `nix/module.nix:179`, `Docs/LIGHTS_CRATE.md:5`, `Docs/NIXOS.md:375`.
   - **Defect**: "3 flashes of 150 ms in 900 ms, then 750 ms dark, a 1.5 s period" adds up to
     1650 ms. The table is `150 on, 150 off, 150 on, 150 off, 150 on, 750 off` = 1500 ms: the
     third flash ends at 750 ms, then the lights stay dark for 750 ms.
   - **Fix**: reword, for example "three 150 ms flashes 300 ms apart, then 750 ms dark; a 1.5 s
     period". The photosensitivity text must be exact.
4. **[SUGGESTION]** `crates/lights/src/lifecycle.rs:51`.
   - **Defect**: the comment says the 25 ms lead ensures "every driver has finished its connection
     setup". It cannot guarantee that: with a slow server the first frame is late, and the
     no-catch-up rule handles it.
   - **Fix**: soften the wording.

## 5. Final Verdict

A full pass over the diff found no CRITICAL or MAJOR finding:

- the base-off is never sent without a synced persistent copy;
- nothing returns early after it;
- the file rules hold;
- no test has changed since the red contract.

The MINOR findings should be fixed or tracked in a follow-up.

**VERDICT: APPROVED**

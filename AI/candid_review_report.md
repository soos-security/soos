# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/proximity-bluez-adapter`
- **Base (merge-base)**: `83418cc0` (re-review after the rebase onto #774 and #775: the branch delta of every code, test, doc and AI file is byte-identical to the reviewed one; no rebase damage)
- **Reviewed-Diff-Fingerprint**: `5ce043c8ee812a4cdd51d1d3301f8a76a0a11dc921d958185df2c4df49db0190`
- **Audited Files**: AI/DECISIONS.md, AI/MOCK_STRATEGY.md, AI/VERIFICATION_MATRIX.md,
  AI/walkthroughs/372_proximity_bluez_adapter.md, Cargo.lock, Cargo.toml, Docs/DAEMON.md,
  Docs/PROXIMITY_CRATE.md, crates/admin-cli/Cargo.toml, crates/admin-cli/src/args.rs,
  crates/admin-cli/src/lib.rs, crates/admin-cli/src/main.rs, crates/admin-cli/src/proximity.rs,
  crates/admin-cli/tests/proximity_status_tests.rs, crates/daemon/Cargo.toml,
  crates/daemon/src/lib.rs, crates/daemon/src/proximity/{adapter,bluez,mod,monitor,store}.rs,
  crates/daemon/tests/proximity_tests.rs, crates/proximity/src/lib.rs,
  crates/proximity/src/record.rs, crates/proximity/tests/it/main.rs,
  crates/proximity/tests/it/record_tests.rs, tests/invariants/src/lib.rs,
  tests/invariants/src/proximity_adapter_contract.rs,
  tests/invariants/src/proximity_crate_contract.rs

## 1. Executive Summary

Second slice of GitHub #682: a BlueZ RSSI adapter seam (`BluezAdapter`, production `ZbusBluez`),
a `ProximityMonitor` that bounds every adapter call with its own clamped deadline, a root-owned
`0600` pairing store, a pure record codec in `soos-proximity`, and a read-only
`soos-admin proximity status`. Nothing in the daemon outside `src/proximity/` names the module,
so no path exists from the monitor or the store into PAM, face, presence or any unlock decision.
No CRITICAL or MAJOR finding. Three MINOR findings and one SUGGESTION; the first MINOR should be
fixed before the pairing slice can create a real store.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:
- Removed/changed assertion lines (`^-` with assert/test markers): one hit, patch line 20, a
  prose line of `AI/MOCK_STRATEGY.md` reworded (not code).
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): none.
- Inline test modules: one new `mod tests` in `crates/daemon/src/proximity/bluez.rs` (added
  tests only).
- Modified existing test: `tests/invariants/src/proximity_crate_contract.rs`
  `test_pxy14_no_consumer_and_never_pam`. The manifest scan now skips exactly
  `crates/daemon/Cargo.toml` and `crates/admin-cli/Cargo.toml` (`ALLOWED_CONSUMERS`, exact path
  match); every other manifest under `crates/` and `tests/` still must not name
  `soos-proximity`, and the `crates/pam/Cargo.toml` exclusions (`soos-proximity`, `zbus`,
  `dbus`, `bluer`, `btleplug`, `bluez`) are unchanged. Justified: the ADR "BLE Proximity Token
  Foundation" schedules the adapter slice as the first consumer, and the original assertion
  message itself said "before the adapter slice". Minimal; not a weakening.
- All other test files are new (rows PXY16-PXY21).

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tried: find any consumer of the proximity module in the daemon (dispatcher, presence worker,
  `main.rs`, session policy). None: outside the module only `lib.rs` declares
  `pub mod proximity;`. PXY21 asserts this statically. PAM cannot reach it (PAM does not depend
  on the daemon; PXY14 keeps `soos-proximity`, zbus and Bluetooth crates out of
  `crates/pam/Cargo.toml`). PASS.
- Tried: monitor state on each outcome. `Ok(Some)` -> `adapter_ready` + `observe`; `Ok(None)`
  (no reading) -> `tick` (silence leads to `Away` via the absence timeout, never `Near`);
  `Err(_)` -> `adapter_unavailable` (`Uncertain`) and `discovering = false`, so the next poll
  reconnects and restarts discovery. PASS.
- Tried: a monitor deadline shorter than the inner 500 ms bound cancels a `ZbusBluez` call
  before its `reset`; the connection is kept, `discovering` is cleared, the next `connect` is a
  no-op and `StartDiscovery` maps `InProgress` to Ok. No stale-state hazard. PASS.
- Record codec: one canonical form, strict order, `\r` refused, uppercase address enforced, key
  length checked before decode, trailing content refused, errors name fields only. PASS.

### PAM Concurrency & Deadlines
- `crates/pam` untouched. PASS.
- Every monitor call goes through `bounded()` (`tokio::time::timeout`) with the deadline clamped
  to 10..=500 ms in `ProximityMonitor::new`, independent of the backend; a hanging mock
  (`std::future::pending`) is cut in PXY17. `ZbusBluez` adds its own 500 ms timeout,
  `method_timeout`, `DBUS_CONNECT_TIMEOUT_MS` on connect and `max_queued(16)`. No unbounded
  D-Bus call. PASS.
- `PairingStore` is synchronous `std::fs` I/O, not called from async code yet (SUGGESTION).

### Panic Safety & Fail-Closed
- No `unwrap`/`expect`/indexing in new production code (`unwrap_or` on the timeout result,
  `HEX.get(..)`, `as_chunks`, const `NonZeroUsize` match). PASS.
- Store: missing directory or record is `Ok(None)`; a symlinked directory or record, a
  non-directory, a non-regular file, a foreign owner, any mode other than exactly `0700`/`0600`,
  an oversized or invalid record and any other I/O error are errors, never "not paired".
  `ELOOP` from `O_NOFOLLOW` maps to `Symlink`. PASS.
- Admin CLI: the same checks give `Invalid`/`Unreadable`, never `NotPaired`. PASS (MINOR 1 is a
  mislabel in the non-root case, still fail-closed).

### Test Integrity & Anti-Weakening
- PXY14 change reviewed above: exact allow-list, PAM assertions intact. PASS.
- PXY17 timing tests use real time on a multi-thread runtime with wide upper bounds
  (`DEADLINE * 10`, 5 s outer timeout); a monitor without `bounded()` would hang and fail.
  PXY19 covers a stale temp symlink, symlinked record and directory, modes, types, oversize.
  PASS.

### Memory, Bounds & Secrets
- Read bounded twice: `metadata.len() > 512` refused, then `take(513)` and a length check. PASS.
- Save: stale `.device.tmp` unlinked (never followed); new temp `create_new` + `O_NOFOLLOW` +
  mode `0600` (re-set on the descriptor against the umask), `sync_all`, `rename`, directory
  `sync_all`; temp removed on failure. Directory created `0700` with an explicit
  `set_permissions`, then re-checked. PASS.
- Logging: the only new log call (`monitor.rs`) carries `from`/`to` labels and the
  `TransitionCause` enum; no RSSI, address or key. `BluezError`, `StoreError` and `RecordError`
  carry no values or paths. The CLI prints the random device id only; a test asserts the address
  is absent. PASS.
- D-Bus surface: pinned `SYSTEM_BUS_ADDRESS`, no `serve_at`, no `request_name`, no signal
  match, no environment lookup (asserted by PXY21). PASS.

### Supply Chain & Automation
- Only workspace path dependencies added (`soos-proximity` to daemon and admin-cli); zbus, nix
  and libc were already in the graph. No CI, script or hook change. PASS.

### English-Only Policy
- Code, comments, docs and walkthrough are English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/admin-cli/src/proximity.rs:120-133` — `trusted()` requires the directory
  owner to equal the caller's effective uid. `/var/lib/soos` is `0755`
  (`packaging/soos-daemon.service` `StateDirectoryMode=0755`, `packaging/arch/soos.install`), so
  a non-root user can `lstat` the root-owned `0700` proximity directory and gets
  `INVALID (the daemon refuses this store)` for a valid store, instead of the documented
  `unknown (permission denied; run as root)` (`Docs/PROXIMITY_CRATE.md`, "soos-admin proximity
  status"). Fail-closed and not reachable in production yet (nothing calls
  `PairingStore::save`), but it will mislead operators once the pair slice lands. Fix: when the
  caller is not root and the directory is root-owned with mode `0700`, report `Unreadable`; add
  a test for that case.
- **[MINOR]** `crates/admin-cli/src/main.rs:411` — `proximity status` always exits 0, even for
  `Invalid`/`Unreadable`; scripts cannot detect a refused store without parsing output. Consider
  a documented non-zero exit for `Invalid`, keeping the command read-only.
- **[MINOR]** `crates/daemon/src/proximity/store.rs:105-108` (and
  `crates/admin-cli/src/proximity.rs:135-138`) — the record is opened without `O_NONBLOCK`; a
  FIFO planted as `device` would block `open` before the regular-file check. Only root can write
  into the `0700` directory, so the impact is negligible; `O_NONBLOCK` (harmless for regular
  files) closes it.
- **[SUGGESTION]** `crates/daemon/src/proximity/store.rs` — `PairingStore` does blocking
  `std::fs` I/O and `sync_all`; when the daemon wires it in, call it through
  `tokio::task::spawn_blocking` (or before the async work starts) so the executor never blocks.

## 5. Final Verdict

**VERDICT: APPROVED**

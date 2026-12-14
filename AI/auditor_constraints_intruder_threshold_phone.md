## Audit Constraints — Issue #839 (Linear SOOS-62): phone-set intruder alarm threshold

Phase 3 audit of `AI/architect_spec_intruder_threshold_phone.md` (revision 2, APPROVED; owner
rulings 2026-12-14: Q1 three migrations authorized, F3 feature first then the #671 extraction)
and of the red contract `ec0039ee` (47 new tests + 3 authorized migrations, matrix ITA64–ITA70).
Branch `feat/intruder-threshold-phone`. English only.

Code read: `crates/intruder/src/{lib,machine,state_file,threshold_file}.rs`,
`crates/remote/src/{intruder,challenge,routes,auth,audit}.rs`,
`crates/remote/src/server/intruder_handlers.rs`, `crates/remote/src/server.rs`
(`issue_options`, `rp_host_gate`, dispatch), `crates/gui/src/intruder_switch.rs`, the contract
files of `ec0039ee` and `tests/common/intruder.rs`.

Red state checked: `cargo test --locked -p soos-intruder --all-features` builds and fails only on
the new ITA66 assertions (`set_threshold` / `threshold` stubs); the other suites stay green.

### Audit checklist results

| Item | Result |
|---|---|
| 1 Panic paths | `crates/intruder/src`, `crates/remote/src/intruder.rs`, `server/intruder_handlers.rs`: no `unwrap`/`expect`/`panic!`/indexing in production code. The stubs add none. Workspace lints deny them. |
| 2 Unsafe | None introduced; `soos-intruder`, `soos-remote` and `soos-gui` stay `#![forbid(unsafe_code)]`. |
| 3 Output isolation | No PAM change. No `println!`/`eprintln!` in the touched library code. |
| 4 Bounded I/O | Body capped by `read_request_body` (`MAX_AUTH_BODY_BYTES`); the file read through `take(MAX + 1)` with `O_NONBLOCK` (a FIFO never blocks); the route waits for the lock for at most `INTRUDER_ROUTE_LOCK_WAIT_MS`. |
| 5 Arithmetic | `threshold - 1` in `set_threshold` is the only new arithmetic; `Threshold >= 1` makes it safe, but it must still be written as `saturating_sub` (C6). |
| 6 Filesystem | Reuse of `open_checked` and `write_atomic_owned(.., Durability::Synced)` (temp file `O_EXCL | O_NOFOLLOW`, mode 0600 at creation, fsync, rename, directory fsync). Pre-existing: `write_atomic_owned` checks the directory with `fs::metadata` (it follows a symbolic link to the directory); not introduced here, out of scope. |
| 7 Secrets | Audit lines carry only `path` (class), the 8-hex credential fingerprint and a `u8`. No account, assertion, challenge or file path is logged. |
| 8 Fail-closed | Every file error falls back to the `remote.toml` value; nothing can disarm (separate file) or ring (D-4). No PAM path. |
| 9 Supply chain | No new dependency. |
| 10 CI | Not touched. |

### Rulings on the tester's five ambiguities

1. **Test 32 (lock hold with virtual time): ACCEPTED as written.** The spec says "the engine
   probe holds the transition lock"; the test holds it the realistic way instead: the engine's
   `on_attempt → trigger` waits in `stop_and_wait` on the scripted `AlarmControl` double (the
   same `own_ring_still_stopping` pattern as `intruder_phone_tests.rs:942`, already used by the
   disarm lock-wait test). It is deterministic: paused Tokio time for the 2 s wait, a bounded
   real wait (`REAL_WAIT`) only for the blocking-pool hand-off, no audio. The developer must not
   take the transition lock any other way than `timeout(INTRUDER_ROUTE_LOCK_WAIT_MS, lock())`.
2. **Test 25 (options route without `rp_id`): DECIDED — `403 passkeys_not_configured`, nothing
   issued, nothing counted.** It falls out of the spec's step order (step 4 `rp_host_gate` maps
   `rp_id = None` to `403 passkeys_not_configured`; `issue_options` refuses the same way), which
   is the disarm options behaviour. No test is added; the developer must not reorder the gates
   so that a challenge or a limiter issuance is recorded before `rp_host_gate` (C10).
3. **Test 45 (`write_threshold(` inside a `spawn_blocking` closure): ACCEPTED, binding.** It is
   the same rule as `write_state` in `set_armed_locked` (an fsync of the file and of the
   directory must never run on the current-thread runtime). The **reads** stay synchronous,
   like `read_armed`: at most 129 bytes, `O_NONBLOCK`, no fsync (C14).
4. **Test 47 (doc phrase ``instead of `intruder_alarm_threshold` ``): ACCEPTED.** The spec asks
   for "the precedence sentence" without wording; the test pins a natural one. Write it in
   `Docs/REMOTE_COMPANION.md` "Threshold from the phone", for example: "While the file is valid,
   the PC uses the phone value instead of `intruder_alarm_threshold` of `remote.toml`."
5. **GUI tests need `system-onnxruntime` on this host: host limitation, not a contract issue.**
   On the owner's NixOS host run them as
   `cargo test --locked -p soos-gui --no-default-features --features system-onnxruntime --test intruder_switch_tests`
   (the default `download-binaries` cannot fetch inside the Nix shell). CI keeps
   `--all-features`. The tests themselves touch only temp directories.

### Developer constraints

| # | Constraint | Applies to (file::fn) | Verified by |
|---|---|---|---|
| C1 | **Purpose separation.** `ChallengePurpose::IntruderThreshold` gets its own `pool_of` arms: `(Tailnet, IntruderThreshold, Tailnet(c))` → `Caller`; `(Tailnet, IntruderThreshold, None)` → `Authenticated`; `(Funnel, IntruderThreshold, WebSession(h))` → `PerSession`; every other binding → `None`/`Mismatch`. The cap is a **separate** arm `ChallengePurpose::IntruderThreshold => MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES`; the `IntruderDisarm` arm string stays byte-identical. Never add `IntruderThreshold` to the same match arm as `IntruderDisarm` or `Unlock` in `check_assertion` callers: the threshold handler passes `IntruderThreshold`, the disarm handler keeps `IntruderDisarm`. No wildcard `_ =>` that would make the new purpose match an existing pool. | `crates/remote/src/challenge.rs::{pool_of, cap}`; `server/intruder_*handlers.rs` | ITA69 test 40; ITA67 test 28; migration 49 |
| C2 | **Single use and expiry.** Assertions go only through `AuthState::check_assertion` (which `take`s the challenge: removed on any match attempt, `Expired` after `CHALLENGE_TTL_MS`, UV unconditional in `verify_assertion`). No new challenge lookup, cache or retry path. On `Rejected` call `record_failure` under the same `auth` guard, as the disarm does. | threshold handler | ITA67 tests 27, 28; grep `check_assertion(` |
| C3 | **Gate order exactly §4.3** (1 CSRF Origin-required with `ACTION_INTRUDER_THRESHOLD[_OPTIONS]`, 2 enabled, 3 runtime, 4 `rp_id`, 5 body present, 6 `rp_host_gate`, 7 `locked_out`, 8 `read_request_body`, 9 strict decode, 10 range, 11 `decode_assertion_body`, 12 `check_assertion`, 13 `persist_counter`, 14 `set_threshold_from_phone`). Steps 1–7 and 10 consume and count nothing; steps 8 (counted refusal), 9, 11 and 12 count one failure on `ctx.unlock_key()` (the shared unlock lockout key). Never call `shared.fail` for `threshold_out_of_range`. | threshold handler | ITA67 tests 24–27 |
| C4 | **Strict body.** A private `#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct ThresholdBody { threshold: u64, assertion: AssertionBody }` — both fields required, no `Option`, no `#[serde(default)]`, no `serde_json::Value`, no float or string coercion (`3.5`, `"4"`, `-1`, `null`, `1e2` and values above `u64::MAX` fail serde → counted `400 bad_request`). The range check is `Threshold::new(body.threshold)` only (never a clamp, never `as u8`). Drop the raw body right after decoding, then the decoded struct right after `decode_assertion_body`, as `intruder_disarm` does. | threshold handler | ITA67 tests 26, 27 |
| C5 | **Answers echo nothing but the validated integer.** `Set` → `{"result":"threshold_set","threshold":N}`, `Unchanged` → `{"result":"threshold_unchanged","threshold":N}` with `N` from the `Threshold` (`u8`); `threshold_out_of_range`, `bad_request` and every other refusal are fixed words through `Response::json` (never the received value, never a serde message). | threshold handler | ITA67 tests 27, 29, 30 |
| C6 | **Machine rule D-4.** `set_threshold(t)`: store `t`; only when `phase == Watching` and `count >= t.get()`, set `count = t.get().saturating_sub(1)`; never touch `phase`, `armed`, `floor_us`, `last_counted_mono_ms`, `lock`, `flashing`, `kill_switch`, `not_locked_seen`; never return or produce an `Action`; return `old != t`. The fire rule in `failure` stays `count + 1 >= threshold` reading `self.threshold`. A lowered threshold already reached fires at the **next** counted failure, never at the change. | `crates/intruder/src/machine.rs::{set_threshold, threshold}` | ITA66 tests 15–22 (proptest included); ITA68 tests 34, 35 |
| C7 | **File reader.** `read_threshold` reuses the open/fstat/bounded-read body of `read_state`, extracted as `pub(crate) fn read_owned_bounded(path, uid, max)` in `state_file.rs`; `read_state` keeps its exact error mapping and order (open: missing → `Ok(None)`, `ELOOP`/`ENXIO` → `NotRegular`; not a regular file → `NotRegular`; then owner → `WrongOwner`, mode `& 0o077` → `InsecureMode`, size (fstat, then after `take(max + 1)`) → `TooLarge`). Then strict serde (`deny_unknown_fields`, `threshold: u8`), `v == THRESHOLD_FILE_VERSION` (1), `Threshold::new(u64::from(threshold))` — out of range is `Malformed`, never clamped. `MAX_THRESHOLD_FILE_BYTES = 128`. The existing state-file tests stay byte-identical and green. | `crates/intruder/src/{state_file,threshold_file}.rs` | ITA64 tests 2–7; existing ITA13/ITA26 suites |
| C8 | **File writer.** `write_threshold` takes a `Threshold` (an out-of-range value cannot reach the disk), derives `parent` (non-empty) and `name` (UTF-8) like `write_state`, serializes `ThresholdState { v: 1, .. }` and calls only `write_atomic_owned(parent, name, uid, &bytes, Durability::Synced)`: directory owned by `uid` and not `0o022`, temp `O_EXCL | O_NOFOLLOW | O_CLOEXEC` mode 0600 at creation, fsync, rename, directory fsync, temp removed on error. No `chmod` after the write, no second writer, no `remove_file` of the target anywhere in soos code (deletion is the owner's reset). | `crates/intruder/src/threshold_file.rs::write_threshold` | ITA64 tests 2, 8, 10; ITA70 test 45 |
| C9 | **Precedence D-1 is one pure total function** `effective_threshold(config, file)`: `Ok(Some(t))` → `(t, Phone, false)`; `Ok(None)` → `(config, RemoteToml, false)`; `Err(_)` → `(config, RemoteToml, true)`. The engine and the GUI both call it; neither keeps a "last good" value. | `threshold_file.rs`; `remote/src/intruder.rs`; `gui/src/intruder_switch.rs` | ITA65 tests 11–14; ITA70 test 41 |
| C10 | **Options route.** `intruder_threshold_options` mirrors `intruder_disarm_options` line for line with `ACTION_INTRUDER_THRESHOLD_OPTIONS` and `ChallengePurpose::IntruderThreshold`, `OptionsCredentials::Registered`, `ctx.unlock_key()`, `ctx.unlock_binding()`. Without `rp_id` it answers `403 passkeys_not_configured` before any issuance (ambiguity 2). | threshold handlers | ITA67 tests 24, 25 |
| C11 | **Serialized phone API.** `set_threshold_from_phone` takes the transition lock only through `timeout(Duration::from_millis(INTRUDER_ROUTE_LOCK_WAIT_MS), self.transition.lock())` (else `Unavailable`), holds it across `sync_file` + `apply_outside` + `sync_threshold` (the re-read), the decision, the write and `machine.set_threshold`, then `sync_light(now_us)` after the body like `set_armed_from_phone`. `Unchanged` only when the re-read gives a **readable** `Phone` file holding the requested value; `RemoteToml` or `file_unreadable` always write (repair). A failed write or a join error → `NotSaved`, machine untouched. Never reentered from `on_tick`/`on_attempt`. | `crates/remote/src/intruder.rs` | ITA67 tests 29–32; ITA68 tests 36–39 |
| C12 | **Lock order and guards.** Order stays: transition lock → `light_shown` → `machine` (std mutex) → ring `start_lock`. A `MutexGuard` of `machine` or `light_shown` is never alive across an `.await` (scope it in a block, as `set_armed_locked` does), and `sync_light` is never called while a machine guard is alive. `sync_threshold` takes the machine guard only for `set_threshold` and drops it before auditing. No new lock. | `intruder.rs::{sync_threshold, set_threshold_from_phone}` | `clippy::await_holding_lock` (workspace `-D warnings`); ITA67 test 32 |
| C13 | **Engine sync.** `sync_threshold` runs under the transition lock in `on_tick` right after `sync_file`, in `set_threshold_from_phone` after the re-read, and once synchronously in `IntruderRuntime::new` (no `changed` line there; an unreadable file gives its WARN). `threshold_path` is derived inside `new` from `state_path.parent()` joined with `soos_intruder::THRESHOLD_FILE_NAME`; `IntruderWiring` and the in-crate test literal are unchanged; `None` is treated as a missing file. `IntruderSnapshot.threshold` reports `machine.threshold()`. | `crates/remote/src/intruder.rs` | ITA68 tests 36–38; ITA67 test 29 |
| C14 | **Blocking I/O.** `write_threshold(` is called only inside a `tokio::task::spawn_blocking(move || …)` closure in `intruder.rs` (test 45 checks it is within 400 characters of `spawn_blocking` with no `fn ` between). The tick and route **reads** stay synchronous and bounded (≤ 129 bytes, `O_NONBLOCK`, no fsync), like `read_armed`. | `crates/remote/src/intruder.rs` | ITA70 test 45 |
| C15 | **Audit lines (§4.4), fixed text only.** `intruder alarm threshold set source=phone` (INFO; `path`, `credential` 8 hex, `threshold` as a `u8` field) only on `Set`; `intruder alarm threshold changed source=file|remote_toml` (INFO; `threshold`) only from the engine for a change it did not make; `intruder alarm threshold file unreadable` (WARN) once per false→true transition through `threshold_unreadable.swap`; `intruder alarm threshold refused path=…` (WARN) for 429, counted malformed bodies and assertions and `passkey_rejected`, behind the existing `shared.intruder_refused_audit` gate. No line for `threshold_unchanged`, `threshold_out_of_range`, CSRF, disabled, `unavailable`, `NotSaved`. Never log the account, a path on disk, the file content, the assertion, the challenge, a serde error text or the `StateFileError` (a `debug!` of a fixed word is acceptable). No push for a threshold change. Avoid the log keywords of the invariant audit (`password`, `frame`, …) in every new log string. | `crates/remote/src/audit.rs`; handlers; `intruder.rs` | ITA67 tests 26, 29, 30; ITA68 tests 37, 38; log-keyword invariant |
| C16 | **Routes.** `INTRUDER_THRESHOLD_OPTIONS_PATH`, `INTRUDER_THRESHOLD_PATH` in `post_route` (POST-only, `405` + `Allow: POST`); `accepts_body` lists only `INTRUDER_THRESHOLD_PATH`, its doc says "true exactly for the thirteen body routes" and names `/api/intruder-alarm/threshold`; neither route is Funnel-public nor in `requires_tailnet_session`. Handlers live in `server/intruder_handlers.rs` or a sibling `server/intruder_threshold_handlers.rs` (keep each under 600 lines), never in `server.rs` (dispatch lines only) or `ring_handlers.rs`. Remove the Phase 2 `404 not_found` stub arm. | `routes.rs`; `server.rs`; handlers | ITA67 test 23; migrations 48, 50 |
| C17 | **Phone card.** Class-only markup of §5 (no `id`, no `innerHTML`, `textContent` only for feedback); values sent as `Number(select.value)` from the static 1..10 options; `saveIntruderThreshold` calls `getAssertion(options.body, true)` with `PASSKEY_PROMPTS.intruderThreshold`, both paths, both action words; select and button disabled during the ceremony; polling never overwrites a dirty or in-flight choice; `disarmIntruder` untouched. | `crates/remote/assets/{index.html,app.js,style.css}` | ITA70 test 46; migration 50; RMC-S50 (29 ids) |
| C18 | **GUI display only.** `soos-gui` calls `read_threshold` + `effective_threshold`; it never calls `write_threshold`, never writes `remote.toml` or the threshold file. `probe_intruder_in` reports the effective value; the probe runs off the UI thread in the existing feature refresh. Texts exactly §6. | `crates/gui/src/{intruder_switch,app}.rs` | ITA70 tests 41–45 |
| C19 | **Single source for the file name.** The literal `"remote-intruder-threshold.json"` appears only in `crates/intruder/src` (`THRESHOLD_FILE_NAME`); `soos-remote` and `soos-gui` use the constant or `threshold_path_next_to`. | all | ITA70 test 44 |
| C20 | **Tests never weakened; nothing audible.** No existing test changes except the three authorized migrations already in `ec0039ee`. No test or manual check plays sound, starts `soos-ring` with a real sink or touches the owner's `~/.config/soos` or `$XDG_RUNTIME_DIR`: the remote suites use the scripted `AlarmControl` double and temp directories only. Verification on this host runs per crate (`-p soos-intruder`, `-p soos-remote --test it <filter>`, `-p soos-gui` with the `system-onnxruntime` features, `-p soos-invariants ia839 ia1c rdb_s2`), heavy builds in the background, then the full gate once before the commit. | developer loop | `git diff ec0039ee -- '*tests*'` shows no change; owner rule "nothing audible" |
| C21 | **Size budget.** At most **+260 net lines** in `crates/remote/src` (state the `wc -l` figure in the PR); all pure logic in `soos-intruder`. | `crates/remote/src` | `wc -l` in the PR body |

### Pre-existing violations found (not introduced by this change)

- `write_atomic_owned` validates the directory with `fs::metadata(dir)`, which follows a symbolic
  link to the directory (`crates/intruder/src/state_file.rs`). The directory is the user's own
  `~/.config/soos`; the owner and mode checks still apply to the resolved directory and the temp
  file is `O_EXCL | O_NOFOLLOW`. Low risk; candidate follow-up (`symlink_metadata` or an
  `O_DIRECTORY | O_NOFOLLOW` descriptor) outside this PR.
- Doc drift F7 (`accepts_body` "eleven") and F8 (challenge-store formula) are fixed by the
  authorized migrations 48 and 49.

### Clearance: CLEARED

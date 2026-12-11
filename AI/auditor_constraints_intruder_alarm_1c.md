## Audit Constraints — Issue #743, Part 1c (phone arm and disarm, the card, the 1b follow-ups)

Phase 3 audit of `AI/architect_spec_intruder_alarm.md` Part 1c (§1c.1 to §1c.10), as revised by
"Revision 4 (1c)" and "Revision 4b (1c)". Part 0 and the owner answers (D1–D7, Q1–Q10) are
binding:
- a phone arm needs only a signed-in caller;
- a phone disarm needs a fresh user-verified passkey of purpose `IntruderDisarm`, with its own
  pools and the shared lockout;
- a stop goes through `POST /api/ring/stop` with no passkey.

The red contract is commit `1519cd2`:
- `crates/remote/tests/intruder_{phone,challenge,followup}_tests.rs`;
- the `setup_render_tests.rs` addition and the two fixtures `tests/fixtures/setup/remote_carried_intruder{,_off}.toml`;
- `setup_deps_contract.rs` (SRD-IA1 to SRD-IA4, the `CARRIED_KEYS` check) and the `ia1c` module of
  `intruder_alarm_contract.rs`;
- the additive harness extensions (`AlarmControl.refuse_while_busy`, the new `IntruderSpec`
  fields, the phone route helpers);
- the stubs in `lib.rs`, `routes.rs`, `server.rs` and `challenge.rs`.

The code about to change:
- `intruder.rs` (`on_tick`, `on_attempt`, `trigger`, new `set_armed_from_phone`);
- `server/intruder_handlers.rs`, the `server.rs` dispatch and a new `AuditGate`;
- `routes.rs` (`post_route`, `accepts_body`, `check_intruder_arm_csrf`);
- `challenge.rs` (`pool_of`, `issue`);
- `audit.rs`;
- `assets/{index.html, app.js, style.css}`;
- `scripts/setup.sh`.

### Facts checked during the audit

- The runtime is `new_current_thread` (`main.rs:544`). `RingRuntime::start_lock` and the planned
  `transition` lock are `tokio::sync::Mutex`, so holding them across an `.await` does not block the
  thread. `IntruderRuntime::machine` is a `std::sync::Mutex`. The engine runs in `tokio::spawn`,
  which needs `Send`, so a `MutexGuard` held across an `.await` would not compile. Clippy
  `await_holding_lock` also catches it.
- `tokio::sync::Mutex` is **not reentrant**. `on_tick` and `on_attempt` run one after the other in
  one task (`run_engine`'s `select!`). If any callee also took `transition`, the engine would
  deadlock itself.
- The real `Supervisor::stop` does nothing in `Idle` or `Stopping(_)` (`crates/ring/src/supervisor.rs:1022`).
  It queues a stop in `Ringing` and aborts in `Starting`. So `ring::stop_and_wait` (`ring.rs:206`),
  which calls `stop` and then polls for `Idle` for at most `STOP_DEADLINE_MS`, is harmless on a ring
  that is already stopping.
- tokio 1.53.3: a running `spawn_blocking` task stops paused time from auto-advancing
  (`runtime/blocking/schedule.rs:25`). A paused-time `timeout(INTRUDER_ROUTE_LOCK_WAIT_MS, …)`
  therefore cannot fire while the engine waits on the blocking pool (test 37).
- Over Funnel, a caller without a session gets `403 login_required` before routing, except on
  `is_funnel_public` routes (`server.rs:1690-1703`). `RegisterOptions` and `RegisterVerify` are
  always `403`. The three new routes are not public (asserted by
  `test_ita21_phone_route_table_and_body_routes`). An anonymous Funnel caller reaches no handler and
  gets no body read, no challenge and no state.
- `check_assertion` (`auth.rs:411`):
  - user verification is unconditional;
  - only `Login` accepts the Android app origin, so `IntruderDisarm` is web-origin only;
  - `take` removes the entry whatever the outcome.
- `pool_of` ends in `_ => None`, so an unlisted `(class, purpose, binding)` is `Mismatch` (fail
  closed). In `issue`, the `_ =>` cap arm gives `MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES` (16). That is
  equal to the intruder cap today, so only the `ia1c` invariant proves the explicit arm.
- `write_state` refuses a parent directory that is group- or world-writable or owned by someone
  else (`state_file.rs:221`, `UnsafeDir`). `read_state` does not check the directory, so in the
  `UnsafeDir` tests the machine stays armed.
- There is no deadline on the whole connection handler; only the head and body reads have
  timeouts. An 11 s lock wait is not cut short. At shutdown the connection tasks are dropped.
- `AuditGate` uses `tokio::time::Instant` (`server.rs:1011`). Under paused time with no advance,
  one gate passes exactly once.
- `setup.sh` has no commented template; its render is the managed file that the byte-equal
  fixtures pin. The commented `intruder_alarm*` keys already live in
  `scripts/install_remote.sh:163-166`.

### Audit checklist results (greps on the touched files)

| Item | Result |
|---|---|
| Panic paths | `grep -nE '\.unwrap\(\|\.expect\(\|panic!\|todo!\|unimplemented!\|unreachable!'` on `intruder.rs`, `server/intruder_handlers.rs`, `challenge.rs`, `routes.rs`, `ring.rs`: 0 hits. Keep it at 0 (C27). |
| Unsafe | `soos-remote` has `#![forbid(unsafe_code)]` (`lib.rs:42`). 0 hits. |
| Output isolation | No `print*`/`dbg!` in the touched files. |
| Bounded I/O | Body through `read_request_body` (bounded, `BODY_READ_TIMEOUT_MS`). The lock wait is bounded by `INTRUDER_ROUTE_LOCK_WAIT_MS`. `stop_and_wait` is bounded by `STOP_DEADLINE_MS`. One write remains unbounded on a hung file system (residual R2). |
| Secrets | The `credential` field is the existing 8-hex fingerprint (`emit_attributed`). The phone lines carry no account, path, assertion or value. |
| Fail-closed | A disarm that fails after the passkey leaves the alarm **armed** (`state_not_saved`, `unavailable`). |
| Supply chain | No new dependency allowed (C28). |
| CI/scripts | Only `scripts/setup.sh`; no workflow change. |

## Audit Constraints — Issue #743, Part 1c

| # | Constraint | Applies to (file::fn) | Verified by |
|---|---|---|---|
| C1 | **Transition lock: placement and no reentry.** Add `transition: tokio::sync::Mutex<()>` to `IntruderRuntime`. Take it **only** at the top of `on_tick`, `on_attempt` and `set_armed_from_phone`, and hold the guard for the whole body. `apply`, `trigger`, `stop_owned`, `detect_ring_end`, `start_failed`, `read_armed` and the shared file-sync helper (C4) never take it: it is not reentrant, and they run under it. `supervise` (engine failure) and the shutdown `stop_owned` at the end of `run_engine` do not take it. Lock order is always `transition` → `ring.start_lock()` → `ring.owner`/`watcher` (std, brief). No code path takes `start_lock` and then `transition`. | `intruder.rs` | review; `grep -n "transition" crates/remote/src/intruder.rs` (3 `lock` sites); every 1b engine test plus tests 37 and F-2 (a self-deadlock hangs them) |
| C2 | **No lock held across the wait for `transition`, except `transition` itself.** The disarm handler takes the `shared.auth` guard only in a block around `check_assertion` and `record_failure`, as in `ring_start`, and drops it before `persist_counter` and before `set_armed_from_phone`. No handler holds `auth`, the session store, `start_lock` or any other lock while it awaits `set_armed_from_phone`. The engine under `transition` awaits `fresh_read`; a route holding a lock that `fresh_read` needs would stall the engine for up to 11 s. The `machine` std guard is always scoped in a `{ }` block that ends before any `.await`. | `server/intruder_handlers.rs`; `intruder.rs::set_armed_from_phone` | review; clippy `await_holding_lock` (`-D warnings`); `Send` bound of `tokio::spawn`; test 37 |
| C3 | **Bounded wait, `Unavailable` outcome.** `set_armed_from_phone` gets the guard with `tokio::time::timeout(Duration::from_millis(INTRUDER_ROUTE_LOCK_WAIT_MS), self.transition.lock())`. On timeout it returns `PhoneArmOutcome::Unavailable` and changes nothing. A missing `state_path` gives `Unavailable` (checked under the lock or before it, with no write). An unbounded `.lock().await` in a route is forbidden. | `intruder.rs::set_armed_from_phone` | invariant `test_ia1c_engine_writes_the_state_file_on_the_blocking_pool` (names the constant); review |
| C4 | **R4b-4: one file-sync step shared with the tick.** Factor the "read the file → step `Arm`/`Disarm` → audit when `armed()` flips" part of `on_tick` into one private helper. `on_tick` and `set_armed_from_phone` (step 3, under the lock) both call it. The audit choice is the same for both callers:<br>- a readable file gives `intruder_alarm_armed`/`disarmed(by)`;<br>- a missing or unreadable file that flips the machine to disarmed gives F-3 `intruder alarm disarmed source=file` once (C16);<br>- the `state unreadable` WARN stays once per transition (`read_armed`).<br>The route decides `AlreadyArmed`/`AlreadyDisarmed` **after** this step, from `machine.armed()`. | `intruder.rs` | `test_ita22_disarm_rereads_the_state_file_under_the_lock`, the F-3 tests, the 1b `test_ita13_*` |
| C5 | **`write_state` only on the blocking pool, and only when there is a change.** Call `soos_intruder::write_state(path, self.file_owner_uid, armed, ArmSource::Phone, now_us / 1000)` inside the `spawn_blocking` closure, written literally so the `ia1c` text check finds `write_state(` within 400 characters after `spawn_blocking` with no `fn ` in between. Clone the `PathBuf` into the closure. `Err(_)` or a `JoinError` → `NotSaved`, with no step and no audit. Never write for `AlreadyArmed` or `AlreadyDisarmed`. Never call `write_state` outside `set_armed_from_phone` in `intruder.rs`. | `intruder.rs::set_armed_from_phone` | `test_ia1c_engine_writes_…`; `test_ita21_arm_write_failure_*`, `test_ita22_disarm_write_failure_*` (file unchanged, no line) |
| C6 | **Step and apply under the lock; the phone stop waits and never touches a find ring.** After a successful write, step `Arm { now_us, mono_ms: self.mono_ms() }` or `Disarm` on the machine. For `Action::StopRing(StopCause::Disarmed)`:<br>- take `start_lock`;<br>- if `ring.owner() == Some(RingOwner::Intruder)` and `control.phase() != Idle`, run `crate::ring::stop_and_wait` in `spawn_blocking`; its `bool` (a `JoinError` counts as `false`) is `restored`;<br>- then `clear_owner_if(RingOwner::Intruder)`;<br>- then feed `Input::RingEnded { now_us }` to the machine, as `detect_ring_end` does.<br>`stopped` is `true` iff a stop was asked; when nothing was stopped, `restored` is `true`. A ring owned by `Find` (or by no one) is **never** stopped by a phone disarm. Any other action the step returns goes through the normal `apply`. The engine's own `apply` keeps the non-waiting `stop_owned`. | `intruder.rs::set_armed_from_phone` | `test_ita22_disarm_while_ringing_stops_and_waits`, `test_ita22_disarm_reports_restored_false`, test 37; **developer-added additive test** (C26) for the find-ring case |
| C7 | **Route answers are exact.** Arm:<br>- `Armed` → `200 {"result":"armed"}`;<br>- `AlreadyArmed` → `200 already_armed`;<br>- `NotSaved` → `503 state_not_saved`;<br>- `Unavailable` → `503 unavailable`.<br>Disarm:<br>- `Disarmed { stopped: false, .. }` → `200 {"result":"disarmed"}`;<br>- `stopped: true, restored: true` → keys exactly `result`, `stopped`;<br>- `restored: false` adds `"restored": false`;<br>- `AlreadyDisarmed` → `200 already_disarmed`.<br>`AlreadyArmed` is never an answer of the disarm route, nor `Disarmed` of the arm route. If the outcome does not fit the route, answer `503 unavailable` through an explicit `match` arm; never a `_ =>` that maps to success. Fixed `result` words only, never data from the request. | `server/intruder_handlers.rs` | `json_keys` assertions in tests 34, 35 and 37 |
| C8 | **Arm handler shape (D5, Q7, `ia1c`).** Gate order:<br>1. `check_intruder_arm_csrf(ctx.head(), &ctx.normalized_host, crate::ACTION_INTRUDER_ARM)`;<br>2. `config.intruder.enabled` (`403 intruder_alarm_disabled`);<br>3. `shared.intruder` present (`503 unavailable`);<br>4. `set_armed_from_phone(true, now_us)`.<br>The function text never contains `check_assertion`, `kill_switch`, `ChallengePurpose` or `read_request_body`. `ACTION_INTRUDER_ARM` appears in exactly **one** `functions()` chunk of `intruder_handlers.rs`. So:<br>- do **not** import it at module level: the import block is its own chunk and would be a second match; write `crate::ACTION_INTRUDER_ARM` inside the handler;<br>- do not put an `impl`, `struct` or `const` item that names those words between the arm handler and the next unindented `fn`: the splitter attaches them to the arm chunk. | `server/intruder_handlers.rs::intruder_arm` | `test_ia1c_arm_handler_has_no_passkey_and_no_kill_switch_refusal` |
| C9 | **`check_intruder_arm_csrf` mirrors `check_ring_csrf` exactly.** If `action != ACTION_INTRUDER_ARM` → `Err(MissingActionHeader)`; otherwise `check_action_csrf(head, normalized_host, action)`. That means:<br>- a single, exact `X-Soos-Action`;<br>- `Sec-Fetch-Site` absent or `same-origin` (`none` refused);<br>- `Origin` optional, but when present exactly `https://<host>` or `https://<host>:443`, and `null` or an empty value refused.<br>Pure, no I/O. | `routes.rs` | `test_ita21_arm_csrf_rules`, `test_ita21_arm_csrf_over_the_socket` |
| C10 | **Disarm options gate order (no state change).** Order:<br>1. `check_auth_csrf(head, rp_id.unwrap_or(normalized_host), ACTION_INTRUDER_DISARM_OPTIONS)` (Origin required);<br>2. enabled;<br>3. runtime present;<br>4. `rp_host_gate`;<br>5. `issue_options(ctx.unlock_key(), ctx.class, ChallengePurpose::IntruderDisarm, ctx.unlock_binding(), OptionsCredentials::Registered)`.<br>Always the **unlock** key (shared lockout) and the caller or session binding, never `ChallengeBinding::None` for a known caller. No kill-switch refusal. | `server/intruder_handlers.rs::intruder_disarm_options` | `test_ita22_disarm_gates_before_the_assertion`, `…without_runtime…`, test 36 |
| C11 | **Disarm gate order and counting (§1c.4).** Run the 12 steps in the spec's order. Steps 1–7 read no body byte, consume no challenge and record no failure. A `held_disarm` with a declared, unsent body must be answered on CSRF, disabled, `503`, `passkeys_not_configured`, `passkey_required`, host or `429`. Exactly these refusals record a failure on `ctx.unlock_key()`:<br>- step 8: a `BodyOutcome::Refuse(_, counted = true)`;<br>- step 9: malformed JSON, an unknown field, a missing `assertion`, or `decode_assertion_body` failing, through `shared.fail(key)`;<br>- step 10: `AssertionFailure::Rejected`, through `record_failure` under the same `auth` guard as `check_assertion`.<br>A store error, a `persist_counter` error, `NotSaved` and `Unavailable` never count. `BodyOutcome::Close` → `None` (no answer). Decode with a private `#[serde(deny_unknown_fields)] struct DisarmBody { assertion: AssertionBody }`. Drop the body buffer and the decoded assertion as soon as each is used, as `ring_start` does. | `server/intruder_handlers.rs::intruder_disarm` | `test_ita22_disarm_malformed_bodies_are_counted`, `…rejects_other_purposes_and_missing_uv`, `…gates_before_the_assertion`, `…without_runtime_is_unavailable_and_uncounted` |
| C12 | **Purpose isolation.** The disarm handler calls `check_assertion(rp, ctx.class, ChallengePurpose::IntruderDisarm, &ctx.unlock_binding(), …)`, a literal purpose and never a variable taken from the request. No other handler ever names `ChallengePurpose::IntruderDisarm`. `IntruderDisarm` is never added to any unlock, lost-mode, camera or ring code path, or to the Android-origin policy (`auth.rs:422` stays `== Login`). | `server/intruder_handlers.rs`; `auth.rs` unchanged | `test_ia1c_disarm_checks_its_own_purpose`; `test_ita22_intruder_challenge_purpose_confusion`; `test_ita22_disarm_challenge_is_no_other_purpose`; `grep -rn "IntruderDisarm" crates/remote/src` (only `challenge.rs` and `intruder_handlers.rs`) |
| C13 | **Pools (§1c.3), explicit arms only.** In `pool_of`:<br>- add `ChallengePurpose::IntruderDisarm` to the tailnet `Tailnet(caller)` arm (→ `Caller`);<br>- add one `(Tailnet, IntruderDisarm, None)` line to the `Authenticated` arm;<br>- add it to the Funnel `Unlock \| Ring` `WebSession` arm (→ `PerSession`).<br>No `(Funnel, IntruderDisarm, None \| Login(_) \| EnrollCode(_) \| Tailnet(_))` arm (they stay `Mismatch`). In `issue`, add the literal arm `ChallengePurpose::IntruderDisarm => MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES,` before `_ =>`. Update the store-size doc comment to the exact formula of §1c.3, with "intruder disarm" in each pool list. No eviction for these pools. | `challenge.rs::{pool_of, issue}` | `test_ita22_intruder_pools_mirror_ring` (explicit expected values), `…are_independent`, `test_ia1c_challenge_cap_arm_is_explicit` |
| C14 | **Routing and the body allow-list.** `post_route` gains the three paths, so other methods give `405` with `Allow: POST`. Matching is case-sensitive and exact, with no prefix match: `/api/intruder-alarm/arm/` and the like give `404`. `accepts_body` gains `INTRUDER_DISARM_PATH` (POST only) and never the arm or options paths. Its doc comment reads "true exactly for the ten body routes". Do not add the three routes to `is_funnel_public`, `check_read_fetch_metadata` or any anonymous allow-list. Replace the `404` stub in `server.rs` with three dispatch lines only. The arm and options handlers return `Response`; the disarm handler takes `&mut stream` and returns `Option<Response>`. | `routes.rs`; `server.rs::handle_connection` | `test_ita21_phone_route_table_and_body_routes`, `test_ita21_arm_body_and_method_refusals`, `test_ia1c_accepts_body_lists_disarm_not_arm`, `test_ita21_arm_over_funnel_session` (anonymous → `login_required`) |
| C15 | **Audit lines (§1c.5).** Add three callsites to `audit.rs` with the existing static-callsite pattern:<br>- `intruder_alarm_armed_by_phone(path)`: `PATH_ONLY`, INFO, message `intruder alarm armed source=phone`;<br>- `intruder_alarm_disarmed_by_phone(path, &credential_hash)`: `ATTRIBUTED`, INFO, message `intruder alarm disarmed source=phone`, through `emit_attributed` (the 8-hex fingerprint, never the id);<br>- `intruder_alarm_disarm_refused(path)`: `PATH_ONLY`, **WARN**, message `intruder alarm disarm refused`.<br>Emit them only from the route, and only on `Armed`, on `Disarmed`, and on a refusal that is `429` or counted (C11). Emit the attributed line **after** the state changed, never before the decision. No line for `already_*`, `NotSaved`, `Unavailable`, CSRF, disabled or `passkey_required`. The `credential_hash` comes from the `Verified` that `check_assertion` returned, never from the request. | `audit.rs`; `server/intruder_handlers.rs` | tests 34, 35 and 37 (one line, `path=`, `credential=` present or absent, no login, no secret) |
| C16 | **F-3 `source=file`.** Add `intruder_alarm_disarmed_by_file()`: field-less, INFO, message exactly `intruder alarm disarmed source=file`. The C4 helper emits it once, when the machine flips from armed to disarmed and `read_armed` gave `None` (missing or unreadable). A readable `armed:false` keeps its `source=pc\|phone` line. | `audit.rs`; `intruder.rs` C4 helper | `test_ita25_state_file_deletion_is_audited_once`, `…corruption…`, `test_ita25_readable_disarm_keeps_its_source` |
| C17 | **Refusal gate.** Add one new `AuditGate` in `Shared`, `intruder_refused_audit = AuditGate::new(INTRUDER_REFUSED_AUDIT_MIN_INTERVAL_MS)`. It is used only by the disarm handler. Do not share it with `ring_refused_audit`, with the engine's `not_reported_gate` or `restarted_gate`, or with the unlock refusal gate. A locked-out disarm emits the intruder line only, never `remote unlock refused` or `remote unlock locked out`: use `shared.fail(key)`, not `fail_unlock`. | `server.rs` (field), `server/intruder_handlers.rs` | `test_ita22_disarm_malformed_bodies_are_counted` (exactly one WARN line, `path=`, no `credential=`) |
| C18 | **F-2 trigger: never skipped, never a false "could not ring".** Under `start_lock`:<br>1. Compute `owner = ring.owner()` and `busy = control.phase() != Idle`.<br>2. When `busy` (whatever the owner):<br>&nbsp;&nbsp;- if `owner == Some(Find)`, call `abort_watcher()` first;<br>&nbsp;&nbsp;- run `crate::ring::stop_and_wait` in `spawn_blocking` (the shared function; a wait-only loop is not allowed, see ambiguity 1);<br>&nbsp;&nbsp;- then `if let Some(o) = owner { ring.clear_owner_if(o) }`;<br>&nbsp;&nbsp;- audit `preempted find ring` only when `owner == Some(Find)`.<br>3. Check the kill switch (unchanged).<br>4. `abort_watcher()`, `set_owner(Some(Intruder))`, start.<br>5. `Err` → `clear_owner_if(Intruder)` **always**, then `start_failed`.<br>Remove `ours_still_playing`. Every path ends in `RingStarted`, `RingStartFailed`, or the kill-switch step. The machine is never left `Triggered`. | `intruder.rs::trigger` | `test_ita25_trigger_waits_for_our_own_stopping_ring`, `…reports_failure_when_our_ring_never_stops`, `test_ita11_*` (1b preemption) |
| C19 | **The status route stays lock-free (1b C14).** `intruder_status` never takes `transition` or `start_lock`, never reads the state file and never steps the machine. During an 11 s route wait or a 2.5 s stop, the card's polling must still answer at once. Update the `intruder_handlers.rs` module doc: it now hosts the three mutating handlers, and "1b adds no mutating intruder route" goes. | `server/intruder_handlers.rs` | review; `grep -n "transition\|start_lock" crates/remote/src/server/intruder_handlers.rs` → only inside the arm/disarm path through `set_armed_from_phone` (none directly) |
| C20 | **F-1 grammar in `setup.sh`.**<br>- Append exactly `intruder_alarm intruder_alarm_threshold` to `CARRIED_KEYS`, after `credentials_path`.<br>- In the per-key validator, `intruder_alarm` reuses `re_bool` (`true\|false`).<br>- `intruder_alarm_threshold` takes, after the same trimming and comment handling as the other keys, only `^(10\|[1-9])$`: no sign, no leading zero, no `_`, no quotes, no float, no hex.<br>- Print the normalized value with `printf '%s'`, never the raw text.<br>- A value outside the grammar is dropped with the existing names-only note; never print the value. | `scripts/setup.sh` (validator, `CARRIED_KEYS`) | `test_srd_ia_carried_keys_list_the_alarm_keys_last`, SRD-IA4 (CI, `/bin/bash`) |
| C21 | **F-1 prerequisite at render time.** When rendering, write `intruder_alarm = true` only if `FEATURE_VALUE[ring] == true` **and** `FEATURE_VALUE[password_alerts] == true`, as resolved after the CLI options and `FEATURE_PREREQS`. Otherwise write `intruder_alarm = false`. Print the plan line `intruder_alarm: off (needs ring and password_alerts)`, in the existing "needs …" plan style, only when the carried value was `true`. A carried `false` is written silently. The threshold is carried as is.<br>Setup:<br>- never adds either key;<br>- has no CLI option for them;<br>- never turns the alarm on;<br>- applies the same rule on every path (unmodeled file, conflict, `--yes`).<br>Do **not** add commented `intruder_alarm*` keys to the setup render: they would break the byte-equal fixtures. The template keys stay in `install_remote.sh` (ambiguity 3). | `scripts/setup.sh` (render, plan) | SRD-IA1 to SRD-IA4 (CI); `test_srd_ia_carried_renders_parse`; `test_rng_installer_ring_true_always_comes_with_rp_id` |
| C22 | **Card: no HTML sink, no new id.**<br>- Use `setText`/`textContent` and `hidden` only. No `innerHTML`, `outerHTML`, `insertAdjacentHTML`, `document.write` or `eval`.<br>- Use `<section class="card intruder" hidden aria-live="polite">` after the ring card. Find every node with `intruderSection.querySelector(".intruder-…")` from `document.querySelector("section.intruder")`.<br>- Add no `id` anywhere (the `test_rmc_s50` set is unchanged).<br>- The stop button posts `/api/ring/stop` with `X-Soos-Action: ring-stop`. No intruder stop route.<br>- The disarm flow shows `PASSKEY_PROMPTS.intruderDisarm` and reuses the existing passkey ceremony helper (UV required, as the unlock flow does). | `assets/app.js`, `assets/index.html`, `assets/style.css` | `test_ia1c_card_markup_is_class_only`, `test_ia1c_card_strings_prompt_and_routes`, `test_rmc_s50` |
| C23 | **Card: server values are never text.**<br>- `reason`, `state`, `state_file` and the route `result` words are mapped through fixed lookup tables to the §1c.7 strings. An unknown word gives the fixed fallback (`The request was refused` for actions; no reason line for status).<br>- Only `threshold` (1–10), `count` (0–10) and `remaining_s` (0–`ALARM_DURATION_S`) are inserted. Insert each only after `Number.isInteger` and a range check; otherwise drop the clause.<br>- Use the singular text when `threshold === 1`.<br>- Show the card iff `status.enabled === true`. | `assets/app.js` | `test_ia1c_card_strings_prompt_and_routes`; review |
| C24 | **Card: bounded traffic and no double submit.**<br>- Poll on load and on `visibilitychange` (visible only). Poll every `RING_POLL_MS` only while the state is `triggered` or `ringing` and the page is visible. Clear the timer otherwise.<br>- Disable the arm, disarm and stop buttons while their request is in flight.<br>- A `503 unavailable` after a disarm shows the "nothing changed, try again" text. Never retry automatically: a retry needs a new assertion. | `assets/app.js` | review |
| C25 | **Zero credential material in logs and answers.** No `debug!`, `info!` or `warn!` in the new code formats the body, the assertion, the challenge, the session hash, the tailnet login, the state-file path, the uid or the threshold. A `debug!` may name a fixed error kind only (`%err` of `CsrfError` or `StateFileError`, which carry fixed text). | `server/intruder_handlers.rs`, `intruder.rs` | test 35 secret scan (`h.secrets`); invariant log-keyword audit; review |
| C26 | **Developer-added additive regression test** (the contract lacks it): a phone disarm while a **find** ring plays (owner `Find`, alarm armed, not ringing) answers `200 disarmed` with no `stopped` key. The double records no stop, and the find ring keeps its owner. Put it in a new test function in `intruder_phone_tests.rs`, or in a new file. It must not edit an existing test. | `crates/remote/tests/` | the new test |
| C27 | **Panic and arithmetic hygiene.** No `unwrap`, `expect`, indexing or unchecked arithmetic in the new production code: `now_us / 1000` is `checked_div`, `saturating_div` or a constant divisor that clippy accepts. `JoinError`s map to the fail-safe outcome (`NotSaved`, or `restored = false`), never to a panic or to success. A poisoned `machine` mutex is recovered as today (`PoisonError::into_inner`). | all touched Rust files | `cargo clippy --locked -p soos-remote --all-targets --all-features -- -D warnings`; the panic grep |
| C28 | **No new dependency, no new crate, no test edit.** 1c is glue inside `soos-remote` plus `setup.sh`. `soos-intruder` stays unchanged except, at most, a doc line. The `ia1c`, SRD-IA, phone, challenge and follow-up tests are immutable; so are the 1b tests. A 1b test that conflicts with C18 or C16 is a **stop-and-report**, never an edit. | workspace | `git diff --stat` against `1519cd2` (no `Cargo.toml` change, no `tests/` change except the C26 addition); `cargo deny --locked check` |
| C29 | **Docs and decisions (§1c.10).** Docs/REMOTE_COMPANION.md documents:<br>- the residuals R1 to R4 below;<br>- the post-passkey `503` that consumes the assertion, nothing changed, the alarm stays armed;<br>- that a signed-in session can stop the alarm (D5);<br>- the setup prerequisite rule.<br>The ADR updates come from §1c.10. | `Docs/REMOTE_COMPANION.md`, `AI/DECISIONS.md` | candid review |

### Judgment of the tester's six ambiguities

1. **The wait detected as a second `stop`: acceptable, and binding (C18, C6).** The spec says "the
   same call as the find pre-emption", which is `ring::stop_and_wait`. That function always calls
   `stop` first. Against the real supervisor this is a proven no-op in `Stopping`/`Idle`
   (`supervisor.rs:1022`), so the observable constraint costs nothing. It also forbids a
   hand-rolled wait-only loop, which would be a second bounded-wait implementation to audit.
2. **`CameraView` covered at the store level only: acceptable.** `check_assertion` passes the
   purpose straight to `ChallengeStore::take`, which the pure test covers for all five other
   purposes. The handler purpose is pinned by `ia1c` and C12.
3. **No test for "setup's own template gets the two commented keys": acceptable, and the spec item
   is void.** `setup.sh` has no commented template. Its render is pinned byte-for-byte by the
   fixtures, and adding comments would break SRD1–SRD6 and SRD-IA1. The commented keys already
   exist in `install_remote.sh:163-166`. C21 forbids adding them to the setup render.
4. **SRD-IA3 compared through `managed_carried(values, …)`, not a fixture: acceptable.**
   `--password-alerts off` also turns off `push_notifications` and `offline_alerts` through
   `FEATURE_PREREQS`, so no single off fixture can serve both runs. The `intruder_alarm = false`
   and threshold lines are still asserted exactly, and so is the note (present or absent).
5. **"Exactly one rate-gated refused line": acceptable.** `AuditGate` runs on paused
   `tokio::time::Instant`, and the test advances no time across the six exchanges. Even on real
   time, the 5 s gate is far longer than the exchanges.
6. **`ia1c` shapes: acceptable, with a trap the developer must avoid (C8).** The "one chunk names
   `ACTION_INTRUDER_ARM`" check fails if the constant is imported at module level: the import
   block is its own chunk. It also fails if a non-function item sits after the arm handler. The
   "ten body routes" sentence and the `querySelector` shapes copy the ring card and the existing
   doc wording.

### Test strength and determinism

- **Real-time tests.** Two tests wait for the full `STOP_DEADLINE_MS` (about 2.5 s each):
  `test_ita25_trigger_reports_failure_when_our_ring_never_stops` and
  `test_ita22_disarm_reports_restored_false`. Both are bounded: `REAL_WAIT` is 5 s, a 2× margin.
  This is accepted; it is the one real-time bound the spec allows, plus the restored-false probe.
- **Test 37 margin.** The helper releases the double 100 ms of real time after the route is
  spawned. The trigger's `stop_and_wait` gives up after 2.5 s, a margin of more than 10×. The
  "route still waiting" check at 40 ms is deterministic, because the helper cannot release before
  100 ms. Auto-advance is held back while the blocking pool is busy (tokio 1.53.3), so the route's
  11 s paused-time timeout cannot fire early.
- **Gap covered by C26.** No test shows that a phone disarm leaves a find ring alone.
- **Accepted gaps.** No test covers the 11 s timeout returning `Unavailable`: it would need a
  real-time hold of 11 s. The timeout is pinned by the constant test, the `ia1c` name check and
  C3.
- **CI-only tests.** SRD-IA1 to SRD-IA4 need `/bin/bash` and run in CI only, as on the owner's
  NixOS host. `test_srd_ia_carried_keys_list_the_alarm_keys_last` and
  `test_srd_ia_carried_renders_parse` run everywhere.
- **No weakening.** The 1b double's new flag defaults off. The existing body-route list is
  re-asserted, and the fixture list only grows.

### Residuals (documented, not blocking)

- **R1.** A phone disarm that times out on the lock or fails to write answers `503` after its
  passkey assertion was consumed. The alarm stays armed (fail-safe), and the owner retries with a
  new assertion (spec R4b-2).
- **R2.** `write_state` and `read_state` are blocking file-system calls with no time bound. The
  write runs on the blocking pool while `transition` is held, so a hung file system (not a local
  XDG state directory) would stall the engine for as long as it hangs. This is the same trust
  class as 1b C6; the state directory is local.
- **R3.** A signed-in session (tailnet or Funnel) can stop a ringing alarm without a passkey (owner
  decision D5). The alarm stays armed and rings again after `threshold` more failures.
- **R4.** An arm accepted while the engine is `engine_failed` answers `armed`. The status and the
  card show `engine_failed` ("restart soos-remote"). No extra refusal is specified.

### Pre-existing violations found (not introduced by this change)

- `server/intruder_handlers.rs` module doc: "1b adds no mutating intruder route" becomes stale with
  1c (fixed under C19).
- `routes.rs:456`: the `accepts_body` doc says "nine body routes" (fixed under C14).
- `challenge.rs`:
  - the `Taken::Plain` doc says "Login, unlock or camera-view challenge" and omits ring and lost
    mode;
  - the store-size doc formula is replaced under C13.

  Cosmetic.
- The project-facts file says 16 forbid-unsafe crates; the list holds 17 (noted in 1b as F-i).

### Clearance: CLEARED

No test has to change. The six ambiguities are accepted as written (C8, C18 and C21 turn 1, 3 and
6 into developer constraints). The one contract gap, a phone disarm leaving a find ring alone, is
closed by the developer-added test of C26. The developer may start Phase 4 under C1–C29.

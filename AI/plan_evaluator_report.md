# Plan Evaluation Report
- **Date**: 2026-12-12
- **Issue**: Intruder alarm Part 2b — flash until disarm or unlock (GitHub #743; no backlog id)
- **Branch**: `feat/intruder-flash-until-disarm` (HEAD `31883fb` plus the uncommitted Revision 8 of the spec)
- **Base commit**: `31883fb`. `origin/main` is now `77ac996` (#801), which changes only camera tests (`git diff --stat HEAD origin/main`: 5 files, none in the intruder, light, GUI-switch, push or test-harness paths).
- **Scope evaluated**: "Revision 8 (Part 2b)" and the rest of Part 2b, second pass.

## 1. Resolution of the previous findings
| Previous finding | Revision 8 | Verified against | Status |
|---|---|---|---|
| 1 (MAJOR) refresh not observable | additive `IntruderLightRefreshHook` + `with_intruder_light_refresh_hook`; `HookLight { show_clear, refresh: Option<…> }`; `LightRecorder::refreshes()` separate from `calls()`; harness wiring next to `tests/common/intruder.rs:529` | `server.rs:213` (the existing hook type is unchanged), `server.rs:1438-1450` (`HookLight`), `tests/common/intruder.rs:529` (`with_intruder_light_hook(recorder.hook(..))`) | Resolved. Existing `calls()`, `shows()` and `clears()` assertions are untouched. Test 12 can now assert the cadence (5–6 refreshes over 60 s at 1 s ticks), the immediate refresh after a backward step, and no refresh while off or during a find ring alone |
| 2 missing migrations | GUI `test_ita17_probe_feature_key_and_state`, `state_file.rs:355` unit test, `test_ia1c_card_strings_prompt_and_routes` added to §2b.9 | the three locations | Resolved, each justified (compile-only or additive) |
| 3 GUI reads the real environment | `probe_intruder_in(remote_toml, uid, runtime_dir, now)`; `probe_intruder` = `…_in(.., None, 0)` | `crates/gui/src/intruder_switch.rs:58`, `crates/gui/src/app.rs:575` (the app's only call site, which must switch to `probe_intruder_in`, as §2b.5 states) | Resolved; test 18 is deterministic with a temp directory and a fixed clock |
| 4 `engine_failed` vs `flashing` | `flashing` only with `!engine_failed`; state `"watching"`, reason `engine_failed`; test 16b | `intruder_handlers.rs` reason priority (`engine_failed` first); `intruder_engine_tests.rs:849` already asserts `reason: engine_failed` without a `state` value that conflicts | Resolved |
| 5 sizes and proptest wording | idle 79 bytes, worst case 135; bullet rewritten | measured in the previous pass | Resolved |

## 2. Re-check of the rest of Part 2b
- Machine (`flashing` beside `Phase`, `needs_lock_polling`, re-arm while flashing, kill switch, session loss, startup), signal v2 (heartbeat, `refreshed + 35 s` cap, clock-step fail-off), v1-reader behaviour, and the exact `home.nix` diff: unchanged since the previous pass. All are consistent with `machine.rs`, `alarm_signal.rs`, `intruder.rs` and `/etc/nixos/home.nix:629-693`.
- Push (#798 moved the push event time): `AlarmNotice` and `PushRuntime::note_alarm` are still at `crates/remote/src/push.rs:1186` and `:1910`; Part 2b changes no push behaviour. #797 (the setup wizard) and #800 touch no file that Part 2b references.

## 3. Findings
1. **[MINOR] §2b.4 wording.** The status paragraph splits "Otherwise the 1b mapping applies" across the inserted `engine_failed` bullets, which makes the precedence order hard to read. State it as one ordered list: `engine_failed` → 1b mapping (`triggered`/`ringing`) → `flashing` → `watching`/`disarmed`. This does not change the design.
2. **[INFO] The GUI's flashing subtitle refreshes only when the GUI re-probes its features** (`app.rs:570`, "once per refresh"). It can lag the end of a flash by one GUI refresh. This is cosmetic, because the switch still disarms at once and the engine ends the flash within one tick. The GUI docs line could mention it.

## 4. Verdict
No CRITICAL or MAJOR finding remains. Part 2b is ready for Phase 2.

VALIDATION_VERDICT: APPROVED

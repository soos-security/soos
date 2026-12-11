# Plan Evaluation Report
- **Date**: 2026-12-11
- **Issue**: Intruder alarm PR 2 — screen vignette (GitHub #743; no backlog id)
- **Branch**: `feat/intruder-vignette`
- **Base commit**: `42cb8d8` (main, parts 1a–1c merged)
- **Scope evaluated**: the two changes of "Revision 7 (Part 2)" in `AI/architect_spec_intruder_alarm.md`, as the coordinator asked: test 8(h') with the engine probe, and `light_closed` under the `light_shown` mutex with the race test 8(h'''). The rest of Part 2 was settled in the previous passes (Revisions 5 and 6).

## 1. Facts Verified Against Code
| Fact | Location | Actual value | Consequence |
|---|---|---|---|
| Probe position | `crates/remote/src/intruder.rs:238-242` | `on_tick` takes the transition lock, then calls the synchronous `probe()` | A 6 s sleep there blocks only the worker thread running the engine task. With `worker_threads = 2`, `serve` and its 4 s `timeout` run on the other worker, so the abort is reached |
| Abort mechanics | `server.rs:1252-1258`, `intruder.rs:646-656` | `serve` calls `engine.abort()` on the `supervise` handle and does not await it. Cancelling `supervise` drops `AbortOnDrop`, which aborts `run_engine` | `run_engine` stops only at its next `Pending` await after the probe returns; until then it can run synchronously-ready code |
| `finish_ring` | `server.rs:691-707` | `control.shutdown(deadline)`, recorded in the double's `shutdowns`, not `stops`; the double goes `Idle` | After `finish_ring` the engine's `stop_owned(Shutdown)` finds `Idle` and records no stop **whether or not the abort happened** |
| Light state | Revision 7 §2.3 | `light_closed` is a `bool` inside the `light_shown` mutex; check plus write and set plus clear both happen under it | The race is excluded by construction |

## 2. Analysis
- **8(h') exercises the abort path.** The probe is synchronous and runs on the engine's worker, so the hold works on the 2-worker real-time runtime. Two precision points remain (finding 1):
  - "no engine `Shutdown` stop recorded" is not a proof of the abort: `finish_ring` has already made the double `Idle`, so the engine's late `stop_owned` records nothing on either path. The proof is that the one `clear` is present **at the moment `serve` returns**, while the probe is still sleeping. Without `clear_light_final`, the only clear would come from the engine's late `sync_light`, after the probe returns.
  - A worker blocked in plain user code keeps whatever sits in its LIFO slot (Tokio does not steal it). The engine wakes nothing just before the probe, so the risk is low; `tokio::task::block_in_place` inside the probe removes it.
- **8(h''') adds little power.** `sync_light` and `clear_light_final` are `pub(crate)`, so an integration test can only race them through `serve` (a phone request against shutdown). That is probabilistic: a correct implementation never fails it, but a wrong one fails only sometimes, even over 200 runs. The guarantee comes from the type, not the test (finding 2).

## 3. Findings
1. **[MINOR] Test 8(h') precision.**
   - Assert the single `clear` immediately when `serve` returns, before the probe's 6 s sleep ends; that is the proof that `clear_light_final` ran.
   - Do not present "no engine `Shutdown` stop" as proof of the abort (it holds on both paths once `finish_ring` has idled the double). Instead assert, for example, that the probe call count stays 1, so no later tick ran.
   - Have the probe sleep through `tokio::task::block_in_place`, so the blocked worker's queued tasks move to the other worker.
2. **[MINOR] Make the closed flag unbypassable by type.** Put `shown` and `closed` in one struct inside the `light_shown` mutex, so no code can read `closed` without the guard. Better still, test the race deterministically in a `#[cfg(test)]` unit test inside `intruder.rs`, with two threads and a barrier around `sync_light` and `clear_light_final`. Keep the 200× test only as a smoke test.

## 4. Verdict
Both Revision 7 changes are sound in design; the two findings are test-precision edits for the tester. No CRITICAL or MAJOR finding remains in Part 2.

VALIDATION_VERDICT: APPROVED

# Walkthrough 453 — Double-blink eye-state backend wired into soos-daemon (GitHub #680)

- **Date**: 2026-12-19
- **Issue**: GitHub #680 (wiring change after the model change of walkthrough 450) —
  **Branch**: `feat/blink-eye-state-wiring`
- **ADR**: 2026-12-19 "Double-Blink Eye-State Backend Wired Into `soos-daemon`" (amends
  "Eye-State Model for the Double-Blink Intent Signal" item (6))
- **Matrix criteria**: DBI24–DBI27 verified (DBI25 with the real bundle locally); DBI23 migrated;
  DBI16 still open (owner hardware check)
- **Behaviour**: unchanged unless `[presence] presence_intent = "double_blink"`. With the gesture
  and the opt-in model attested in the deployed manifest, presence unlock now waits for a double
  blink instead of never unlocking. Without the model it still never unlocks, now with a named
  reason in the log and in `soos-admin status`.

## 1. Context

Walkthrough 402 delivered the burst and the `EyeStateEstimator` seam with no backend, so the
gesture failed closed. Walkthrough 450 attested Google's MediaPipe Face Landmarker v2 as an opt-in
model (`models/optional_models.toml`) and added `OrtEyeStateEstimator`, without wiring it, because
the sonar branch was changing the presence worker. That branch is merged; this change connects the
two.

## 2. Selection (`crates/daemon/src/eye_state_backend.rs`)

`select_eye_state_backend(gesture, attested, load)` is the whole rule, with the loader injected so
it is tested without ONNX Runtime:

| Gesture | Manifest attests the bundle | Loader | Result | Backend | Start-up line |
|---------|-----------------------------|--------|--------|---------|---------------|
| none | any | never called | `NotRequested` | none | none |
| double blink | no | never called | `ModelMissing` | none | `warn` "double blink: model missing" + install steps |
| double blink | yes | error | `LoadFailed` | none | `warn` "double blink: model load failed" |
| double blink | yes | ok | `Ready` | the model | `info` |

`load_eye_state_backend(pipeline_config, gesture)` is the production loader: it returns
`NotRequested` before touching the disk, then opens its own `ModelRegistry` on the deployed
manifest with the pipeline's production checks (`verify_pinned`, `verify_store_owner_for_euid`)
and calls `OrtEyeStateEstimator::from_registry`, which re-checks the compiled pin, reads and hashes
the bundle once and checks both converted graphs against their pins. Any error is `LoadFailed`; the
loader never panics.

`soos-daemon` runs it in the presence branch of `main.rs`, through `spawn_blocking` (the read,
hash, conversion and two session builds take a fraction of a second), logs `startup_notice()` and
passes `estimator()` to `.with_intent(...)`. Only `Ready` yields a backend; every other case keeps
`Aborted(ModelUnavailable)` before the camera wakes.

**Why a second registry.** Threading the pipeline's registry out of `initialize_pipeline` would add
a field to `PipelineComponents` (built by struct literals in several test suites) or move the body
of `initialize_pipeline` (pinned by source-text contracts). Opening the manifest again with the same
checks is small and keeps both untouched; the bundle is hashed twice at start-up (about 10 ms).

**Why a load failure does not stop the daemon.** An attested entry whose file is missing or altered
already stops the start in `initialize_pipeline` (`verify_integrity` hashes every attested model).
A later failure (conversion pin, session, shapes) only refuses the gesture: stopping the daemon
would take face authentication down for an opt-in presence feature.

## 3. Status line (`crates/admin-cli/src/presence_intent.rs`)

`soos-admin status` prints `Presence Intent:` after `Absence Lock:`. It reads `daemon.toml` with the
shared bounded reader, then, for `"double_blink"`, the manifest under `[pipeline] models_dir`
(default `/var/lib/soos/models`): `off`, `double blink (presence off: ...)` when
`[presence] enabled = false` (the daemon never loads the model then; the manifest is not read), `double blink (eye-state model attested; ...)`,
`double blink: model missing (...)`, `double blink: model file missing (...)`, or
`unknown (...)`. It prints only fixed words. A refused `presence_intent` value is never echoed, and
a manifest file name that is not a plain name is never joined to the directory. The hash is the
daemon's job. soos-admin does not link ONNX Runtime, so the model id is a copy, pinned equal by
`test_dbi26_admin_status_line_mirrors_the_model_id`.

Installing the model has no setup or admin path yet. The optional PAD member is also installed by
hand: `scripts/download_models.sh --with-optional`, then append the optional table to the
deployed manifest. Setup and admin support are a recorded follow-up.

## 4. Thresholds

- The code uses `EYE_CLOSED_BELOW` 0.3 and `EYE_OPEN_ABOVE` **0.6**. The "0.3 / 0.7" written in
  the model ADR and walkthrough 450 is a slip. The new ADR records the correction.
- Evidence so far is synthetic: the MediaPipe test portrait read 0.77 / 0.73 open (above 0.6), and
  a crudely painted closure read 0.42 / 0.39. That closure falls in the hysteresis band, which is
  neither closed nor open, so it cannot confirm a gesture (fail closed).
- The real bundle loads through the daemon loader and refuses a faceless crop (DBI25, run with
  `SOOS_MODELS_DIR=/home/willi363/projet/soos-680-dl/keep`).
- The repository has no recorded real frames of a natural or deliberate blink. The thresholds and
  the tight 112×112 crop (against MediaPipe's enlarged face region) are therefore unchanged and not
  yet checked on real frames. This is the owner hardware check of DBI16.

## 5. Lock screen

The dedicated "Blink twice to unlock" state already runs end to end:

- the daemon sends `LockWidgetState::AwaitingIntent` (wire byte 3);
- `soos-lockstatus` renders it as text and JSON `awaiting_intent`, which the hyprlock and swaylock
  bridges use;
- `soos-lock-widget` and the lock-eyes companion show it.

Two adapters do not show it yet: the KDE wallpaper plugin draws it as Scanning, and the GNOME
extension drops the line. The owner decision of 2026-12-19 asks for the prompt there too. Their
change-set invariants (LKK9, LKG7) refuse a KDE or GNOME change in a change set that touches
`crates/daemon/`, so that change is its own branch (`feat/lockscreen-blink-prompt`).

## 6. Test migration (old → new)

`intent_crate_contract::test_dbi23_eye_state_model_is_pending_never_faked`: the manifest assertions
are unchanged (the bundle stays out of `models/manifest.toml`).

- **Old**: `main.rs` contains `.with_intent(config.presence_intent.gesture(), None)` and the warning
  "presence_intent is set but no eye-state model is installed yet".
- **New**: `main.rs` contains `.with_intent(config.presence_intent.gesture(), eye_state.estimator())`,
  calls `load_eye_state_backend(&pipeline_config, gesture)` and logs `eye_state.startup_notice()`.
  It no longer contains the `None` call. `eye_state_backend.rs` keeps the fail-closed selection:
  both warnings, the `NotRequested` and `ModelMissing` early returns, `LoadFailed`,
  `from_registry` and `verify_pinned`.

## 7. Remaining

- **Owner hardware check (DBI16)**: record natural viewing and deliberate double blinks with the
  real camera, in RGB and IR. Check the 0.3 / 0.6 thresholds, compare the tight crop with the
  enlarged face region, and measure the false-confirm rate, the success rate and the added unlock
  time.
- KDE and GNOME "Blink twice" prompt (separate change set).
- Setup / admin download of the optional model (follow-up; no existing pattern).

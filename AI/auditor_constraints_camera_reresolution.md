# Auditor Constraints: Fail Safe After a Camera Re-Resolution at Runtime

Batch 14 (GitHub #491), branch `fix/camera-reresolution`. Audit of the spec
(`AI/architect_spec_camera_reresolution.md`), the tester contract and the code about to change.

Clearance: CLEARED (with the constraints below)

1. **Unsafe confined.** The only new `unsafe` blocks are the `VIDIOC_QUERYCTRL`, `VIDIOC_G_CTRL`
   and `VIDIOC_S_CTRL` ioctls in `crates/camera-v4l/src/image_controls.rs`, each with a
   `// SAFETY:` comment; the `#[repr(C)]` mirrors (`struct v4l2_queryctrl` 68 bytes,
   `struct v4l2_control` 8 bytes) and the request codes are asserted by unit tests. `soos-daemon`
   and `soos-vision` add no `unsafe` (`camera_trust.rs` carries `#![forbid(unsafe_code)]`).
2. **No panic paths.** No `unwrap`/`expect`/indexing in production code; the trust mutex is
   poison-tolerant (`unwrap_or_else(PoisonError::into_inner)`); counters saturate.
3. **Bounded.** Pinned controls: 9 ids, at most 18 ioctls per read, one write per changed id;
   trust sets: `MAX_CAMERA_TRUST_SESSIONS` ids each, `MAX_CAMERA_TRUST_UIDS` UIDs (overflow fails
   closed: baseline reset or UID not recorded); logind steps bounded by `DBUS_CONNECT_TIMEOUT_MS`
   and `DBUS_CALL_TIMEOUT_MS`; achromatic sampling at most `MAX_ACHROMATIC_SAMPLES` pixels.
4. **Fail closed.** Every new state ends in "camera not ready" or `Unavailable /
   CameraUnavailable` (`PAM_IGNORE`), a presence skip or `CameraChanged`; never `Allow`. A logind
   failure never re-arms. The counter only ever moves up; a lower value is ignored.
5. **No I/O under the trust lock**; the dispatcher check is an atomic load plus a short mutex.
6. **Logging.** Control names and values, device paths, UIDs and session ids only; never frame
   content, embeddings, user names in new lines (existing presence lines unchanged). The
   dispatcher refusal of a suspended UID goes through the rejection throttle (`log_rejection`);
   the suspension start is logged once per counter value; the resolver refusal once per refusal
   period.
7. **No new dependency**, no OpenCV, no nokhwa, no change to `crates/pam`.
8. **Tests are contracts.** Existing assertions untouched; the supervisor fake changes are setup
   only (new fields with defaults that keep the old behaviour: empty control map = nothing to
   verify).
9. **Residuals documented** (ADR, ARCHITECTURE): same-port cloned gadget, gadget at boot,
   mid-stream control changes, emitter state, all-`Underexposed` reclassification, alerts.

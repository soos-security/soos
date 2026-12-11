# Walkthrough 321 — Camera frames stamped with the driver capture time

- **Date**: 2026-12-10
- **Issue**: GitHub #503 (review finding CAMV-02, tracking #477; no backlog id) — **Branch**: `fix/camera-driver-timestamp`
- **Matrix criteria**: CDT1–CDT5
- **ADR**: 2026-12-10 "Camera Frames Stamped With the Driver Capture Time"

## 1. Context

`run_capture_loop` stamped every published `Frame` with the clock read at publication, and
`V4lCaptureSource::next_buffer` dropped the V4L2 buffer timestamp and sequence. A buffer that sat in
the 4-deep MMAP done queue while the root capture thread was descheduled was therefore published as
brand new and passed the daemon's 150 ms freshness rule (`is_frame_fresh`) and the presence
`not_before_ns` bound, which measured the age of the copy, not of the image.

## 2. Change

- `crates/camera-v4l/src/capture.rs`:
  - `BufferMeta` gains `timestamp_ns: Option<u64>` (driver capture time, `CLOCK_MONOTONIC`) and
    `sequence: u32` (driver frame counter).
  - Pure helpers: `timestamp_is_monotonic` (flag mask `V4L2_BUF_FLAG_TIMESTAMP_MASK` equals
    `V4L2_BUF_FLAG_TIMESTAMP_MONOTONIC`), `driver_timestamp_ns` (checked `timeval` to ns; zero,
    out-of-range or overflowing stamps are untrusted), `frame_timestamp_ns` (trusted stamp clamped
    to [stream set-up, publication clock]), `stale_buffer_age_ns` (4 frame intervals, floor
    `MIN_STALE_BUFFER_AGE` = 250 ms) and `driver_sequence_jumped` (wrap-aware; repeated or backwards
    counters are not jumps).
  - `run_capture_loop` reads the clock once at entry (stream set-up, before `VIDIOC_STREAMON`), then
    per publishable buffer: stamps it with `frame_timestamp_ns`, drops it when it is at least
    `stale_buffer_age_ns` old (not a rejection, no sequence consumed), distrusts the driver clock
    after `MAX_CONSECUTIVE_STALE_BUFFERS` (30) stale buffers in a row (one warning), trusts it
    again after `MIN_CONSECUTIVE_FRESH_BUFFERS` (8) fresh driver stamps in a row (one info line; a
    stale or missing stamp restarts the run; pure state machine `DriverClockTrust::classify`),
    and publishes past the `idle_fps` throttle after a driver sequence jump, at most
    once per throttle interval (`last_forced`), so a driver that skips on every buffer cannot defeat
    the throttle.
  - `buffer_timestamp_ns(flags, sec, usec)`: pure conversion of the raw `v4l2_buffer` clock fields,
    `sec`/`usec` taken as signed `i64` (a negative field is untrusted), then
    `timestamp_is_monotonic` and `driver_timestamp_ns`.
- `crates/camera-v4l/src/v4l_impl.rs`: `next_buffer` fills the new fields from `v4l::buffer::Metadata`
  through `buffer_timestamp_ns` (the `time_t` fields widened to `i64`, so a negative value is
  untrusted on every target, including 32-bit `time_t`).
- `Docs/CAMERA_V4L_CRATE.md`, `AI/DECISIONS.md` (ADR), `AI/VERIFICATION_MATRIX.md` (CDT1–CDT5).

The daemon freshness rule, the PAM contracts and the #331 stream-start bound are unchanged: a frame
can only look older than before, never fresher.

## 3. Design notes

- The driver sequence jump cannot identify the backlog in advance: the drained buffers carry
  consecutive sequences and the jump appears on the first fresh buffer after them. The age rule
  therefore drops the backlog; the jump makes the fresh frame replace at once any backlog frame
  that was already published (useful while idle-throttled, and for drivers without a monotonic stamp).
- The 30-buffer fallback keeps a driver that sets the monotonic flag with a different clock from
  silencing the camera forever; it falls back to the pre-#503 behaviour, never to something weaker.
- The publication clock is now read before the payload copy instead of after it, which only makes
  the stamp earlier.

## 4. Tests

`crates/camera-v4l/src/capture.rs` unit tests `test_503_*` (15): flag and conversion rules, the
min/clamp rule, the stale bound, the sequence jump rule, the issue's regression test (a buffer stamped
one second before the clock is not published; a fresh buffer carries its driver stamp), the
no-rejection rule, the stale-clock fallback, the throttle bypass, its rate limit
(`test_503_sequence_jumps_are_rate_limited_by_idle_throttle`: a counter that skips on every buffer
yields one forced publication only) and the raw-field conversion
(`test_503_buffer_timestamp_from_raw_fields`: negative seconds/microseconds, `TIMESTAMP_COPY`). Before the implementation, 9 of
the first 11 failed on their assertions (the 2 that passed guard the unchanged fallback behaviour).
Existing `BufferMeta` literals in `capture.rs`, `tests/capture_validation_tests.rs` and
`src/v4l_impl/supervisor_tests.rs` gained `timestamp_ns: None, sequence: 0` (setup only; no
assertion changed).

## 5. Verification

- `cargo test -p soos-camera-v4l --all-features`: all green; clippy clean.
- Full workspace gate: see the commit's gate record (fmt, clippy, test, deny).

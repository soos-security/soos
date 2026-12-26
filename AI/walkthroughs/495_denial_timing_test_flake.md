# 495: The denial timing test measures the daemon again

## What changed

- `Cargo.toml`: `[profile.dev.package.soos-frame]` and `[profile.dev.package.soos-camera-v4l]` with
  `opt-level = 3`. Development and test builds only; `overflow-checks` stays on.
- `tests/invariants/src/build_perf_contract.rs`: contract BP9 pins the two overrides and their entry in
  `Docs/SECURITY_AND_QUALITY_GUIDELINES.md`.

No production source, no existing test and no tolerance changed. Shipped artifacts use
`[profile.release]`, so their behaviour is the same and no ADR is needed.

## Why

`test_vpad01_spoof_and_non_match_denials_are_latency_indistinguishable` (GitHub #631, matrix FBO2)
failed now and then on `main`: the spoof median was 251 ms and the non-match median 265 to 293 ms, for a
tolerance of 40 ms. In the failed runs the non-match median was 291 ms or more.

The consensus loop of a non-match ends at the floor, within about 1 ms. For a lock-screen or gdm
service, the dispatcher then calls `camera.notify_activity()` just before the denial hold. The V4L2
camera only stores an `Instant` there. The mock camera builds a 921,600-byte frame and drops the one it
replaces, which wipes it. Unoptimized, that took 12 to 58 ms. A spoof pays the same cost, but about
200 ms before the floor, where the hold absorbs it; a non-match pays it after the floor.

The `opt-level = 3` override of `zeroize` was meant to make the wipe fast, but the wipe of a `Vec<u8>`
is generic code, compiled into the crate that uses it: `soos-frame`.

## Measurements

Temporary traces, removed before the commit; one run is six requests per class. The table covers the
runs with the finest trace; the 58 ms above comes from an earlier traced run.

| Build | Runs | Spoof median | Non-match median | Median frame build + wipe |
|---|---|---|---|---|
| dev, before | 5 | 250 to 251 ms | 265 to 289 ms | 6.8 + 14.7 ms (worst total 51 ms) |
| dev, `soos-frame` optimized | 5 | 250 to 252 ms | 258 to 269 ms | 10.4 + 1.1 ms |
| dev, both crates optimized | 8 | 250 to 252 ms | 251 to 252 ms | 0.1 + 1.0 ms (worst total 6 ms) |
| `release-fast` | 20 | 250 to 251 ms | 251 to 253 ms | 0.1 + 1.0 ms (worst total 5 ms) |

- Test alone, unmodified: 48 of 50 runs passed before, 50 of 50 after.
- Whole `it` binary after the change: 10 of 10 runs passed (1062 tests each).

## Is there a real leak?

Not behind this failure: in the optimized build the two classes are 1 to 2 ms apart, and that remainder
is still the mock frame.

A smaller residual predates this change and is not fixed here. The loop awaits its last inference
without a bound, so a non-match whose last inference is slower than its estimate can be answered after the
floor. The mocks are too fast to show it. A throwaway extractor of 40 ms plus or minus 20 % made 1 of 90
non-match requests late, by 0.09 ms. The rate and the size depend on how much the inference time varies
and on how the captures fall against the deadline; the real models were not measured.

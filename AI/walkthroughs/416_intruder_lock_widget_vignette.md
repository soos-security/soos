# Walkthrough 416 — Intruder alarm part 4b: the `soos-lock-widget` vignette

- **Date**: 2026-12-13
- **Issue**: GitHub #743 (no backlog id) — **Branch**: `feat/intruder-lock-widget-vignette`
- **Spec**: `AI/architect_spec_intruder_alarm.md` Part 4, §4.3 (PR 4b scope), tests 18 to 24, 28,
  30 and 31 of §4.6; audit `AI/auditor_constraints_intruder_alarm_4b.md` (C1 to C17); red contract
  `fc22418b`
- **Matrix criteria**: ITA46 and ITA47 (partial: automated tests green, host checks E-W1 to E-W4
  pending owner device checks, owner default Q4-2)
- **Number**: 415 is the last walkthrough on `origin/main` (`415_locate_maps_link_ios.md`); 417
  is reserved by the parallel branch `feat/lights-upower-keyboard`.

## 1. Context

PR 4a (walkthrough 409) gave every lock-screen adapter one reader of the intruder alarm signal
(`soos_lockstatus::alarm`) and the hyprlock 0.5 Hz blink. swaylock-plugin still showed nothing.
This change makes `soos-lock-widget` draw the §12 red edge vignette itself, with the strobe ×3 of
`soos_intruder::strobe::steps` (1 Hz under reduced motion), on every output in step.

## 2. Change

- **`crates/lock-widget/src/vignette.rs`** (pure):
  - `VignetteState` wraps a `StrobeCursor`: not live → live sets the origin to the widget's
    monotonic ms, live → live keeps it (a heartbeat never restarts a burst), live → not live
    clears it. `on` and `next_edge_ms` read the cursor; nothing is copied from the step table.
  - `VignetteCache::for_size` computes `vignette_alpha(d, band)` once per depth, then the edge
    colours with `1 - (1 - a) * (1 - 0.0)` and the corner tile with `1 - (1 - a_x) * (1 - a_y)`
    in `f32`, the exact expression of the reference rule, so the cached path equals it byte for
    byte (C4). Each vector is allocated with `try_reserve_exact`; the cache is refused over
    `MAX_VIGNETTE_CACHE_BYTES`, for a zero band or over the layout budgets (C5).
    `vignette_cache_bytes` gives `4 · (B + B²)` before any allocation, for the all-surface budget
    of `wayland.rs`.
  - `paint_vignette` returns at once for a cache of another width or height (C6), then walks the
    rows of `clip ∩ canvas`: in the top and bottom bands a forward copy of the corner row, a fill
    with the edge colour and a reversed copy for the right corner; in the side rows a forward and a
    reversed copy of the edge colours; off fills the same segments with `BACKGROUND`. It does no
    float work and allocates nothing (C7); every lookup is a `get`, and a miss writes nothing.
- **`raster.rs`**: `Canvas::row_span_mut`, a bounds-checked `pub(crate)` accessor over
  `offset()`; `data` stays private, no `unsafe` (C2).
- **`render.rs`**: `paint_full_over` fills the canvas, paints the vignette over it when
  `Some((cache, true))`, then calls `paint_widget_over`, which fills the widget box, repaints the
  vignette clipped to the box, then draws the ring, star, label and remote line with the existing
  calls (C8). `paint_full` and `paint_widget` are now their `None` forms, byte-identical (the
  existing render tests and test 23 prove it).
- **`wayland.rs`**:
  - the alarm read timer (`Timer::immediate`, then `ToDuration(ALARM_WATCH_POLL_MS)`) calls
    `alarm_live(runtime_dir, uid, unix_now_ms())` and `VignetteState::set_live`, and requests a
    draw only on a change (C11); a failed insertion leaves the widget running without a vignette;
  - on every not live → live transition any armed strobe timer is removed and one
    `Timer::from_deadline` is inserted at the burst's first edge; each firing draws every output
    with one `now`, then returns `ToInstant(started.checked_add(next_edge))` from the burst origin,
    or paints off and returns `Drop` once not live, when the edge saturates (`u64::MAX`) or the
    deadline overflows (C12, C13);
  - `ShmBuffer::vignette_painted` records the state written into each buffer; a buffer whose
    state differs gets its four bands repainted and damaged (one `damage_buffer` per band rect,
    plus the widget box); otherwise only the widget box is repainted, as before (C10);
  - `OutputSurface::vignette` is built at the first frame that wants the vignette on, only when
    the caches of the other surfaces plus `vignette_cache_bytes` stay within
    `MAX_VIGNETTE_CACHE_BYTES`; it is dropped with the buffers when the size changes, and goes
    with the surface on `output_destroyed` and `closed` (C9); a refused surface shows no vignette
    until its size changes, with one fixed stderr line per run (C14).
- **Docs**: `Docs/LOCKSCREEN_WIDGET.md` §13.2 rewritten from "Planned" to the shipped behaviour
  with the photosensitivity warning (WCAG 2.3.1, `SOOS_REDUCE_MOTION=1`), the §4 budgets
  paragraph (`MAX_VIGNETTE_CACHE_BYTES`, the 500 ms read and the strobe cost as an offline
  estimate), the §12.3 pointer and the §13.4 header; the ADR 2026-12-10 Part 4 amendment notes
  the PR 4b delivery; matrix ITA46 and ITA47.

## 3. Constraints and residual risks

All auditor constraints C1 to C17 are met; no test was changed (C16). The residual risks R1 to R4
of the audit stand: the default strobe exceeds the WCAG 2.3.1 three-flash rule (owner decision,
reduced motion and the warning mitigate it); the read timer wakes the widget twice per second
even when idle (one bounded read, no draw); the cache build is a one-off `O(B²)` stall at the
first live frame of a size; a same-uid process can forge the signal (35 s TTL bound).

## 4. Evidence

- `cargo test --locked -p soos-lock-widget --all-features`: the 9 vignette tests (18 to 24, 31)
  and the unchanged buffer (7), CLI (5), render (18) and scene (19) suites green.
- `cargo test --locked -p soos-invariants --all-features` filtered `ia4`, `lka12`, `ia1b`: every
  `ia4` test (including test 28), `lka12` and `ia1b` green; the filter `ia4` also matches
  `setup_deps_contract::test_srd_ia4_alarm_values_outside_the_grammar_are_dropped`, which needs
  `/bin/bash` and fails on this NixOS host before this change as well.
- `cargo clippy --locked -p soos-lock-widget --all-targets --all-features -- -D warnings`: clean.
- Pending owner device checks (Q4-2): E-W1 (look and layering under swaylock-plugin), E-W2 (CPU
  while live, target under 2 % of one core), E-W3 (multi-output phase), E-W4 (start and end
  latency within 0.5 s).

## 5. Gate

- Per crate: `cargo test --locked -p soos-lock-widget --all-features` passes 58/58, plus the invariant contracts `ia4`, `lka12` and `ia1b` in `soos-invariants`.
- `cargo fmt --all -- --check`: clean.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`: the only finding is the pre-existing lint at `crates/daemon/tests/status_memory_locked_tests.rs:69`, raised by the local toolchain (1.95) and not by CI (1.98.1); this change does not touch it.
- `cargo test --locked --workspace --all-targets --all-features`, run in two parts on this NixOS host (the workspace without the ONNX crates, then `soos-inference-ort`, `soos-vision`, `soos-daemon`, `soos-enrollment-cli` and `soos-gui` with `system-onnxruntime`): the ONNX part is green; the first part fails the same 117 tests, by identical name, on this branch and on `origin/main` (`336bd88a`). The causes are host-specific (no `/bin/bash`, no `/bin/cat`, no `systemd-creds`), so the branch introduces no regression.
- `cargo deny --locked check`: not run, cargo-deny is not installed on this host; CI runs it.

## 6. Follow-ups

- E-W1 to E-W4 on a swaylock-plugin host, then ITA46 and ITA47 can move to verified.
- A GNOME vignette through `--watch --alarm` (spec §4.8 note), not in Part 4.

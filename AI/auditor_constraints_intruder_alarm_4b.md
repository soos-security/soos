## Audit Constraints — Issue #743, Part 4, PR 4b (`soos-lock-widget` intruder alarm vignette)

Phase 3 audit of `AI/architect_spec_intruder_alarm.md` Part 4 §4.3 (behaviour, `wayland.rs` timers,
the new pure `vignette.rs` with its precomputed cache, memory and CPU bounds §4.3.4), §4.6 tests
18–24, 28, 30, 31, §4.8 V10, V11, V15, V16, and the PR 4b rows of §4.9–§4.11. PR 4a items are out of
scope (audited in `AI/auditor_constraints_intruder_alarm_4a.md`, merged).

Red contract: commit `fc22418b` on `feat/intruder-lock-widget-vignette`. Checked on 2026-12-13 with
`nix develop --command cargo test --locked -p soos-lock-widget --all-features`
(`CARGO_TARGET_DIR=<worktree>/target`): it compiles without warnings; the 9 tests of
`lock_widget_vignette_tests` fail on their assertions; `lock_widget_buffer_tests` (7),
`lock_widget_cli_tests` (5), `lock_widget_render_tests` (18) and `lock_widget_scene_tests` (19)
pass (test 30). `ia4` test 28 fails on the stub `wayland.rs` (no `alarm_live(`), as the tester
recorded. No dependency or `Cargo.lock` change.

### Facts verified for this audit

- A-1. **The contract is satisfiable as written.** A throwaway prototype (scratch copy outside the
  worktree, not committed): `VignetteState` over `StrobeCursor`, a cache built from the alpha
  table of `vignette_alpha` with the reference expression, `paint_vignette` mapping each pixel to
  `edge`/`corner` by its depths, `paint_full_over` = fill, vignette on over the whole canvas,
  `paint_widget_over`; `paint_widget_over` = fill the box, vignette clipped to the box, then the
  existing ring, star and text calls. All 9 tests pass (debug, 0.96 s). No test needs to change.
- A-2. Test 23 is not fragile. Its "untouched box pixel" check (`plain == BACKGROUND` ⇒
  `over == reference`) also catches pixels where the ring's anti-aliased edge blends at a tiny
  coverage `t`. In the plain render such a pixel rounds back to `BACKGROUND` only when
  `t · 245 < 0.5` (the red-channel gap between `BACKGROUND` and `RING_NOT_RECOGNIZED`). Over any
  vignette colour every channel gap to the ring colour is at most 245, so the same pixel also
  rounds back to the vignette colour. Star coverage is a multiple of 1/16, and every star channel
  gap is above 8, so a partial star pixel never equals `BACKGROUND`. Text is drawn with
  `fill_rect` at full coverage.
- A-3. Byte-exactness depends on the expression. The reference computes
  `1.0 - (1.0 - a_x) * (1.0 - a_y)` in `f32`, also for edge pixels where `a_y = 0`. There
  `1 - (1 - a)` can differ from `a` by one ulp. The cache must use the same expression with
  `0.0` for the far axis (C4). Rust does not contract to FMA, and the i686 CI job is
  `cargo check` only, so the results are deterministic.
- A-4. Test 31 numbers recomputed by hand: `isqrt(33,554,432) = 5792`; band 1043 → 4,355,568 B ×
  2 = 8,711,136; 2896² → band 521 → 1,087,848 × 8 = 8,702,784; 8192×4096 → band 737 → 2,175,624
  × 2 = 4,351,248. Analytic bound: `sum_min = isqrt(8 · 2^26) + 1 = 23,171`, bound 8,730,699 B
  ≤ 9,000,000. The derivation (Cauchy–Schwarz on the shorter sides, `m² ≤ w·h`,
  `B ≤ 0.18 m + 0.5`) is sound. `B` depends only on `m`, so the `(m, m)` loop covers every shape.
- A-5. Buffers stay at scale 1 (`scale_factor_changed` is a no-op): the cache is keyed by the
  buffer size, so scale factors cannot inflate it. `for_size` above `buffer_len`'s budget is
  `None`, so `B ≤ 1043` and one corner tile is at most 1,087,849 pixels (4.35 MB).
- A-6. Signal read path (unchanged, from PR 4a): `alarm_live` → `runtime_dir_is_private`
  (`symlink_metadata`, dir owned by uid, `mode & 0o077 == 0`) → `read_alarm_signal`
  (`O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`, regular file, owner uid, not g/o-writable, `take(257)`)
  → `is_live` (35 s TTL cap). Each read is bounded, opens no FIFO and follows no symlink, and
  every error reads as off.
- A-7. Photosensitivity: `soos_intruder::strobe::steps(false)` is 60/60 ×3 + 460 ms (760 ms
  period). A 1 s window can hold 5 flashes, which is above the WCAG 2.3.1 three-flash threshold
  on about 59 % of the screen (the bands) in saturated red. This is the owner's recorded
  decision (V6/V15, Q9): the strobe is the default, reduced motion gives a 1 Hz pulse, and §13
  carries a warning. It is not a blocker, but the widget must not make it worse (C12, C13).

### Rulings on the tester's ambiguities and extra assertions

| Item | Ruling |
|---|---|
| Amb. 1: 1×1 and 2×5 have band 0; test 20 asserts "cache exists exactly when band > 0" and every pixel `BACKGROUND` | **Accepted.** §4.3.3 `for_size` returns `None` when the band is 0, test 19 lists the same sizes, and the reference rule gives alpha 0 there. |
| Amb. 2: `MAX_VIGNETTE_CACHE_BYTES = 9_000_000` in `vignette.rs` | **Accepted.** §4.3.4 names the constant, not its module. `vignette.rs` owns the cache. `wayland.rs` must import it from there and must not redefine it (C9). |
| Tests 21/24: the corner pixel is coloured | **Accepted.** It stops a vacuous pass on an all-background canvas, and §4.3.1 requires the corners to be composed. |
| Test 22: reference colour inside clip ∩ bands; a foreign-size cache writes nothing | **Accepted.** The first follows from the single colour rule of §4.3.3. The second is literal in the `paint_vignette` doc comment. The 1920×1081 and 1919×1080 caches have the same band as the canvas, so the guard must compare **width and height**, not the band (C6). |
| Test 23: `paint_full_over(on)` equals vignette-on + `paint_widget_over`; `paint_full_over(Some(false))` equals `paint_full` | **Accepted.** It follows from the draw order of §4.3.1 (background, vignette, widget), and off means background. A-1 shows it is satisfiable. |
| Test 31: analytic bound about 8.73 MB | **Accepted.** It proves the spec's "at most about 8.8 MB" for every layout, not only the three samples (A-4). |

### Constraints

| # | Constraint | Applies to (file::fn) | Verified by |
|---|---|---|---|
| C1 | No `unwrap`/`expect`/`panic!`/`unreachable!`/`todo!`, no slice indexing, no unchecked `+ - * /` or `as` casts in production code. Use `get`/`get_mut`, `chunks_exact(_mut)`, `zip`, and `checked_*`/`saturating_*` for every size, offset, band and `w - band`/`h - 2·band` term. `u32`→`usize` conversions use `usize::try_from`. | `vignette.rs` (all), `render.rs::paint_*_over`, new `raster.rs` row accessor, `wayland.rs` additions | `cargo clippy -p soos-lock-widget --all-targets --all-features -- -D warnings` (workspace `indexing_slicing`, `arithmetic_side_effects`, `cast_*` are warn → deny); `test_lka12_no_panic_or_print_macro_in_production_code` |
| C2 | `#![forbid(unsafe_code)]` stays the first code line of `lib.rs` and `main.rs`, and no `unsafe` appears anywhere in the crate. Row access to the buffer is added as a safe `pub(crate)` method on `Canvas` (bounds-checked `get_mut` over `offset()`), and `Canvas::data` stays private. | `lib.rs`, `main.rs`, `raster.rs` | `test_lka12_both_crate_roots_forbid_unsafe`; `test_business_crates_forbid_unsafe_code` (`lock-widget` listed) |
| C3 | No new dependency. The alarm API comes only through `soos_lockstatus::alarm` (`alarm_live`, `unix_now_ms`, `ALARM_WATCH_POLL_MS`, `StrobeCursor`, `strobe_steps`, `vignette_*`). No direct `soos-intruder` edge, and no `read_alarm_signal(`/`write_alarm_signal(` in `crates/lock-widget/src`. | `Cargo.toml`, `wayland.rs`, `vignette.rs` | `test_lka12_dependency_allow_lists`; `test_ia4_lock_adapters_never_write_the_signal` (27) |
| C4 | **Cache colours = reference rule, byte for byte.** Compute `alphas[d] = vignette_alpha(d, band)` once for `d < band`. Edge entry `d` = `mix(BACKGROUND, Rgb(VIGNETTE_RGB…), 1.0 - (1.0 - alphas[d]) * (1.0 - 0.0))`. Corner entry `(row = dy, col = dx)` = the same expression with `alphas[dx]`, `alphas[dy]`, in this operand order, in `f32`. Store the exact `Canvas::put` byte layout `[b, g, r, 0xFF]`, including for the off fill. Never use a shortcut such as `mix(.., a_x)`, integer re-quantisation or `f64`. | `vignette.rs::VignetteCache::for_size` | tests 20, 21 (whole-buffer equality includes the alpha byte), 22, 24 |
| C5 | `for_size` returns `None` when `buffer_len(w, h)` is `None` (zero side, over `MAX_SURFACE_DIM`/`MAX_SURFACE_PIXELS`), when the band is 0, when `4·(B + B²)` overflows (checked) or exceeds `MAX_VIGNETTE_CACHE_BYTES`, or when allocation fails. Allocate with `Vec::try_reserve_exact` and treat a failure as `None` (fail-off). `bytes()` returns exactly `4·(edge.len() + corner.len())`, with `edge.len() == B` and `corner.len() == B²`; no other storage (no pre-mirrored rows). | `vignette.rs::VignetteCache::{for_size, bytes}` | tests 19, 31 |
| C6 | `paint_vignette` writes nothing unless `canvas.width() == cache.width && canvas.height() == cache.height`. It writes only pixels in `clip ∩ canvas ∩ (four band rects)`. Each pixel maps to `corner[dy·B + dx]` (both depths `< B`), `edge[dx]` (side bands) or `edge[dy]` (top and bottom outside the corners), with `dx = min(x, w-1-x)` and `dy = min(y, h-1-y)`. The right-hand corners use the mirrored column order, read by a reversed iterator. Every lookup uses `get`, and a miss skips the pixel (never panics). `band_rects()` uses saturating arithmetic and returns exactly the test-19 rectangles. | `vignette.rs::{paint_vignette, band_rects}` | tests 19–22, 24 |
| C7 | **No float work per edge.** `paint_vignette`, and every helper it calls, does only slice copies and fills (`copy_from_slice` of cached rows, `chunks_exact_mut` + 4-byte copies for mirrored corners). It never calls `vignette_alpha`, `mix`, `vignette_band_px` in a per-pixel loop, or any `f32` operation, and it allocates nothing. The cache is built once per surface size; `draw_all` never rebuilds it. Moving the float work into a helper only to get around the text check of test 28 is a violation. | `vignette.rs::paint_vignette` and its helpers; `wayland.rs::draw_all` | test 28 (`ia4`, static); review of the call graph by the candid reviewer |
| C8 | `paint_full_over` = fill the whole canvas with `BACKGROUND`, then `paint_vignette(.., true, whole canvas)` only when `Some((cache, true))`, then the widget as `paint_widget_over`. `paint_widget_over` = fill `layout.widget` with `BACKGROUND`, then `paint_vignette(.., true, layout.widget)` only when `Some((cache, true))`, then ring, star, label and remote line with the **existing** calls and clip. Neither writes outside the canvas, and `paint_widget_over` writes nothing outside `layout.widget`. `paint_full` and `paint_widget` keep their bodies and behaviour; making them call `…_over(…, None)` is allowed only if their output is byte-identical. | `render.rs` | tests 23, 30 (`test_lka10_paint_full_and_widget_only_writes_inside_the_box`) |
| C9 | **Memory bound across surfaces.** The cache lives in `OutputSurface` (`Option<VignetteCache>`). It is built lazily at the first frame that wants the vignette on, and before it is built the code checks that the cache bytes of the other surfaces (summed fresh over `surfaces`, saturating, like `pixels`) plus this cache's `4·(B + B²)` (computed from `vignette_band_px`, checked, before any allocation) is at most `MAX_VIGNETTE_CACHE_BYTES`. Otherwise this surface shows no vignette (fail-off, at most one fixed stderr line per run, see C14). The cache is dropped (`= None`) in `configure_surface` whenever the size changes or the surface fails its budget (next to `buffers.clear()`), and it goes with the surface on `output_destroyed` and `closed`. A same-size configure keeps it (no rebuild). A resize storm therefore costs at most one rebuild per configured size, alongside the shm buffers that are already reallocated. | `wayland.rs::{OutputSurface, configure_surface, draw_all}` | review; test 31 (constant); clippy |
| C10 | **Per-buffer state.** `ShmBuffer` gains `vignette_painted: Option<bool>`. A first full paint (`painted == false`) uses `paint_full_over` with the wanted state and records it. Afterwards, when the wanted state differs from the buffer's (including `Some(true)` → off after the alarm ends), `paint_vignette(.., wanted, whole canvas)` runs over the band rects, then `paint_widget_over`, and `damage_buffer` is called for each of the four `band_rects()` and the widget box (several calls, no union that grows past them). Otherwise only the widget box is repainted and damaged, as today. When no cache exists (fail-off, or not live), wanted is off, and a buffer holding `Some(true)` cannot exist without a cache, because C9 drops the cache together with the buffers. | `wayland.rs::{ShmBuffer, draw_all}` | review; E-W1/E-W4 |
| C11 | **Alarm read timer.** One calloop `Timer` armed at start-up, period `ALARM_WATCH_POLL_MS`, never dropped while the widget runs. Each firing calls `alarm_live(config.runtime_dir.as_deref(), config.uid, unix_now_ms())` on the main thread (the only alarm I/O) and then `VignetteState::set_live(live, now_ms())`, and it requests a draw **only** when `set_live` returns true. It returns `ToDuration(ALARM_WATCH_POLL_MS)` or an equivalent `ToInstant`. If inserting this timer fails, the widget keeps running without a vignette (fail-off); it never exits for this reason. The daemon poller thread, its channel and its back-off are unchanged. | `wayland.rs::setup_and_run` / `Widget` | test 28; review; E-W4 |
| C12 | **Strobe timer on absolute deadlines.** There is at most one strobe timer at any time (`strobe_armed` flag or `RegistrationToken`). On every not-live → live transition, any armed strobe timer is removed and a new one is inserted (`Timer::from_deadline`), so the first edge is `origin + first step` and never a deadline left over from an old burst. Each firing draws the current state (`draw_all`) and returns `TimeoutAction::ToInstant(d)` with `d = started.checked_add(Duration::from_millis(next_edge_ms(now)))`. The deadline always comes from `StrobeCursor` (origin-based) and never from `now + step`. When the state is not live, `next_edge_ms` is `None` or `u64::MAX`, or `checked_add` fails, the firing paints the off state and returns `TimeoutAction::Drop` and clears the flag. It never returns `ToInstant(now)` or `ToDuration(0)`, so there is no busy loop. No `Instant + Duration` operator (it panics on overflow). | `wayland.rs` | test 28; review; E-W1, E-W3 |
| C13 | **Rhythm source.** The state is `VignetteState::new(config.prefs.reduced)`, the same `MotionPrefs` that `resolve_motion_prefs` builds from `--reduce-motion` and `SOOS_REDUCE_MOTION=1`. The step table is only `strobe_steps` through `StrobeCursor`, with no local durations, no per-output timers and no faster rate. Every surface is drawn by one `draw_all` per edge with one `now` for all of them, so the outputs stay in step. The 33 ms animation and retry timer and the strobe timer both draw the state of their own `now` (idempotent). A busy buffer skips a flash and never shifts the grid. | `wayland.rs`, `vignette.rs::VignetteState` | tests 18 (incl. reduced 1 Hz); E-W3 |
| C14 | **No sensitive or state logging.** No stderr line on alarm transitions and none per frame. The only allowed new output is one fixed-text line per run for "vignette over its memory budget" (or a failed timer insertion), with no size of the signal, no timestamps and no path contents, following the `outputs_reported`/`skip_reported` pattern. Signal contents (`since`, `until`, `refreshed`) are never printed. Only `wayland.rs`/`main.rs` may touch stderr. | `wayland.rs` | `test_lka12_stderr_is_only_written_by_the_binaries`; review |
| C15 | **Input and layer unchanged.** No seat, keyboard, pointer or touch object; `Layer::Background` and `KeyboardInteractivity::None` stay; no new Wayland global. The centre `[B, w-B) × [B, h-B)` is never written by the vignette (V16). | `wayland.rs` | `test_lka12_widget_binds_no_seat_and_draws_a_background_layer`; test 20 |
| C16 | **Immutable tests.** The 9 vignette tests, `ia4` test 28 and the existing suites (test 30) pass unchanged; no test file is edited. | all | `cargo test --locked -p soos-lock-widget --all-features`; `cargo test --locked -p soos-invariants ia4` |
| C17 | **Docs (PR 4b scope).** `Docs/LOCKSCREEN_WIDGET.md` §13.2 is rewritten from "Planned" to the shipped behaviour: 500 ms re-read, strobe ×3 / 1 Hz reduced, under the widget, the skipped-never-shifted limit, fail-off over the cache budget, and the photosensitivity warning naming `SOOS_REDUCE_MOTION=1` and WCAG 2.3.1. The §4 budgets line gains `MAX_VIGNETTE_CACHE_BYTES` (9,000,000 B, all surfaces). The "Cost" row stays labelled as an offline estimate until E-W2. The walkthrough and the matrix rows ITA46/ITA47 follow the usual Phase 6 rules. | Docs | `ia4` test 29 stays green; review |

### Residual risks (accepted, recorded)

- R1. The default strobe exceeds the WCAG 2.3.1 three-flash rule over a large red area (A-7). This
  was the owner's decision (V6/V15). Mitigations: reduced motion (1 Hz) and the doc warning (C17).
- R2. The 500 ms read timer now wakes the widget twice per second even when nothing animates. The
  spec accepts it ("always armed"); each wake is one `stat` plus one bounded open on tmpfs, with
  no draw.
- R3. Building the cache runs `O(B²)` `f32` work on the main thread at the first live frame of a
  surface: about 1.1 M colours at the largest allowed surface, a one-off stall of a few ms to
  tens of ms per size. It is bounded by C5/C9 and repeated only on a real resize.
- R4. A same-uid process can forge the signal and make the widget strobe (V10). This is the same
  trust class as the writer, bounded by the 35 s TTL, at under 2 % of one core (F4-d, E-W2
  pending).

### Pre-existing violations found (not introduced by this change)

None in `crates/lock-widget/src` (grep for `unwrap`/`expect`/`panic!`/`todo!`/`unimplemented!`/
`unreachable!`/`unsafe`: only the `forbid` attributes).

### Clearance: CLEARED

No test must change. The developer may start, bound by C1–C17.

# Walkthrough 347 — Per-session Funnel camera-view challenge pool

- **Date**: 2026-12-11
- **Issue**: GitHub #614 (review finding RWAN-01, tracking #477) — **Branch**:
  `fix/remote-funnel-camera-pool`
- **Owner decisions** (2026-12-10): Q1 a (migrate the assertion that pinned the shared pool),
  Q2 a (16 in total, refusal without eviction), Q3 a (`sessions revoke-all` split out to #749)
- **Matrix criteria**: ROR14; ADR 2026-12-11 "Per-Session Funnel Camera-View Challenge Pool"

## 1. Context

Batch 5 (#662, walkthrough 261) made the Funnel limiter key and the `(Funnel, Unlock)` challenge
pool per web session, so one stolen session cookie could no longer lock the owner's own session
out of unlock. The `(Funnel, CameraView)` pool stayed shared (4 pending in total) because counting
it per session changes an assertion of `camera_challenge_tests::test_rlc_camera_view_challenge_pool`,
which the zero-test-weakening rule forbids without the owner's consent (matrix ROR14 "pending").
A cookie thief could therefore keep that pool full with 4 camera options every 120 s and delay the
owner's camera view over Funnel for up to 8 hours.

## 2. Change

- **`crates/remote/src/lib.rs`**: new `MAX_PENDING_FUNNEL_CAMERA_CHALLENGES` =
  `MAX_PENDING_CHALLENGES × MAX_WEB_SESSIONS` (16).
- **`crates/remote/src/challenge.rs`**: `pool_of` maps `(Funnel, CameraView, WebSession(hash))`
  to `Pool::PerSession(hash)` instead of `Pool::Authenticated`; the per-session branch of `issue`
  uses the new total for `CameraView`. The quota is checked with the same constant-time hash
  comparison as the unlock pool and still never evicts. Module and type docs and the store bound
  are updated (one authenticated pool fewer, one per-session pool more).
- No server change: `camera_options` already binds its challenge to the caller's web session and
  uses the per-session limiter key.

## 3. Tests

- **New** `owner_reachability_tests::test_ror14_funnel_camera_pool_is_per_session` (ROR14): four
  sessions each fill their own 4 entries, a session's 5th and a fifth session are refused, the
  total is 16, the unlock pool keeps room for every session, nothing is evicted and a challenge is
  taken by its own session only. It did not compile before the change (missing constant) and the
  shared pool refused the second session.
- **Migrated (owner-authorized, #614 Q1)** `camera_challenge_tests::test_rlc_camera_view_challenge_pool`:
  the assertion "session 2 is refused once session 1 holds 4" becomes "session 1's 5th is
  refused, session 2 is accepted" (pending 5). Every other assertion is unchanged.
- **Updated with the formula (grouped branch `fix/remote-security-p1-batch`)**
  `intruder_alarm_contract::ia1c::test_ia1c_challenge_cap_arm_is_explicit` pins the store-size doc
  formula of `challenge.rs`; the `(Funnel, CameraView)` pool moving from the fixed pools to the
  per-session pools turns `8 × … + 3 × … × MAX_WEB_SESSIONS` into `7 × … + 4 × … ×
  MAX_WEB_SESSIONS`. The pinned text follows; the IntruderDisarm cap assertion is unchanged.

## 4. Documentation

`Docs/REMOTE_COMPANION.md` (section 2b and the camera risks of section 8) no longer describes the
shared camera pool as a residual; ADR 2026-12-11 amends the 2026-11-20 ADR; matrix ROR14 is
verified. Follow-up issue #749 tracks `soos-remote sessions revoke-all`.

## 5. Verification

`cargo nextest run --locked -p soos-remote --all-features`, `cargo clippy --locked -p soos-remote
--all-targets --all-features -- -D warnings`, `cargo test --locked -p soos-invariants
--all-features`, `cargo fmt --all -- --check`. The full workspace gate runs in the PR CI.

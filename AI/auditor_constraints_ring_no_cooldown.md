# Auditor Constraints — Drop the Ring Cooldown and Hourly Cap (GitHub #739)

- **Date**: 2026-12-10
- **Inputs**: `AI/architect_spec_ring_no_cooldown.md`, `AI/plan_evaluator_report.md` (APPROVED), red contract
  0ab6667 (10 failing tests on assertions only; the kept-protection tests pass).
- **Clearance: CLEARED**. The change removes code only; no new input, allocation, I/O or dependency. The removed
  limits are an owner decision with the residual risk stated in the spec (continuous ringing by a holder of a
  user-verified owner assertion). The serialised start (audit constraint 21 of #678) keeps its purpose (one ring at
  a time) and is still tested (`test_rng_two_concurrent_starts_one_rings`).

## Developer constraints

1. Remove only what spec section 2 lists; `start_lock` and the busy re-check after the passkey stay.
2. No `unwrap`/`expect`/panic path introduced; no unused import left (`clippy -D warnings`).
3. `GET /api/ring` keeps every key except `retry_after_s`; no new key; no device name, volume or tool name.
4. `app.js`: every ring text stays a fixed English string; an unknown result code still maps to the generic text;
   the start button can only be disabled by the WebAuthn capability or `reachable === false`.
5. No change to `crates/ring`, to the passkey or lockout code, or to the push scheduler.
6. Docs must state the residual risk plainly (spec section 1) and must not introduce the word "cooldown" in camera
   sources or `server.rs`.

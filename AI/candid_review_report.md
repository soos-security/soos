# Candid Review Report

- **Date**: 2026-12-23
- **Target Branch**: `feat/lost-mode-lock-screen-sign`
- **Base (merge-base)**: `d4f63d89`
- **Reviewed-Diff-Fingerprint**: `31f176b80795785b07912a822e604dffc58262d12db4f7799cfc4befdce72057`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_lost_mode_v2.md`,
  `AI/walkthroughs/474_lost_mode_lock_screen_sign.md`, `Docs/DAEMON.md`, `Docs/IPC_PROTOCOL.md`,
  `Docs/LOCKSCREEN_WIDGET.md`, `Docs/PRESENCE_CORE_CRATE.md`, `crates/daemon/src/config.rs`,
  `crates/daemon/src/dispatcher.rs`, `crates/daemon/src/main.rs`,
  `crates/daemon/tests/it/lost_mode_sign_tests.rs`, `crates/daemon/tests/it/main.rs`,
  `crates/lock-widget/src/font.rs`, `crates/lock-widget/src/lib.rs`, `crates/lock-widget/src/lost_sign.rs`,
  `crates/lock-widget/src/wayland.rs`, `crates/lock-widget/tests/lock_widget_lost_sign_tests.rs`,
  `crates/lockstatus/src/args.rs`, `crates/lockstatus/src/client.rs`, `crates/lockstatus/src/lib.rs`,
  `crates/lockstatus/src/lost_mode.rs`, `crates/lockstatus/src/main.rs`,
  `crates/lockstatus/tests/lockstatus_lost_mode_tests.rs`, `crates/presence-core/src/lost_mode.rs`,
  `crates/protocol/src/lib.rs`, `crates/protocol/src/types.rs`, `crates/protocol/tests/lost_mode_sign_tests.rs`,
  `tests/invariants/src/lib.rs`, `tests/invariants/src/lost_mode_sign_contract.rs`

## 1. Executive Summary

The diff adds the opt-in lost-mode lock-screen sign of GitHub #908 (owner decision 4): a new
read-only request kind `LostModeSign = 9`, a marker-disjoint `LostModeSignResponse`, two root
configuration keys (`[lost_mode] lock_screen_sign`, default `false`, and `lock_screen_contact`,
allow-list validated), a `soos-lockstatus --lost-mode` mode, and a steady red frame plus text in
`soos-lock-widget`. No authentication path, PAM code or unlock decision changes. The sign is a
display only and fails off. No blocking defect was found; two MINOR and two SUGGESTION items are
recorded. Local run: `cargo test -p soos-protocol -p soos-lockstatus -p soos-lock-widget
-p soos-presence-core --all-features` green (the daemon suite was not rebuilt here, by the
no-heavy-build constraint of this review).

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:

- Test files touched: five new files (`crates/daemon/tests/it/lost_mode_sign_tests.rs`,
  `crates/lock-widget/tests/lock_widget_lost_sign_tests.rs`,
  `crates/lockstatus/tests/lockstatus_lost_mode_tests.rs`, `crates/protocol/tests/lost_mode_sign_tests.rs`,
  `tests/invariants/src/lost_mode_sign_contract.rs`) and two registrations (`mod` lines in
  `crates/daemon/tests/it/main.rs` and `tests/invariants/src/lib.rs`).
- Removed or changed assertions / `#[test]` / `proptest!` / `should_panic`: **none** (the only
  `^-` hits are documentation lines, imports and the `LostModeConfig` derive).
- New escape hatches (`#[ignore]`, `cfg(any())`, `should_panic`, tolerance, epsilon): **none**.
- Inline `mod tests` changes: **none**.

Conclusion: purely additive; no test weakened.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Off by default: `LostModeConfig::default()` gives `lock_screen_sign = false`; `LostModeSign::answer`
  returns `(false, "")` unless enabled **and** engaged, so off-armed and off-unarmed answers are the
  same bytes (no oracle). PASS.
- Wrong TOML types (`lock_screen_sign = "yes"`, `lock_screen_contact = 5`) and invalid contacts are hard
  config errors naming the key; keys added to `KNOWN_DAEMON_KEYS`. PASS.
- `LostMode::is_engaged` is the existing fail-closed probe (any entry or stat error other than
  `NotFound` reads as armed): a stat error shows the sign, which is the safe display direction. PASS.
- Dispatcher order: wire validation, then `SO_PEERCRED` (`uid_hint` must equal the peer UID for a
  non-root peer), then step 6d0; it returns before the lost-mode arming step and the pipeline, so it
  cannot arm, unlock, open the camera or record an attempt. Shared lock-screen quota (8/s per UID)
  bounds it; the widget adds 0.5 request/s to at most 4/s of lock-state polls. PASS.
- Codec disjointness: marker `0x4C4D` varint-encodes as `0xCD 0x98 0x01`, first byte above `0x7F`
  where `Response` holds its one-byte verdict; covered by LMS1. Max payload 1+32+3+1+2+256 = 295. PASS.
- Allow-list: ranges exclude C0/C1 controls, soft hyphen, combining marks, bidi/format characters,
  U+2028/2029, private use; the Greek holes (U+0378–0385, U+0387, U+038B, U+038D, U+03A2) are
  explicitly excluded; `<`, `>` and `&` excluded for Pango labels. PASS.
- Client: `query_lost_mode_sign` accepts only a current answer bound to its own request id;
  a `Response` (refusal) or garbage is an error, and every error maps to "hidden". PASS.
- Widget: three failed polls in a row before hiding (no blink); a change forces one full repaint;
  partial repaints with alarm bands repaint the sign on top and damage the five rects; text is an
  opaque fill so repainting is idempotent. Glyph table has no duplicate arm. PASS.
- Daemon `src/` is now 19,432 lines (BL7 threshold 20,000). PASS, see SUGGESTION 2.

### PAM Concurrency & Deadlines
- `crates/pam` is untouched. `soos-lockstatus --lost-mode` uses the existing bounded `exchange`
  (250 ms `EXCHANGE_BUDGET_MS`, deadline on connect/read/write). PASS.

### Panic Safety & Fail-Closed
- No `unwrap`/`expect`/indexing in new production code (`u32::try_from(..).unwrap_or`, saturating
  arithmetic, `.min` clipping of rects). `run_lost_mode` wraps the work in `catch_unwind`, always
  exits 0 and never writes to stderr. No path reaches `Allow` or `PAM_SUCCESS`. PASS.

### Test Integrity & Anti-Weakening
- Additive only (section 2). The tests would fail against plausible wrong implementations: sign shown
  when off, contact leaked while unarmed, other UID served, burst not limited, Response decoding as
  the sign answer, unbound request id accepted. PASS.

### Memory, Bounds & Secrets
- Contact bounded to 64 characters / 256 bytes at load and re-checked on receipt (`is_current`);
  frame size bounded by `MAX_MESSAGE_SIZE` as before. Logs are `debug!` with `peer_uid` only;
  no contact, no latch path. The contact line is owner-chosen public text by design. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` change. PASS.

### English-Only Policy
- Code, comments, docs and walkthrough are in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/daemon/src/dispatcher.rs` (`handle_lost_mode_sign`) — unlike
  `handle_lock_state_request`, the sign answer is not restricted to a UID with a local seat session:
  with the sign turned on, any local account (an SSH user, a service account) can learn whether the
  machine-wide latch is armed and read the contact line. The spec (§8) chose this deliberately and
  the information is the public sign itself, so no change is required; consider documenting it in
  `Docs/LOCKSCREEN_WIDGET.md` §16 or gating it like `LockState` in a follow-up.
- **[MINOR]** `crates/lock-widget/src/lost_sign.rs` (`text_rect`/`paint_lost_sign`) — a 64-character
  contact on a narrow (portrait) output at a large `text_scale` is clipped at the side bands rather
  than scaled down; cosmetic only.
- **[SUGGESTION]** `crates/lock-widget/src/wayland.rs` (`spawn_sign_poller`) — the poller thread polls
  even when the sign has never been shown; harmless (0.5 request/s under the shared quota).
- **[SUGGESTION]** `crates/daemon/src/` is at 19,432 lines, 568 below BL7; the workspace tree note in
  `AGENTS.md` (~17,390) is stale. Plan the next extraction before adding more daemon code.

## 5. Final Verdict

**VERDICT: APPROVED**

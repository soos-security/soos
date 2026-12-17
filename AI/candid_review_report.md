# Candid Review Report

- **Date**: 2026-12-17
- **Target Branch**: `chore/pico-fido-key-guide`
- **Base (merge-base)**: `c5b4550d`
- **Reviewed-Diff-Fingerprint**: `04d00244a5210eefaafda0140d169ca419c91b283bc8bcd4a4324a41ffe8a256`
- **Audited Files**: `AI/walkthroughs/428_diy_security_key_guide.md`, `Docs/DIY_SECURITY_KEY.md`,
  `Docs/HWKEY_ADAPTER_CRATE.md`, `Docs/README.md`, `README.md`

## 1. Executive Summary

Documentation-only change for GitHub #818: a guide to build a FIDO2 key from a Raspberry Pi Pico 2
with pico-fido v8.0 and use it with soos, plus index links. Every soos command, flag, default,
config key, PAM argument and user-visible message in the guide was checked against the code and
the reference docs and matches. Security advice is consistent with the ADRs and is candid about
the limits (no secure element, irreversible fuses, RP2350 challenge results). No code, test,
configuration or automation file changes. One MINOR documentation gap was found in the first
pass and is fixed in this diff; no open finding.

## 2. Test Changes

Mechanical listing of the frozen patch: no test files, no removed or changed assertions, no new
escape hatches, no inline test modules. Nothing to justify. The new Docs page is indexed in
`Docs/README.md` (required by `test_docs_index_lists_every_docs_page`).

## 3. Deep Reasoning Audit

### Logic & Architecture
Checked each claim against the source:
- `soos-admin key enroll --user --label [--device hidrawN]`, `list`, `revoke <key-id>`, `purge`:
  `crates/admin-cli/src/args.rs` `KeyAction` - PASS. "Needs a terminal", PIN without echo, then
  touch: `args.rs` doc and `hwkey.rs` `require_terminal` - PASS. Label `pico2` matches
  `[A-Za-z0-9._-]{1,32}` - PASS. Output "key id, user, label" (`main.rs:526`) - PASS.
- "the key has no PIN set: set one first" (`enroll.rs:80`), credProtect / CTAP 2.1
  (`enroll.rs:83`), PIN 4 to 63 (`hwkey.rs:61`, `pin_protocol.rs:34`) - PASS.
- 8 active keys per user (`crates/hwkey/src/record.rs` `MAX_KEYS_PER_USER = 8`), 3 minimum
  retries (`mode.rs` `KEY_MIN_PIN_RETRIES = 3`) - PASS.
- `[hwkey] mode` values and semantics, `lock_on_removal` default false, `connection_timeout_ms`
  5000 (range 100..=10000), "Security Key Unlock" status line: `Docs/DAEMON.md` and
  `admin-cli/src/main.rs:80` - PASS.
- PIN protocol 2 required, unlock does not arm removal lock, `DevicePolicy=closed` until the
  setup slice: ADR 2026-12-12 "Physical Security Key PIN Blind Relay and Unlock Modes" items (1)
  and (8), `packaging/soos-daemon.service:80` - PASS.
- `key_pin` PAM line, `timeout_ms=5000`, prompts `Security key PIN: `, `[soos] Touch the security
  key now.`, `[soos] Security key verified. Unlocking...`, `[soos] Security key not accepted.`:
  `Docs/PAM_MODULE.md` lines 135-155, 203-204 - PASS.
- Upstream spot-check (`gh api`): v8.0 published 2026-08-23, `pico_fido_pico2-8.0.uf2` size
  893440 and SHA-256 `97116184...c168` match; `MAX_PIN_RETRIES 8` in `src/fido/fido.h` at v8.0 -
  PASS.
- Scenario tried: a reader adds `key_pin` to `sudo` as advised in §6.4. With the default
  `[auth] elevation = "deny"`, the daemon refuses every privilege-granting service before the key
  path ("after every gate ... elevation", `Docs/DAEMON.md` `[hwkey] mode`), so the key never
  works on `sudo`/`su` until `elevation = "allow"`. The guide does not say so: MINOR (fails closed
  to the password, no security impact). Re-review: fixed at `Docs/DIY_SECURITY_KEY.md:276-278`,
  which now states that `sudo`, `su` and polkit need `[auth] elevation = "allow"`, that the
  default `"deny"` refuses before the key, and points to `Docs/DAEMON.md` `[auth]` for the
  trade-off. Accurate, does not push the reader to weaken the default. RESOLVED.

### PAM Concurrency & Deadlines
No PAM code change. The recommended `timeout_ms=5000` is inside the clamped 10-5000 range and
matches `Docs/PAM_MODULE.md`. PASS.

### Panic Safety & Fail-Closed
No code. The guide states every refusal falls back to the password and that lock on removal
never unlocks, consistent with the ADR. PASS.

### Test Integrity & Anti-Weakening
No test touched. PASS.

### Memory, Bounds & Secrets
Security advice checked: `key_pin` explicitly forbidden on `swaylock` / `swaylock-plugin` with
the correct reason (password sent as PIN, retries spent); PIN reuse warned against; secure boot
and secure lock flagged irreversible with upstream's conservative rule and the consequence that
secure boot locks the board to upstream-signed firmware; honest limits cite the RP2350 challenge
results and upstream threat model and recommend a certified key when an equipped attacker is in
scope; the RP2040 is excluded. No secret, credential or firmware binary in the repository. PASS.

### Supply Chain & Automation
No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook changes. The firmware is fetched by the
reader from upstream with a pinned SHA-256 check and a stop on mismatch. PASS.

### English-Only Policy
All text English; no emojis (only typographic em dash, ellipsis and section signs, as used
elsewhere in `Docs/`). Internal anchors (`#8-honest-limits`, `#61-...`, `#43-...`, `#63-...`,
`#66-...`, `#7-other-uses-websites-and-ssh`, `#10-...`, `#2-hardware`, `#4-hardening`,
`#41-the-presence-button`) all match headings; linked Docs pages exist. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR, RESOLVED in this diff]** `Docs/DIY_SECURITY_KEY.md:342` (§6.4) — recommends `key_pin` on `sudo` and `su`,
  but with the default `[auth] elevation = "deny"` the daemon refuses those services before the
  key path, so the key never unlocks them. Add one sentence: for `sudo`, `su` and polkit the
  key also needs `[auth] elevation = "allow"` in `/etc/soos/daemon.toml` (`Docs/DAEMON.md`
  `[auth]`), with its documented trade-off. Not blocking: the behaviour fails closed.

## 5. Final Verdict

**VERDICT: APPROVED**

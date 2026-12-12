# Candid Review Report

- **Date**: 2026-12-12 (re-review after the rebase onto `ec63762f`, PRs #767 soos-intent and #768 soos-web-crypto)
- **Target Branch**: `feat/proximity-foundation`
- **Base (merge-base)**: `ec63762f`
- **Reviewed-Diff-Fingerprint**: `adb1c107d014903abc6afda661a223e14d59d881f980e498e294311fb38bb4a2`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/MOCK_STRATEGY.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/360_proximity_crate.md`, `Cargo.lock`, `Cargo.toml`, `Docs/PROXIMITY_CRATE.md`, `Docs/README.md`, `crates/proximity/Cargo.toml`, `crates/proximity/src/{challenge,config,device,filter,lib,machine}.rs`, `crates/proximity/tests/it/{challenge,config,device,filter,machine}_tests.rs`, `crates/proximity/tests/it/main.rs`, `tests/invariants/src/lexing_contract.rs`, `tests/invariants/src/lib.rs`, `tests/invariants/src/proximity_crate_contract.rs`

## 1. Executive Summary

First slice of GitHub #682: the ADR "BLE Proximity Token Foundation" and a new `std`-only,
dependency-free, I/O-free crate `soos-proximity` (paired-device types, validated config, RSSI
moving median over a fixed array, `Near`/`Uncertain`/`Away` machine, 71-byte challenge format).
No crate consumes it yet, and the PAM dependency invariant gained refusals only. The code is
panic-free on arbitrary input, bounded, and redacts addresses and keys in `Debug`. No CRITICAL or
MAJOR finding. Four MINOR items (branch name drift in docs, stale counters after the rebase, replay/single-use rules of the
challenge not written down, a comment placement in the invariant) and one SUGGESTION.

### Rebase Check (onto `ec63762f`)
- Diff size unchanged (27 files, 2227 insertions, 1 deletion). Conflict files re-read: `Cargo.toml` members keep `crates/web-crypto`, `crates/intent` and `crates/proximity` once each; `test_business_crates_forbid_unsafe_code` holds `intent`, `web-crypto` and `proximity` once each (21 entries); `Docs/README.md`, `AGENTS.md`, `AI/ARCHITECTURE.md` add only the proximity rows; `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/MOCK_STRATEGY.md` delete no line; `Cargo.lock` adds only the `soos-proximity` package. No code under `crates/proximity` changed. No rebase damage found beyond the stale counters listed in section 4.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:
- Test files touched: all new (`crates/proximity/tests/it/*`, `tests/invariants/src/proximity_crate_contract.rs`) plus two existing invariant files.
- Removed lines (`^-`): exactly one, in `.agents/skills/dev-workflow/references/project-facts.md` (crate count 18 -> 19 in prose). No assertion, `#[test]` or `proptest!` removed.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): none.
- `tests/invariants/src/lexing_contract.rs`: `test_fil_pam_dependency_graph_has_no_async_runtime` keeps its async-runtime assertion unchanged and gains a second assertion refusing `soos-proximity`, `zbus`, `dbus`, `bluer`, `btleplug`, `bluez-async` in the resolved normal graph of `soos-pam`. Strengthening only.
- `tests/invariants/src/lib.rs`: `"proximity"` appended to `test_business_crates_forbid_unsafe_code`; new module registration. Strengthening only.

## 3. Deep Reasoning Audit

### Logic & Architecture
- "Proximity alone never unlocks": the crate exposes only a state and `is_near()` (true only in `Near`); no API grants anything. ADR items (1)/(2) state the gate treats `Uncertain` exactly like `Away`, and `machine.rs:12-13` documents the same. PASS.
- Start-up: `new` gives `Uncertain` (`machine.rs:82`); a never-reporting adapter reaches `Away` after `sample_timeout_ms`, never `Near`. PASS.
- Adapter failure: `adapter_unavailable` clears the filter and both dwell anchors and enters `Uncertain` (`machine.rs:142-151`); a later `Near` needs a fresh full dwell. PASS.
- Could `observe` lose a transition with `timed_out.or(next)` (`machine.rs:130`)? After a timeout the evidence is reset, so the next sample only anchors a dwell (`MIN_DWELL_MS >= 500`, so `now - start = 0 < dwell`) and `Away -> Away` is a no-op; at most one transition per call. PASS.
- Clock step back: `advance` takes the max (`machine.rs:162-165`); dwell and timeout cannot be shortened. PASS.
- Invalid RSSI does not refresh `last_evidence_ms` (the filter returns `None` first), so garbage samples cannot keep `Near` alive. PASS.
- Config: hysteresis computed with `saturating_sub` on `i16` (`config.rs:99`), timeout >= away dwell enforced; the machine refuses an unvalidated config. PASS.
- Filter: an even-count median picks the lower middle (`filter.rs:57`), the conservative side for `Near`. PASS.

### PAM Concurrency & Deadlines
- `crates/pam` untouched. The invariant now refuses the proximity crate and D-Bus/Bluetooth client crates in the PAM graph, and `proximity_crate_contract::test_pxy14` checks `crates/pam/Cargo.toml` text too. PASS.

### Panic Safety & Fail-Closed
- `ProximityChallenge::decode` on arbitrary length: `try_into` to `[u8; 71]` maps to `WrongLength`; field reads via `get` + `try_from`; `unwrap_or(0)` on an index that is always in range. No indexing, no arithmetic overflow (`checked_sub`, `checked_add`). PASS.
- `IdentityAddress::parse` on arbitrary UTF-8 (multi-byte characters, extra or missing parts, empty string): consumes at most 7 `split` items, 2-byte non-hex parts refused. PASS.
- `DeviceId::parse_hex` uses `as_chunks` (stable since 1.88, MSRV 1.92, already used elsewhere in the workspace). PASS.
- `RssiFilter::push`: `get_mut(self.next)?`, `checked_rem(window)`; window validated `1..=15`. PASS.

### Test Integrity & Anti-Weakening
- No existing assertion modified or removed (section 2). New tests include proptests for decode totality (PXY11), filter bound (PXY5), anti-flap (PXY7) and silence-ends-away (PXY8); a plausible wrong implementation (for example `Uncertain` counted as near, no dwell, evidence kept after an adapter failure) would fail them. PASS.

### Memory, Bounds & Secrets
- All types are fixed-size arrays; the only allocations are `signing_input` (`SIGNING_DOMAIN.len() + 71`) and fixed-length hex/BlueZ strings. PASS.
- `Debug`: `IdentityAddress`, `DevicePublicKey`, `ChallengeSignature` redacted; `ProximityChallenge` shows only timestamps (no nonce); `RssiFilter` shows window and len only; `ProximityMachine` shows the state only. `DeviceId` and `PcId` use derived `Debug`, acceptable because both are random handles, not hardware identifiers or keys. `IdentityAddress` has no `Display`; `to_bluez_string` is documented "never for a log line". PASS.
- The crate holds no secret material (public key only); `Zeroize` not required. PASS.

### Supply Chain & Automation
- No new dependency; only `proptest` as a dev-dependency (already in the workspace). `Cargo.lock` adds the package entry only. No CI or script change. PASS.

### English-Only Policy
- All code, comments, docs and ADR text in English. PASS.

### Crate Registration (AGENTS.md Crate Granularity)
- `Docs/PROXIMITY_CRATE.md` + `Docs/README.md` index, both workspace trees (`AGENTS.md`, `AI/ARCHITECTURE.md`), project facts, `#![forbid(unsafe_code)]` (`lib.rs:15`), business-crate list entry, `[lints] workspace = true`, `publish.workspace = true`. No consumer (enforced by PXY14). The `cargo build --timings` critical path is listed as still open in ADR item (10); for a dependency-free leaf crate this is acceptable, but the PR description must still state it per AGENTS.md. PASS.

### Challenge Format Sanity
- Domain separation: `soos-proximity-challenge-v1\0` prefix plus magic and version inside the encoding. PASS.
- Expiry bound: lifetime `1..=5000` ms enforced on construction and on decode; `is_live_at` is half-open. PASS.
- Replay: not addressed in writing (MINOR below).

## 4. Detailed Findings & Action Items

- **[MINOR]** `AI/DECISIONS.md:242`, `AI/VERIFICATION_MATRIX.md:4168`, `AI/walkthroughs/360_proximity_crate.md:4` — all three name the branch `feat/proximity-crate`, but the reviewed branch is `feat/proximity-foundation`. Align the branch name in the ADR, the matrix heading and the walkthrough with the branch that is actually merged.
- **[MINOR]** `crates/proximity/src/challenge.rs:1-16`, `Docs/PROXIMITY_CRATE.md`, ADR item (6) — the replay rules of the challenge are not written down: the verifier of #684 must accept a signature only for a challenge it issued and still holds pending, consume the nonce on first use (single use, even within the 5 s lifetime), check liveness against its own clock (the device cannot trust the PC clock fields), and verify against the paired device's key only. Document these as requirements for #684 now, since the format is declared fixed for the Android and Wear OS apps.
- **[MINOR]** `tests/invariants/src/lexing_contract.rs:478-479` — the new comment sits after `);` on the same line with a hanging continuation (a rustfmt artefact). Move it to its own line above `let proximity` for readability.
- **[MINOR]** `tests/invariants/src/lib.rs:664` and `.agents/skills/dev-workflow/references/project-facts.md:46` — counters went stale in the rebase: the proximity comment says `(18 -> 19)` but the list now has 21 entries (it should read `(20 -> 21)`), and the project facts say "20 crates" while the authoritative list holds 21 (the `intent` entry from #767 is not counted; main already said 19 for 20 entries). Prose only, no check reads these numbers.
- **[SUGGESTION]** `crates/proximity/src/challenge.rs` — consider reserving a purpose/action byte in the signed encoding before it is frozen for the mobile apps, so a signature for one action can never be reused for another; today the version-wide domain string is the only separation.

## 5. Final Verdict

No CRITICAL or MAJOR finding: the crate fails closed (`Uncertain` is never near, an adapter failure drops evidence, clock steps are clamped), is bounded and panic-free on arbitrary input, redacts addresses and keys, is registered per the crate granularity rules, and the PAM invariant only gained refusals.

**VERDICT: APPROVED**

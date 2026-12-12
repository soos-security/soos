# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/fido2-key-unlock`
- **Base (merge-base)**: `3e826dbd` (rebased; range-diff against the reviewed `a33874a6` series shows the two code commits identical and the docs commit changed only in merged context lines of `project-facts.md` and `tests/invariants/src/lib.rs`)
- **Reviewed-Diff-Fingerprint**: `a564ac73f06c182d2cadf97fa412f8565a1363d281977423f1ffc1f593eab640`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/MOCK_STRATEGY.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_hwkey.md`, `AI/walkthroughs/410_fido2_key_foundation.md`, `Cargo.lock`, `Cargo.toml`, `Docs/HWKEY_CRATE.md`, `Docs/HWKEY_ADAPTER_CRATE.md`, `Docs/README.md`, `crates/admin-cli/{Cargo.toml,src/args.rs,src/error.rs,src/hwkey.rs,src/lib.rs,src/main.rs,tests/key_command_tests.rs}`, `crates/hwkey/**` (new), `crates/hwkey-adapter/**` (new), `tests/invariants/src/{hwkey_crate_contract.rs,lexing_contract.rs,lib.rs}`

## 1. Executive Summary

First slice of GitHub #817: the pure crate `soos-hwkey` (store rules and codec, challenge book,
ES256 assertion verification, plain-stick pad, mode decision, removal watch), the adapter crate
`soos-hwkey-adapter` (authenticator seam, test-only mock, CTAPHID framing, sysfs hidraw
discovery, store file, CSPRNG) and the root-only `soos-admin key list | revoke`. Nothing is wired
into the daemon or PAM. The verification logic is correct (ES256 over
`authenticatorData || clientDataHash`, exact 37-byte authData, constant-time `rpIdHash`, UP and
UV required for unlock, AT/ED refused, bounded DER, counter checked after the signature), the
proof types cannot be forged outside the crate, a `PresenceProof` has no path to `decide`, and
the plain stick can never stand alone. Parsers are bounded and panic-free. No test was weakened.
No CRITICAL or MAJOR finding; seven MINOR findings and suggestions, mostly for the next slices.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:
- Removed or changed assertions (`^-` with assert/#[test]/proptest/should_panic): **none**.
- New escape hatches (`#[ignore]`, `cfg(any())`, `should_panic`, tolerance): **none**.
- Inline `mod tests` added or removed: **none**.
- Test files touched: new `crates/hwkey/tests/it/*`, `crates/hwkey-adapter/tests/it/*`,
  `crates/admin-cli/tests/key_command_tests.rs`, `tests/invariants/src/hwkey_crate_contract.rs`
  (all new). Existing files: `tests/invariants/src/lib.rs` adds `hwkey` and `hwkey-adapter` to
  `test_business_crates_forbid_unsafe_code` (strengthening, required by the AGENTS.md crate
  rule) and registers the new module; `tests/invariants/src/lexing_contract.rs` adds one new
  assertion to `test_fil_pam_dependency_graph_has_no_async_runtime` refusing both crates in the
  resolved PAM graph (strengthening). No existing assertion is altered.

Tests run (through the build lock, shared target):
- `cargo test -p soos-hwkey -p soos-hwkey-adapter --all-features`: 45 + 20 passed.
- `soos-invariants` filtered `hwk`: 4 passed; `fil`: 92 passed; `business_crates_forbid`: 1 passed.
- `soos-admin-cli --test key_command_tests`: 3 passed.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Signature forgery / flag spoofing: UV and UP are read from the signed authData, so a PIN-less
  assertion cannot claim UV; a 38+ byte authData (extensions) or AT set is refused; the message
  verified is exactly `authData || clientDataHash` of the consumed challenge. PASS.
- Cross-user use: `find` matches the credential against `challenge.user()`, the `UnlockProof`
  carries that user, and `decide` treats a proof of another user as absent. PASS.
- Replay: nonce removed on consume (even when expired), duplicate nonces refused, purpose and
  user bound in the domain-separated `clientDataHash` and re-checked by `verify_*`. PASS.
- Counter: refused when either value is non-zero and received <= stored; checked after the
  signature (no oracle); `commit_counter` re-checks under the store lock. Both-zero is accepted
  (keys that always report 0), which relies on the nonce alone. Correct per WebAuthn, but see
  MINOR-1.
- `decide` per mode: Off = face verdict; KeyOnly = FIDO2 only; KeyAndFace = face AND (FIDO2 or
  stick when the policy allows); Fallback = key only when `CameraUnavailable`, never after a
  mismatch. `KeyPolicy` fields are private and `new` refuses the stick outside KeyAndFace;
  `KeyFactor` constructors are `pub(crate)` and only built from verified proofs. No bypass found.
- Plain-stick pad: tried copy-before-owner, copy-after-owner, interrupted write, abandoned
  pending pad, garbage pad; the retired-digest history detects the second presenter after a
  rotation, garbage never compromises. PASS.
- Store codec: strict canonical re-encode comparison, bounded size (32 KiB), records (32), keys
  per user (8), credential id (255), key validated on curve; revocation has no reverse path and
  a revoked credential cannot be re-enrolled (duplicate check covers revoked records). PASS;
  see MINOR-5.

### PAM Concurrency & Deadlines
- PAM untouched; `lexing_contract` and HWK15 prove neither crate is reachable from `soos-pam`.
  `Authenticator::get_assertion` takes a deadline. PASS.

### Panic Safety & Fail-Closed
- CTAPHID `Reassembler::push`: fixed 64-byte input, `split_at` on constant sizes, `get(..)` with
  `unwrap_or_default`, length capped at 57 + 128x59 before `reserve`, sequence strictly checked,
  sequence overflow reset. HID descriptor scan: bounded by input, long items and truncated items
  end the scan. Hex decoder, pad and store decoders: no indexing, no unwrap. PASS.
- Only `expect` is in the test-only mock, annotated. Every error is a refusal. PASS.

### Test Integrity & Anti-Weakening
- See section 2. New tests would fail against plausible wrong implementations (missing UV
  check, missing purpose check, counter regression, cross-user proof, stick alone). The
  both-zero counter branch is untested (MINOR-1).

### Memory, Bounds & Secrets
- Store file: `symlink_metadata` on the directory, `O_NOFOLLOW` on store, lock and temp files,
  exact owner and mode checks (fail closed), stale temp unlinked then `create_new`, `sync_all`,
  `rename`, directory sync, `flock` non-blocking retries bounded by 2 s. PASS.
- Discovery: at most 256 entries, descriptors at most 4 KiB read through `take`. PASS.
- Secrets: credential ids, public keys, nonces, pads, `PinUvAuthParam`, raw assertions redacted
  in `Debug`; errors are fixed classes; `soos-admin key list` prints only key id (a non-secret
  handle), user, label, kind, status. PASS.
- Admin: `require_root(geteuid)` before any action; store also refuses non-owner entries. PASS.

### Supply Chain & Automation
- No new external crate: `p256`, `sha2`, `subtle`, `getrandom`, `libc`, `nix`, `thiserror` are
  workspace dependencies; the `mock` feature is enabled only from `[dev-dependencies]`. PASS.

### English-Only Policy
- All code, comments and docs in English; the only non-ASCII strings (`émile`, `naïve`) are
  deliberate invalid inputs in tests. PASS.

### Owner decision (4): unreadable sysfs counts as "present"
Judged acceptable. `/sys/class/hidraw` is kernel-backed and read by root; an unprivileged
attacker cannot make it unreadable (only resource exhaustion such as EMFILE/ENOMEM, or a
physical attacker creating more than 256 hidraw nodes, can), while a lock on every transient
error is a user-visible denial of service. The feature only removes rights, so a missed lock
equals the behaviour without the feature and can never unlock. Locking would be the stricter
choice only if the failure were attacker-inducible, which it is not in practice. However the
collapse of "unknown" into `true` hides the failure from the runner (MINOR-2).

### PIN blind relay (ADR item 4)
Sound in principle and honestly labelled as future work awaiting owner confirmation: only
`pinHashEnc` (encrypted to the key's ECDH share), the encrypted token and `pinUvAuthParam`
cross the socket, never the PIN or its plain hash. Caveat: the platform's key-agreement key is
unauthenticated in CTAP2, so whoever answers on the socket could supply its own share and
decrypt `pinHashEnc` (MINOR-6).

## 4. Detailed Findings & Action Items

- **[MINOR-1]** `crates/hwkey/src/assertion.rs` (counter rule) and `AI/DECISIONS.md` item (9) —
  the both-zero branch (accepted) and the stored-non-zero / received-zero branch (refused) have
  no dedicated test, and item (9) says a cloned authenticator "is caught by the counter rule",
  which is false for keys that always report 0. Add both branch tests and qualify item (9).
- **[MINOR-2]** `crates/hwkey-adapter/src/hidraw.rs` `still_present` — an I/O error or
  `TooManyEntries` silently reads as present, so the future runner cannot log that the lock on
  removal is currently blind. Return a tri-state (Present / Absent / Unknown) and have the
  runner log a rate-limited warning (and surface it in status) on sustained Unknown.
- **[MINOR-3]** `crates/hwkey-adapter/src/hidraw.rs` — presence is keyed by the node name
  `hidrawN`; the kernel reuses the lowest free minor, so another FIDO device plugged within the
  two-poll window takes the same name and suppresses the lock. For the runner slice, bind the
  armed key to a stable device identity (sysfs device path / bus id, or re-verify with a silent
  assertion after a change).
- **[MINOR-4]** `crates/hwkey/src/assertion.rs` / `mode.rs` — `UnlockProof::factor()` is usable
  before `commit_unlock`, and `Challenge` is `Clone` (a cloned challenge can be verified twice;
  with a zero-counter key the same answer verifies again). For the dispatcher slice, make
  `decide` take a committed proof (or have commit return the factor) and drop `Clone` from
  `Challenge`.
- **[MINOR-5]** `crates/hwkey/src/record.rs` — revoked records count toward `MAX_RECORDS` and
  toward the per-user label uniqueness for ever with no purge path, so after 32 enrol/revoke
  cycles enrolment is impossible and a label cannot be reused. Plan a root-only purge of
  revoked records (keeping their credential ids in a bounded deny list) or exclude revoked
  labels.
- **[MINOR-6]** `AI/DECISIONS.md` item (4) — state that the PAM module must authenticate the
  socket peer as root (`SO_PEERCRED`) before sending `pinHashEnc`, since the key-agreement share
  it encrypts to is unauthenticated; "the daemon never learns it" holds for an honest daemon.
- **[MINOR-7]** `crates/admin-cli/src/hwkey.rs` `KeyRow::from` — a revoked and compromised stick
  is shown as `compromised`, hiding that it is already revoked (a second revoke then fails with
  "already revoked"). Show `revoked` first or both.
- **[SUGGESTION]** `crates/hwkey-adapter/src/ctaphid.rs` — a `CTAPHID_ERROR` init packet during
  a message in progress is reported as `Interrupted`, losing the device error code; harmless
  (both fail closed).

## 5. Final Verdict

**VERDICT: APPROVED**

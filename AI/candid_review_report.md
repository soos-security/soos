# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/fido2-ctap-transport`
- **Base (merge-base)**: `3c23279b` (rebased from `bc7ba45d` onto main with #824, #826, #827 and #828; the last `git range-diff` shows the four code commits identical and the non-Markdown diff identical apart from `Cargo.lock` hunk offsets; the docs commit changed through a union merge, see MAJOR-1 and MAJOR-2; each fix changed only `AI/DECISIONS.md` by one deleted line, and the code commits stayed identical)
- **Reviewed-Diff-Fingerprint**: `4a7cce7a5069de682408a184422eb6f3a7ca89342eaad2c801da25aca9a57147`
- **Audited Files**: .agents/skills/dev-workflow/references/project-facts.md, AGENTS.md, AI/ARCHITECTURE.md, AI/DECISIONS.md, AI/MOCK_STRATEGY.md, AI/VERIFICATION_MATRIX.md, AI/architect_spec_hwkey_transport.md, AI/walkthroughs/411_fido2_ctap_transport.md, Cargo.lock, Cargo.toml, Docs/DAEMON.md, Docs/HWKEY_ADAPTER_CRATE.md, Docs/HWKEY_CRATE.md, Docs/README.md, crates/admin-cli/Cargo.toml, crates/admin-cli/src/args.rs, crates/admin-cli/src/hwkey.rs, crates/admin-cli/src/main.rs, crates/admin-cli/tests/key_command_tests.rs, crates/daemon/Cargo.toml, crates/daemon/src/config.rs, crates/daemon/src/hwkey.rs, crates/daemon/src/lib.rs, crates/daemon/src/main.rs, crates/daemon/tests/it/hwkey_removal_tests.rs, crates/daemon/tests/it/main.rs, crates/hwkey-adapter/Cargo.toml, crates/hwkey-adapter/src/ctap2.rs, crates/hwkey-adapter/src/enroll.rs, crates/hwkey-adapter/src/hid_authenticator.rs, crates/hwkey-adapter/src/hidraw.rs, crates/hwkey-adapter/src/lib.rs, crates/hwkey-adapter/src/mock.rs, crates/hwkey-adapter/src/pin_protocol.rs, crates/hwkey-adapter/src/removal_monitor.rs, crates/hwkey-adapter/src/transport.rs, crates/hwkey-adapter/tests/it/{enroll_tests,fake_key,hidraw_tests,main,mock_flow_tests,removal_monitor_tests,transport_tests}.rs, crates/hwkey/src/{assertion,challenge,lib,record,removal}.rs, crates/hwkey/tests/it/{assertion_tests,mode_tests,removal_tests,store_tests}.rs, tests/invariants/src/daemon_docs_contract.rs, tests/invariants/src/hwkey_crate_contract.rs

## 1. Executive Summary

This is PR 2 of #817. It adds:
- the CTAPHID transport over hidraw;
- CTAP2 CBOR encoding and decoding;
- the PIN/UV auth protocols 1 and 2, run in the root admin process;
- `soos-admin key enroll | purge`;
- a tri-state removal poll with a stable device identity;
- the daemon's opt-in lock-on-removal runner.

I read the whole raw diff and traced every security-relevant hunk into its callers. The code has no CRITICAL or MAJOR defect:
- The lock path can only lock: there is no unlock action.
- Arming needs a presence proof that is both verified and committed to the store.
- `Unknown` never locks.
- The transport and the CBOR parsing are bounded and cannot panic.
- By default (`[hwkey]` absent) the runner never starts.

The rebase onto `3c23279b` (#827, #828) introduced MAJOR documentation defects in `AI/DECISIONS.md` through the union merge. Both are resolved: MAJOR-1 (a stale copy of the "Android Proximity Token Service" ADR) in `76961123`, and MAJOR-2 (the first #817 ADR listed twice) in `2def9110`. The branch diff of `AI/DECISIONS.md` is now one removed line (the original #817 ADR, identical to `origin/main`) and two added lines (the amended #817 ADR, identical to the version reviewed at `5539819c`, and the transport ADR). Each title appears once, and the file has no duplicated line. The report also records four MINOR findings and two suggestions on the code; those do not block the merge.

Re-check after the rebase (through the build lock): `cargo check -p soos-daemon --all-targets` builds, `soos-daemon --test it` filtered on `hwkey` 4/4, `soos-invariants` filtered on `hwk` 4/4 and on `pxy` 19/19.

I ran the narrow tests through the build lock. All passed:

| Test target | Result |
|---|---|
| `soos-hwkey` and `soos-hwkey-adapter`, all features | 49 + 45 integration tests and the unit tests pass |
| `soos-admin-cli --test key_command_tests` | 8/8 |
| `soos-invariants`, filter `hwk` | 4/4 |
| `soos-daemon --test it`, filter `hwkey` | 4/4 |

`cargo deny --locked check` reports advisories, bans, licenses and sources ok.

## 2. Test Changes

This listing is mechanical, taken from `target/candid_diff.patch`.

**Removed or changed check lines:**
- **`crates/hwkey-adapter/tests/it/hidraw_tests.rs`, `test_hwk10_removal_poll`.**
  - Three boolean checks `assert!(still_present(.., "hidraw4"))` became `assert_eq!(still_present(.., &identity), DeviceState::…)`, expecting `Present`, `Absent` and `Absent`.
  - The scenarios are the same three: the key present, the key removed, and the node reused by a keyboard. The expected outcomes are also the same.
  - Only the API changed: from a node name and a bool to an identity and a tri-state (review MINOR-2 and MINOR-3 of #817, and the owner decision on `Unknown`).
  - This is not a weakening: `Absent` means exactly what the old `false` meant.
- **`crates/hwkey/tests/it/mode_tests.rs`, `fido_proof()`.**
  - It now commits the proof and returns `CommittedUnlock`, the type that `decide` takes after MINOR-4.
  - This is a helper only. Every assertion on `decide` is unchanged.
- **`crates/hwkey-adapter/tests/it/mock_flow_tests.rs`.**
  - The flow returns `CommittedUnlock` instead of `UnlockProof`.
  - The commit, previously done on `Ok`, is kept.
- **`tests/invariants/src/hwkey_crate_contract.rs`, HWK15.**
  - The blanket check "the daemon never names hwkey" is replaced by an allow-list of four daemon files: `hwkey.rs`, `main.rs`, `config.rs` and `lib.rs`.
  - New checks require that the runner starts exactly once, and only inside `if config.hwkey.lock_on_removal { .. } else { None }`.
  - `PURE_CONSUMERS` and `ADAPTER_CONSUMERS` each gain only `crates/daemon/Cargo.toml`.
  - Item (14) of the first ADR makes the daemon wiring a stated deliverable of PR 2, so the PR scope requires this change.
  - The dispatcher, pipeline and presence files stay excluded, and the PAM checks are unchanged.
  - The change is narrow and justified.
- **`tests/invariants/src/daemon_docs_contract.rs`.**
  - `CONFIG_FILE_TABLES` goes from 14 to 15 entries by adding `("HwkeyConfigFile", "hwkey")`.
  - This is additive: it extends the contract to the new table.

**New escape hatches** (`#[ignore]`, `should_panic`, tolerance): none.

**New tests:**
- **HWK18 (transport):**
  - INIT nonce filtering;
  - bad answers;
  - keepalives never extend the deadline;
  - cancel at the deadline;
  - CTAP status mapping;
  - oversized or malformed answers;
  - the allow list;
  - device removal;
  - file I/O bounded by poll;
  - refusal of non-device files.
- **HWK19 (enrolment):**
  - protocols 2 and 1;
  - a wrong PIN;
  - every failure stores nothing;
  - the store limits are checked before the key is touched;
  - the RFC 5869 and NIST SP 800-38A vectors.
- **HWK20 (monitor):**
  - off never opens a device;
  - arming, then a single lock;
  - unknown never locks;
  - node reuse;
  - revocation.
- **HWK21 (admin):** the enrol output, the refusals and the root-only check.
- **HWK22 (daemon):** strict config parsing and the status body.
- **Pure crate:** additions to HWK7, HWK2 and HWK4.

## 3. Deep Reasoning Audit

### Logic & Architecture
- **Arming from an unverified device.**
  - Tried: a device that is not an enrolled key tries to arm the watch.
  - Before `arm_presence` runs, `probe` needs `verify_presence` to succeed and `store.update(commit_presence)` to succeed.
  - A fake FIDO device that cannot sign for an enrolled credential never arms.
  - PASS.
- **Unlocking from the monitor.**
  - Tried: any path from the monitor to an unlock.
  - `RemovalAction` has only `None` and `Lock`.
  - The daemon maps `Lock` to `SessionLocker::lock_seat_sessions`, bounded at 3 s.
  - There is no unlock path. PASS.
- **Double lock.**
  - Tried: one removal locking twice.
  - `observe_state` clears `armed` on `Lock`, and the monitor clears `armed_device`.
  - The lock channel has a capacity of 1 and is fed with `try_send`.
  - PASS.
- **Revocation while armed.**
  - Tried: the armed key is revoked.
  - `poll_armed` loads the store. It disarms when the key is not active or is missing, and reports `Revoked`.
  - An unreadable store keeps the watch, which only ever removes rights.
  - PASS.
- **`Unknown` state.**
  - Tried: sysfs is unreadable, or the scan is incomplete and the device was not found.
  - The absent streak restarts, nothing locks, and the status reads `unknown`.
  - PASS.
- **A different key on the reused `hidrawN`.**
  - The identity is the canonical sysfs path, which ends with an HID instance number the kernel never reuses.
  - The new device therefore reads as `Absent`.
  - PASS.
- **Enrolment policy.**
  - Tried: a response that does not meet the policy.
  - `meets_enrolment_policy` requires UP, UV and `credProtect == 2`, all parsed from the extension output of the response.
  - The `rpIdHash` is checked.
  - `PublicKey::from_sec1` checks that the point is on the curve.
  - The store rules are checked before the key is used, and again under the lock.
  - Every early return comes before `store.update`.
  - PASS.
- **Canonical CBOR.**
  - Integer keys are in ascending order.
  - Text keys are sorted by length first: `id`, `name`, `displayName`, and `alg`, `type`.
  - COSE keys are in the order 1, 3, -1, -2, -3.
  - PASS.
- See also MINOR-1 and MINOR-4 below.

### PAM Concurrency & Deadlines
- **PAM module.** `crates/pam` is untouched, and HWK15 still refuses `hwkey` and `hidraw` in the PAM manifest. PASS.
- **Transport.**
  - Every read and write waits in `poll` with the time left before the deadline: rounded up, `EINTR` retried, `0` treated as a timeout.
  - Keepalives never extend the deadline.
  - A message reads at most 4096 reports.
  - The cancel is bounded to 100 ms.
- **Other bounds.**
  - A probe is bounded at 1.5 s per device.
  - Enrolment is bounded at 3 s to open the key, then 60 s.
- **Daemon thread.** It stops through a channel, and the join is bounded by `HWKEY_STOP_BUDGET`. See MINOR-2 below.

### Panic Safety & Fail-Closed
- **No panics.**
  - The new production code has no `unwrap`, no `expect` and no indexing.
  - It uses `get`, calls `split_at` only on checked lengths, and maps every `try_into`.
  - `take` checks the length before `split_at`.
  - `Reassembler::push` calls `split_at(2)` on a fixed 59-byte body.
  - PASS.
- **Fail closed.** Any probe error leaves the watch disarmed, so nothing locks. Any transport error is a typed error. PASS.

### Test Integrity & Anti-Weakening
- **Changed assertions.** As section 2 shows, each changed assertion either maps one-to-one to the new API or is an additive, narrow widening tied to the PR scope.
- **New tests.** They would fail against a plausible wrong implementation: the crypto is checked against published vectors, and the keepalive test checks the deadline.
- **Fake key.** It reuses `PlatformKey::agree` and `authenticate` (SUGGESTION-2).

### Memory, Bounds & Secrets
- **Bounds.**
  - A CTAPHID message is limited to 7609 bytes before anything is buffered.
  - ciborium decodes from that slice with a recursion limit of 16 and refuses trailing bytes.
  - Other limits:
    - the PIN token: at most 64 bytes;
    - descriptors: 4 KiB;
    - the identity path: 1024 bytes;
    - probed identities: at most 16.
  - A hostile USB device posing as a FIDO key can only cause a bounded wait and a typed error.
  - PASS.
- **PIN handling.**
  - The PIN is held in `Zeroizing<String>`, is 4 to 63 bytes and contains no NUL.
  - Its `Debug` output is redacted.
  - It is read with echo off, at most 256 bytes.
  - It is never printed or logged.
  - The shared keys and the token are `Zeroizing`.
  - MINOR-3 lists the temporary copies that remain.
- **Crypto.** All correct:
  - Protocol 1 derives its key as `SHA-256(Z)`, uses a zero IV and authenticates with `LEFT(HMAC, 16)`.
  - Protocol 2 uses HKDF-SHA-256 with a salt of 32 zero bytes and the infos `CTAP2 HMAC key` and `CTAP2 AES key`. It prepends a random IV and uses the full HMAC.
  - `pinHashEnc = enc(LEFT(SHA-256(PIN), 16))`.
  - The ECDH secret `Z` is the x-coordinate.
- **Status file.**
  - The file holds one enum line.
  - It is created with `create_new`, `O_NOFOLLOW` and mode 0640, then `sync_all`, then renamed into the root runtime directory.
  - The logs carry enums only.
  - PASS.
- **Config.**
  - `[hwkey]` uses `deny_unknown_fields` and is listed in `KNOWN_DAEMON_KEYS`.
  - With the default (off), nothing is spawned.

### Supply Chain & Automation
- **New direct dependencies of the adapter:**
  - `aes 0.8.4`, already locked through `aes-gcm`;
  - `ciborium`;
  - `hmac 0.12`;
  - `zeroize`.
- **Other dependency changes.**
  - `p256` and `sha2` are no longer optional.
  - `Cargo.lock` only gains dependency edges: no new package enters it.
  - New nix features: `poll` in the adapter and `term` in the admin CLI.
- **cargo deny.** `cargo deny --locked check` passes.
- **Automation.** There is no change to `.github/`, `scripts/` or any service unit.
- **Device policy.**
  - The ADR records that `DevicePolicy=closed` stays, and that setup PR 5 must add `DeviceAllow=char-hidraw rw`.
  - Until then the probe fails and the watch stays disarmed, which is fail-safe.

### English-Only Policy
- Code, comments, docs, the ADR, the walkthrough and the test names are all in English. PASS.

## 4. Detailed Findings & Action Items

- **[MAJOR-2, RESOLVED in `2def9110`]** `AI/DECISIONS.md:290` and `:292` (old numbering)
  - **Defect.** The ADR "[2026-12-12] Physical Security Key Unlock (FIDO2) and Lock on Removal (GitHub #817 ...)" appears twice. Line 290 is the original from `origin/main`. Line 292 is the copy this branch amends: item (8) gains the `unknown` amendment ("an unreadable sysfs ... acceptable (amended 2026-12-12 ...)") and item (5) gains the zero-counter amendment ("... rule when the key keeps a counter ..."). The word diff between the two lines is exactly those two amendments. The branch diff of `AI/DECISIONS.md` has zero removed lines, which is the symptom: an in-place amendment must remove the old line.
  - **Effect.** The same defect class as MAJOR-1: two contradictory versions of one decision in the ADR register, and the unamended one still says an unreadable sysfs reads as "present" with no `unknown` state and no counter caveat.
  - **Correction.** Delete line 290, keeping the amended line 292 in its place. The expected branch diff of `AI/DECISIONS.md` against `origin/main` is then one removed line (the original #817 ADR) and two added lines (the amended #817 ADR and the transport ADR), and exactly one entry for each title. No code change is needed.
- **[MAJOR-1, RESOLVED in `76961123`]** `AI/DECISIONS.md:292` (old numbering)
  - **Defect.** The rebase onto `3c23279b` union-merged `AI/DECISIONS.md`, and the branch now adds a second copy of the ADR "[2026-12-12] Android Proximity Token Service (GitHub #682 ...)". Line 291 is the version on `origin/main` (5864 characters, with amendment (11) from the review of #824 recorded by #828). Line 292 is the older version (4499 characters) without that amendment, carried in by the branch's context.
  - **Effect.** The ADR register is the project's anti-hallucination source of truth; it would hold two contradictory versions of one decision, the stale one last.
  - **Correction.** Delete line 292 so that the branch's diff of `AI/DECISIONS.md` only adds the two #817 entries and the two amendment notes; then re-run `--prepare` and a new review of the docs delta. No code change is needed.

- **[MINOR-1]** `crates/hwkey-adapter/src/removal_monitor.rs:267`
  - **Defect.** A device identity is pushed into `probed` before the probe runs. Any transient failure therefore marks the device as probed for good. Examples of such failures:
    - the key is busy with a browser session;
    - `EACCES` under `DevicePolicy=closed`;
    - a timeout.
  - **Effect.** The device is never probed again until it is plugged in again or the store changes, so lock on removal stays silently disarmed (the status reads `disarmed`). This is fail-safe, but surprising.
  - **Correction.** Retry failed probes with a bounded backoff, or only remember devices whose probe completed (`NoCredentials` or a verified answer).
- **[MINOR-2]** `crates/daemon/src/hwkey.rs:201`
  - **Defect.** `RemovalRunner::stop` says the thread "ends within one poll". But a step in the disarmed state can probe up to `MAX_PROBED_DEVICES` × `PRESENCE_PROBE_TIMEOUT` (24 s in the worst case, 1.5 s typically).
  - **Effect.** The 600 ms budget then runs out while the `spawn_blocking` join keeps running, and the Tokio runtime shutdown waits for it. The wait is bounded, so this does not block the merge.
  - **Correction.** Fix the comment, or check the stop channel between device probes.
- **[MINOR-3]** `crates/hwkey-adapter/src/pin_protocol.rs`
  - **Defect.** Some copies of secret material are never zeroized:
    - the `Sha256::digest` of the PIN in `Pin::hash16`, which is equivalent to the PIN;
    - the protocol 1 `Sha256::digest(z)`;
    - the ECDH affine point and its `x()` bytes in `agree`;
    - the plaintext `block` temporaries in `aes256_cbc_decrypt`;
    - the AES round keys, because `aes` is built without its `zeroize` feature;
    - the heap copies that `String` reallocation leaves in `read_pin_without_echo` (`crates/admin-cli/src/hwkey.rs`).
  - **Effect.** Limited: these live briefly in the root-only enrolment process.
  - **Correction.** Zeroize the digests, and pre-allocate the PIN buffer with `String::with_capacity(257)`.
- **[MINOR-4]** `crates/hwkey-adapter/src/removal_monitor.rs:288`
  - **Defect.** There is a TOCTOU between the scan, which reads the identity, and `opener.open(device.dev_path())`, which opens by node name. If a device is swapped onto the same `hidrawN` inside that window, the armed identity is bound to a device other than the one that answered.
  - **Effect.** Limited to locking or not locking, never to an unlock. It also needs a physical swap within milliseconds.
  - **Correction.** After a verified probe, read the node's identity again before arming.
- **[SUGGESTION-1]** `crates/admin-cli/src/hwkey.rs`, `read_pin_without_echo`
  - Echo is not restored if the process is interrupted (SIGINT) during the read.
  - A guard with a signal handler, or a note in the docs, would avoid leaving the terminal silent.
- **[SUGGESTION-2]** `crates/hwkey-adapter/tests/it/fake_key.rs`
  - The fake authenticator reuses the platform's `PlatformKey::agree` and `authenticate`, so the end-to-end PIN tests only show that the code agrees with itself.
  - The RFC 5869 and NIST vectors pin the primitives.
  - The PR 5 hardware check (YubiKey, Pico 2) should close the remaining gap.

## 5. Final Verdict

**VERDICT: APPROVED**

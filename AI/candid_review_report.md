# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `fix/pam-remote-host-silent`
- **Base (merge-base)**: `ebb009c`
- **Reviewed-Diff-Fingerprint**: `112664b3d686b855b776c5a6143b512376b714ba58b08cd39f6c236513544432`
- **Audited Files**: AI/VERIFICATION_MATRIX.md, AI/walkthroughs/307_pam_remote_host.md, Docs/PAM_MODULE.md, crates/pam/src/lib.rs, crates/pam/tests/remote_host_tests.rs

## 1. Executive Summary
GitHub #562 (PAM-05): the module now returns PAM_IGNORE silently for a non-local PAM_RHOST, before UID resolution,
any daemon connection and any conversation message. No CRITICAL or MAJOR finding. Gate: soos-pam tests green, clippy
-D warnings clean, soos-invariants (pam, matrix_citations, walkthrough) 137 passed.

## 2. Test Changes (mechanical listing)
Only one new file (crates/pam/tests/remote_host_tests.rs). No removed or changed assertion, no #[ignore], no
should_panic, no tolerance. No existing test touched. No existing test or Docker matrix script sets PAM_RHOST
(grep of tests/, scripts/, crates/ finds only the new file).

## 3. Deep Reasoning Audit
### Logic & Architecture
Tried: remote value before the disable flags (placed after, so a disabled module stays quiet either way); loopback
values; empty value; non-UTF-8; padded " 1.2.3.4". All classified as intended. PASS.
Real-host behaviour (from knowledge of those projects, not verified on this machine): sshd sets PAM_RHOST to the
peer address or resolved name (remote, ignored as intended; ssh to loopback gives 127.0.0.1/::1 or "localhost",
still local, handled by the daemon binding). sudo, su, polkit-agent-helper-1, swaylock and hyprlock do not set
PAM_RHOST (absent, None, unchanged). login(1) sets it only with -h. gdm sets it to the display hostname, empty for
local displays, "" is local; remote XDMCP gets password anyway (initial login never uses face). sddm and lightdm
use "localhost" or leave it unset for local seats (in the allow-list); remote XDMCP sets the peer. xrdp sets the
client address: remote. No known local lock screen sets a non-local value, but a DM that put the seat's own
hostname or FQDN there would silently lose face login, fail-closed (see finding 1).
### PAM Concurrency & Deadlines
No threads, async or blocking calls added; check is a pure item read before connect. PASS.
### Panic Safety & Fail-Closed
No unwrap/expect/indexing; to_bytes().to_vec() is infallible; get_item errors map to None (treated local, then the
daemon binding still decides, so no fail-open beyond prior behaviour). Whole flow remains inside catch_entry. The new
branch returns PAM_IGNORE only; no error to PAM_SUCCESS path. The fault-injection trigger still runs first (PHS11
tests pass); the RHOST read happens after with_pam_service, so it follows the same libpam-after-trigger ordering.
setcred is a report-only hook that always returns PAM_IGNORE, unaffected. NoPamHandle uses the default None. PASS.
### Test Integrity & Anti-Weakening
Remote test asserts PAM_IGNORE, empty infos, and a listener never contacted; the local test asserts the daemon is
asked and SUCCESS, which would fail for an implementation ignoring all RHOST values. PASS (see finding 2).
### Memory, Bounds & Secrets
PAM_RHOST copy is bounded by libpam's NUL-terminated item; it is never logged (log only has the service name) and
never sent over IPC. PASS.
### Supply Chain & Automation
No Cargo, CI or script change. PASS.
### English-Only Policy
Code, docs, matrix and walkthrough in English. PASS.

## 4. Detailed Findings & Action Items
- **[MINOR]** `crates/pam/src/lib.rs:68` -- exact, case-sensitive allow-list: "LOCALHOST", "localhost.localdomain",
  "::ffff:127.0.0.1" or 127.0.0.2 count as remote and silently disable face login for such a local host. Fail-closed
  and documented; consider widening only if a real host shows it.
- **[MINOR]** `crates/pam/tests/remote_host_tests.rs:1` -- the real PamHandle::remote_host adapter (PAM_RHOST read
  via pam_bindings) has no test; a test double is the only coverage and the trait default None would hide a missing
  override. Optionally add a real-handle test (as pur tests do) or a Docker matrix case with PAM_RHOST set.
- **[SUGGESTION]** `Docs/PAM_MODULE.md` -- mention that loopback sshd still reaches the daemon (and its messages).

## 5. Final Verdict
**VERDICT: APPROVED**

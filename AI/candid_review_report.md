# Candid Review Report

- **Date**: 2026-12-11
- **Target Branch**: `fix/install-packaging-hygiene-batch`
- **Base (merge-base)**: `0c4ed490`
- **Reviewed-Diff-Fingerprint**: `7ec09745bafb8f7b2fb20a72d6c2ed7ac1c80b4d271cc81b6c5190dcf497682a`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/339_retire_legacy_push_sender_unit.md`, `Docs/REMOTE_COMPANION.md`, `crates/remote/src/config.rs`, `crates/remote/src/push.rs`, `crates/remote/tests/push_system_socket_tests.rs`, `packaging/soos-push-sender.service` (deleted), `scripts/install_remote.sh`, `scripts/setup.sh`, `tests/invariants/src/install_lifecycle_contract.rs`, `tests/invariants/src/legacy_push_sender_retirement_contract.rs` (new), `tests/invariants/src/lib.rs`, `tests/invariants/src/push_sender_system_contract.rs`, `tests/invariants/src/remote_push_contract.rs`, `tests/invariants/src/remote_security_hardening_contract.rs`, `tests/invariants/src/setup_deps_contract.rs`, `tests/invariants/src/setup_user_phase_contract.rs`

## 1. Executive Summary

GitHub #752: the legacy user unit `soos-push-sender.service` is deleted, `install_remote.sh`
no longer builds or installs the sender and retires an earlier install (best-effort
`systemctl --user disable --now`, then removal of unit, enablement link and binary) on install,
update and `--uninstall`; `soos-remote` drops the `$XDG_RUNTIME_DIR` runtime-socket fallback and
uses the system socket (peer uid 0) alone, or the explicit `push_socket_path` alone. Every changed
or removed assertion targets the retired unit, its installation or its socket fallback; nothing
unrelated was weakened, and the retirement is covered by six new LPR contracts. No CRITICAL or
MAJOR finding.

## 2. Test Changes (mechanical listing, with justification)

No `#[ignore]`, `should_panic`, tolerance or removed `#[test]` attribute was added. Changed or
removed assertions:

| File | Change | Justified by #752? |
|---|---|---|
| `crates/remote/tests/push_system_socket_tests.rs` PSS10 default path | two candidates → one (system socket, peer 0) | Yes: removal of the runtime-socket fallback is the issue's core; strengthened by new LPR5 test over four uids. Explicit-path and first-existing-candidate tests unchanged. |
| `remote_push_contract.rs` RMC-S35 | exact 38-line sandbox of the user unit and forbidden-directive list removed; `soos-remote.service` `AF_UNIX` check kept | Yes: the file no longer exists; the system unit's exact line set is still enforced by PSS1. |
| `remote_push_contract.rs` RMC-S39 | doc needle `systemctl --user enable --now soos-push-sender` → `soos-push-sender@` | Yes: the guide must no longer offer the user unit (LPR6 asserts its absence). |
| `remote_push_contract.rs` RMC-S40 | needles `-p soos-push-sender`, `packaging/soos-push-sender.service`, binary install removed; uninstall-removal and "enable only printed" checks kept | Yes: LPR1 now asserts the inverse. |
| `remote_security_hardening_contract.rs` RSH1 | `SENDER_UNIT` retargeted to `soos-push-sender@.service` | Yes, and not weaker: same `InaccessiblePaths=` line, directly after `TemporaryFileSystem=/run:ro`, verified present in the system unit. |
| `remote_security_hardening_contract.rs` RSH12 | `ExecStart=%h/.local/bin/soos-push-sender` check removed | Yes: the unit holding that line is gone; the in-binary sandbox probe constants and signatures are still asserted. |
| `push_sender_system_contract.rs` PSS1 | `exists(LEGACY_UNIT)` → `!exists(LEGACY_UNIT)` | Yes (inverted to the new behaviour). |
| `install_lifecycle_contract.rs` ILC11 | try-restart of both units → `soos-remote.service` only; fixture no longer copies the deleted unit | Yes; reload-before-restart and "never enable" kept. |
| `setup_user_phase_contract.rs` SET-U17 | sender binary installed → asserted absent; fixture/stub lines for the deleted unit removed | Yes. |
| `setup_deps_contract.rs` | stub and fixture lines for the deleted unit removed (no assertion) | Yes (fixture only; copying a deleted file would panic). |

## 3. Deep Reasoning Audit

### Logic & Architecture
- Derived default equals configured → only `/run/soos-push/<uid>/push.sock` with peer uid 0; system socket absent → no fallback, push fails (fail-closed). Explicit path → only that path, peer = owner. PASS.
- A config that writes the legacy runtime path explicitly equals the derived default and is now routed to the system socket with peer 0 checked: safe. PASS.
- `setup.sh` fingerprint now covers the two installed files; its legacy migration (`legacy_sender_present`, `LEGACY_SENDER_UNIT`) is kept and is harmless once the unit is gone. PASS.
- `scripts/uninstall.sh` still removes the legacy unit path. PASS.

### PAM Concurrency & Deadlines
- No change under `crates/pam`. N/A.

### Panic Safety & Fail-Closed
- `push_socket_candidates` has no indexing or panics; no error path to `Allow`/`PAM_SUCCESS`. PASS.

### Test Integrity & Anti-Weakening
- See section 2. New LPR tests run the real `install_remote.sh` under `env_clear` with stub `cargo` and `systemctl` first on `PATH` and a temporary `HOME`; no real host `systemctl`, `sudo` or `pkexec` is reachable (the script calls none of the latter). PASS.
- LPR2/LPR3 can fail against plausible wrong implementations (try-restart of the sender, no removal, disable after reload). PASS.

### Memory, Bounds & Secrets
- No new allocation or logging of secrets. PASS.

### Supply Chain & Automation
- `install_remote.sh`: all paths quoted, `rm -f` on fixed `${CONFIG_HOME}`/`${BIN_DIR}`-derived paths, symlinks removed rather than followed, `systemctl` best effort with `|| true`, no call when nothing exists, no privilege escalation, enable commands only printed. `setup.sh`: message/fingerprint edits and one `try-restart` argument dropped, still under `run_bounded`. PASS.
- No `Cargo.*`, `deny.toml` or `.github/` change.

### English-Only Policy
- All added text is English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `tests/invariants/src/legacy_push_sender_retirement_contract.rs:265` — the doc comment claims "a failing `systemctl` does not fail the install", but the stub `systemctl` always succeeds, so that property is not exercised. Add a stub mode that exits non-zero for `disable`, or drop the claim.
- **[MINOR]** `AI/DECISIONS.md:226`, `AI/VERIFICATION_MATRIX.md:3978` — they name branch `chore/retire-legacy-push-sender-unit`, but the change ships on `fix/install-packaging-hygiene-batch`.
- **[SUGGESTION]** `crates/push-sender/tests/sandbox_tests.rs:61` — the comment still refers to the deleted `packaging/soos-push-sender.service`; the binary's `RunMode::User` path is now unreachable from any shipped unit (deferred in the ADR; track the follow-up issue).
- **[SUGGESTION]** `scripts/install_remote.sh:96` — under `set -e`, a directory at `~/.local/bin/soos-push-sender` makes `rm -f` abort the install. This fails closed, but the error is unclear.

## 5. Final Verdict

**VERDICT: APPROVED**

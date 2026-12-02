# Plan Evaluation Report
- **Date**: 2026-12-02
- **Issue**: Security review 2026-11-10 batch 17 part B, opt-in TPM2 sealing of the store keys (GitHub #501 `BSTO-03`, tracking #494; no backlog id)
- **Branch**: `feat/store-key-sealing`
- **Base commit**: `f345d23`
- **Plan**: `AI/architect_spec_key_sealing.md`

## 1. Coverage Matrix
| Acceptance line | Spec element | Status |
|---|---|---|
| Plain key files stay the default; sealing only via `keys seal --tpm2` / `keys unseal` (root) | §1, §3 `Commands::Keys` | Covered |
| Refuse with no data change: systemd < 250, no TPM2, `systemd-creds` missing, daemon running | §1 refusals, `check_available`, exclusive key lock | Covered |
| Crash-safe seal/unseal: write sealed, verify, then remove plain (reverse for unseal) | §2 crash-safe transitions | Covered |
| Daemon loads plain or sealed; failure → no start → password | §3 daemon wiring, §4 | Covered |
| `rekey` re-seals a sealed store; part A protocol unchanged | §2 rotation plug-in (same steps, custody trait) | Covered |
| Purge / uninstall / secret-scan lists cover the sealed files | §3 purge | Covered |
| `soos-daemon.service` sandbox still allows the chosen mechanism; decision documented | §3 unit decision (`DeviceAllow=/dev/tpmrm0 rw`) | Covered |
| Keys never logged, zeroized; no new `unsafe` | §4 | Covered |
| Subprocess: argv only, absolute path, bounded output, timeout | §2 `run_bounded` | Covered |
| Hardware-free tests (fake sealer) | §2 trait `CredentialSealer` | Covered |
| Docs incl. TPM-clear data-loss warning; VISION_CRATE CRR23 sentence | header, §4 | Covered |

## 2. Facts Verified Against Code
| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| Part A key read entry points | `crates/biometric-store/src/crypto.rs` | `read_existing_key`, `open_key_for_rotation`, `create_staged_key`, `read_staged_key` | Yes |
| Rotation driver steps | `crates/biometric-store/src/rekey.rs`, `crates/evidence-store/src/rekey.rs` | open+handle, staged, preflight, rewrite, verify, rename, overwrite | Yes |
| Daemon init literal order (KPR17, SORT-S4) | `crates/daemon/src/pipeline.rs::initialize_pipeline` | lock, `refuse_mint_over_data(` x2, `MasterKey::load_or_create(` | Yes: the sealed branch comes first, as an alternative, keeping the literals |
| GUI contract KPR16 | `crates/gui/src/store_mode.rs::resolve_gui_store` | contains `load_or_create_for_store(` | Yes: kept in the plain branch |
| Unit sandbox | `packaging/soos-daemon.service` | `DevicePolicy=closed`, video only; `io.systemd.Credentials` inaccessible; `ProtectSystem=strict` | Yes: the TPM node must be allowed |
| `LoadCredential*=` missing-file rule | `systemd.exec(5)` (systemd 262) | missing is non-fatal only for the credstore search-path form | Yes: justifies the subprocess choice |
| `--tpm2-pcrs=` empty = no PCRs; a signed policy key is used automatically | `systemd-creds(1)` | as stated | Yes: seal refuses while `tpm2-pcr-public-key.pem` exists |
| Evidence key format | `crates/evidence-store/src/crypto.rs` | 32 raw bytes, same validation as the master key | Yes: byte-level sealing helpers serve both |

## 3. Pillar Analysis
### Pillar 1 — Architecture & threat model
- Scenario: the opt-in silently binds to PCR 11 through an installed signed-policy key. Result: FINDING (MAJOR, fixed in spec §1: seal refuses while such a key exists; owner question recorded).
- Scenario: a stolen laptop. Result: residual accepted by D1 (no PCR binding), documented.
### Pillar 2 — PAM deadline & concurrency
- PAM untouched. Daemon start: key-lock wait 30 s + two decrypts bounded by 10 s each = 50 s < `TimeoutStartSec=60`. Result: PASS (tight; noted in the ADR).
- Seal/unseal take the exclusive key lock: no holder can read a half-transitioned key. Result: PASS.
### Pillar 3 — Panic safety & fail-closed
- Scenario: crash between writing `S` and removing `K`. Result: PASS: both present → `KeySealIncomplete` for every loader; the command resumes after verifying equality.
- Scenario: overwriting `K` before its unlink would leave a garbage `K` next to `S`. Result: FINDING (MAJOR, fixed in spec §2: unlink first, overwrite through the kept handle).
- Scenario: a child that never exits or floods stdout. Result: PASS: timeout + kill, `take(max + 1)`.
### Pillar 4 — Dependencies
- No new crate (`std::process`, existing `zeroize`, `nix`, `getrandom`). Result: PASS.
### Pillar 5 — Data confidentiality
- The child's stdout holds the decrypted key: `Zeroizing` buffer; stderr discarded; errors carry the exit status only. Result: PASS.
### Pillar 6 — Test integrity
- Existing contracts kept unchanged: KPR1–KPR19 (rotation, plain paths), SORT-S4, and the signatures of `rekey_template_store`, `rekey_snapshot_store`, `run_rekey`, `open_store_for_write` (new `_with` variants beside them).

## 4. Findings
- **[MAJOR]** Unlink-then-overwrite ordering for the retired plain key — spec amended.
- **[MAJOR]** Signed PCR policy auto-binding — spec amended (refusal).
- **[MINOR]** The daemon start budget is tight (50 s of 60 s) — documented.

## 5. Verdict
VALIDATION_VERDICT: APPROVED

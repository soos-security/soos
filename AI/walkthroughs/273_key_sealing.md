# Walkthrough 273 — Opt-in TPM2 Sealing of the Store Keys

- **Date**: 2026-12-02
- **Issue**: GitHub #501 `BSTO-03` (security review 2026-11-10, batch 17 part B; tracking #494 /
  #477). No backlog id — **Branch**: `feat/store-key-sealing` (from `origin/main` `f345d23`)
- **Spec**: `AI/architect_spec_key_sealing.md`; plan gate `AI/plan_evaluator_report.md`
  (APPROVED)
- **Matrix criteria**: KSL1–KSL17 and KSL19 verified, KSL18 pending (real TPM2 host, owner hardware task)
- **ADR**: "[2026-12-02] Opt-in TPM2 Sealing of the Store Keys"

## 1. Context

Part A (walkthrough 269) documented that encryption at rest does not protect a disk, an image or
a backup of `/var/lib/soos`, because `master.key` and `evidence.key` sit next to the data. Owner
decision D1 chose an explicit opt-in: seal both keys with `systemd-creds` using the host key plus
the TPM2, without PCR binding, so a copied disk or backup no longer carries a usable key. Plain
key files stay the default and the only path without TPM2 or systemd.

## 2. Phases

- **Architect**: byte-level sealing module in `soos-biometric-store` (`sealing.rs`) serving both
  key files (same 32-byte format); `CredentialSealer` trait with the production `SystemdCreds`;
  crash-safe `seal_key_file` / `unseal_key_file`; `unseal_key_if_sealed` for every key holder;
  a `RotationKeyCustody` trait in both store crates so `rekey` keeps the part A protocol.
- **Plan gate**: two MAJOR findings fixed in the spec before tests — unlink the retired form
  before overwriting it (an overwrite first would leave a garbage key next to the credential),
  and refuse sealing while a signed PCR policy key exists (`systemd-creds` would bind to PCR 11
  automatically, against D1).
- **Tester**: KSL1–KSL14 behaviour tests with a fake sealer and a stand-in program
  (hardware-free, `AI/MOCK_STRATEGY.md`); KSL15–KSL17 static contracts.
- **Auditor** constraints: (1) no `unwrap`/`expect`/`panic` in the new production code; (2)
  `systemd-creds` from an absolute path, argv only, `env_clear`, stderr to `/dev/null`, stdout
  bounded with `take(max + 1)`, deadline with `kill` + `wait`, stdin EPIPE tolerated; (3)
  decrypted keys only in `Zeroizing` / `MasterKey`; the child's output never in an error or a
  log; (4) every new file `O_CREAT | O_EXCL | O_NOFOLLOW`, `0600`, synced, directory synced; (5)
  sealed files validated on the descriptor (regular, root/euid, no group/world bit, bounded
  size); (6) no `unsafe`; (7) the part A literals of `initialize_pipeline` (KPR17, SORT-S4) kept;
  (8) `rotation_pending` covers the staged credential. CLEARED.
- **Developer**: implementation below; all contracts green on the first run.

## 3. What Changed

- `crates/biometric-store/src/sealing.rs` (new): constants, `KeyStorage`, `CredentialSealer`,
  `SystemdCreds` (`check_available`: program, systemd >= 250, `has-tpm2` through `systemd-analyze`
  with the `systemd-creds` fallback, no signed policy key),
  `run_bounded`, `seal_key_file` / `unseal_key_file` (write, sync, verify, `link`, then unlink and
  overwrite the old form), `unseal_key_if_sealed`, `SealedKeyCustody`.
- `rekey.rs` of both store crates: `RotationKeyCustody`, `PlainKeyCustody`,
  `rekey_*_store_with`; `rekey_template_store` / `rekey_snapshot_store` delegate with the plain
  custody, so the part A steps are byte-for-byte the same sequence.
- `keys.rs` (biometric): `rotation_pending` also reports `<key>.cred.next`.
- New errors: `SealingUnavailable`, `KeySealIncomplete`, `SealedKeyMismatch`,
  `CredentialCommand`.
- `soos-enroll`: `keys seal --tpm2` / `keys unseal` (`src/keys.rs`, exit 75 with a stop/start
  hint while a key holder runs, TPM-clear warning after a seal), `run_rekey_with_sealer`
  (sealed stores rotate through `SealedKeyCustody`; evidence through an adapter),
  `open_store_for_write_with`, sealed-first loads in the full service and the migration readers.
- `soos-daemon` `initialize_pipeline` and `soos-gui` system store: sealed-first loads.
- `packaging/soos-daemon.service`: `DeviceAllow=/dev/tpmrm0 rw` (only addition). The daemon runs
  `systemd-creds decrypt` itself instead of `LoadCredentialEncrypted=` (reasons in the ADR).
  Owner-approved test amendment (Q1, 2026-12-02, row KSL19): the existing allowlist test
  `systemd_hardening_tests::test_unit_keeps_peer_proc_and_camera_access` accepts exactly this one
  more entry; every other device allowance, `/dev/tpm0` included, still fails it.
- Purge/scan: `uninstall.sh`, Debian `postrm`, RPM/Arch hints, `secret_scan.sh`.
- Docs: store crates, packaging §7.3.1 and §8 table, `ENROLLMENT_CLI.md`, `ARCHITECTURE.md`
  unit excerpt, and the CRR23 sentence in `Docs/VISION_CRATE.md`.

## 4. Owner Decisions on This Delivery (2026-12-02)

- **Q1**: the allowlist amendment above is approved (owner-approved test amendment, KSL19).
- **Q2**: sealing keeps refusing while a signed PCR policy key `tpm2-pcr-public-key.pem` exists.
- **Q3**: KSL18 (real TPM2 host) stays an owner hardware task.
- **Q4**: the TPM2 support check prefers `systemd-analyze has-tpm2` (`SYSTEMD_ANALYZE_PATHS`,
  same bounded runner) and falls back to `systemd-creds has-tpm2` when `systemd-analyze` is
  absent or fails (an older one has no such verb); test
  `test_ksl11_has_tpm2_prefers_systemd_analyze_then_falls_back_to_systemd_creds`.

## 5. Fail-Closed Review

Every sealing error ends in a daemon that does not start (PAM returns `PAM_IGNORE`, the password
prompt follows) or a CLI that exits non-zero with the keys unchanged. A sealed store never
reaches key minting. PAM code is untouched.

## 6. Residuals

- A TPM2 clear, a firmware TPM reset, a mainboard swap or the loss of
  `/var/lib/systemd/credential.secret` loses a sealed host's templates and evidence (re-enroll).
- No PCR binding: a whole stolen computer that boots normally still decrypts the key.
- Backups taken before sealing keep the plain keys; `rekey` after sealing retires them.
- KSL18: validation on a real TPM2 host (seal, reboot, daemon start, unseal) is pending; CI has
  no TPM.

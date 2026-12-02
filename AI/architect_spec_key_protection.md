# Architect Spec — Key Protection at Rest and a Rekey Path

- **Issue**: GitHub #494 (security review 2026-11-10, remediation batch 17, tracking #477)
- **Findings**: #501 `BSTO-03`, #572 `PPHY-04`, #635 `XCRY-01` (all INFO)
- **Branch**: `feat/store-key-protection` (GitHub-only review findings: not registered in `BRANCH_TO_ISSUE`)
- **Base**: `origin/main` `ee96b13`
- **Matrix rows**: KPR1-KPR14 (component `key-protection`)
- **Walkthrough**: `AI/walkthroughs/269_key_protection.md`
- **Scope of this branch**: Part A only (§3). #572 and #635 are fixed in full; #501 is fixed on
  the documentation side only and stays open (`Refs #501`) until Part B (§4, decided, delivered
  in a follow-up PR).

## 0. Owner decisions (2026-12-02)

- **D1 (Q1, sealing mechanism)**: option **B2 as an explicit opt-in**: `soos-enroll keys seal
  --tpm2` / `soos-enroll keys unseal`, `systemd-creds` with the host key plus TPM2
  (`--with-key=host+tpm2`), **no PCR binding**. Plain key files stay the default and the only
  path without TPM or systemd. Delivered in a follow-up PR, not in this branch.
- **D2 (Q2)**: `delete` only suggests `rekey`; no automatic rotation after `delete`.
- **D3 (Q3)**: Part A proceeds in this branch now, designed so that Part B plugs in without
  changing the rekey protocol.

## 1. Scope and fix-design caveats

- C1 (#501): the confirmed gap is a documentation one: nothing states that encryption at rest
  does not protect against a holder of the disk, a disk image or a backup of `/var/lib/soos`
  while `master.key` sits next to the templates. The `delete` success message must stop
  implying that residual copies are protected. Sealing (D1) is optional hardening and needs the
  ADR recorded here.
- C2 (#572): no `mlockall` covers hibernation; the doc must say so and require encrypted
  swap/resume or no hibernation. `mlockall` in `soos-enroll` and `soos-gui` (system store as
  root) goes through the safe `nix::sys::mman::mlockall` (feature `mman` of the existing
  workspace `nix = 0.29`; no new crate, no `unsafe`).
- C3 (#635): per-user crypto-erasure stays an accepted residual of ADR 2026-09-30 "Biometric
  Template Erasure Model". Rekey only helps against a key-only leak or live-disk residue after
  the old key is destroyed; it does **not** help when a pre-rekey backup holds both the old key
  and the old ciphertext. Docs and CLI output say so. Refusing to mint a key while data exists
  is a usability hardening (the current re-mint is already fail-closed).
- C4 (task constraints): key material never becomes unreadable by mistake (crash-safe, old key
  kept until every rewritten file is verified under the new key); keys never logged or printed;
  files created with safe modes and no TOCTOU; no change weakens PAM fail-closed behaviour.

## 2. Blast radius

| Area | Files | Change |
|---|---|---|
| biometric-store | `src/crypto.rs`, `src/keys.rs` (new), `src/rekey.rs` (new), `src/store.rs`, `src/error.rs`, `src/lib.rs` | key lock, staged key, store-aware loading, template rekey |
| evidence-store | `src/crypto.rs`, `src/rekey.rs` (new), `src/store.rs`, `src/error.rs`, `src/lib.rs` | store-aware loading, snapshot rekey |
| enrollment-cli | `src/args.rs`, `src/service.rs`, `src/main.rs`, `src/lib.rs`, `src/memory.rs` (new), `Cargo.toml` (`nix` feature `mman`) | `rekey`, key lock in store builds, no silent minting, delete text, `mlockall` |
| gui | `src/store_mode.rs` | key lock + store-aware loading for the system store, `mlockall` as root |
| daemon | `src/pipeline.rs` | shared key lock before any key, refuse an unfinished rotation, no silent minting |
| scripts / packaging | `scripts/uninstall.sh`, `packaging/debian/postrm`, `packaging/rpm/soos.spec`, `packaging/arch/soos.install`, `scripts/secret_scan.sh` | purge and hints cover `*.key.next` |
| unit | `packaging/soos-daemon.service` | unchanged: every new file is under `/var/lib/soos` (`ReadWritePaths=` already) |
| docs | `Docs/BIOMETRIC_STORE_CRATE.md`, `Docs/EVIDENCE_STORE_CRATE.md`, `Docs/ENROLLMENT_CLI.md`, `Docs/MEMORY_PROTECTION_AND_SWAP.md`, `Docs/PACKAGING_AND_PROVISIONING.md` | honesty paragraphs, rekey procedure |
| registers | `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `tests/invariants/src/key_protection_contract.rs` | ADR, matrix section, static contracts |

## 3. Part A

### 3.1 Honest documentation and CLI text (#501 docs side, #635)

- `soos_enrollment_cli::DELETE_SUCCESS_MESSAGE` (one `pub const`, used by `main.rs`):
  `[OK] Biometric template overwritten (best effort) and removed. Residual copies (snapshots,
  backups, flash spare blocks) stay decryptable while the current master key exists; run
  'soos-enroll rekey' to retire that key, and use full-disk encryption for a hard guarantee.`
  It never says "unrecoverable", "securely" or "stay encrypted" (invariant).
- `Docs/BIOMETRIC_STORE_CRATE.md` and `Docs/EVIDENCE_STORE_CRATE.md` gain a section headed
  "What encryption at rest does not protect": without full-disk encryption the key file is read
  together with the data; a disk, image, snapshot or backup of `/var/lib/soos` decrypts every
  template / snapshot; exclude `/var/lib/soos` from backups or protect the keys separately;
  TPM sealing is the decided opt-in follow-up (D1). `Docs/PACKAGING_AND_PROVISIONING.md` points
  to it.
- `Docs/ENROLLMENT_CLI.md`: key destruction is all-or-nothing; per-user crypto-erasure is
  impossible while other users stay enrolled; `rekey` retires the old key and does not protect
  a backup taken before it.

### 3.2 Hibernation and root CLIs (#572)

- `Docs/MEMORY_PROTECTION_AND_SWAP.md`: the sentence "`mlockall` does not protect against
  hibernation" plus "encrypted swap and resume devices, or no hibernation"; scope: the daemon,
  `soos-enroll` and `soos-gui` (system store as root) lock their memory; `soos-admin` holds no key.
- `soos_enrollment_cli::memory::lock_process_memory_best_effort() -> bool`:
  `nix::sys::mman::mlockall(MCL_CURRENT | MCL_FUTURE)`; `true` on success. `soos-enroll`
  calls it right after the root check for every subcommand; on `false` it prints
  `MEMORY_LOCK_REFUSED_WARNING` (one fixed line on stderr) and goes on (exit status unchanged).
  `soos-gui` calls the same function only when `resolve_gui_store` returns `GuiStore::System`,
  logging the same fixed text at `warn` on refusal; never for `--dev-store` or Polkit mode.

### 3.3 No silent key minting (#635 verifier correction)

`MasterKey::load_or_create_for_store(key_path, store_dir)` in both store crates:
- key file present → validated read (unchanged rules);
- key file missing and the store holds data → `MissingKeyWithData { key_path }`, nothing
  created; "data" = (biometric) any regular file named `<uid>.cbor.enc` in `store_dir`;
  (evidence) any regular `*.enc` file in a real `YYYY-MM-DD` partition of `store_dir`;
- key file missing and no data (store missing or empty) → today's minting;
- probe bounded by `MAX_KEY_PROBE_ENTRIES = 65_536` entries in total; reaching the bound, or an
  unreadable directory, counts as "data present" (fail closed: error, no key).

`MasterKey::refuse_mint_over_data(key_path, store_dir)` is the guard alone. The daemon (both keys)
and the `soos-enroll` builders call it immediately before `MasterKey::load_or_create`, because
the existing contract SORT-S4 checks that literal call after the ONNX Runtime provider check;
`EvidenceStore::open` and the `soos-gui` system store call `load_or_create_for_store`. `load_or_create` keeps its behaviour (tests and
`--dev-store`).

### 3.4 Key lock and staged key (shared by Part A and Part B)

In `soos-biometric-store` (`src/keys.rs`), re-exported:
```rust
pub const KEY_LOCK_FILE_NAME: &str = ".keys.lock";
pub const STAGED_KEY_SUFFIX: &str = ".next";
pub fn key_lock_path(master_key_path: &Path) -> PathBuf;   // <parent>/.keys.lock
pub fn staged_key_path(key_path: &Path) -> PathBuf;        // <key_path>.next
pub struct KeyLock { /* Flock<File> */ }                   // Debug: "KeyLock"
impl KeyLock {
    pub fn acquire_shared(lock_path: &Path, wait: Duration) -> Result<Self, BiometricStoreError>;
    pub fn try_acquire_exclusive(lock_path: &Path) -> Result<Self, BiometricStoreError>;
}
impl BiometricStore { pub fn with_key_lock(self, lock: KeyLock) -> Self; }
```
- Lock file opened `O_RDWR | O_CREAT | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`, mode `0600`,
  accepted only when the open descriptor is a regular file owned by root or the euid with no
  group/other bit (else `KeyError`, nothing changed). Missing parents are created like key
  parents (`KEY_PARENT_DIR_MODE`). Content is never written.
- `acquire_shared`: polls `LOCK_SH | LOCK_NB` every 10 ms up to `wait`; past it
  `KeyRotationInProgress`. `try_acquire_exclusive`: one `LOCK_EX | LOCK_NB`; contention →
  `KeyInUse`.
- **Holders of the shared lock** (every process that holds a store key and may write with it):
  the daemon (for its lifetime, `DAEMON_KEY_LOCK_WAIT = 30 s` < `TimeoutStartSec=60`, before
  any key is read), `soos-enroll` store builds (`STORE_LOCK_TIMEOUT` = 5 s, attached to the
  `BiometricStore` it opens), `soos-gui` system store (attached likewise). `migrate` does not take
  it: with a stale key it only fails to decrypt and never writes.
- **Unfinished rotation**: after taking the shared lock, the daemon, `soos-enroll` store builds
  and the GUI system store refuse with `KeyRotationInProgress` when `staged_key_path(master)` or
  (evidence enabled) `staged_key_path(evidence)` exists. The daemon therefore does not start
  (fail closed → `PAM_IGNORE`); the message names `soos-enroll rekey`.

### 3.5 `soos-enroll rekey` (#635)

```
soos-enroll rekey [--format table|json] [--evidence-dir P] [--evidence-key-file P]
```
(global `--key-file`, `--biometrics-dir`). Root only. Rotates `master.key` and, when
`evidence.key` exists, `evidence.key` (a missing evidence key is reported as skipped, nothing
created). Steps:
1. `KeyLock::try_acquire_exclusive(key_lock_path(master))`; `KeyInUse` → exit 75 with
   `REKEY_DAEMON_RUNNING_HINT` ("stop soos-daemon and close soos-gui: systemctl stop
   soos-daemon; soos-enroll rekey; systemctl start soos-daemon"). The CLI never runs `systemctl`.
2. Per store: `rekey_template_store(bio_dir, key_path)` /
   `rekey_snapshot_store(evidence_dir, evidence_key_path)` (protocol §3.6).
3. Output: counts (`rewritten`, `already_current`, `resumed`, `old_key_overwritten`) and the
   C3 reminder; never key bytes, fingerprints or file contents. Any store error → exit 1.

### 3.6 Crash-safe rotation protocol (per store; key `K`, staged `K.next`)

Caller holds the exclusive key lock; the function takes the store lock (biometric directory
`flock` / evidence base-directory `flock`) for the whole pass.
1. Open `K` `O_RDWR | O_NOFOLLOW | O_NONBLOCK`, validate on the descriptor (rules of
   `read_existing_key`), read `k_old`, keep the handle `H_old`. Missing `K` → `Io(NotFound)`.
2. `K.next` exists → resume: validate and read `k_new`. Else generate `k_new`, write it to
   `K.next` (`O_CREAT | O_EXCL | O_NOFOLLOW`, `0600`), `fsync` file and directory.
3. **Pre-flight, no write**: list the store (bounded); each file must decrypt (and decode) with
   `k_new` (already current) or `k_old` (to rewrite). A file readable with neither →
   `RekeyUndecryptable { path }`; nothing is rewritten; a `K.next` created by this run is
   overwritten and removed, a resumed one is kept.
4. **Rewrite**: each file under `k_old` is decrypted, re-encrypted with `k_new` in the bound v2
   envelope, written to a temporary file (`O_CREAT | O_EXCL | O_NOFOLLOW`, `0600`, `fsync`),
   renamed over the original only if the path still holds the inode read, directory `fsync`;
   the old inode is overwritten best effort. Snapshot: the temporary file is read back and
   decrypted with `k_new` before the rename; template: re-read with `k_new` after the rename and
   compared with the decoded original. A failure stops the run with both keys kept.
5. **Verify**: every listed file must decrypt with `k_new`; else `RekeyIncomplete` (both keys
   kept; re-run resumes).
6. **Commit**: `rename(K.next, K)`, directory `fsync`; then overwrite `H_old` in place
   (3 CSPRNG passes, `fsync` each, best effort, reported as `old_key_overwritten`).
A crash before step 6 leaves `K` = old, `K.next` = new, files under either: the next run
resumes. A crash after the rename leaves `K` = new and every file under it.

Report types: `soos_biometric_store::KeyRotationReport` and
`soos_evidence_store::KeyRotationReport` `{ rewritten: usize, already_current: usize, resumed:
bool, old_key_overwritten: bool }`.

### 3.7 Error variants

`soos-biometric-store::BiometricStoreError` and `soos-evidence-store::EvidenceStoreError` gain
`MissingKeyWithData { key_path: PathBuf }`, `KeyRotationInProgress`, `RekeyUndecryptable {
path: PathBuf }`, `RekeyIncomplete(String)`; the biometric crate also `KeyInUse`. `Display`
shows paths and counts only. `EnrollmentCliError` maps `KeyInUse` to exit 75 in `main`.

### 3.8 Purge, scan and packaging

`destroy_keys` (`scripts/uninstall.sh`) and the Debian `postrm` purge list also destroy
`master.key.next` and `evidence.key.next` first; RPM/Arch removal hints name them;
`scripts/secret_scan.sh` flags `*.key.next`.

## 4. Part B — opt-in TPM sealing (decided D1, follow-up PR)

`systemd-creds encrypt --with-key=host+tpm2` with no PCR policy, opt-in through
`soos-enroll keys seal --tpm2` / `keys unseal`; the daemon reads a sealed key through
`LoadCredentialEncrypted=`; the CLIs and the GUI decrypt through `systemd-creds decrypt` as root.
Plug-in points left by Part A: every key read goes through `read_existing_key` /
`load_or_create_for_store` / the rotation open of §3.6 step 1; step 2 writes `K.next` and step 6
renames it, so a sealed store seals `K.next` and renames the sealed file without changing the
protocol. Trade-offs accepted with D1: a TPM clear or mainboard swap makes the sealed host's
templates and evidence unreadable (fail closed: password fallback, re-enroll); a whole stolen
laptop is not covered without a PCR policy.

## 5. Fail-closed check

Every new error (missing key with data, rotation in progress, key in use, undecryptable file,
incomplete rotation) ends in a daemon that does not start or a CLI that exits non-zero; no path
yields `Allow`. PAM code is untouched. The daemon's 30 s wait is start-time only.

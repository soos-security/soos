# Architect Spec — Key Protection at Rest and a Rekey Path

- **Issue**: GitHub #494 (security review 2026-11-10, remediation batch 17, tracking #477)
- **Findings**: #501 `BSTO-03`, #572 `PPHY-04`, #635 `XCRY-01` (all INFO)
- **Branch**: `feat/store-key-protection` (GitHub-only review findings: not registered in `BRANCH_TO_ISSUE`)
- **Base**: `origin/main` `ee96b13`
- **Matrix rows**: KPR1-KPRn (component `key-protection`, numbered by the tester)
- **Walkthrough**: `AI/walkthroughs/269_key_protection.md` (reserved)
- **Status**: **Part A specified, Part B blocked on an owner decision (§6).** No test or
  production code is written until the owner answers §6; Part A does not depend on the answer
  except for the hook described in §4.6.

## 1. Scope and fix-design caveats

The issue lists three changes: seal `master.key` / `evidence.key` with `systemd-creds` or a
TPM, add a rekey command, document hibernation and the root CLIs. The verifier notes bind the
design:

- C1 (#501): the confirmed gap is a documentation one: nothing states that encryption at rest
  does not protect against a holder of the disk, a disk image or a backup of `/var/lib/soos`
  while `master.key` sits next to the templates. The `delete` success message must stop
  implying that residual copies are protected. Sealing is *optional hardening* that "needs an
  ADR, because it affects recovery when the TPM is cleared and the root CLIs (soos-enroll,
  soos-gui) that read the key directly".
- C2 (#572): no `mlockall` covers hibernation; the doc must say so and require encrypted
  swap/resume or no hibernation (ADR 2026-11-20 "Unit Sandboxing and Core-Dump Protection"
  item 1 already records hibernation as a documented residual). `mlockall` in `soos-enroll` and
  `soos-gui` store mode is the "deeper" fix; the crates are `#![forbid(unsafe_code)]`, so it must
  go through a safe wrapper (`nix::sys::mman::mlockall`, feature `mman` of the existing
  workspace `nix = 0.29`; no new crate).
- C3 (#635): per-user crypto-erasure is an accepted residual of ADR 2026-09-30 "Biometric
  Template Erasure Model" (single key, per-template keys rejected). Rekey only helps against a
  key-only leak or live-disk residue after the old key is destroyed; it does **not** help when a
  pre-rekey backup holds both the old key and the old ciphertext. Docs and CLI output must state
  this precondition honestly. A removed key being re-minted is fail-closed today (templates fail
  to decrypt → `PAM_IGNORE`); refusing to mint while templates exist is a usability hardening.
- C4 (task constraints): key material must never become unreadable by mistake (crash-safe,
  atomic, old key kept until the new one is verified against every rewritten file); keys are
  never logged or printed; files created with safe modes and no TOCTOU (`O_CREAT | O_EXCL`,
  `O_NOFOLLOW`, checks on the open descriptor, `link(2)`/`rename(2)` publication, directory
  `fsync`); no change may weaken PAM fail-closed behaviour (every new error ends in a daemon
  that refuses the request or does not start → `PAM_IGNORE`, never `Allow`).

## 2. Blast radius

| Area | Files | Change |
|---|---|---|
| biometric-store | `src/crypto.rs`, `src/store.rs`, `src/error.rs`, `src/lib.rs` | rekey primitives, `load_or_create_if_empty`, staged-key helpers |
| evidence-store | same files | same primitives for `evidence.key` and snapshots |
| enrollment-cli | `src/args.rs`, `src/service.rs`, `src/main.rs`, `src/lib.rs` | `rekey` subcommand, no silent minting, honest `delete` text, best-effort `mlockall` |
| gui | `src/store_mode.rs`, `src/main.rs` | no silent minting on the system store, best-effort `mlockall` in store mode as root |
| daemon | `src/pipeline.rs`, `src/main.rs` | no silent minting with templates present; refuse start during an unfinished rekey (shared key lock) |
| scripts / packaging | `scripts/uninstall.sh`, `packaging/debian/postrm`, `packaging/rpm/soos.spec`, `packaging/arch/soos.install`, `scripts/secret_scan.sh` | purge and hints also destroy `*.key.next` and the lock file |
| unit | `packaging/soos-daemon.service` | nothing new: every new file lives in `/var/lib/soos` (`ReadWritePaths=/var/lib/soos` already) |
| docs | `Docs/BIOMETRIC_STORE_CRATE.md`, `Docs/EVIDENCE_STORE_CRATE.md`, `Docs/ENROLLMENT_CLI.md`, `Docs/MEMORY_PROTECTION_AND_SWAP.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `AI/ARCHITECTURE.md` (threat model line) | honesty paragraphs, rekey procedure |
| registers | `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `tests/invariants/src/lib.rs` (`key_protection_contract`) | ADR, matrix section, static contracts |

## 3. Part A — decision-independent changes

### 3.1 Honest documentation and CLI text (#501, #635)

- `crates/enrollment-cli/src/main.rs` `delete` success line becomes exactly:
  `[OK] Biometric template overwritten (best effort) and removed. Residual copies (snapshots,
  backups, flash spare blocks) stay decryptable while the current master key exists; run
  'soos-enroll rekey' to retire that key, and use full-disk encryption for a hard guarantee.`
  (single `pub const DELETE_SUCCESS_MESSAGE: &str` in `soos_enrollment_cli`, used by `main.rs`
  and the invariant).
- `Docs/BIOMETRIC_STORE_CRATE.md` §1 gains a "What encryption at rest does not protect"
  paragraph: without full-disk encryption the key file is readable together with the data; a
  disk, image, snapshot or backup of `/var/lib/soos` decrypts every template; exclude
  `/var/lib/soos` from backups or protect `master.key` separately; offline write access is out
  of scope (it already compromises `/etc/shadow` and PAM). Same paragraph (evidence wording) in
  `Docs/EVIDENCE_STORE_CRATE.md` and a short pointer in `Docs/PACKAGING_AND_PROVISIONING.md`.
- `Docs/ENROLLMENT_CLI.md` §1 "Template Erasure (honest scope)": key destruction is
  all-or-nothing; per-user crypto-erasure is impossible while other users stay enrolled;
  `rekey` retires the old key for future exposure only and does not protect a backup taken
  before it.

### 3.2 Hibernation and root CLIs (#572)

- `Docs/MEMORY_PROTECTION_AND_SWAP.md` §1/§2: one explicit sentence "`mlockall` does not
  protect against hibernation: the suspend-to-disk image contains every page, locked or not;
  encrypted swap and resume devices, or no hibernation, are required." Scope sentence: the
  daemon locks its whole address space; `soos-enroll` and `soos-gui` (store mode, root) lock
  theirs best effort (below); `soos-admin` holds no key.
- New `soos_enrollment_cli::memory::lock_process_memory_best_effort() -> bool` (safe,
  `nix::sys::mman::mlockall(MCL_CURRENT | MCL_FUTURE)`), called first in `soos-enroll` `main`
  for every subcommand that loads a key (`enroll`, `import`, `verify`, `delete`, `list`,
  `migrate`, `rekey`); a refusal prints one fixed-text warning on stderr
  (`Warning: memory locking refused; key material may reach swap. Use encrypted swap.`) and
  never changes the exit status. `soos-gui` calls the same helper (re-exported, no duplicate) only
  when it opens the **system** store as root, never for `--dev-store` or the Polkit path (a GUI
  locking every GPU mapping of an unprivileged session is pointless and risky).
  Note: `MCL_FUTURE` with ONNX models loaded is the same footprint the daemon already locks.
- ADR 2026-09-30 "Swap Protection Is `mlockall` Only" is amended (new ADR line, old text kept):
  production page locking now covers the two root CLIs through the safe `nix` wrapper.
  `daemon_docs_contract::test_memory_protection_doc_only_claims_wired_layers` stays a contract.

### 3.3 No silent key minting (#635 verifier correction)

- New `MasterKey::load_or_create_for_store(key_path, store_dir) -> Result<MasterKey, _>` in
  both store crates: if the key file exists → `read_existing_key`; if it is missing and the
  store directory holds at least one `*.cbor.enc` (biometric) / `*.webp.enc` in a date
  partition (evidence) → `Err(KeyError::MissingKeyWithData)` with a fixed message naming the
  restore-or-purge choice, no file created; if it is missing and the store is empty or absent
  → today's minting (`publish_new_key`). The probe is bounded (reuse
  `MAX_ENROLLMENT_PROBE_ENTRIES`; reaching the bound counts as "data present" → fail closed).
- Callers switched: daemon `pipeline.rs` (both keys), `soos-enroll` `enroll`/`import`
  (`service.rs` 1958/2023), `soos-gui` system store. `load_or_create` stays (tests and the
  `--dev-store` path keep using it; no existing test changes).
- Daemon effect: missing key + templates → start fails with the fixed error (journal), PAM gets
  no socket → `PAM_IGNORE`. Same fail-closed outcome as today, minus the silent loss of the
  restore option.

### 3.4 `soos-enroll rekey` (#635)

```
soos-enroll rekey [--biometric] [--evidence] [--evidence-dir P] [--evidence-key P]
                  [--key-file P] [--biometrics-dir P] [--format table|json]
```
No flag → both stores (evidence skipped silently when `evidence.key` is missing, as `migrate`
does). Root only (existing root check). Output reports counts only (rewritten, already under
the new key, skipped), never a key, a fingerprint of a key, or a UID-to-key mapping.

**Daemon exclusion (shared key lock).** New lock file `<state>/.keys.lock`
(`/var/lib/soos/.keys.lock`, `pub const KEY_LOCK_FILE_NAME` in `soos-biometric-store`), opened
`O_RDWR | O_CREAT | O_NOFOLLOW | O_CLOEXEC`, mode `0600`, accepted only if the open descriptor is a
regular file owned by root or the euid with no group/other bits (same validation as key files).
- `soos-daemon` takes `flock(LOCK_SH)` before loading any key and holds it for its lifetime.
  It waits at most `KEY_LOCK_START_WAIT = 30 s` (< `TimeoutStartSec=60`), then fails the start
  with a fixed error ("a key rotation is in progress"): fail closed, `Restart=` retries.
- `rekey` takes `flock(LOCK_EX | LOCK_NB)`; contention → exit 75 (`EX_TEMPFAIL`) with
  `soos-daemon is running: run 'systemctl stop soos-daemon', then 'soos-enroll rekey', then
  'systemctl start soos-daemon'.` The CLI never runs `systemctl` itself.
- This closes the race of a daemon writing evidence with the old key after the pass, and a
  daemon starting mid-rotation. `enroll`/`delete`/`import` keep their store `flock`; `rekey`
  also takes the store lock (biometric directory `flock`, evidence base-directory `flock`) for
  the whole pass.

**Crash-safe protocol (per store, key path `K`, staged path `K.next`):**
1. Under both locks, open and validate `K` with `O_RDWR | O_NOFOLLOW` (retained handle `H_old`,
   same validation as `read_existing_key`), read `k_old`.
2. If `K.next` exists → **resume**: validate it like a key file and read `k_new`. Else generate
   `k_new`, write it to `K.next` with `O_CREAT | O_EXCL`, `0600`, `fsync`, directory `fsync`.
   From here until step 6 both keys exist on disk.
3. **Pre-flight (no write)**: every file of the store must decrypt with `k_old` or `k_new`
   (template: bound or legacy envelope, AAD/UID check as today; snapshot: same). Any file that
   decrypts with neither → abort, exit 1, nothing written, `K.next` kept only if it pre-existed
   (a fresh `K.next` from step 2 is removed with an overwrite, since no file uses it yet). The
   message names the file path, never key material. Bounds: existing listing limits of the
   stores (`MAX_ENROLLMENT_PROBE_ENTRIES`, evidence partition limits); reaching a bound aborts.
4. **Rewrite**: for each file still under `k_old`, decrypt, re-encrypt with `k_new` as the bound
   v2 envelope (legacy v1 is upgraded on the way), write to a temp file in the same directory
   (`O_CREAT | O_EXCL`, `0600`, `fsync`), **read it back and decrypt with `k_new`, compare the
   plaintext** (constant-time not required, zeroized buffers), then atomic `rename` over the
   original (expected-inode check as `migrate_template` does) and directory `fsync`. The old
   inode is overwritten best effort through a retained handle, as `enroll` replacement does.
5. **Verify**: re-list the store; every file must decrypt with `k_new`. Any failure → stop
   before step 6, exit 1, both keys kept, message "rekey incomplete; run 'soos-enroll rekey'
   again" (re-run resumes at step 2).
6. **Commit**: `rename(K.next, K)` (atomic replace), directory `fsync`. Then overwrite the old
   inode through `H_old` (3 CSPRNG passes, `fsync` each, best effort as the erasure ADR), close.
   A crash before the rename leaves `K` = old, `K.next` = new, files under either: the next run
   resumes. A crash after the rename leaves `K` = new and every file under `k_new`: done.
7. Release locks. The output reminds that backups taken before the rotation still decrypt
   with the old key held in them (C3).

Daemon start with `K.next` present (interrupted rekey, no running `rekey`): the daemon refuses
to start with "unfinished key rotation; run 'soos-enroll rekey'" (fail closed; files may be
under either key and evidence written with `k_old` would be lost on commit).

No automatic rekey after `delete`: the issue suggests it, but `delete` runs from `soos-gui`
through `pkexec` while the daemon is up, and rekey needs the daemon stopped. `delete` prints the
§3.1 hint instead. (Spec decision; the owner may overrule, §6 Q2.)

### 3.5 Error types (both store crates)

```rust
// soos-biometric-store (mirror in soos-evidence-store, its own error enum)
pub enum BiometricStoreError {
    // existing variants unchanged …
    /// The key file is missing while the store holds encrypted data (no key is minted).
    MissingKeyWithData { key_path: PathBuf },
    /// A key rotation is staged (`<key>.next` exists) or another process holds the key lock.
    KeyRotationInProgress,
    /// A stored file decrypts with neither the current nor the staged key.
    RekeyUndecryptable { path: PathBuf },
}
pub struct RekeyReport { pub rewritten: usize, pub already_current: usize, pub resumed: bool }
pub fn rekey_store(store_dir: &Path, key_path: &Path, lock_timeout: Duration)
    -> Result<RekeyReport, BiometricStoreError>;
pub const STAGED_KEY_SUFFIX: &str = ".next";
```
`Display` of every variant: paths and counts only. `Debug` of `MasterKey` stays redacted.

### 3.6 Purge, scan and packaging

`scripts/uninstall.sh --purge-data`, `packaging/debian/postrm` purge list, RPM/Arch removal
hints and `scripts/secret_scan.sh` also cover `master.key.next`, `evidence.key.next` (key
material, destroyed first with `shred -u`, links removed not followed) and `.keys.lock`
(ordinary removal). Invariants ILC* keep passing; new invariant checks the lists.

## 4. Part B — sealing the keys at rest (BLOCKED: owner decision §6 Q1)

Mechanism options and their trade-offs:

| Option | Protects against | Costs |
|---|---|---|
| B0 Plain file (today) + §3.1 docs | nothing beyond file modes | none; #501 closed as documented residual (verifier's "smallest fix") |
| B1 `systemd-creds --with-key=host` | a backup of `/var/lib/soos` alone | host secret `/var/lib/systemd/credential.secret` is on the same disk: no protection for a disk or `/var` holder |
| B2 `systemd-creds --with-key=host+tpm2`, no PCR policy | disk, image or backup taken off the machine; cross-host restore | TPM cleared / mainboard swap ⇒ **every template and evidence snapshot permanently unreadable** (fail-closed, re-enroll; evidence lost); no protection against a stolen whole laptop (TPM unseals without PCR policy); needs systemd ≥ 250 + tpm2-tss; two code paths (no TPM, `install.sh --skip-systemd`, containers keep plain files); `soos-enroll`, `soos-gui` and installers must call `systemd-creds encrypt/decrypt` as root subprocesses; rekey must re-seal; daemon loads via `LoadCredentialEncrypted=` |
| B3 B2 + PCR 7 (Secure Boot state) | also a stolen laptop booted from other media | firmware/Secure Boot change ⇒ keys lost as above, more often |
| B4 Passphrase wrap | everything offline | incompatible with unattended unlock at boot; rejected |

§4.6 hook in Part A: all key reads already go through `read_existing_key` /
`load_or_create_for_store`; Part B adds a `KeySource` (`PlainFile` | `SystemdCredential`) behind
those functions without changing Part A's rekey protocol (step 2 seals `K.next`, step 6
renames the sealed file).

## 5. Fail-closed check

Every new error path (missing key with data, rotation in progress, lock contention,
undecryptable file, sealing failure) ends with the daemon not serving or refusing a match →
`PAM_IGNORE`; no path yields `Allow`. PAM code is untouched. The daemon's shared lock wait (30 s)
stays inside `TimeoutStartSec=60` and outside the PAM latency budget (start-time only).

## 6. Owner questions

- **Q1 (blocking Part B)**: sealing mechanism. Recommendation: **B2 as an explicit opt-in**
  (`soos-enroll keys seal --tpm2`, reversible with `keys unseal`), plain file stays the default
  and the only path without TPM/systemd; no PCR policy. Rationale: real protection for disk and
  backup holders, while a TPM clear can never destroy templates or evidence on a host whose owner
  did not choose it. Alternative: B0 now (close #501 as documented residual) and track sealing in
  a follow-up issue.
- **Q2 (non-blocking)**: confirm that `delete` only hints at `rekey` instead of running it
  automatically (rekey needs the daemon stopped; `delete` runs from the GUI while it is up).
- **Q3 (non-blocking)**: confirm Part A may proceed in this branch before Q1 is answered.

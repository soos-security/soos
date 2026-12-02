# Architect Spec — Opt-in TPM2 Sealing of the Store Keys

- **Issue**: GitHub #501 `BSTO-03` (security review 2026-11-10, remediation batch 17 part B,
  tracking #494 / #477)
- **Branch**: `feat/store-key-sealing` (GitHub-only review finding: not registered in
  `BRANCH_TO_ISSUE`)
- **Base**: `origin/main` `f345d23` (part A, `AI/architect_spec_key_protection.md`, merged)
- **Owner decision**: D1 of `AI/architect_spec_key_protection.md` and ADR 2026-12-02 "Key
  Rotation, No Silent Key Minting and Root CLI Page Locking": option B2 as an explicit opt-in,
  `systemd-creds` with the host key plus TPM2 (`--with-key=host+tpm2`), no PCR binding.
- **Matrix rows**: KSL1-KSL19 (component `key-sealing`)
- **Walkthrough**: `AI/walkthroughs/273_key_sealing.md`
- **Extra doc follow-up**: one sentence in `Docs/VISION_CRATE.md` (CRR23, ADR camera
  re-resolution item 5).

## 1. Behaviour

- Plain key files (`/var/lib/soos/master.key`, `/var/lib/soos/evidence.key`) stay the default
  and the only path without TPM2 or systemd. Nothing seals automatically.
- `soos-enroll keys seal --tpm2` (root): seals `master.key` and, when present, `evidence.key`
  into `<key>.cred` (`systemd-creds encrypt --with-key=host+tpm2 --tpm2-pcrs=`), then removes the
  plain files. `soos-enroll keys unseal` (root) is the exact reverse.
- Refusals with no data change: not root; `systemd-creds` absent from the absolute paths
  `/usr/bin/systemd-creds`, `/bin/systemd-creds`; `systemd-creds --version` below 250; `systemd-creds
  has-tpm2` not reporting full support (seal only; owner decision Q4: `systemd-analyze has-tpm2`
  from `/usr/bin` or `/bin` is preferred, `systemd-creds has-tpm2` is the fallback); a signed PCR policy key
  (`tpm2-pcr-public-key.pem` in `/etc/systemd`, `/run/systemd`, `/usr/lib/systemd`) present,
  because `systemd-creds` would bind to it automatically, contradicting "no PCR binding" (seal
  only); the key lock held by a key user (`soos-daemon`, `soos-gui`, `soos-enroll`: exit 75 with
  the same hint as `rekey`); an unfinished rotation (`*.next` present).
- Every holder of a key (daemon, `soos-enroll` store builds, `soos-gui` system store, `migrate`
  readers) loads either the plain key or the sealed credential. Both present = unfinished
  seal/unseal → `KeySealIncomplete` (fail closed; re-running the command finishes it).
- `rekey` re-seals: on a sealed store the staged key is `<key>.cred.next` (sealed) and the commit
  renames it over `<key>.cred`; no plain key is ever written.

## 2. Types (`soos-biometric-store`, new `src/sealing.rs`, re-exported)

```rust
pub const SEALED_KEY_SUFFIX: &str = ".cred";
pub const SYSTEMD_CREDS_PATHS: [&str; 2] = ["/usr/bin/systemd-creds", "/bin/systemd-creds"];
pub const MIN_SYSTEMD_CREDS_VERSION: u32 = 250;
pub const SEAL_COMMAND_TIMEOUT: Duration = Duration::from_secs(10);
pub const MAX_SEALED_KEY_BYTES: usize = 16 * 1024;
pub const MAX_COMMAND_OUTPUT_BYTES: usize = 64 * 1024;
pub const SIGNED_PCR_POLICY_KEY_PATHS: [&str; 3];
pub fn sealed_key_path(key_path: &Path) -> PathBuf;              // <key>.cred
pub fn credential_name(key_path: &Path) -> Result<String, E>;    // "soos-" + file name, [A-Za-z0-9._-]
pub enum KeyStorage { Missing, Plain, Sealed, Incomplete }
pub fn key_storage(key_path: &Path) -> Result<KeyStorage, E>;   // lstat only
pub trait CredentialSealer {
    fn check_available(&self, require_tpm2: bool) -> Result<(), E>;
    fn seal(&self, name: &str, plaintext: &[u8]) -> Result<Vec<u8>, E>;
    fn unseal(&self, name: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, E>;
}
pub struct SystemdCreds { /* program candidates, timeout */ }   // production adapter
impl SystemdCreds { pub fn system() -> Self; pub fn with_program(p: PathBuf) -> Self;
    pub fn encrypt_args(name: &str) -> Vec<String>; pub fn decrypt_args(name: &str) -> Vec<String>; }
pub fn parse_systemd_version(output: &[u8]) -> Option<u32>;
pub struct CommandOutput { pub success: bool, pub stdout: Zeroizing<Vec<u8>> }
pub fn run_bounded(program: &Path, args: &[String], stdin: &[u8], timeout: Duration,
    max_output: usize) -> Result<CommandOutput, E>;
pub fn unseal_key_if_sealed(key_path: &Path, sealer: &dyn CredentialSealer)
    -> Result<Option<Zeroizing<[u8; MASTER_KEY_LEN]>>, E>;
pub enum SealOutcome { Done, Resumed, AlreadyDone, NoKey }
pub fn seal_key_file(key_path: &Path, sealer: &dyn CredentialSealer) -> Result<SealOutcome, E>;
pub fn unseal_key_file(key_path: &Path, sealer: &dyn CredentialSealer) -> Result<SealOutcome, E>;
pub struct SealedKeyCustody<'a>;   // byte-level rotation custody of a sealed key
```

`E` = `BiometricStoreError`, new variants: `SealingUnavailable(String)`, `KeySealIncomplete {
key_path }`, `SealedKeyMismatch { key_path }`, `CredentialCommand(String)` (exit status /
reason only, never stdin, stdout or stderr content).

Subprocess rules (`run_bounded`): absolute program path, argv only (no shell), `env_clear()`,
stdin written from a thread, stdout read through `take(max_output + 1)` into a `Zeroizing`
buffer (over the bound → error), stderr to `/dev/null`, `try_wait` poll every 10 ms up to the
timeout, then `kill` + `wait` and an error. Argv: encrypt `["encrypt", "--with-key=host+tpm2",
"--tpm2-pcrs=", "--name=<name>", "-", "-"]`; decrypt `["decrypt", "--name=<name>", "-", "-"]`.

### Crash-safe transitions (key `K`, sealed `S = K.cred`)

`seal_key_file`: `K` only → read `K` (validated read, handle kept), seal, write `S.tmp`
(`O_CREAT|O_EXCL|O_NOFOLLOW`, `0600`, `fsync`; a stale `S.tmp` is removed first: ciphertext
only), read it back and unseal: must equal the key, else remove `S.tmp`, `SealedKeyMismatch`;
`rename(S.tmp, S)`, dir `fsync`; then `unlink(K)`, dir `fsync`, overwrite the old inode through
the kept handle (best effort). `K` + `S` → unseal `S` and compare with `K`: equal → finish
(unlink + overwrite) = `Resumed`; different → `SealedKeyMismatch`, nothing changed. `S` only →
`AlreadyDone`. Neither → `NoKey`. At every instant at least one of `K`, `S` decrypts to the key.

`unseal_key_file`: `S` only → read + unseal `S`, write `K.tmp` (`O_EXCL`, `0600`, `fsync`),
re-read it with the validated key reader and compare, `link(K.tmp, K)` (never replaces),
remove `K.tmp`, dir `fsync`, then `unlink(S)` and overwrite its inode. `K` + `S` → compare,
equal → remove `S` (`Resumed`), else `SealedKeyMismatch`. `K` only → `AlreadyDone`.

Sealed file read: `O_NOFOLLOW|O_NONBLOCK`, regular file, owner root or euid, no group/other
bit, `1..=MAX_SEALED_KEY_BYTES` bytes; decrypted plaintext must be exactly 32 bytes.

### Rotation (`rekey`) plug-in, protocol unchanged

`rekey.rs` of both store crates gains a custody trait used by the unchanged step sequence of
part A §3.6 (open current + keep handle, staged read/create, pre-flight, rewrite, verify,
commit rename, overwrite retired inode):

```rust
pub trait RotationKeyCustody {   // evidence: same with its MasterKey / EvidenceStoreError
    fn open_current(&mut self) -> Result<MasterKey, E>;
    fn staged_exists(&self) -> Result<bool, E>;
    fn read_staged(&mut self) -> Result<MasterKey, E>;
    fn create_staged(&mut self) -> Result<MasterKey, E>;
    fn discard_staged(&mut self);
    fn commit_staged(&mut self) -> Result<(), E>;
    fn overwrite_retired(&mut self) -> bool;
}
pub struct PlainKeyCustody;      // today's behaviour, used by rekey_template_store / rekey_snapshot_store
pub fn rekey_template_store_with(dir, &mut dyn RotationKeyCustody) -> Result<KeyRotationReport, E>;
pub fn rekey_snapshot_store_with(base, key_path, &mut dyn RotationKeyCustody) -> Result<..>;
```
Sealed custody: current = unseal `S` (handle kept), staged = `S.next` (fresh CSPRNG key sealed,
written `O_EXCL` `0600` + `fsync` + dir `fsync`, read back and verified before use), commit =
`rename(S.next, S)`. `rotation_pending(K)` also reports `K.cred.next`.

## 3. Wiring

- `soos-enroll`: `Commands::Keys(KeysCommand)` with `seal --tpm2` (flag required) and
  `unseal`, `--evidence-key-file`, `--format table|json`; `run_keys_seal` / `run_keys_unseal`
  (`src/keys.rs`) take `&dyn CredentialSealer`; `run_rekey` delegates to
  `run_rekey_with_sealer(.., &SystemdCreds::system())`; `open_store_for_write` delegates to
  `open_store_for_write_with`; full-service and migration loaders call `unseal_key_if_sealed`
  first. The evidence sealed custody adapter lives in `src/keys.rs`.
- `soos-daemon` `initialize_pipeline`: after the key lock, `unseal_key_if_sealed` for the master
  key and, when evidence is enabled, the evidence key; `None` keeps the part A literal
  `refuse_mint_over_data` + `load_or_create` path. Any error → daemon does not start →
  `PAM_IGNORE` → password.
- `soos-gui` system store: same sealed-first load.
- **Unit decision**: the daemon decrypts through `systemd-creds decrypt` as a child, NOT through
  `LoadCredentialEncrypted=`: the plain default must start unchanged, and a per-store opt-in
  would need a generated drop-in plus `daemon-reload` (the CLI never runs `systemctl`); the
  "missing is not fatal" search-path form only covers `/etc/credstore.encrypted`, outside the
  store, and its behaviour before systemd 254 is not guaranteed. Sandbox change:
  `DeviceAllow=/dev/tpmrm0 rw` only (the host key `/var/lib/systemd/credential.secret` is
  readable under `ProtectSystem=strict`; root decrypts in-process, so the blocked
  `io.systemd.Credentials` varlink socket stays blocked).
- Purge / scans: `destroy_keys` and Debian `postrm` destroy `master.key.cred`,
  `master.key.cred.next`, `evidence.key.cred`, `evidence.key.cred.next`; RPM/Arch hints name
  `*.key.cred`; `secret_scan.sh` flags `*.key.cred`.

## 4. Fail-closed and secrecy

No path yields `Allow`: every sealing error stops the daemon start or makes the CLI exit
non-zero; PAM is untouched. Keys stay in `MasterKey` / `Zeroizing`; the child's stdout buffer
is `Zeroizing`; nothing from stdin/stdout/stderr is logged or put into an error. No `unsafe`.
Accepted trade-offs (D1): a TPM clear, firmware TPM reset or mainboard swap makes a sealed host's
keys unrecoverable (templates and evidence lost, re-enrol); a stolen whole laptop is not covered
without PCR binding; a plain key backup taken before sealing still decrypts (rekey after
sealing).

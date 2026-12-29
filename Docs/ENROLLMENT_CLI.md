# `soos-enrollment-cli` — Root Enrollment and Diagnostics Tool

`soos-enrollment-cli` (`soos-enroll`) is the administrative command-line interface for the `soos` local biometric PAM subsystem. It provides privileged user enrollment, template deletion (best-effort overwrite, encryption-backed erasure), diagnostic verification, and template inventory enumeration.

---

## 1. Architectural Role & Security Invariants

In accordance with `AI/ARCHITECTURE.md` (§8 Monorepo Structure, §9 Privacy, Persistence, and Anti-Intrusion):
- **Root-Only Modification**: State-modifying operations (`enroll`, `delete`) mandate root execution (effective UID 0), preventing unauthorized tampering with biometric credentials. Arguments are parsed before the privilege check, so `--help`, `--version` and usage errors work for any user; every subcommand still requires root (GitHub #237).
- **Single-Face Security Invariant**: The tool strictly enforces that exactly one human face is visible in any frame evaluated for enrollment or verification. Multi-face or zero-face candidate frames are rejected.
- **Encrypted Persistence**: All biometric templates are serialized to canonical CBOR and encrypted using authenticated AES-256-GCM via `soos-biometric-store` under `/var/lib/soos/biometrics/<uid>.cbor.enc` with POSIX permissions `0600` owned by `root:root`.
- **Template Erasure (honest scope)**: `delete` and re-`enroll` overwrite the discarded template file in place with kernel CSPRNG bytes (3 passes, each followed by `fsync()`) before it is unlinked or replaced, then sync the directory. This is **best effort only**: it does not reach the physical blocks on copy-on-write filesystems (btrfs, ZFS), with data journaling, snapshots or backups, or on SSD/eMMC media with wear levelling. The actual guarantee is that every template is AES-256-GCM ciphertext under `/var/lib/soos/master.key`; residual copies are unreadable without that key, and destroying the key (together with full-disk encryption for the key file itself) is the only complete erasure. Key destruction is **all-or-nothing**: one key encrypts every template, so per-user crypto-erasure is impossible while other users stay enrolled. `soos-enroll rekey` re-encrypts the remaining templates under a fresh key and retires the old one, which makes residual copies on the live disk undecryptable with the current key; it does not protect a backup taken before the rotation (the backup holds the old key too). The `delete` success line says so (GitHub #501, #635). See ADR 2026-09-30 "Biometric Template Erasure Model" in `AI/DECISIONS.md` and `Docs/BIOMETRIC_STORE_CRATE.md` §3.4.
- **Zeroization**: Sensitive biometric vector buffers (`Vec<f32>`) implement `Zeroize` via `zeroize::Zeroizing` and are automatically scrubbed from memory when dropped.

---

## 2. Command Reference

### `soos-enroll enroll`
Enrolls a user with multi-frame quality selection and interactive confirmation:

```bash
# Interactive enrollment of the user who invoked sudo (SUDO_UID)
sudo soos-enroll enroll

# Interactive enrollment of a specified UID
sudo soos-enroll enroll --uid 1000 --frames 5

# Enrolling root is only possible explicitly
sudo soos-enroll enroll --uid 0

# Enrollment by username with automated non-interactive confirmation
sudo soos-enroll enroll --username alice --yes
```

**Options**:
- `-i, --uid <UID>`: Target Linux User ID. Without `--uid` and `--username`, the target is the invoking user: the real UID when it is not root, otherwise `SUDO_UID` (then `PKEXEC_UID`) when it names a non-root user. Root is never an implicit target: with no such variable the command fails before any capture and asks for `--username`/`--uid`; `--uid 0` (or `--username root`) enrolls root explicitly. A malformed `SUDO_UID`/`PKEXEC_UID` fails closed. The resolved target UID is printed before capture (GitHub #184 / STO-11).
- `-u, --username <NAME>`: Target username (resolved via system user database).
- **Account binding** (GitHub #499, BSTO-01): the template records the name of the account that owns the target UID (`getpwuid_r`), inside the AES-GCM-authenticated payload. A UID without an account (or an account database that cannot answer) is refused with `EnrollmentCliError::AccountNotFound` before any capture; create the account first. `--mock` is exempt (its templates never authenticate, see Global Options).
- `--frames <N>`: Number of candidate frames to capture and evaluate (default: 5, bounded 1–30).
  Each candidate after the first is a distinct capture: the CLI waits up to `ENROLL_FRESH_FRAME_TIMEOUT_MS` = 500 ms for a frame whose `sequence` is greater than the previous candidate's and fails with a starved-camera error otherwise (nothing stored). A frame rejected by presentation attack detection is an invalid candidate, shown as `PAD-rejected frames` in the confirmation summary, and does not abort the enrollment; if no candidate is valid and at least one was PAD-rejected, the PAD error is reported (GitHub #228 / STO-05). A face rejected by the pre-PAD quality gate (too small or too blurred, GitHub #218) is also an invalid candidate, never an abort; when no candidate is usable the enrollment ends with the low-quality error and nothing is stored (GitHub #285).
- `-y, --yes`: Automatically confirm enrollment without interactive confirmation prompt. Without it, the confirmation summary warns when the user is already enrolled and saving replaces the existing template (`EnrollmentSummary::already_enrolled`, GitHub #233). When the user was not enrolled at the start of the capture, the confirmed write goes through `BiometricStore::enroll_if_absent` (GitHub #312, STO-NEW-2): a template another `enroll`, `import` or GUI save created during the capture or while the prompt was open is never replaced and the command fails with `EnrollmentCliError::AlreadyEnrolled` (`enroll_concurrent_template_tests.rs`, row SKE6). `--yes`, or a confirmation that showed the existing enrollment, still replaces.
- `--model-id <ID>`: Override of the embedding model identifier stored in template metadata. Default: the loaded embedding extractor `MODEL_ID_EMBEDDING` = `sface_2021dec` (GitHub #182 / STO-09, #278; the former `mobilefacenet` alias and the retired `arcface_w600k_mbf` are refused by the daemon).
- `--model-version <VER>`: Override of the model version stored in template metadata. Default: `EMBEDDING_MODEL_VERSION` = `2.0.0`, the attested `models/manifest.toml` version (pinned by a test).
- Any override that differs from the loaded model prints a warning before capture and sets `model_overridden` in the confirmation summary: `soos-daemon` refuses templates whose `model_id` differs from its loaded extractor (`Verdict::Unavailable` / `ReasonClass::ModelUnavailable`, PAM falls back to the next module), so such a template can never authenticate. Since the SFace switch (GitHub #278) a template is current only when its `model_id` is `sface_2021dec` and its vector has 128 values: any other id (including the former `mobilefacenet` / `1.0.0` alias and the retired `arcface_w600k_mbf`) or any other length is refused with `Verdict::Unavailable` / `ReasonClass::ModelUnavailable` before inference, so login falls back to the password. Embeddings are not convertible between models: re-enroll affected users (`soos-enroll list` warns about foreign templates; `soos-enroll migrate` lists them and never rebinds them).

### Thresholds of `enroll` and `verify` (GitHub #525, ENRL-02)

`enroll` and `verify` apply the match and PAD thresholds `soos-daemon` authenticates with: the `[pipeline.thresholds]` of `/etc/soos/daemon.toml`, read in the same bounded read as the camera settings and parsed by the shared `soos-policy` parser with the daemon's security floor (`crates/enrollment-cli/src/thresholds.rs`). Every other pipeline setting is the shared `VisionPipelineConfig` default.

- No `daemon.toml`: the built-in defaults (`match_threshold = 0.50`, `pad_threshold = 0.85`), the values the daemon also runs with.
- `daemon.toml` without the section: the same defaults, and the source says so.
- `daemon.toml` whose section cannot be applied (not TOML, mistyped, below the security floor, out of range) or that cannot be read: the command fails with `InvalidDaemonThresholds` before the key, the store, the models or the camera are touched; nothing is captured or stored (fail closed, like the daemon start).

The enrollment summary prints `Match threshold`, `PAD threshold` and `Threshold source`; the verification report prints `Threshold source` next to the match threshold and the PAD line. The liveness rule itself is unchanged: a PAD rejection is an invalid candidate, not an abort (ADR 2026-09-30, GitHub #228, kept by the owner decision of 2026-12-10).

### `soos-enroll verify`
Performs a one-shot diagnostic verification against an enrolled biometric template. A template of another embedding model or vector length (for example the retired ArcFace `arcface_w600k_mbf`, 512D) is refused before any capture with `EnrollmentCliError::TemplateModelMismatch` ("re-enroll with `soos-enroll enroll`"), so two embedding spaces are never compared (GitHub #278):

```bash
sudo soos-enroll verify --uid 1000
```

**Report Details**:
- Match verdict: `Allow` (similarity >= threshold) or `Deny`.
- Match score: Cosine similarity value `[-1.0, 1.0]`.
- Face count and detection confidence.
- Presentation Attack Detection (PAD) status (GitHub #216, #236): the report carries the PAD outcome class (`pad_result`), the liveness score returned by the PAD model (`pad_score`) and the effective threshold applied to the frame modality (`pad_threshold`, the IR threshold for monochrome frames). The `PAD Anti-Spoof` line reads, for example:
  - `PASSED (score=0.930, threshold=0.85)` — live presentation;
  - `SPOOF(score=0.120, threshold=0.85)` — presentation attack: `Deny` verdict with the PAD score, never a generic error;
  - `IR_GATE_REJECTED(<reason>)` — the fail-closed IR liveness gate rejected a monochrome crop before the PAD model ran (no score);
  - `NO_COLOUR` — a face in a picture without colour (an infrared camera, or too little light): `Deny`, no model ran (ADR 2026-12-26);
  - `FACE_TOO_SMALL(width=<w>px, min=<m>px)`, `FACE_BLURRED(sharpness=<s>, min=<m>)` — the pre-PAD quality gate (GitHub #218) rejected the face: `Deny` report, PAD did not run (GitHub #285);
  - `NO_FACE`, `MULTIPLE_FACES`, `LOW_CONFIDENCE(<c>)` — PAD did not run.
  Every non-`Allow` verdict, including a spoof, makes `soos-enroll verify` exit with status 1 after printing the report. The PAD score is a calibration aid only: it is not a secret, and no frame or embedding is printed.
- Latency breakdown: camera frame capture, neural vision pipeline, cosine matching, total roundtrip.

### `soos-enroll rekey`
Rotates `master.key` and, when it exists, `evidence.key` (GitHub #635; ADR 2026-12-02 "Key Rotation, No Silent Key Minting and Root CLI Page Locking"): a fresh key is generated, every template and snapshot is re-encrypted under it and read back, and the old key is retired only once every file is verified.

```bash
sudo systemctl stop soos-daemon      # and close the soos desktop app (soos)
sudo soos-enroll rekey               # or: --format json, --evidence-dir, --evidence-key-file, --allow-empty
sudo systemctl start soos-daemon
```

- **Root only.** The command takes the key lock exclusively: while `soos-daemon`, a root `soos-gui` on the system store or another `soos-enroll` keeps a key, it changes nothing and exits with status `75` and the stop/start commands above. It never runs `systemctl` itself.
- **Crash-safe**: the new key is staged as `master.key.next` / `evidence.key.next` (`0600`, created exclusively); every file must decrypt with the old or the staged key before anything is written; each file is rewritten atomically; the staged key is renamed over the key only after all files are verified, then the old key file is overwritten (best effort). After a crash or a failure, run the command again: it resumes with the staged key. Until then the daemon, the store commands and the GUI refuse to start with "A key rotation is in progress or unfinished".
- **Refusals**: a file that decrypts with neither key stops the rotation before any write (the staged key of that run is destroyed). A missing `evidence.key` means evidence was never enabled: it is skipped and no key is created.
- **Which stores**: the ones `soos-daemon` uses, see "Store Paths" in section 3. The summary names the key file (the `.cred` file when the key is sealed) and the directory of each store (`key_file` and `directory` in the JSON).
- **Empty or missing store** (GitHub #949): when a key exists but the directory of its store is missing or holds no template (no snapshot for `evidence.key`), the store that uses the key may be in another directory, and replacing the key would lose it. Both stores are checked first; `rekey` then changes neither, says which key file and directory are concerned, and exits with status `1`. If the store is elsewhere, name it in `daemon.toml` or with the path option. If it is really empty, confirm it by name: `--allow-empty templates`, `--allow-empty evidence`, or both. This is also needed when the retention has deleted every snapshot. An interrupted rotation over an empty store is refused the same way, with both keys kept.
- **One key file for both stores**: refused before any change, whether the two settings give the same path or two links to one file, plain or sealed; so are key files that cannot be compared. Replacing the key of one store would destroy the key of the other. No option bypasses it: see "Separate Key Files" in section 3.
- **Symbolic links in the evidence store**: the store does not follow a dated directory or a snapshot that is a symbolic link, so its snapshots would lose their key. `rekey` names the link and changes nothing. Move the files into the store, or remove the link.
- **Output**: paths and counts only (rewritten, already current, resumed), never key bytes, fingerprints or file contents; exit status `1` when a store failed. The final line reminds that backups taken before the rotation still decrypt with the old key they hold: rekey does not protect a backup taken before it.
- **No silent minting**: `enroll`, `import`, `list`, `delete`, `soos-gui` and `soos-daemon` never create a new key while templates (or snapshots) exist; a lost key is reported (`Key file ... is missing while the store holds encrypted data`) so it can be restored from a backup.
- **Memory**: like every subcommand, `rekey` locks its pages with `mlockall` (best effort; a refusal prints one warning) so the keys do not reach swap.

Verification: `crates/biometric-store/tests/key_rotation_tests.rs`, `crates/evidence-store/tests/key_rotation_tests.rs`, `crates/enrollment-cli/tests/rekey_tests.rs`, `crates/enrollment-cli/tests/store_paths_tests.rs`, `crates/daemon/tests/it/key_rotation_guard_tests.rs`, `soos-invariants::key_protection_contract` (matrix rows KPR1–KPR19, ESP1–ESP17).

### `soos-enroll keys seal --tpm2` / `soos-enroll keys unseal`

Opt-in TPM2 sealing of `master.key` and `evidence.key` (GitHub #501, ADR 2026-12-02 "Opt-in TPM2
Sealing of the Store Keys"). Plain key files stay the default; nothing seals automatically.

```bash
sudo systemctl stop soos-daemon
sudo soos-enroll keys seal --tpm2        # master.key -> master.key.cred, evidence.key -> evidence.key.cred
sudo systemctl start soos-daemon
sudo soos-enroll keys unseal             # reverse (daemon stopped as well)
```

- Root only. `--tpm2` is required (the only mechanism: `systemd-creds --with-key=host+tpm2`, no
  PCR binding). `--evidence-key-file` and the global `--key-file` select the keys; `--format
  json` prints `{"master_key": ..., "evidence_key": ...}` with the states `sealed`,
  `sealed_resumed`, `already_sealed`, `unsealed`, `unsealed_resumed`, `already_plain`, `no_key`
  (never key material).
- Two links to one key file are refused with nothing changed: the retired file is overwritten, which
  would wipe the other key too. One path given for both keys is accepted.
- Refused with nothing changed: `systemd-creds` missing, systemd older than 250, no fully
  supported TPM2 (`systemd-analyze has-tpm2`, falling back to `systemd-creds has-tpm2`, seal only), a signed PCR policy key present (seal
  only), an unfinished rotation (`*.next`), or a key holder running (exit 75 with the stop/start
  hint, like `rekey`; the CLI never runs `systemctl`).
- Crash-safe: the new form is written, synced and verified to decrypt to the same key before the
  old one is removed. After a crash both forms may exist; `soos-daemon`, `soos-gui` and the other
  commands then refuse the key until the same command is run again.
- `soos-enroll rekey` on a sealed store re-seals: the staged key is `*.key.cred.next` and no plain
  key is written.
- **Warning**: a TPM2 clear, a mainboard swap or a reinstall that loses
  `/var/lib/systemd/credential.secret` makes every template and evidence snapshot unreadable for
  good (face login falls back to the password; re-enroll). A stolen whole computer is not
  protected without PCR binding. Backups taken before sealing still hold the plain keys: run
  `soos-enroll rekey` after sealing to retire them.

### `soos-enroll presence on|off|status` (GitHub #516, DPRS-02)

```bash
sudo soos-enroll presence status --username alice   # Presence auto-unlock for UID 1000: off
sudo soos-enroll presence on --username alice
sudo soos-enroll presence off -i 1000
```

Presence auto-unlock is a per-user opt-in (`Docs/DAEMON.md` §6). **A new enrollment (`enroll` and
`import`, and the GUI direct-store enrollment) defaults to off**; an enrollment made before the
option existed keeps presence, and replacing a template never changes the choice. `presence on`
removes the user's `<uid>.presence-off` marker, `presence off` creates it; both are idempotent,
need root, refuse a user with no template (`NotEnrolled`), and leave one `authpriv` journal record
(`presence-on` / `presence-off`, UID only, no biometric data). The daemon picks the change up on
its next tick, no restart. `presence on` prints that presence does not run the lock screen's own
auth modules, a second factor included.

### `soos-enroll presence calibrate-distance` (GitHub #766)

```bash
sudo systemctl stop soos-daemon                              # the daemon owns the camera
sudo soos-enroll presence calibrate-distance                 # 15 frames, table output
sudo soos-enroll presence calibrate-distance --frames 30 -f json
sudo systemctl start soos-daemon
```

Calibration helper of the presence face distance gate (`[presence] min_face_ratio`,
`Docs/DAEMON.md` §6, GitHub #685). Sit alone at your usual seat, facing the screen, and run it.
It captures `--frames` distinct camera frames (`5..=60`, default `15`), runs the loaded face
detector only (no PAD, no embedding, no template is read or written), and keeps a frame as a
sample only when it holds exactly one face at or above `min_face_confidence`. With at least five
samples it takes the lower median of the face ratios (smaller face-box side divided by the frame
width) and suggests that value times `0.75`, rounded down to two decimals and capped at `0.6`, the
daemon's upper bound: you can lean back in the same chair and still pass, while someone across
the room does not.

The report prints the suggestion as a `[presence]` snippet for `/etc/soos/daemon.toml`, the
number of usable frames, and a warning when the shipped default `0.10` would refuse you at that
seat. **It never writes `daemon.toml`** (edit it as root, then restart `soos-daemon`) and **it
never logs, prints or stores a measured face size**: the only value derived from the
measurement is the rounded-down suggestion. `-f json` prints exactly `suggested_min_face_ratio`,
`usable_frames`, `evaluated_frames` and `default_rejects_seat`.

It fails closed, with exit code 1 and no suggestion, when fewer than five frames show exactly one
face (`CalibrationInsufficientFrames`, counts only), when the seat is so far that the suggestion
would fall below the daemon's smallest enabled value `0.05` (`CalibrationFaceTooFar`: move
closer; it never suggests turning the gate off), when `--frames` is out of range, and on any
camera or detector error (a broken detector is never read as "no face"). Like `enroll`, it
needs root and reports `CameraBusy` next to a running daemon.

Verification: `crates/enrollment-cli/tests/presence_distance_calibration_tests.rs` (matrix rows
PCAL1-PCAL12) and `tests/invariants/src/presence_calibration_contract.rs` (PCAL13-PCAL15).

### `soos-enroll presence calibrate-attention` (GitHub #686)

```bash
sudo systemctl stop soos-daemon                              # the daemon owns the camera
sudo soos-enroll presence calibrate-attention                # 30 frames, table output
sudo soos-enroll presence calibrate-attention --frames 60 -f json
sudo systemctl start soos-daemon
```

Calibration helper of the presence attention gate (`[presence] attention = "head"`,
`Docs/DAEMON.md` §6.4). Sit alone at your usual seat and look at the middle of the screen while it
runs. It captures `--frames` distinct camera frames (`5..=60`, default `30`, a few seconds with the
detector in the loop), runs the loaded face detector only (no PAD, no embedding, no template is
read or written), and keeps a frame as a sample only when it holds exactly one face at or above
`min_face_confidence` with its five keypoints. The head pose of each sample comes from the same
5-point estimator the presence scan uses (`soos_vision::estimate_head_pose`).

The pure `soos_policy::suggest_attention_window` (`Docs/POLICY_CRATE.md` §5.2) turns the samples
into a window: the lower median yaw and pitch are the centre; the margin on each axis is 10 degrees
plus twice the median absolute deviation (MAD) of that axis; the yaw bound is
`ceil(|median yaw| + margin)` and the pitch window `floor(median - margin)..=ceil(median + margin)`,
clamped to the daemon bounds (`5..=45`, `-60..=60`). The dwell stays at its default.

The report prints the snippet to paste into `/etc/soos/daemon.toml`:

```toml
[presence]
attention = "head"
attention_max_yaw_deg = 10
attention_min_pitch_deg = -2
attention_max_pitch_deg = 18
```

**It never writes `daemon.toml`**: merge the keys into your `[presence]` table as root and restart
`soos-daemon`. The suggested angles are printed on purpose: this is the owner's own calibration
tool, run by root at the seat, and the window is what the owner pastes. **No per-frame pose, no
median and no frame is logged, printed or stored**; the daemon itself never logs a pose (matrix
PATN10). `-f json` prints exactly `attention_max_yaw_deg`, `attention_min_pitch_deg`,
`attention_max_pitch_deg`, `usable_frames` and `evaluated_frames`.

It fails closed, with exit code 1 and no suggestion, when fewer than five frames give a pose
(`CalibrationInsufficientFrames`, counts only), when a pose is not finite, when the MAD of an axis
is above 8 degrees (the head moved too much: keep looking at the screen and retry), when the median
pose lies outside every window the daemon accepts (the head was not facing the screen), when
`--frames` is out of range, and on any camera or detector error. Like `enroll`, it needs root and
reports `CameraBusy` next to a running daemon.

Verification: `crates/policy/tests/attention_calibration_tests.rs` (PACAL1-PACAL7),
`crates/enrollment-cli/tests/presence_attention_calibration_tests.rs` (PACAL8-PACAL12) and
`tests/invariants/src/presence_attention_calibration_contract.rs` (PACAL13-PACAL15). Calibration
on the real camera is pending (PACAL16).

### `soos-enroll delete`
Deletes an enrolled biometric template (best-effort in-place overwrite before unlink; see "Template Erasure" above for what this can and cannot guarantee). The success line states that residual copies stay decryptable while the current master key exists and points to `soos-enroll rekey` and full-disk encryption; it never runs a rotation itself, because `delete` also runs from `soos-gui` while the daemon is up (owner decision 2026-12-02):

```bash
sudo soos-enroll delete --uid 1000
sudo soos-enroll delete --username alice --yes
```

### `soos-enroll list`
Lists all enrolled biometric templates with identity and model metadata. Every template whose model id or dimension is not the loaded embedding model's adds a `[WARN] UID N: ... re-enroll` line on stderr (the JSON on stdout is unchanged, GitHub #278):

```bash
# Human-readable table output
sudo soos-enroll list

# Machine-readable JSON output
sudo soos-enroll list --format json
```

**Account warnings** (GitHub #499, BSTO-01): `list` also compares the account recorded in each template with the account that owns its UID now and prints, on stderr only (the table and the JSON are unchanged):
- `[WARN] UID N: the template was enrolled for another account than the one that owns this UID now ...` or `[WARN] UID N: no account owns this UID (deleted account?) ...`, with `soos-enroll delete --uid N`: `soos-daemon` refuses such a template (`Unavailable`, password fallback);
- `[INFO] UID N: the template records no account name ...`: a template enrolled before the account binding; it keeps working and should be re-enrolled to bind it.

**Deleting an account**: run `sudo soos-enroll delete --uid <UID>` **before** `userdel`. A bound template is refused once the UID belongs to another account, but an account re-created with the same name and the same UID would match it again (no account-lifetime marker is available, ADR 2026-11-20 "Templates Bound to the Account Name; Explicit Enrollment Targets"), and an unbound legacy template is never refused.

`list` reads each template through `BiometricStore::get_metadata`: the file is authenticated and decrypted, but the embedding vector is never materialised, and a template file larger than `MAX_TEMPLATE_FILE_BYTES` (64 KiB) is refused as corrupt before it is read (GitHub #235 / STO-19).

The JSON array is produced by `serde_json` (`format_enrolled_json`), so usernames and model identifiers containing quotes or backslashes are escaped (GitHub #232).

### `soos-enroll import`
Imports an existing embedding (JSON array of 128 finite floats, or a CBOR `BiometricTemplate`) into the encrypted store. This is the command the GUI runs through `pkexec` (GitHub #156, review findings CAM-08 / STO-12):

```bash
# From standard input (the GUI path; the plaintext embedding never touches the filesystem)
sudo soos-enroll import --uid 1000 --file - < embedding.json

# From a file
sudo soos-enroll import --uid 1000 --file /home/alice/embedding.json
```

Input contract (`crates/enrollment-cli/src/service.rs`):
- **Bounded**: every input is capped at `MAX_IMPORT_INPUT_BYTES` (64 KiB) while it is read (`Read::take`); an endless or oversized stdin, or a larger file, is refused with `EnrollmentCliError::InvalidImport`.
- **Validated**: the template must belong to the loaded embedding model (`--model-id` defaults to `MODEL_ID_EMBEDDING` = `sface_2021dec`; a JSON or CBOR template of any other model, such as the retired `arcface_w600k_mbf`, is refused with `InvalidImport` because embeddings of two models are not convertible, GitHub #278), and the embedding must have exactly `IMPORT_EMBEDDING_DIM` (128) values, all finite (an overflowing JSON number such as `1e39` becomes infinity and is refused). Values are never echoed in errors.
- **Zeroized**: the raw input and the parsed embedding live in `Zeroizing` buffers.
- **File inputs** (`read_import_file`): opened with `O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK` and checked on the open descriptor: regular file only (symlinks, directories and FIFOs are refused), at most 64 KiB, and, under `pkexec`, owned by the invoking user (`PKEXEC_UID`, parsed by `parse_pkexec_uid`), so a Polkit caller cannot make root import another user's file.
- **Account binding** (GitHub #499): the imported template is bound to the account of the target UID; a UID without an account is refused with `AccountNotFound` (nothing stored).
- **Colour mark** (ADR 2026-12-26): a template import keeps the mark recorded in the template. An embedding array from standard input, the way the soos app sends an enrolment, is marked as a colour enrolment; one read from a file is not, because its origin is unknown. `soos-enroll list` prints one `[INFO]` line on standard error for each template without the mark, with the command to enrol again; the template stays valid.
- Nothing is stored when any check fails.
- **No silent overwrite** (GitHub #237): a file import onto a user who already has a template fails with `EnrollmentCliError::AlreadyEnrolled` before the file is read; pass `-y, --yes` to replace it. The same rule applies to the standard-input channel (`--file -`): the check runs before stdin is read, so a refused import never consumes its input. The GUI confirms the enrollment itself and therefore passes `--yes`. A replacement is reported (`EnrollmentOutcome::replaced_existing`), and the CLI prints a warning whenever a template was replaced. Without `--yes` the write itself goes through `BiometricStore::enroll_if_absent` (GitHub #291): the duplicate check is repeated under the store lock that covers the write, so a template enrolled by another `enroll`, `import` or GUI save between the early check and the write is never replaced and the import fails with `AlreadyEnrolled` (verified by `import_enroll_if_absent_tests.rs`, row SGU3).

Verification: `crates/enrollment-cli/tests/import_stdin_tests.rs`, `import_tests.rs` (matrix rows ISE5–ISE7), `cli_hygiene_tests.rs` (rows CDJ5–CDJ7) and `import_stdin_overwrite_tests.rs` (rows CDJ7, CDJ9).

### `soos-enroll debug-vision`
Captures one camera frame, runs the face detector and writes a standalone HTML report drawing the bounding boxes, confidence scores and 5-point landmarks on an HTML5 canvas (GitHub #149 / STO-02 hardening):

```bash
# Geometry-only report in the root-only default directory (/var/lib/soos/debug/soos-debug-<unix_secs>-<pid>.html)
sudo soos-enroll debug-vision

# Explicit output path (absolute, no '..', under an allowed FHS prefix; the file must not exist)
sudo soos-enroll debug-vision --output /var/lib/soos/debug/lighting-check.html

# Opt in to embedding the raw camera frame (biometric data) in the report
sudo soos-enroll debug-vision --embed-frame

# Mock camera and synthetic detector, no hardware required
sudo soos-enroll --mock debug-vision
```

Filesystem and privacy contract (`crates/enrollment-cli/src/service.rs`):
- **Atomic root-only creation**: the report is opened with `O_CREAT | O_EXCL | O_NOFOLLOW` and mode `DEBUG_REPORT_FILE_MODE` (`0600`) in a single `open(2)` call; the mode is never fixed up with `chmod` after the write.
- **Never overwrite, never follow**: a pre-existing file or symbolic link at the output path, a symbolic link in any component of the output directory, or an output directory not owned by the effective user or writable by its group or others, aborts the command with `EnrollmentCliError::DebugReportRefused` and leaves the existing target byte-identical. This closes the root truncate-through-symlink primitive of the former `std::fs::write` into the current working directory. The directory is opened component by component with `O_PATH | O_DIRECTORY | O_NOFOLLOW` and the report is created relative to that pinned descriptor, so no component can be swapped between the check and the write (GitHub #526).
- **Safe default location**: without `--output`, reports go to `DEFAULT_DEBUG_REPORT_DIR` (`/var/lib/soos/debug`), created with `DEBUG_REPORT_DIR_MODE` (`0700`) when missing; an existing directory is accepted as is and never `chmod`-ed. An explicit `--output` passes `validate_fhs_path` (absolute, no `..`, allowed FHS prefix) and is validated before the camera is touched.
- **Frame embedding is opt-in**: by default the report contains only detection geometry and resolution. `--embed-frame` embeds the raw RGB24 frame as base64; the report then carries a visible privacy warning and the CLI prints a reminder to delete it after use. The raw frame is biometric data (`AI/ARCHITECTURE.md` lists storing raw frames on disk as an anti-pattern), so embedding is a deliberate, per-invocation administrator decision.
- **Detector errors are propagated**: a failing detector aborts the command (`EnrollmentCliError::Inference`) instead of silently producing a report with zero detections, and no file is created.

Verification: `crates/enrollment-cli/tests/debug_vision_tests.rs` (matrix rows EN12–EN14).

---

### Guided multi-angle enrollment (`GuidedEnrollmentSession`, used by `soos-gui`)

`soos_enrollment_cli::guided_enrollment` collects samples over four steps and fuses them (GitHub #183 / STO-10). A sample is recorded only when:

| Check | Rule | Feedback on failure |
|---|---|---|
| Liveness / centering | PAD live and face centered | `SpoofDetected` / `PromptCenterFace` |
| Pose finiteness | yaw, pitch, roll finite | `PromptHoldStill` |
| Roll (all steps) | `abs(roll) <= 10` degrees | `PromptHoldStill` |
| Frontal | `abs(yaw) <= 8`, `abs(pitch) <= 10` | `PromptCenterFace` / `PromptHoldStill` |
| Turn left | yaw in `[-25, -10]`, `abs(pitch) <= 15` | `PromptTurnLeft` (not enough) / `PoseOutOfRange` (too far) |
| Turn right | yaw in `[10, 25]`, `abs(pitch) <= 15` | `PromptTurnRight` / `PoseOutOfRange` |
| Tilt up | pitch in `[-25, -8]`, `abs(yaw) <= 15` | `PromptTiltUp` / `PoseOutOfRange` |
| Embedding validity | non-empty, at most `MAX_GUIDED_EMBEDDING_DIM` (2048) values, same dimension as the first sample, all values finite, L2 norm > 1e-6 | `InvalidEmbedding` |
| Identity consistency | cosine >= `MIN_SAMPLE_CONSISTENCY_COSINE` (0.5) with every accepted frontal sample and, for off-axis steps, with the frontal mean direction | `IdentityMismatch` |

Each step records at most `MAX_SAMPLES_PER_STEP` (20) samples (`GuidedEnrollmentSession::new` clamps the target to `1..=20`). The composite template is the mean direction of the L2-normalized samples, `t = m / ||m||` with `m = sum_i s_i / ||s_i||`; `compute_composite_embedding` re-validates every sample (dimension, finiteness, consistency with the frontal anchor) and fails closed instead of returning a non-finite or contaminated vector.

**Session-level liveness (GitHub #217 / PAD-12).** Liveness is tracked over the session with a
`LivenessPolicy`, not per frame:

- a sample is recorded only after `min_consecutive_live_frames` consecutive live frames; a live frame
  that is not yet sampled returns `PromptHoldStill`;
- a spoof frame discards every sample of the current step and resets the streak (`SpoofDetected`);
- the `max_spoof_events`-th spoof frame aborts the session: every sample is discarded,
  `SessionAborted` is returned from then on and `compute_composite_embedding` fails;
- `interrupt_liveness_streak()` breaks the streak without counting a spoof event (frames with no
  PAD verdict or rejected by the quality gate).

`LivenessPolicy::strict()` (3 frames, 3 spoof events; both values clamped to `1..=32`) is the policy
of the GUI (`soos_gui::worker::new_guided_enrollment_session`). `GuidedEnrollmentSession::new`
keeps a single-frame gate (`LivenessPolicy::single_frame()`), still with the step reset and the
spoof abort, for compatibility with its existing contract.

---

### `soos-enroll migrate`
Re-encrypts every legacy (payload format v1, unbound) biometric template and evidence snapshot with the AES-GCM associated-data bound v2 envelope (GitHub #287, owner decision 2026-10-01; ADR 2026-10-01 "Operator-Run Migration of Legacy v1 Storage Envelopes"). Legacy files stay readable without it: there is no cut-off, the command only removes the remaining unbound files. It never converts embeddings: a template of the retired ArcFace model keeps its model id and vector and stays refused by the daemon; the summary lists such UIDs in `reenrollment_required` (JSON) and prints a `[WARN] UID N: ... re-enrollment` line for each (GitHub #278).

```bash
# Report what would be migrated, write nothing
sudo soos-enroll migrate --dry-run

# Migrate, human-readable summary
sudo soos-enroll migrate

# Machine-readable summary (serde_json), custom evidence location from [pipeline.evidence]
sudo soos-enroll migrate --format json --evidence-dir /var/lib/soos/evidence --evidence-key-file /var/lib/soos/evidence.key
```

- **Root only**, like every other subcommand (arguments are parsed first, so `--help` works for any user).
- **Templates**: `BiometricStore::migrate_legacy_templates` over `--biometrics-dir` / `--key-file`. Unlike `list` and `delete`, `migrate` (with or without `--dry-run`) **never creates the master key or the biometrics directory**: the key is loaded with `MasterKey::load_existing`, and a missing key or directory reports the template store as skipped (nothing can exist to migrate) while evidence is still processed. **Evidence**: `EvidenceStore::migrate_legacy_snapshots` over `--evidence-dir` (default `/var/lib/soos/evidence`) with the key `--evidence-key-file` (default `/var/lib/soos/evidence.key`). A missing evidence key means evidence was never enabled: evidence is reported as skipped and **no key is created**. An existing key is validated like the daemon validates it.
- **Atomic and symlink-safe**: every rewrite goes through the store's own write path (temporary file created `0600`, `fsync`, `rename`, directory `fsync`); no cryptography is duplicated in the CLI. Symlinks are refused or skipped, never followed.
- **Idempotent**: v2 files are never rewritten; a second run reports `0` migrated.
- **Per-file failures** (tampered or foreign file, symlink, I/O error) are counted and listed with their UID or path and reason; they never abort the other files and leave the file untouched. A failure of a whole store (unlistable or symlinked directory) is reported the same way and the other store is still migrated. The command exits with status `1` when anything failed, `0` otherwise.
- **Summary**: per store `migrated` (with `--dry-run`: would migrate), `already_current`, `failed`, `failures[]` (`item`, `error`), plus `skipped` when the store was not examined. Neither output contains embedding values, frame bytes or key material.
- **Concurrency** (GitHub #289): each template rewrite runs under the biometric store lock shared with `enroll`, `import` and `delete` (an exclusive `flock` on the biometrics directory, held only around the file mutation, never across a camera capture), so a concurrent `delete` is never undone and a concurrent re-enrollment is never overwritten. A template that still changed between the read and the rewrite is reported as a per-file failure ("changed concurrently") and left as found; a lock still held after 5 s is reported as a per-file failure too. The template store is opened with `BiometricStore::open_existing`, so a biometrics directory removed after the existence check is never recreated. The daemon may keep running (it only reads templates, and new evidence is always written as v2).

Verification: `crates/enrollment-cli/tests/migrate_tests.rs`, `crates/biometric-store/tests/bulk_migration_tests.rs`, `crates/evidence-store/tests/legacy_migration_tests.rs` (matrix rows SMI1–SMI6, SMI10–SMI11).

### Audit record of template writes (GitHub #500, BSTO-02)

Every successful `enroll`, `import` and `delete` (and the `soos-gui` direct system-store save) sends one value-free record to the systemd journal (native protocol, `/run/systemd/journal/socket`, best effort: a missing socket never fails the write):

| Field | Value |
|---|---|
| `MESSAGE_ID` | `6f0c1e0d8b5a4f7e9a2c3d4b5e6f7a81` (`TEMPLATE_AUDIT_MESSAGE_ID`, `crates/enrollment-cli/src/audit.rs`) |
| `SYSLOG_IDENTIFIER` / `SYSLOG_FACILITY` / `PRIORITY` | `soos-enroll` or `soos-gui` / `10` (authpriv) / `5` (notice) |
| `SOOS_TEMPLATE_OP` | `enroll`, `import` or `delete` |
| `SOOS_TEMPLATE_UID`, `SOOS_TEMPLATE_ACCOUNT` | target UID, recorded account name (when bound) |
| `SOOS_TEMPLATE_REPLACED` | `1` when an existing template was replaced |
| `SOOS_INVOKER_UID` | `SUDO_UID` (else `PKEXEC_UID`), when valid |

No embedding value, score or key material is ever part of the record. Watch it with `journalctl MESSAGE_ID=6f0c1e0d8b5a4f7e9a2c3d4b5e6f7a81`. A root attacker can suppress the record (root is outside the threat model); it is meant for honest-admin auditing and for noticing a mistaken enrollment.

## 3. Global Options

- `--biometrics-dir <PATH>`: Override biometric template storage directory (default: see "Store Paths" below).
- `--key-file <PATH>`: Override cryptographic master key path (default: see "Store Paths" below).
- `--models-dir <PATH>`: Override ONNX neural models directory (default: `/var/lib/soos/models`).
- `--camera-device <PATH>`: Override V4L2 camera device node. Without it (or with `auto`/`default`), the device is resolved exactly like `soos-daemon` through the shared `soos_camera_v4l::resolve_camera_device`: `[pipeline] camera_device` from `/etc/soos/daemon.toml` if explicit, otherwise the first colour capture node (colour cameras only whatever `[pipeline] sensor_preference` says, ADR 2026-12-26; an infrared-only machine or an explicit infrared device is refused with a message before any model or camera is opened), reported through its stable `/dev/v4l/by-id/` alias when udev created one, otherwise as the `/dev/videoN` node itself; with no capture node at all the `/dev/v4l/by-id/default-camera` sentinel is returned and opening it fails as "device not found" (GitHub #152, #197). The selection is pinned by the hermetic fixture table in `crates/enrollment-cli/tests/device_resolution_hermetic_tests.rs`. `daemon.toml` is read by the shared reader `soos_camera_v4l::daemon_config` (GitHub #289, `Docs/CAMERA_V4L_CRATE.md`): bounded to 1 MiB, opened without blocking, symbolic links followed like `soos-daemon` follows them (the same file the daemon reads); a missing, unusable or malformed file yields the soos-daemon defaults, and a key of the wrong type falls back to its own default while the other key still applies. Each case prints a `[WARN] camera settings: ...` line on stderr that names the key, never its value, with the configuration path sanitized like the `soos-admin` note. The notes are those of the very read the camera commands apply (GitHub #291): `enroll`, `verify` and `debug-vision` call `build_full_service_with_notes`, which resolves the device once through `resolve_camera_device_from_config_reported` and prints that call's notes before the device path is validated and before the camera or any model is opened; `daemon.toml` is never read a second time for the notes (verified by `full_service_config_notes_tests.rs`, row SGU6). The same read supplies `[pipeline] allow_virtual_camera` (`CameraDeviceChoice::allow_virtual_camera`, `false` when absent, mistyped or the file is unusable): `build_full_service_with_notes` opens the camera with `enrollment_camera_config(device_path, choice.allow_virtual_camera)`, so `soos-enroll` refuses a virtual or output-capable V4L2 node exactly like `soos-daemon` unless the operator opted in (GitHub #318, row VCO3).
- `--mock`: Mock camera and synthetic inference, for testing without hardware (GitHub #524, ENRL-01). A template enrolled with `--mock` records the reserved model id `MOCK_EMBEDDING_MODEL_ID` = `soos_mock_embedding`, which `soos-daemon` refuses as a foreign model, so it never authenticates anyone; `--mock enroll` never replaces a template of another model (`EnrollmentCliError::MockWouldReplaceTemplate`, even with `--yes`), and only `--mock verify` accepts mock templates. The enroll command prints a warning that the capture is simulated. The flag keeps working against the default store because the packaging CI jobs enroll this way into a disposable container.

### Store Paths

Every subcommand finds the stores and their keys in the same way (GitHub #949):

| Store | Option | Key of `/etc/soos/daemon.toml` | Built-in default |
|---|---|---|---|
| Templates | `--biometrics-dir` | `[pipeline] biometrics_dir` | `/var/lib/soos/biometrics` |
| Master key | `--key-file` | `[pipeline] master_key_path` | `/var/lib/soos/master.key` |
| Evidence | `--evidence-dir` | `[pipeline.evidence] base_dir` | `/var/lib/soos/evidence` |
| Evidence key | `--evidence-key-file` | `[pipeline.evidence] key_path` | `/var/lib/soos/evidence.key` |

- An option wins over `daemon.toml`, which wins over the default. The four keys are read by `soos_camera_v4l::daemon_config::parse_daemon_store_paths`, and a test of `soos-daemon` pins that its own loader gives the same paths and refuses the same values. A daemon started with `--config` on another file is not followed: give the paths as options.
- A missing `daemon.toml` means the defaults, as for the daemon. A file that cannot be read or parsed, or a path that is not a string, is an error, never the defaults, unless options give every path that the command uses.
- A path must be absolute, without `..`, and under `/var`, `/run`, `/etc`, `/usr`, `/tmp`, `/dev`, `/opt` or `/home`. `soos-daemon` has no such rule, so a store under `/srv` or `/mnt` works for the daemon and is refused with an error here, which names the key of `daemon.toml`.

#### A Store Outside the Allowed Paths

`rekey` and `migrate` handle both stores, so they do not run while one of them is under `/srv`, even if the other is not. Give the store an allowed path for the time of the command, for example for `base_dir = "/srv/evidence"`:

```bash
sudo systemctl stop soos-daemon
sudo mkdir /run/soos-evidence
sudo mount --bind /srv/evidence /run/soos-evidence
sudo soos-enroll rekey --evidence-dir /run/soos-evidence     # or: migrate
sudo umount /run/soos-evidence
sudo systemctl start soos-daemon
```

For a key file under `/srv`, bind its directory in the same way and give the file with `--evidence-key-file` or `--key-file`. Do not point the command at the empty default directory with `--allow-empty evidence`: the snapshots under `/srv` would lose their key.

#### Separate Key Files

`master_key_path` and `[pipeline.evidence] key_path` must be two files. If they are one, give the evidence store its own copy before `rekey`:

```bash
sudo systemctl stop soos-daemon
sudo soos-enroll keys unseal                                 # only if the key is sealed
sudo install -m 600 -o root -g root /var/lib/soos/one.key /var/lib/soos/evidence-copy.key
# in /etc/soos/daemon.toml, under [pipeline.evidence]: key_path = "/var/lib/soos/evidence-copy.key"
sudo soos-enroll rekey                                       # each store gets its own new key
sudo systemctl start soos-daemon
```

Copy the file, never link it.

---

## 4. Lazy Initialization & Model Attestation

- **Lazy Service Construction**: The CLI separates store-only initialization (`build_store_only`) from full biometric pipeline initialization (`build_full_service`). Non-biometric operations (`list`, `delete`) initialize solely the cryptographic `BiometricStore`, avoiding camera device allocation and neural model loading. This allows headless or unprovisioned machines to inspect and clean up templates without camera or model files.
- **Model Registry Attestation**: Biometric capture operations (`enroll`, `verify`) attest against official neural models defined in `models/manifest.toml`:
  - Face Detection & 5-Point Landmarks: `scrfd_500m_kps` (`scrfd_500m_kps.onnx`)
  - Presentation Attack Detection: `minifasnet_v2_pad` (`minifasnet_v2_80x80.onnx`), constructed by `service::build_pad_detector` with `OrtPadDetector::new`, i.e. the crate default live class index `DEFAULT_MINIFASNET_LIVE_CLASS_INDEX = 1` shared with `soos-daemon` and `soos-gui` (never overridden; matrix PLC2, GitHub #146)
  - Feature Embedding (128D): `sface_2021dec` (`sface_2021dec.onnx`)
- **Deterministic Camera Addressing**: Satisfies Criterion C4 by resolving camera device paths via `/dev/v4l/by-id/`, eliminating enumeration races across kernel restarts.


---

## 5. Troubleshooting

### Camera busy (`Camera is busy: another process holds the camera device ...`)

`soos-daemon` is the exclusive owner of the camera while it runs, so `soos-enroll enroll`, `verify`, `debug-vision`, `presence calibrate-distance` or `presence calibrate-attention` started next to a running daemon cannot open the device (`EBUSY`). When the capture budget expires without a frame (`FIRST_FRAME_TIMEOUT_MS` = 2 s for the first frame, `ENROLL_FRESH_FRAME_TIMEOUT_MS` = 500 ms for each later candidate) and the camera reports `CameraStatus::Error { kind: CameraErrorKind::DeviceBusy, .. }`, `EnrollmentService::acquire_frame_after` returns `EnrollmentCliError::CameraBusy` instead of the generic starved-camera error (GitHub #337). The message is static text (no device path, user or runtime value) and names both ways out:

- enroll from the soos desktop app (`soos`), which captures through the daemon preview IPC while the daemon keeps running; or
- stop the daemon (`sudo systemctl stop soos-daemon`), run `soos-enroll enroll`, then start it again (`sudo systemctl start soos-daemon`).

The status is read only once the budget has expired, after the last frame poll failed: a frame that arrives in time is always used whatever the status, and budgets and polling are unchanged. Any other status (`Starting`, `Suspended`, `Stopped`, `Ready`, or an `Error` of another kind such as device not found) keeps `Camera error: Frame capture timed out or starved`. Like every other error, `CameraBusy` is printed as `[ERROR] <message>` on stderr with exit code 1, and nothing is stored.

Verification: `crates/enrollment-cli/tests/enroll_camera_busy_tests.rs` (matrix rows ECB1, ECB2, ECB-F; ECB3 is a review check of `main.rs`, recorded as pending because no automated test is feasible).

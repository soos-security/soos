# Walkthrough 456 — Setup downloads the opt-in eye-state model of the double blink (GitHub #881)

- **Date**: 2026-12-19
- **Issue**: GitHub #881 (follow-up of #680, walkthroughs 450 and 453) — **Branch**:
  `feat/setup-eye-model-download`
- **ADR**: 2026-12-19 "Eye-State Model for the Double-Blink Intent Signal", amendment "Setup
  download"
- **Matrix criteria**: EMD1–EMD12 verified
- **Behaviour**: unchanged for every installed system. Nothing is downloaded or removed unless
  the owner passes `./scripts/setup.sh --eye-model on|off`, or answers the new question of the
  `soos-setup` Advanced mode, which is asked only when `daemon.toml` already sets
  `[presence] presence_intent = "double_blink"`.

## 1. Context

With `presence_intent = "double_blink"`, presence unlock needs Google's MediaPipe Face
Landmarker v2 bundle (`mediapipe_face_landmarker_v2`, 3,758,596 bytes, Apache-2.0). It is opt-in:
`models/optional_models.toml` attests it, the shipped `models/manifest.toml` does not. Until now
the owner had to run `scripts/download_models.sh --with-optional` (which also fetches the
disabled PAD member) and append the table to the deployed manifest by hand. Owner decision of
2026-12-19: the setup Advanced mode offers the download when the double blink is chosen.

## 2. The download: `download_models.sh --optional-only <id>`

The setup step reuses the existing download path instead of a second one. The new option runs
the unchanged parser and validation of both files, keeps only the named opt-in entry and
fetches it like every model:

- curl `--proto =https --proto-redir =https --tlsv1.2`, time-bounded, `--max-filesize` set to
  the pinned `size_bytes`;
- an unpredictable `mktemp` file in the target directory, the exact size checked before
  hashing, the pinned SHA-256 checked, any other file discarded;
- `0644`, root:root when run as root, atomic rename.

It never copies or writes `manifest.toml`; `--check-only --optional-only <id>` verifies the file
in place. An id that is unknown, declared only by the main manifest or malformed is refused.

## 3. The setup step (`scripts/setup.sh`, "eye model")

`--eye-model on|off` follows the `--sonar on|off` scheme. The step runs as root after the
security key unlock step, before the daemon check, and inside `--only-phase presence`. Its
markers report under the presence step of the wizard.

`on`:

1. Refuses a missing or linked models directory or manifest, a manifest over 64 KiB, and an
   opt-in table whose source is not under `https://storage.googleapis.com/mediapipe-models/`
   (the official prefix of OGP4) or whose file name is not a bare name. This happens before any
   download.
2. Journals `eye_model_changed` and backs up the manifest, then runs
   `download_models.sh --optional-only mediapipe_face_landmarker_v2`, bounded by
   `EYE_MODEL_DOWNLOAD_TIMEOUT_S` (960 s).
3. Builds the candidate manifest in the models directory: the deployed manifest without any
   older block, followed by the opt-in table, unchanged, between two marker lines:

   ```
   # BEGIN soos-setup optional model mediapipe_face_landmarker_v2 (scripts/setup.sh --eye-model)
   [models.mediapipe_face_landmarker_v2]
   ...
   # END soos-setup optional model mediapipe_face_landmarker_v2
   ```

4. Verifies the candidate with `download_models.sh --check-only --manifest <candidate>`. This
   hashes every attested model, the new one included. Only then is the candidate renamed over
   `manifest.toml`.
5. Restarts soos-daemon and waits until it is ready; the daemon hashes every attested model
   again at start-up.

Any failure restores the manifest byte for byte, removes a file the step added and
try-restarts the daemon. The line says nothing was attested and the double blink stays refused.
A failure of a later step of the run, or a signal, undoes the step through the journal.

`off` removes the block and the file (moved aside until the run ends, so a rollback can put it
back), restarts the daemon, and warns when the double blink is configured, because presence then
never unlocks. A table an administrator appended by hand (no managed block) is never changed by
`on` or `off`.

**Reinstall.** `scripts/install.sh` copies the repository manifest, which drops the block.
`system_up_to_date` accepts the repository manifest followed by the current block, so the model
never makes the system phase run again. When a reinstall does run, setup attests its block
again from the file already there, verified by `--check-only`. Without the option it never
downloads: a missing or altered file is reported `[SKIP]` with the command, and nothing is
attested.

**Why no new network tool.** `scripts/install.sh` already downloads the models as root with the
same script and the same curl. Setup itself calls no network tool (EMD10 bans `curl` and `wget`
in the step). Downloading as the session user and copying as root was rejected: a user-owned
staging file would add a window to swap it.

**Review follow-ups (EMD11).**

- A BEGIN line without its END line is refused by `on` and `off`, with nothing changed: setup
  never guesses where its block ends.
- The candidate manifest is checked against soos-daemon's 64 KiB bound before any change.
- `on` keeps an existing file of the same name aside, so an undo restores its bytes.
- Setup and the wizard both accept `presence_intent = "double_blink"` and the literal
  `'double_blink'`.
- Setup passes `--require-url-prefix https://storage.googleapis.com/mediapipe-models/`, so
  `download_models.sh` itself also refuses a source outside the official prefix.
- The file kept aside is named for the undo only after its copy or move succeeded; a partial
  copy is deleted, never restored over the intact file (EMD12).
- A hand-appended table is skipped before the candidate size check (EMD12).

## 4. Wizard (`soos-setup`)

No setup question writes `presence_intent`, because no `soos-admin` writer exists for it. So the
interactive wizard reads `/etc/soos/daemon.toml` (bounded, read only, never echoed) with
`platform::double_blink_configured`, and `Wizard::with_double_blink` enables
`Decision::EyeModel`. The question is asked:

- in the Advanced mode only, after the sonar;
- only when the double blink is configured and presence is not answered off.

It is recommended on, because the owner already chose a gesture that never unlocks without the
model. "Keep the current setting" stays the default cursor. The question names the source, the
size (about 3.8 MB), the pin and the fail-closed rule. The answers-file key is `eye_model`;
`true` with `presence = false` is a conflict.

## 5. Status texts

The `soos-admin status` lines "double blink: model missing" and "model file missing", and the
soos-daemon start-up warning "double blink: model missing", now name
`./scripts/setup.sh --eye-model on`. They keep the manual path.

## 6. Planned migrations (old → new)

| Item | Old | New |
|---|---|---|
| `download_models.sh` options | `--with-optional` fetches every opt-in entry with the attested models and copies the manifest | + `--optional-only <id>`: one opt-in entry, the manifest never written |
| `setup.sh` `system_up_to_date` | deployed manifest byte-equal to the repository manifest | equal to it, or to it followed by the current managed block |
| `setup.sh` phases of a full run | ... key unlock, verify | ... key unlock, **eye model**, verify (also in `--only-phase presence`) |
| `--only-phase` refusal of presence options | `--presence`, `--absence-lock`, `--sonar`, `--key-unlock`, `--key-plain-stick` | + `--eye-model` |
| Setup harness repo files | `models/manifest.toml` | + `models/optional_models.toml` |
| Setup harness fake `download_models.sh` | anything but `--check-only` exits 64 | + `--optional-only` (fake bundle, `STUB_EYE_DL_RC`), `--check-only` fails while a checked manifest attests the model without its file (`STUB_EYE_CHECK_RC`) |
| `Decision::ALL` | 18 | 19 (`EyeModel` after `Sonar`); `decisions_tests` expected lists gain it; the Advanced count with defaults kept stays 16 (not asked without the double blink) |
| `Answers` | no `eye_model` | `eye_model: Option<bool>` → `--eye-model on|off` |
| `terminal::run_wizard` | `(script, signals)` | `(script, signals, double_blink)` |
| `soos-admin status` missing lines, daemon start-up warning | manual path only | name `./scripts/setup.sh --eye-model on` first |
| `--check-config` calls in `setup.sh` (DCC9) | 4 | 4 (the step edits the models manifest, not `daemon.toml`) |

## 7. Checks

- The real bundle (a copy downloaded on 2026-12-19, not downloaded again) passes
  `download_models.sh --check-only --optional-only mediapipe_face_landmarker_v2` with the
  repository's `models/optional_models.toml`: 3,758,596 bytes, SHA-256 `64184e22…`.
- The repository manifest followed by the managed block, built by setup's own functions, parses
  as TOML with the four model tables.
- The URL is the one of the model ADR (`float16/1/face_landmarker.task` under the MediaPipe
  bucket).

## 8. Remaining

- A setup or wizard question that writes `presence_intent` needs a `soos-admin` writer
  (follow-up).
- `soos-admin` has no models subcommand. None was invented here (follow-up).
- A table appended by hand (the eye model, or the optional PAD member) is still replaced by a
  reinstall, as before.
- DBI16 (owner hardware check of the thresholds on real blinks) is unchanged.

# Walkthrough 452 — Experimental ultrasonic sonar: kept baseline, root switch, setup and GUI row (GitHub #819 PR 4)

- **Date**: 2026-12-19
- **Issue**: GitHub #819 (PR 4 of 5) — **Branch**: `feat/sonar-setup-switch`
- **ADR**: 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing", amendment "PR 4"
- **Matrix criteria**: SSW1–SSW15 verified
- **Behaviour**: unchanged for every installed system. The sonar stays off by default; nothing
  turns it on but `soos-admin sonar on`, `setup.sh --sonar on` (Advanced mode of the wizard) and
  the owner's own calibration and user unit.

## 1. Context

PR 1 delivered the DSP (`soos-sonar`), PR 2 the user-level helper (`soos-sonar-helper`), PR 3
the daemon integration (`[presence] sonar_enabled`, `sonar_max_unconfirmed_s`). Until now the
helper calibrated at every start of `--monitor`, so the owner had to leave the desk before
starting the unit, and the only way to turn the daemon side on was to edit `daemon.toml` by hand.

Owner answers of 2026-12-19: keep the calibrated baseline on disk (echo magnitudes, never
audio), calibrated once by a dedicated command while the owner is away; off by default,
experimental, setup Advanced mode only, with the consent text (some young people and most pets
hear the tones).

## 2. Decisions (ADR amendment "PR 4")

1. **The baseline record** (`crates/sonar-helper/src/baseline.rs`, pure): magic `SOOSSONB`,
   format version, DSP revision, the configuration words, a 64-bit FNV-1a fingerprint of the
   built-in output and input names, the direct-path magnitude, the noise power and one magnitude
   per echo bin. 1 404 bytes by default, at most 2 364, always smaller than one frame of samples.
   Strict decoding, then `soos_sonar::Baseline::restore` applies the SNR gates again.
2. **The file** (`crates/sonar-helper/src/store.rs`): `$XDG_STATE_HOME/soos/sonar-baseline`
   (else `~/.local/state/soos/`), 0600, `create_new` temp plus rename, directories created 0700
   one component at a time, owner and mode checked on read, the open file checked against the
   checked path. It is the only file the helper writes (SAH16 migrated, SSW10 pins it).
3. **The flows**: `--calibrate` saves; `--monitor` loads and never calibrates; an unusable
   record or another built-in route at start plays nothing and exits refused (exit 2); another
   built-in route during a run is refused like an external one (`route-not-calibrated`,
   `Unknown`).
4. **The root switch** `soos-admin sonar on [--max-unconfirmed-s N] | off`: a managed block
   after the `[presence]` header (after the absence lock block when it holds the header), `on`
   only with the absence lock on, the bound mirrored from `soos-presence-core`; `absence-lock`
   refuses any change while the sonar is on. No `calibrate` subcommand: root never touches audio.
   `soos-admin status` prints `Sonar:` from `daemon.toml` only.
5. **Setup**: `--sonar on|off`, `phase_sonar` journaled and restorable like the absence lock;
   off before the absence lock step, on after; `--absence-lock off` turns a soos-admin sonar off
   too. Setup prints the owner's steps and never runs the helper or its unit (a calibration needs
   the owner away from the desk).
6. **Wizard**: `Decision::Sonar`, Advanced only, after the security key questions, asked only
   when the absence lock is answered on, recommended off, with the consent text.
7. **GUI**: a read-only `Sonar:` row, hidden while off.

8. **Review follow-ups**: writer and reader apply the same directory rule (linked ancestors
   followed, the `soos` directory itself never a link); `--calibrate` and a `baseline missing`
   refusal print `baseline path <absolute path>` (the shell and the user manager may have
   different `XDG_STATE_HOME`); the setup plan warns that the absence lock and its delay cannot
   change while the sonar is on; SSW10 also bans `print!(`, `eprint!(`, `extern ` and
   `tempfile` in `store.rs`.

## 3. Planned migrations (old -> new)

| Item | Old | New |
|---|---|---|
| SAH16 (`sonar_helper_contract`) | no file write anywhere in the helper | the only writer is `store.rs` (baseline file and its temp), pinned by SSW10 |
| `--monitor` | calibrates at start (owner away at every start) | loads the stored baseline; refuses without one |
| `--calibrate` output | `calibration ok pings 32 silences 8 rate 48000` | `... rate 48000 saved`, then `baseline path <path>` for a file store |
| `cli::run`, `cli::run_forwarding` | `(mode, backend, out[, forward])` | `(mode, backend, store, out[, forward])`; CLI and link tests set up `MemoryStore::calibrated()` (assertions unchanged) |
| `soos_sonar::Baseline` | magnitudes crate-private | `direct_magnitude`, `noise_power`, `magnitudes` public, `restore` added |
| `Decision::ALL` | 17 | 18 (`Sonar` after `KeyPlainStick`); `decisions_tests` expected list gains it; the Advanced count with defaults kept stays 16 |
| setup harness fake `soos-admin` | absence-lock, key-unlock | + `sonar` |
| DCC9 `--check-config` calls in `setup.sh` | 3 (preview, absence lock, key unlock) | 4 (+ `phase_sonar`, one call) |
| `soos-admin absence-lock` | any change allowed | refused while the sonar is on (unchanged requests pass) |
| `RouteRefusal` | 6 classes | + `NotCalibrated` (`route-not-calibrated`) |
| `HelperError` | Route, Audio, Sync, Calibration | + `Baseline(BaselineError)` |

## 4. Owner flow

```
sudo soos-admin absence-lock on
sudo soos-admin sonar on                      # or ./scripts/setup.sh --absence-lock on --sonar on
sudo systemctl restart soos-daemon            # setup does this itself
# as the owner, in the session, never as root; leave the desk first:
soos-sonar-helper --calibrate                 # about 2 s of tones; saves the baseline
systemctl --user enable --now soos-sonar-helper.service
```

Turning it off: `./scripts/setup.sh --sonar off` (or `sudo soos-admin sonar off` and a daemon
restart), then `systemctl --user disable --now soos-sonar-helper.service`. After a new speaker,
microphone or a sonar configuration change: `soos-sonar-helper --calibrate` again, then
`systemctl --user restart soos-sonar-helper.service`.

## 5. Tests

- `soos-sonar`: SSW1 (restore round trip and gates).
- `soos-sonar-helper`: SSW2–SSW4 (codec, strict decoding and proptests, file store, CLI flows).
- `soos-admin-cli`: SSW5–SSW6 (writer, absence-lock cross-check, status line).
- `soos-setup-tui`: SSW7 (question, mapping, retry, marker).
- `soos-gui`: SSW8 (row and poll).
- `soos-invariants`: SSW9 (setup harness), SSW10–SSW15 (static contracts, docs).

No test plays or records audio; nothing runs `systemctl`.

## 6. What remains (PR 5)

Hardware validation on real laptops: band response through the helper, `pactl` port names per
driver, `pw-cat --properties` on older PipeWire, alignment and baseline stability across
reboots and volume changes (how often a stored baseline is refused by the gates or the
direct-path tolerance), false detections with pets, fans and passers-by, the power cost against
the camera-only watch, mixing with music and calls; it may retune item (8) of the ADR (a retune
bumps the DSP revision or changes the configuration, which invalidates stored baselines).

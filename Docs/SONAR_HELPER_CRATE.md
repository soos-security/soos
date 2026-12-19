# `soos-sonar-helper` Crate — User-Level Audio Helper of the Experimental Sonar

## 1. Purpose

`soos-sonar-helper` (`crates/sonar-helper`, binary `soos-sonar-helper`) is the user-level audio adapter of the
**experimental**, opt-in ultrasonic sonar presence sensing (GitHub #819 PR 2, ADR 2026-12-19 "Experimental
Ultrasonic Sonar Presence Sensing", amendment "PR 2", matrix SAH1 to SAH20). It plays the chirp of
[`soos-sonar`](SONAR_CRATE.md) on the built-in speaker, records the built-in microphone, aligns the capture on the
direct path and hands the frames to the pure DSP. It is a thin adapter: the signal processing stays in `soos-sonar`.

The sonar **never unlocks** and never locks: its verdicts only map to the four camera decisions of
`soos_sonar::SonarHint`, and every `Unknown` (the helper's own causes included) is camera-only. In PR 2 the helper
only prints verdict classes; the presence integration of PR 3 sends its 8-byte message to the daemon.

It runs in the owner's **user session**, never as root (it refuses uid 0), under a sandboxed systemd user unit that
is shipped **disabled and off by default**: no package, script or NixOS option turns it on. Some young people and
most pets hear 18 to 20 kHz tones; the owner enables the mode only with the consent of everyone in the room.

Business crate: `#![forbid(unsafe_code)]`, workspace lints, in `test_business_crates_forbid_unsafe_code`. Normal
dependencies: `soos-sonar` and `zeroize` only. Nothing depends on it.

## 2. Modules

| Module | Content |
|---|---|
| `route` | The internal-speaker rule: four read-only `pactl` queries, bounded parsers, `Route` / `RouteRefusal`, `InternalRoute` (only the rule builds one) |
| `tools` | Fixed absolute tool paths, cleared environment, bounded queries, `StreamChildren` (capture reader thread, playback pump, both reaped on drop) |
| `audio` | The `AudioBackend` / `Capture` seam, `PingTrain`, `Emission`, the `pw-cat` arguments and `STREAM_PROPERTIES`, `SystemAudio` |
| `sync` | Alignment of a ping run on the direct path (`find_direct_offset`, `FrameCutter`) |
| `flow` | `calibrate` / `calibrate_on_route` (self-test and calibration plans), `monitor`, `monitor_stored` (route bound to the stored baseline, #819 PR 4), their bounds |
| `baseline` | The codec of the baseline kept between starts (#819 PR 4): echo magnitudes bound to the format version, the DSP revision, the configuration and a route fingerprint; `StoredBaseline`, strict decoding |
| `store` | `BaselineStore`, `FileStore`: the baseline file, the only file the helper writes (#819 PR 4) |
| `message` | `SonarReport`, `ReportVerdict`, `ReportUnknown`: the verdict message and its strict 8-byte encoding |
| `link` | `DaemonLink` (sender thread), `Pacer` (send schedule) and `frame`: the one-way link of `--monitor` to the daemon socket (#819 PR 3) |
| `buffer` | `SampleBuf`, the bounded sample buffer wiped after every frame and on drop |
| `error` | `AudioError`, `SyncError`, `BaselineError`, `HelperError`: classes only |
| `cli` | The command line |
| `mock` | `ScriptedRunner`, `MockAudio`, `MockRoom`, `MemoryStore` (feature `mock-audio`, tests only) |

## 3. The internal-speaker rule

The helper emits only when the default output is the built-in speaker **and** the default input the built-in
microphone. It reads them with `pactl get-default-sink`, `pactl get-default-source`, `pactl list sinks` and
`pactl list sources` (PulseAudio, or PipeWire through `pipewire-pulse`), in the C locale (the tool environment is
cleared). An endpoint is internal only when:

- its card is on the PCI bus (`device.bus = "pci"`) or has the `internal` form factor, and no other form factor;
- nothing names an external device: `bluetooth` or `usb` bus, a monitor (`device.class = "monitor"` or a `.monitor`
  name), or `hdmi`, `displayport`, `iec958`, `spdif`, `bluez`, `bluetooth`, `usb`, `headphone`, `headset`, `line` in
  the name, the profile, the active port, its type or its description;
- for the output, the active port is a speaker (`type: Speaker`, or a port name containing `speaker` when the type is
  not printed: `analog-output-speaker`, UCM `[Out] Speaker`);
- for the input, the active port is the internal microphone (`analog-input-internal-mic`, or the description
  `Internal Microphone` or `Digital Microphone`, UCM `[In] Mic1`), typed `Mic` when the type is printed.

Anything else is `output-external`, `output-not-internal-speaker`, `input-external`, `input-not-internal-microphone`
or `no-default` (missing or ambiguous default), and **nothing is played**. A failing query (no `pactl`, no server) is
an audio error, also without emission. Plugging headphones into the jack of the built-in card switches the active
port, so the rule refuses; during a run the direct path vanishes at once, the estimator answers
`Unknown(OutputChanged)` and the run stops within one frame (40 ms), before the next route check (every 2 s).

The helper **never changes a volume, a mute, a port, a profile or a default**: the only `pactl` arguments are the four
queries above, and the stream arguments set no volume. The chirp's level is bounded by the DSP cap (-20 dBFS) at
whatever volume the owner set.

## 4. Streams and bounds

- **Tools**: `pw-cat` (PipeWire) for both streams and `pactl` for the route, each resolved from a fixed list
  (`/usr/bin`, `/run/current-system/sw/bin`, `/usr/local/bin`), root-owned, not group or world writable, executable;
  never through `PATH`. Every child runs with only `XDG_RUNTIME_DIR` in its environment, in `/`, stderr discarded.
- **Format**: raw mono 32-bit float at 48 kHz on the named device (`--target <sink>`, `--target <source>`). Every
  stream sets `node.dont-reconnect` (never moved to another device when its target goes away) and
  `node.dont-fallback` (never linked to the default device when its target is missing at link time): the stream
  fails, and the run with it, instead of playing on an unverified device.
- **No `pacat`**: `pacat` cannot forbid PulseAudio's fallback to the default device (no "don't move" or "don't
  fall back" option), so a PulseAudio-only system plays nothing (`audio tool-not-found`). `pactl` is still needed for
  the route (PulseAudio or `pipewire-pulse`).
- **Ping train**: one period is the chirp then zeros, `max(frame, 48 000 / 25)` samples (1 920 by default), played
  over and over by a pump thread; 25 pings per second.
- **Alignment**: playback and capture are separate processes, so the helper reads one period plus one frame, scans it
  with the `soos-sonar` analyser in windows 256 samples apart, and cuts every later period so that the direct path
  sits 128 samples into the frame (`DIRECT_LEAD_LAGS`). A drift smaller than the 512-lag search is absorbed by the
  analyser; a larger one is an output change and restarts the run.
- **Route re-checks**: the rule runs before every run, again right before the ping run of a calibration (the
  silent run takes about 0.7 s, long enough to plug in headphones; a refused or different route is
  `route route-changed` or the refusal itself, and nothing is played), and every 2 s inside ping runs. Both must
  name the same output and input as at the start of the run.
- **Parser hardening**: a key the rule reads (`Name:`, `Active Port:`, `device.bus`, `device.form_factor`,
  `device.profile.name`, `device.class`) that appears twice in a block, for example through a newline inside another
  value, an active port listed twice, or an active port missing from the `Ports:` list makes the endpoint unknown: no
  emission.
- **Bounds**: every run has a sample budget (warm-up of 0.5 s, the alignment, its frames) and every chunk a 2 s read
  deadline; queries a 1.5 s deadline and a 16 KiB (one line) or 1 MiB (enumeration) output bound; the capture channel
  holds at most 8 chunks of 4 KiB. A monitor run lasts at most 60 s (1 500 frames): its children are then killed and
  reaped, the route is checked again and the run realigned. Five failed runs in a row end the monitor (the unit
  restarts it 30 s later); a refused route waits 5 s before the next check.

## 5. Self-test, calibration and monitor

```
soos-sonar-helper --check-route              # the rule only; plays nothing
soos-sonar-helper --self-test                # 4 silent and 16 ping frames through the calibrator
soos-sonar-helper --calibrate                # 8 silent and 32 ping frames (leave the desk); saves the baseline
soos-sonar-helper --monitor [--seconds N]    # load the baseline, then a verdict line on every change
```

Since #819 PR 3, `--monitor` also hands every verdict to `link::DaemonLink`, which sends it to the daemon socket
`/run/soos/daemon.sock` (one-way, `Docs/IPC_PROTOCOL.md` §16): at once on a change (at most every 250 ms) and again
every second, each frame on its own connection (connect, write, close: it never holds one of the owner's two per-UID
daemon connections between reports), the connect and the write bounded by 250 ms each and the stop by 1 s; any error
drops that report and the next due report tries again. The printed lines
are unchanged; self-test, calibration and `--check-route` send nothing. The daemon admits the reports only with
`[presence] sonar_enabled = true` and the absence lock on (`Docs/DAEMON.md` §6.7); without a daemon, or with the
sonar off there, the monitor runs as before and the daemon stays camera-only.

The calibration records the emission-free frames in a run **without any playback process**, then the ping frames in
an aligned ping run, and hands both to `soos_sonar::Calibrator`. Its refusals (`band-not-passed`, `echo-too-weak`,
`room-not-still`, `unstable-latency`, `clipped`, `microphone-silent`, ...) come back as `HelperError::Calibration`;
an alignment failure as `HelperError::Sync`, a route refusal as `HelperError::Route`, a tool failure as
`HelperError::Audio`. Output lines are classes with integer counts only, for example `self-test ok pings 16
silences 4 rate 48000`, `calibration refused calibration band-not-passed` or `verdict present`; never a sample, a
level, an SNR or a device name.

Exit codes: `0` success, `1` an audio failure (retried by the unit), `2` a refusal (route, alignment or calibration;
`RestartPreventExitStatus=2 78`, so the chirp is not replayed in a loop), `78` a bad argument or environment (root, no
usable `XDG_RUNTIME_DIR`).

### 5.1 The baseline kept between starts (#819 PR 4)

Owner decision of 2026-12-19: the empty-room baseline is calibrated once, by `--calibrate` while the owner is away
from the desk, and kept; `--monitor` loads it and **never calibrates** (in PR 2 and PR 3 it calibrated at every start,
so the owner had to leave the desk before starting the unit). The record holds **echo magnitudes, never audio**: the
mean direct-path magnitude, the matched-filter noise power and one mean magnitude per lag of the echo window (336
values with the default configuration, at most `MAX_ECHO_LAGS` 576; always fewer values than one analysed frame has
samples, so it cannot hold a frame). Layout, little endian: magic `SOOSSONB`, format version `1`, DSP revision `1`,
the configuration (rate, band, chirp and fade lengths, amplitude bits, range, number of bins), a 64-bit FNV-1a
fingerprint of the built-in output and input names (the names themselves are not stored), the two scalars, then the
magnitudes: 1 404 bytes by default, at most `MAX_BASELINE_BYTES` (2 364). Decoding is strict: exact length, magic,
version and DSP revision (`version`), the helper's configuration (`config-changed`), then
`soos_sonar::Baseline::restore` applies the direct-path and echo SNR gates again (`gates-refused`).

The file is `$XDG_STATE_HOME/soos/sonar-baseline` (else `$HOME/.local/state/soos/sonar-baseline`; the `soos` state
directory of `soos-lights`), the **only file the helper writes** (`store.rs`, contract SAH16 as migrated by PR 4 and
SSW10): missing directories created one at a time with mode 0700, the directory owned by the owner and not group or
other writable (writer and reader apply the same rule: an existing ancestor is resolved like any path, so a linked
`/home -> var/home` works, but the `soos` directory itself must not be a link), a temp `.sonar-baseline.<pid>.<n>.tmp` created with `create_new` mode **0600**, written, synced,
renamed over the file, the directory synced. Reading refuses a link, a non-regular file, another owner, any group or
other permission bit (`unsafe-file`), a file over the bound (`too-large`), and a file swapped between the check and the
open.

Without a usable baseline the monitor plays nothing and exits refused (`monitor refused baseline missing`, `malformed`,
`version`, `config-changed`, `gates-refused`, `unsafe-file`; exit 2, so the unit does not replay it), and the daemon
stays camera-only. When the built-in output or input at start is not the calibrated one, it exits with `monitor
refused baseline route-changed`; when it changes to another built-in device during a run, the run stops at once and
the monitor reports `verdict unknown route-not-internal` (`RouteRefusal::NotCalibrated`, class
`route-not-calibrated`) until the calibrated route comes back. A configuration change (a future retune of PR 5) is
`config-changed`. In every case: calibrate again with `soos-sonar-helper --calibrate`, then `systemctl --user restart
soos-sonar-helper.service`.

**Same state directory on both sides.** The path comes from the environment of each process: `--calibrate` run from a
shell uses that shell's `XDG_STATE_HOME` (else `HOME`), the unit uses the systemd user manager's. When they differ
(a shell that exports another `XDG_STATE_HOME`, `sudo -u`, a container), `--calibrate` saves where `--monitor` does not
look, and the monitor refuses with `baseline missing`. Both sides print the absolute path: `--calibrate` adds `baseline
path <path>` after `... saved`, and the monitor adds it after `monitor refused baseline missing` (in the user journal).
Compare it with `systemctl --user show-environment`, and calibrate from a shell with the same environment (or unset
`XDG_STATE_HOME` in both). The path is the owner's own state directory; nothing else is printed.

## 6. The verdict message

`SonarReport { seq, verdict }` is encoded in 8 bytes: `'S'`, version `1`, a verdict code (`1` present, `2` absent,
`3` approaching, `4` leaving, `5` unknown), a cause code (`0` for a definite verdict; `1` settling, `2` wrong-length,
`3` non-finite, `4` clipped, `5` silent, `6` output-changed, `7` route-not-internal, `8` audio-unavailable) and the
sequence number (`u32`, little endian). Decoding is strict (length, header, codes). The message carries no sample,
level, score, device or time; `ReportVerdict::hint` gives the only action the daemon may take. The monitor reports on
change; the daemon link of PR 3 repeats the latest verdict every second so the daemon can drop a stale one (3 s).

## 7. Privacy

No audio is stored, logged or sent. Captured samples live only in `SampleBuf`s (wiped after every frame and on drop,
`zeroize`) and in the capture chunks (`Zeroizing`, wiped when consumed); the only file the crate writes is the
baseline of §5.1 (echo magnitudes, 0600), it has no logger, and it prints only from the command line, through classes
(contracts `sonar_helper_contract` SAH16 and `sonar_switch_contract` SSW10). `Debug` of a buffer or
an emission shows its length only. The kernel pipe between the capture tool and the helper is the one copy the
helper cannot wipe.

## 8. The user unit

`packaging/soos-sonar-helper.service` runs `soos-sonar-helper --monitor`. It is installed by `scripts/install.sh`
(ExecStart rewritten to `<prefix>/bin/soos-sonar-helper`), the Arch, RPM and Debian packages
(`dh_installsystemduser --no-enable`), and the NixOS option `services.soos.sonar.enable` (default `false`), always
**disabled**. Hardening (namespace-free, ADR 2026-11-20 "Unit Sandboxing and Core-Dump Protection"):
`NoNewPrivileges=yes`, `RestrictAddressFamilies=AF_UNIX` (PipeWire and PulseAudio sockets only, no network family),
`IPAddressDeny=any`, `MemoryDenyWriteExecute=yes`, `LockPersonality=yes`, `RestrictRealtime=yes`,
`RestrictSUIDSGID=yes`, `SystemCallArchitectures=native`, `UMask=0077`, `LimitCORE=0`, `MemorySwapMax=0`,
`SystemCallFilter=@system-service`, `RestrictNamespaces=yes`. `ProtectSystem=strict`, `PrivateNetwork=yes` and the
other `Protect*` / `Private*` settings are deliberately absent: in a user manager each implies `PrivateUsers=` and
fails with `226/NAMESPACE` where unprivileged user namespaces are refused; the file-write rule (the baseline only) and
the no-network rule are enforced in code and by `RestrictAddressFamilies=AF_UNIX`.

Opt in (experimental; some young people and most pets hear the tones): the administrator turns the daemon side on
(`sudo soos-admin sonar on`, or `./scripts/setup.sh --sonar on` in the Advanced mode; it needs the absence lock on),
then the owner, in the session and never as root, leaves the desk and runs `soos-sonar-helper --calibrate`, then
`systemctl --user enable --now soos-sonar-helper.service`. Setup prints these steps and never runs them. Opt out with
`systemctl --user disable --now soos-sonar-helper.service` (and `soos-admin sonar off`). The
uninstaller removes the binary and the unit; a user who enabled it runs `systemctl --user disable
soos-sonar-helper.service`.

## 9. Limits

- Unverified on hardware (PR 5): the band response of each laptop, the `pactl` port names of each driver (the rule
  fails closed on names it does not know), `pw-cat --properties` and `node.dont-fallback` on older PipeWire releases
  (a refused option is an audio error, never an emission; a release that ignores `node.dont-fallback` would leave the
  link-time fallback the direct-path check stops within one frame), the playback-to-capture latency stability, mixing with music and calls.
- The internal-speaker rule needs `pactl` (PulseAudio or `pipewire-pulse`); without it nothing is emitted.
- PulseAudio without PipeWire plays nothing: `pacat` cannot be pinned to the built-in device.
- Pets, fans and passers-by change the echo; the sonar only restricts when the camera runs (ADR item (1)).

## 10. Build cost

A leaf crate (`soos-sonar`, `zeroize`) that nothing depends on: the `cargo build --timings` critical path of the
workspace is unchanged.

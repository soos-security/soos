# soos-daemon Reference

> Crate: `crates/daemon` (`soos-daemon`)
> Scope: configuration file, connection model, authorization per request kind, startup and swap protection, presence auto-unlock.
> Source of truth: `crates/daemon/src/config.rs` (keys and defaults), `crates/daemon/src/dispatcher.rs`
> (request handling), `crates/admission/src/limits.rs` (the admission logic lives in the Tokio-free
> crate `soos-admission`, re-exported by the daemon at its former paths, GitHub #671,
> `Docs/ADMISSION_CRATE.md`), `crates/presence-core/src/` (the presence state, likewise in the
> Tokio-free crate `soos-presence-core`, `Docs/PRESENCE_CORE_CRATE.md`), `crates/daemon/src/preview.rs`. When this
> document and the code disagree, the code is right; the repository invariant
> `daemon_docs_contract::test_daemon_doc_documents_every_daemon_toml_key` fails the build when a
> parsed key is missing here (GitHub #206, review finding DMN-17).

---

## 1. Configuration File

`soos-daemon` reads its configuration from, in order:

1. `--config <FILE>` (`-c`): the file must exist and parse, otherwise the daemon refuses to start.
2. `/etc/soos/daemon.toml` (`DEFAULT_CONFIG_PATH`).
3. The built-in runtime defaults (`DaemonConfig::runtime_default()`), only when
   `/etc/soos/daemon.toml` does not exist.

Both files are read with the bounded reader shared with the daemon clients,
`soos_camera_v4l::daemon_config::read_daemon_config_text` (GitHub #315): the path is pinned with
`O_PATH` (symbolic links followed), must be a regular file of at most `MAX_DAEMON_CONFIG_BYTES`
(1 MiB), and the pinned inode is read through `/proc/self/fd/<n>`. There is no check-then-open:
a directory, FIFO, device node, unreadable, oversized or non-UTF-8 file at either path is a
startup error (a FIFO is refused at once, never read), not a fall back to the defaults.

No `daemon.toml` is packaged: a fresh install runs on the runtime defaults below. Every load path
starts from `DaemonConfig::runtime_default()`, so an absent file, an empty file and a file with an
empty `[pipeline]` table produce the same configuration (GitHub #205, see §1.4).

Parsing uses `toml` with `serde`: a malformed file or a value of the wrong type is a startup error
(`DaemonError::Config`). **Unknown keys and tables are ignored**, but each one is reported once at startup and by
`--check-config` as a configuration warning naming the key path, never its value (GitHub #522): a misspelt
`[presence] enable = false` leaves presence on and says so. Check spelling against this page.
Validation errors listed below are also startup errors; the daemon is fail-closed and never starts
with a half-applied configuration.

`--mock-camera` forces `[pipeline] use_mock_camera = true` (development only). It is applied
after the file is validated, so it does not make a file with `enforce_active_session = false`
acceptable (§1.3).

Non-fatal problems (an unknown `sensor_preference`, infrared settings that are not applied, and
`allow_virtual_camera = true`, which weakens the camera trust boundary; GitHub #318) are collected in
`DaemonConfig::warnings` while the file is parsed and logged at `warn` level by `main.rs` once
logging is initialized; a warning names the key, never its value.

### 1.1 Root keys

| Key | Type | Default | Notes |
|---|---|---|---|
| `log_level` | string | `"info"` | `tracing_subscriber::EnvFilter` directive; the `RUST_LOG` environment variable wins when set. |

### 1.2 `[socket]`

| Key | Type | Default | Validation / notes |
|---|---|---|---|
| `socket_path` | path | `/run/soos/daemon.sock` | Must be a file name directly inside `socket_dir` (`SocketConfig::validate`, a startup error otherwise; GitHub #315): the stale-node checks resolve its file name relative to `socket_dir`; a stale symlink or non-socket node is refused. |
| `socket_dir` | path | `/run/soos` | Validated at bind time: not a symlink, not writable by group or others unless the sticky bit is set (anyone who can write it could rename the socket and answer `pam_soos.so` in the daemon's place, GitHub #513); when `enforce_root_owner`, owned by root and, when `socket_group` is set, by that group (`socket::validate_directory_group`, GitHub #315). Under systemd it is created by `RuntimeDirectory=soos` with the unit's `Group=soos`. |
| `socket_mode` | integer | `0o660` | Permission bits applied with `fchmodat`. Write it as a TOML octal literal (`0o660`). It must never grant world access (AGENTS.md prohibits `0666`); keep `0o660`. |
| `enforce_root_owner` | bool | `true` | Require `socket_dir` to be owned by UID 0. `false` is refused unless `[pipeline] use_mock_camera = true` (test harnesses only, GitHub #513), like `enforce_active_session`. |
| `socket_group` | string | `"soos"` | Group given to the socket node (`fchownat`); members of this group may connect. |

### 1.3 `[dispatcher]`

| Key | Type | Default | Validation / notes |
|---|---|---|---|
| `max_concurrent_connections` | integer | `8` | Global connection permits; must be at least 1 and strictly above `[peer_limits] reserved_root_connections`. |
| `connection_timeout_ms` | integer (ms) | `2500` (`DEFAULT_CONNECTION_TIMEOUT_MS`) | Budget of one request (read, verification, encoding) and idle timeout of a persistent connection (§2). Must lie in 100..=10000. The default matches the GDM line `timeout_ms=2500` (user decision 2026-09-30); console/sudo requests stay capped by their 1000 ms PAM client deadline. |
| `enforce_active_session` | bool | `true` | Local-session policy for `Auth` and the local seat session check of `PreviewFrame` (§3). `false` is accepted only together with `[pipeline] use_mock_camera = true` (test harnesses); otherwise it is a startup error (GitHub #315, orchestrator decision). |
| `logind_sessions_dir` | path | `/run/systemd/sessions` | logind runtime session records read by the session policy. |

### 1.4 `[pipeline]`

| Key | Type | Default | Validation / notes |
|---|---|---|---|
| `camera_device` | path | auto (`/dev/v4l/by-id/default-camera` sentinel) | `""`, `auto` and `default` keep auto-detection; any other value is used verbatim (ADR 2026-09-30 "Single Camera Resolver"). A value holding a NUL byte is a startup error naming the key, never the value (GitHub #318; no path can hold one and `v4l` would panic on it). |
| `allow_virtual_camera` | bool | `false` | Opt-in to open a virtual or output-capable V4L2 node (v4l2loopback, vivid, output or memory-to-memory capability), copied to `CameraConfig::allow_virtual_device` (GitHub #318, ADR 2026-10-02 "Virtual V4L2 Nodes Are Never Biometric Cameras"). Test rigs only: when `true` the daemon logs a configuration warning at startup, because any local writer of such a node can inject frames. A value that is not a boolean is a startup error. |
| `sensor_preference` | string | colour cameras only | soos uses colour cameras only (ADR 2026-12-26 "Colour Cameras Only Until Infrared Is Proven", §6.8). `prefer_ir`/`ir`, `prefer_rgb`/`rgb` and `any` (case-insensitive) are still read, so an existing file stays valid, but no value selects an infrared camera: `prefer_ir` and `any` are logged as ignored. An unknown value is logged as a configuration warning (GitHub #315). |
| `allow_infrared` | bool | `false` | Development only: applied by a build with the `infrared-lab` feature of `soos-camera-v4l`, which no package or installer enables. The project's own tests enable it, so never install a daemon that `cargo test --release` left in `target/release`: run a normal `cargo build --release` first. Any other build ignores it with a warning. A value that is not a boolean is a startup error. |
| `idle_timeout_secs` | integer (s) | `10` | Inactivity delay before the capture thread drops to its idle rate / standby. |
| `warmup_frames` | integer | `0` (`DAEMON_DEFAULT_WARMUP_FRAMES`) | Frames discarded after each camera (re)start. The daemon default is the same with and without a config file (GitHub #205); the camera crate's library default of 20 does not apply to the daemon. |
| `use_mock_camera` | bool | `false` | Simulated camera (development only). `true` is logged as a startup warning; `[dispatcher] enforce_active_session = false` is reported as a configuration warning at startup and by `--check-config` (GitHub #540). |
| `models_dir` | path | `/var/lib/soos/models` | Directory holding `manifest.toml` and the attested ONNX models; checksums are verified before the socket opens (fail-closed). |
| `inference_intra_threads` | integer | ONNX Runtime default (`soos_inference_ort::default_intra_threads()`) | ONNX Runtime intra-op threads per model session (GitHub #252); spin-waiting stays disabled. |
| `biometrics_dir` | path | `/var/lib/soos/biometrics` | Encrypted templates (`0700 root:root`). |
| `master_key_path` | path | `/var/lib/soos/master.key` | Template master key (`0600 root:root`). |

#### `[pipeline.evidence]` (opt-in intrusion snapshots)

| Key | Type | Default | Notes |
|---|---|---|---|
| `enabled` | bool | `false` | Strictly opt-in. When set, the daemon seals a snapshot for an admitted `PasswordFailed` event (reason `PasswordFailed:<service>`, the sanitized PAM service, GitHub #529; such captures leave the last `cap / 5` slots of the per-UID and of the global daily cap, defaults 2 and 20, to `PadFailed`; `Docs/IPC_PROTOCOL.md` §11 lists the admission rules) and for every `Auth` request vetoed as a presentation attack (reason `PadFailed`, the capture that triggered the veto, one per request, written on the blocking pool after the `Deny` / `PadFailed` response is rendered; GitHub #261). A `PasswordFailed` snapshot can only be captured while the camera is already producing frames: for about `idle_timeout_secs` (default 10 s) after the last camera activity the camera stays warm, so a password failure in that window gets a frame; once the camera has gone idle, the event is still recorded but no frame can be sealed. **Known limitation (review EVID-03, GitHub #530, closed by this documentation on the owner ruling of 2026-12-03): an intruder who waits for the camera to go cold before submitting a wrong password evades `PasswordFailed` evidence capture.** Waking the camera from the event itself is deliberately not done, as that would destroy the property that an event cannot switch the camera on, and the event socket accepts events from any `soos`-group peer for its own UID (`Docs/EVIDENCE_STORE_CRATE.md` §Known Limitation). Since review PPHY-03 (GitHub #571, remediation batch 8), the per-UID daily cap no longer refuses outright once full: it evicts the oldest entry of an evictable class first (`soos-evidence-store`'s `SnapshotClass::{Observed, Telemetry}` ring, `Docs/EVIDENCE_STORE_CRATE.md` §"Per-class eviction"), so covering the camera to burn the quota on `PasswordFailed` frames of nothing no longer costs the presentation-attack snapshot that matters once the lens is uncovered. |
| `base_dir` | path | `/var/lib/soos/evidence` | `0700 root:root`. |
| `key_path` | path | `/var/lib/soos/evidence.key` | Evidence encryption key, loaded or created only when `enabled` is set (GitHub #312): a disabled store never touches it, so a missing key means evidence was never enabled. |
| `retention_days` | integer | `7` | Snapshots older than this are purged: at startup, every hour, after every write and after a refused write, even while `enabled` is off (GitHub #528). |
| `daily_cap_per_uid` | integer | `10` | Maximum snapshots per UID and day. |
| `daily_cap_total` | integer | `100` (`DEFAULT_DAILY_CAP_TOTAL`) | Maximum snapshots per day across all UIDs (GitHub #276); refused before any write without consuming the per-UID quota. The day's total is derived from the snapshot files already stored, so it survives a restart. |

#### `[pipeline.thresholds]`

| Key | Type | Default | Validation |
|---|---|---|---|
| `match_threshold` | float | `0.50` | Must lie in `[0, 1]` and be at least `ThresholdConfig::MIN_MATCH_THRESHOLD` (0.40). Default calibrated for SFace (GitHub #278); a host that still sets the retired `0.70` keeps it. |
| `pad_threshold` | float | `0.85` | Must lie in `[0, 1]` and be at least `ThresholdConfig::MIN_PAD_THRESHOLD` (0.50); PAD can never be disabled from the file (GitHub #170). |

The section is parsed by `soos_policy::pipeline_thresholds_from_toml` / `soos_policy::ThresholdConfigFile`, shared with `soos-enroll` (GitHub #525): `soos-enroll enroll` and `soos-enroll verify` apply the same thresholds, merged over the defaults and validated with the same security floor, and print them with their source. A file whose section cannot be applied makes `soos-enroll` refuse to capture or compare, as `soos-daemon` refuses to start.

#### `[pipeline.rate_limit]` (authentication attempts per target UID)

| Key | Type | Default | Notes |
|---|---|---|---|
| `max_attempts` | integer | `40` | Attempts accepted per window and per target UID, shared by every face request (`sudo`, GDM, lock screens) and by presence scans (GitHub #323; was `5`). Presence never consumes the last 5 attempts of a window (`PRESENCE_RESERVED_ATTEMPTS`), so PAM always keeps at least the former budget. A value of `5` or less with presence enabled is accepted with a startup warning (presence then never scans). A rate above 120 attempts per minute (`MAX_RATE_LIMIT_ATTEMPTS_PER_MINUTE`) is accepted with a startup warning that the brute-force limit is weakened (GitHub #523). |
| `window_duration_secs` | integer (s) | `60` | Sliding window. |
| `max_tracked_uids` | integer | `1024` | Bounded limiter table. Below `64` (`MIN_RATE_LIMIT_TRACKED_UIDS`) a startup warning says that LRU eviction can reset an active target's history (GitHub #523). |

#### `[pipeline.face_backoff]` (escalating per-UID presentation-attack back-off, GitHub #507, remediation batch 8)

An additive mechanism layered on top of `[pipeline.rate_limit]`, keyed on a dimension that
rate limit never sees — presentation-attack vetoes — rather than on raw attempt count. It is
**on by default**: the owner ruled on 2026-12-03 (`AI/DECISIONS.md` ADR 2026-12-03 "Face
Back-off Enabled by Default, Ending in Password Required") that the escalation stays enabled and
ends in "password required"; the numeric `[pipeline.rate_limit] max_attempts` budget above
(ADR 2026-10-02 item (8) / risk (b)) is unchanged and the escalation sits on top of it. Every
key below is optional. Shared by the PAM `Auth` path and the presence worker: a spoof veto on
either path escalates the same per-UID state, persisted at
`/var/lib/soos/state/face-backoff.state` (mode `0600`) so neither a reboot nor a daemon restart
resets it. Only presentation-attack vetoes count: never a non-match, a no-face capture, an
empty-room presence scan or a passer-by (fix-design caveat `G202-01`).

| Key | Type | Default | Notes |
|---|---|---|---|
| `free_vetoes` | integer | `3` | Presentation-attack vetoes that cost no cool-down. `0` escalates from the first veto. Range `0..=1000`. |
| `base_cooldown_secs` | integer (s) | `30` | Cool-down applied to the first charged veto; doubles with each further veto up to `max_cooldown_secs`. Must be at least `1` (a silently disabled back-off is the failure mode this validation exists for). Range `1..=3600`. |
| `max_cooldown_secs` | integer (s) | `900` | Upper bound of one cool-down. Must be at least `base_cooldown_secs`. Range `base..=86400`. |
| `decay_secs` | integer (s) | `3600` | Quiet period after which a UID's veto counter is forgotten. Must be at least `1`. Range `60..=604800`. |
| `max_tracked_uids` | integer | `1024` | Maximum UIDs tracked at once; the least recently vetoed UID not currently cooling down is evicted at capacity. Must be at least `1`. Range `1..=65536`. |
| `password_required_vetoes` | integer | `7` | Charged vetoes (vetoes beyond `free_vetoes`) after which the UID leaves the cool-down ladder for the terminal **password required** state: face is refused with no expiry and no decay (the 10th veto with the default 3 free ones) until a root peer reports a password success (below). Must be at least `1` (`0` is refused at load, never a silent "off"). |

Escalation at the defaults: vetoes 1–3 free, veto 4 costs 30 s, 5 costs 60 s, 6 costs 120 s, 7
costs 240 s, 8 costs 480 s, 9 and beyond cost the 900 s cap — about 4 trials per hour at
steady state instead of the roughly 43 200 hands-free presentation trials a day the presence
path allowed before this batch (review DDEC-01 / DPRS-01, GitHub #507, #515; the numeric
`rate_limit` budget itself stays open, see above). The cap holds for every later veto: the
cool-down is `base * 2^k` with a checked multiplication, so it never decreases and never wraps
back to zero (a bare `base << k` silently returned `0` from veto 58 on).

On the PAM `Auth` path the gate runs after the attempt reservation and before the camera wake:
a request refused by a cool-down (`ProtocolError`/`RateLimited`) still costs one attempt of the
shared `[pipeline.rate_limit]` window, so probing during a cool-down also drains that budget,
and never turns the camera on. The back-off is keyed on `CLOCK_REALTIME`; when it cannot be
read, the gate fails closed — the `Auth` is answered `Unavailable`/`InternalError`
(`PAM_IGNORE`, the password still works) and the presence tick is skipped as
`clock_unavailable` — and a veto is stamped with the instant the gate read when a later read
fails, never with `0` (where it would decay at once).

**Terminal state: password required (owner ruling of 2026-12-03, GitHub #507).** After
`password_required_vetoes` charged vetoes (the 10th veto at the defaults, roughly 30 + 60 + 120 +
240 + 480 + 900 s of cool-downs into an attack) the cool-down no longer expires: every `Auth`
request is answered `ProtocolError`/`RateLimited` (`PAM_IGNORE`, the password still works) and
presence skips the owner as `face_backoff`, with no camera wake, until the state is reset. The
state is never forgotten by decay, never evicted at capacity and survives a restart. What an
existing install now experiences: an owner whose face is never presented as an attack sees no
change; a UID that collects 10 spoof vetoes (for example a person holding up a phone replay at a
locked laptop) must type its password once, which clears the state when the reset reaches the
daemon.

**The reset** is a `PasswordSucceeded` event (`Docs/IPC_PROTOCOL.md` §11) that the daemon
honours **only from a root peer** (`SO_PEERCRED` UID 0) and only for the UID it names; an
unprivileged peer, even one naming its own UID, resets nothing, because a reset any peer can send
is forgeable (`G202-01`). `pam_soos.so` sends it from `pam_sm_setcred` when the face line of the
same PAM transaction was asked and did not grant, so another credential did (GitHub #925, #926,
`Docs/PAM_MODULE.md` §6). Every "yes" below needs the soos face line in the PAM stack of that program:
it is missing from `sudo` when soos is active for GDM only, and `/etc/soos/<service>.disable` turns it off.

| Host | A password typed there resets the state |
|---|---|
| `sudo` that asks for the password and runs a command (it names the user who typed it, not the target user) | yes |
| `sudo -v` and `sudo -l`, also the password that `soos-cli` and `./setup.sh` ask for (they use `sudo -v`) | no: `sudo` calls `pam_setcred` only when it prepares a command, and the command that follows runs on the ticket, without a password |
| Console `login`, GDM login | yes |
| `su` | for the account it switches to, whose password it asks for, and only where its PAM file includes the shared auth stack (for example Ubuntu); not on Arch Linux, whose `su` has its own `pam_unix` line |
| GNOME unlock, which goes through GDM | expected, not confirmed on real hardware yet |
| Other display managers, `doas` | when they call `pam_setcred` with `PAM_ESTABLISH_CRED` or `PAM_REINITIALIZE_CRED`; not checked one by one |
| polkit | no: `polkit-agent-helper-1` never calls `pam_setcred` |
| A lock screen that runs as the user (`hyprlock`, `swaylock`) | no: not a root peer (accepted by the ruling) |

A login without a password resets nothing: a key-based SSH login, a cron job, `sudo` with
`NOPASSWD` or within its timestamp. The two known exceptions, a refused password first and then another
credential on the same PAM handle, are in `Docs/PAM_MODULE.md` §6. Where the password does not reset the state, run
`sudo -k true` and type the password (`-k` makes `sudo` ask again; soos must be active for `sudo`),
or log in again; until then the face stays refused, which is what "password required" means. Setting
`password_required_vetoes` very high keeps the time-bounded ladder only.

**Per-lock-period cap and summary on the presence path (GitHub #515, owner ruling of
2026-12-03).** Independently of the persisted state, presence stops scanning a lock period after
`PRESENCE_MAX_SPOOF_VETOES_PER_LOCK` (5, `crates/presence-core/src/period.rs`, not
configurable) presentation-attack vetoes in that period (tick skipped as `period_veto_cap`, no
camera wake, no attempt, no PAD trial): the password is required until the session is locked
again. Only vetoes count, never a non-match or an empty room. Each lock period also logs a
rate-limited summary (`Presence lock period summary`: `uid`, `spoof_vetoes`, `no_matches`,
`capped`, `ended`; `warn` when a veto was seen, otherwise `info`): at the scan that reaches the
cap, at most once per `PRESENCE_SUMMARY_INTERVAL_MS` (5 min) while counts change, and once when
the period ends. It carries counts only: no embedding, frame, score or user name, and presence
evidence is still never sealed (ADR 2026-10-02 decision (9)).

### 1.5 `[preview]` (camera preview for `soos` and `soos-remote`, GitHub #143, #345)

| Key | Type | Default | Validation / notes |
|---|---|---|---|
| `enabled` | bool | `false` | When `false`, only a root peer may request preview frames. |
| `allowed_uids` | list of integers | `[]` | Unprivileged UIDs allowed when `enabled`; at most `MAX_PREVIEW_ALLOWED_UIDS` (64). |
| `max_requests_per_sec` | integer | `40` | Per-peer-UID rate limit, root included (shared by every preview client of that UID). |
| `remote_view` | bool | `false` | Daemon-side opt-in for the live camera view of `soos-remote` (ADR 2026-10-07 "Live Camera View in `soos-remote` Through the Daemon Preview Channel"). A peer whose cgroup is the `soos-remote.service` user unit of its own UID is refused unless this is `true`. No effect unless `enabled = true` and the peer UID is in `allowed_uids`; `true` with `enabled = false` is accepted and inert. See below. |

Every unprivileged preview peer (GUI or companion) must also own an **active local seat session**:
the same record predicate as the root-peer `Auth` path (`UID` equal to the peer UID, `ACTIVE=1`
or `STATE=active`, `REMOTE=0` exactly — an absent or malformed `REMOTE` refuses —, a non-empty
`SEAT` and `CLASS=user`). A lingering user manager (`CLASS=manager`), an SSH session or a full
logout therefore gets no preview; a locked seat session still qualifies. Root peers skip this
check and the cgroup recognition below (ADR 2026-09-29 rule).

**Remote companion recognition.** On the first `PreviewFrame` of an unprivileged connection the
daemon reads the peer's `/proc/<pid>/cgroup` once (at most 16 KiB) and classifies it with
`classify_preview_peer_cgroup` (`crates/admission/src/preview_peer.rs`): only the systemd
hierarchies are considered (`0::` and `name=systemd`); a path below
`/user.slice/user-<u>.slice/user@<u>.service/` whose first non-`.slice` component is exactly
`soos-remote.service` (`REMOTE_COMPANION_UNIT`), with `<u>` equal on both sides and equal to the
peer UID, is the remote companion; any other path (`soos-gui.service`, `session-4.scope`,
`soos-remote@x.service`, ...) is local. A missing PID, an unreadable or oversized file, a
malformed or UID-inconsistent path, or lines that disagree refuse the preview (fail closed). The
result is cached for the connection. The first non-empty frame served to a companion connection
logs one `info` line (`Remote camera view: first preview frame served to soos-remote on this
connection`) with the peer UID only, never a size, dimension, sequence or pixel. This
recognition is an administrative opt-in and an audit aid, **not a security boundary**: any
process of the owner can start a unit of that name, or run `soos-remote` outside it (it is then
classified local and bypasses `remote_view`), and such code can already read the GUI preview.
A live camera view holds one of the UID's `max_connections_per_uid` connections for its whole
duration (§1.6) and uses at most `camera_fps` (≤ 10) of the shared per-UID preview quota.

**Preview placement (ADR 2026-10-12 "soos-remote Security Hardening").** On every preview request
of an unprivileged peer, after the UID-level local seat session check, the daemon checks where
the peer process itself runs (from the same cgroup read): inside `session-<id>.scope` that
session's own record must be a local seat session of the UID; under `user@<uid>.service` the UID
must match and own a local seat session and **no** remote (or UID-less) session, the rule of the
root `Auth` user-manager path; any other placement keeps the UID-level rule. So a preview client
started from an SSH session is refused, and `soos-remote` and user-unit GUIs are refused while an
SSH session of the owner (or a process left running from one) exists. A `soos-remote.service`
peer receives frames converted to Grey, YUYV or RGB24 within 640x480 (MJPEG decoded, NV12 and
larger frames decimated), because `soos-remote` has no image decoder.

### 1.6 `[peer_limits]` (GitHub #157, #175)

| Key | Type | Default | Validation / notes |
|---|---|---|---|
| `max_connections_per_uid` | integer | `2` | Concurrent connections of one unprivileged UID; at least 1. Root is exempt from this per-UID cap, but a setuid-root PAM host (real UID the unprivileged invoker, euid 0) is bounded by its own, separate, non-configurable `ROOT_CONNECTIONS_PER_INVOKER` = 2 concurrent connections per invoking account (`crates/admission/src/limits.rs`, GitHub #558 `PAM-01`); a genuine root peer (real UID 0) or an unresolvable origin stays uncapped up to the global capacity. Every UID inside an `/etc/subuid` range counts as one shared account holding at most one connection and no reserve (GitHub #514): membership of group `soos` extends to a member's subordinate UIDs. `/etc/subuid` is examined on the blocking pool, at most once per second (`SUBUID_RECHECK_INTERVAL_MS`), never on a Tokio worker; a late (250 ms) or failed examination keeps the last published ranges. One extra **auth-reserved** connection per unprivileged UID (not configurable) is admitted only for one `Auth` request whose whole first request arrives within 200 ms (ADR 2026-10-12); anything else on it is closed unanswered. |
| `reserved_root_connections` | integer | `2` | Permits usable only by root peers (`RootPeerOrigin::Root`/`Unknown`) and by setuid-root PAM hosts (`RootPeerOrigin::Setuid`, up to their own `ROOT_CONNECTIONS_PER_INVOKER` per invoker, GitHub #558); strictly below `max_concurrent_connections`. |
| `max_requests_per_connection` | integer | `1024` | At least 1. |
| `max_connection_lifetime_ms` | integer (ms) | `30000` | At least 1. |
| `max_events_per_window` | integer | `5` | `PasswordFailed` events per account (all subordinate UIDs share one key), and per PAM service and target UID for root peers; `0` drops all events. |
| `event_window_ms` | integer (ms) | `10000` | At least 1. |

### 1.7 `[presence]` (presence auto-unlock of locked local sessions, GitHub #323)

| Key | Type | Default | Validation / notes |
|---|---|---|---|
| `enabled` | bool | `true` | Enabled by default (owner decision). `false` keeps the worker from starting. |
| `scan_interval_ms` | integer (ms) | `2000` | Minimum time between the starts of two scans of one session; `1000..=60000`. `0` is refused (never "immediately" nor "disabled"). |
| `lock_grace_ms` | integer (ms) | `3000` | Time a session must have been observed locked before any scan or unlock; `1000..=60000`. `0` is refused. |
| `min_face_ratio` | float | `0.10` | Presence face distance gate (GitHub #685): the smallest face a presence scan accepts, as the smaller face-box side divided by the frame width. `0.0` disables the gate; any other value must be within `0.05..=0.6`. A non-finite or out-of-range value is a startup error naming the key (even with `enabled = false`). See §6 step 10. To fit it to your seat, run `soos-enroll presence calibrate-distance` (GitHub #766, `Docs/ENROLLMENT_CLI.md`): it suggests a value and writes nothing. |
| `attention` | string | `"off"` | Attention gate of presence unlock (GitHub #686): `"off"` or `"head"`, ASCII case-insensitive. `"head_and_eyes"` (eye gaze, needs a landmark model) is not supported yet and is refused like any other value; the error names the key, never the value. |
| `attention_dwell_ms` | integer (ms) | `1000` | Continuous time the head must face the screen; `300..=3000`. |
| `attention_max_yaw_deg` | integer (degrees) | `20` | Largest accepted absolute yaw (head turned left or right); `5..=45`. |
| `attention_min_pitch_deg` | integer (degrees) | `-15` | Lower end of the pitch window (negative: head tilted up); `-60..=60`, lower than `attention_max_pitch_deg`. |
| `attention_max_pitch_deg` | integer (degrees) | `30` | Upper end of the pitch window (positive: head tilted down; a camera above the screen sees a slightly lowered head); `-60..=60`. |
| `presence_intent` | string | `"none"` | Intent gesture of presence unlock (GitHub #680): `"none"` (presence unchanged) or `"double_blink"`, exact lower-case strings. `"long_close"` is not offered (owner decision 2026-12-12) and is refused like any other value; the error names the key, never the value. The eye-state model is opt-in: with `"double_blink"` presence unlocks only when the deployed models manifest attests `mediapipe_face_landmarker_v2` and the model loads; otherwise presence never unlocks and the daemon warns at start-up ("double blink: model missing" or "model load failed"). See §6.5. |
| `absence_lock` | string | `"off"` | Maximum security mode (GitHub #811): `"off"` or `"on"`, exact lower-case strings. With `"on"` the camera samples the owner while the owner's seat session is **unlocked**, and the owner's unlocked seat sessions are locked once the owner has not been seen for `absence_lock_delay_s`. It only ever locks. `"on"` needs `enabled = true` (a startup error otherwise). Any other value, and any other key that looks like these (ASCII case-insensitive: starting with `abs` or containing `absen`, such as `absense_lock` or `Absence_Lock`, in `[presence]`, at the root or in another table), is a startup error naming the key, never the value. It applies only to users who opted in to presence (§6 "Per-user opt-in"). See §6.6 for the costs. |
| `absence_lock_delay_s` | integer (s) | `8` | Time without the owner in front of the camera before the lock; `3..=120`, validated even when `absence_lock = "off"`. |
| `sonar_enabled` | boolean | `false` | **Experimental** ultrasonic sonar of the absence watch (GitHub #819 PR 3, §6.7): with `true`, the latest sonar verdict of the owner's user-level helper `soos-sonar-helper` may keep the camera off on a tick of the absence watch. It needs `absence_lock = "on"` (a startup error otherwise). Off by default; the sonar never unlocks and never locks on its own. |
| `sonar_max_unconfirmed_s` | integer (s) | `60` | Longest time the camera may stay off while the sonar says `present`: the camera matches the owner again at least this often; `10..=300`, validated even when the sonar is off. Any other key containing `sonar` (ASCII case-insensitive, anywhere in the file) is a startup error naming the key, never the value. |

Presence is also a **per-user opt-in** (security review 2026-11-10, DPRS-02 / GitHub #516), stored
next to the template and not in `daemon.toml`: see §6 "Per-user opt-in". `enabled = true` only
starts the worker; a user enrolled since that change is skipped until `soos-enroll presence on`.

The attention keys are validated even when `attention = "off"`. See §6.4 for the gate. To fit the
window to your seat and camera, run `soos-enroll presence calibrate-attention` (GitHub #686,
`Docs/ENROLLMENT_CLI.md`): it prints suggested `attention*` lines and writes nothing.

Both intervals are validated even when `enabled = false`. When `ceil(window / scan_interval)`
exceeds `max_attempts - 5`, a startup warning says that presence scans will be throttled by the
rate limit. See §6 for the behaviour.

### 1.8 Example

```toml
log_level = "info"

[dispatcher]
connection_timeout_ms = 2500

[pipeline]
camera_device = "auto"
warmup_frames = 0

[pipeline.thresholds]
match_threshold = 0.50
pad_threshold = 0.85

[presence]
enabled = true
scan_interval_ms = 2000
lock_grace_ms = 3000
min_face_ratio = 0.10
# Maximum security mode: lock when the owner leaves the camera frame (camera on while
# unlocked). The shipped default is "off".
absence_lock = "on"
absence_lock_delay_s = 8

[auth]
# Opt in to face for every PAM service, sudo and polkit included. The shipped default is "deny".
elevation = "allow"
# With "deny": lock screens to add to the built-in list. The shipped default is empty.
# extra_face_services = ["my-lock-screen"]

[lost_mode]
# Opt-in dead-man rule: arm lost mode after 72 hours without a successful owner
# authentication. The shipped default is 0 (off).
auto_arm_after_hours = 72
# Show a steady sign on the lock screen while lost mode is armed. The shipped default is false.
lock_screen_sign = true
lock_screen_contact = "Reward if found: call +33 6 00 00 00 00"

[proximity]
# Face and presence unlock need the owner's paired phone near; lock when it walks away.
# The shipped defaults are gate = "off" and walk_away_lock = false.
gate = "face_and_presence"
walk_away_lock = true
walk_away_delay_s = 30

[hwkey]
# Unlock with a FIDO2 security key: off (default), key_only, key_and_face or fallback.
mode = "fallback"
# Lock the session when a verified FIDO2 security key is unplugged. The shipped default is false.
lock_on_removal = true
# A plain USB stick with the face (only with mode = "key_and_face"). The shipped default is false.
# plain_stick = true
```

---

### `[auth]` (security review 2026-11-10, DIPC-04 / GitHub #512, batch 9 / GitHub #486)

| Key | Type | Default | Validation / notes |
|---|---|---|---|
| `elevation` | string | `"deny"` | `"deny"` or `"allow"`, ASCII case-insensitive; any other value is a hard config error at load time, never a silent default. `"deny"` (the default since ADR 2026-12-03 "Face Is Opt-In For Privilege-Granting Services", an allow list since ADR 2026-12-26 "Face Only For Known Login and Lock-Screen Services", GitHub #927) accepts a face `Auth` only from the services listed below. Every other PAM service is refused: `sudo`, `su`, `runuser` and `polkit-1` with their aliases, `doas`, `please`, `chsh`, `chfn`, and any name the daemon does not know. The answer is `Unavailable`/`PolicyRefused`, before the rate-limit reservation, the security key and any camera wake; PAM then falls through to the password. The check is on the `service` field of the request inside the daemon, so a caller that sets the field itself gains nothing. `"allow"` opts in to face for **every** service. Rationale: `sudo` suppresses PAM module output, so with `"allow"` same-uid malware could obtain a silent root approved by the face of an owner who happens to be at the screen (review DIPC-04, attack chain CH-LOCAL-02). |
| `extra_face_services` | array of strings | `[]` | Lock screens or logins to add to the list below while `elevation` is `"deny"` (GitHub #927). At most 16 names, exact and case-sensitive, 1 to 64 characters of `[A-Za-z0-9._-]` with no leading dot. `sudo`, `su`, `runuser`, `polkit-1`, `doas`, `please` and their aliases are refused here. One invalid name is a hard config error: the daemon does not start, and `soos-daemon --check-config` reports it. **Add only a program that opens or unlocks a session**: a tool that runs a command or changes an account would get the face without a deliberate act. |

**Services that may use the face by default**: `cinnamon-screensaver`, `cosmic-greeter`, `gdm-password`, `greetd`, `gtklock`, `hyprlock`, `i3lock`, `kde`, `lightdm`, `login`, `lxdm`, `ly`, `mate-screensaver`, `physlock`, `plasmalogin`, `sddm`, `soos-admin`, `swaylock`, `swaylock-plugin`, `vlock`, `waylock`, `xfce4-screensaver`, `xscreensaver`.

- GNOME's lock screen uses the GDM name above; a Quickshell lock screen uses the console login name unless its author chose another one. `soos-admin` is the diagnostic `soos-admin test-pam`, not a PAM service.
- **My lock screen is not on the list**: it asks for the password, which always works. `sudo journalctl -u soos-daemon` shows `refuses face authentication for a service that is not a known login or lock screen` with the exact `service="..."` name. Put that name in `extra_face_services`, then `sudo systemctl restart soos-daemon`. Do not use `elevation = "allow"` for that: it also opens `sudo`. If the name shown is `su`, `hyprlock` did not find `/etc/pam.d/hyprlock` and fell back to `su`: create that file instead, `su` is refused in this key.
- **Limit**: the daemon knows a program only by its PAM service name. A `service=` argument that root wrote on a PAM line, or a privilege tool built to call itself `login`, is not recognised.
- **To turn the face off for one service** whatever this table says, create `/etc/soos/<service>.disable` (for example `/etc/soos/doas.disable`); see `Docs/PAM_MODULE.md` section 7.
- **Upgrade impact**: a service that is neither a known login nor a known lock screen stops getting the face; face `sudo` has needed `elevation = "allow"` since ADR 2026-12-03.

### `[lost_mode]` (security review 2026-11-10, PPHY-02 / GitHub #570, batch 9 / GitHub #486)

The root key `lost_mode` holds one table; it configures the opt-in dead-man rule only (arming and clearing lost mode
by hand is `soos-admin lost-mode`, see §3).

**What lost mode is** (ADR 2026-12-23 "Lost Mode Survives a Reboot, Locks on Arming and Refuses the Remote
Unlock", GitHub #908): "password only". While the latch is armed the daemon refuses every face `Auth`, presence
unlock, the proximity tap unlock, the security key unlock and the companion's remote unlock (request kinds 5
`RemoteUnlockPermit` and 8 `RemoteUnlockGate` answer `Unavailable`/`PolicyRefused`, which `soos-remote` turns into
its existing `403 unlock_disabled`). Nothing else is refused: the phone can still ring the PC, arm the intruder
alarm, locate it, lock it, and read the alerts, push devices and status.

- **Where**: `/var/lib/soos/latch/lost-mode` (directory `0750`, root, group of `/run/soos`, created or narrowed by the
  daemon at start through an `O_NOFOLLOW` descriptor, never fatal), inside the daemon's `StateDirectory=`: no unit
  directive was added and nothing was widened (`ReadWritePaths=/var/lib/soos /run/soos` is unchanged, pinned by
  LMV11). It survives a reboot and a daemon restart; only `sudo soos-admin lost-mode clear` removes it. A latch
  armed under `/run/soos` before the upgrade keeps counting and is copied to the persistent location at the first
  start. When the persistent directory is unusable, arming falls back to `/run/soos/lost-mode` (one `warn`: a
  reboot clears that copy).
- **Lock on arming**: the daemon polls the latch every second (and evaluates the dead-man rule) and, on each arming
  it observes, locks every local seat session that is not locked yet through logind `LockSession` (the walk-away
  and key-removal lock action), at most 3 attempts, bounded by 3 s each. All three arming paths (the phone, any
  `soos` member over the socket, `soos-admin lost-mode arm`, the dead-man rule) lock the same way. A latch already
  armed when the daemon starts (after a reboot) does not lock again, so the owner can sign in with the password. A
  failed lock never touches the latch. The lock never stops a ring or disarms the intruder alarm.
- **Who can arm**: root for any UID, any `soos` member for its own UID; the latch is machine-wide and, with
  persistence, lasts until root clears it. The worst state is the password-only baseline.
- **Recovery when you get the PC back**: sign in with the password, run `soos-admin lost-mode status`, then
  `sudo soos-admin lost-mode clear` while `soos-daemon` runs (it removes both locations; a clear made while the
  daemon is stopped is not seen by the dead-man rule, which may re-arm at start if its window has expired). If
  `/var/lib/soos/latch` is not a directory (only root can make it so), `clear` names it: remove that entry by
  hand as root and clear again. Face, presence, tap, key and remote unlock work
  again at once; with the dead-man rule on, the clear also restarts its countdown. Re-check your passkeys and push
  devices (`Docs/REMOTE_COMPANION.md` §2m). A Debian `apt purge` deletes `/var/lib/soos`, latch included; a plain
  remove keeps it.

| Key | Type | Default | Validation / notes |
|---|---|---|---|
| `auto_arm_after_hours` | integer | `0` (off) | `0` or `1`..=`8760`; anything else (a negative number, a string, a float, a boolean, a value above one year) is a hard config error at load time naming the key. **Opt-in dead-man rule** (ADR 2026-12-11 "Opt-In Dead-Man Rule Arms Lost Mode"): once this many hours have passed on `CLOCK_BOOTTIME` (suspend and lid-closed time included) without a successful owner authentication, the daemon arms the persistent lost-mode latch `/var/lib/soos/latch/lost-mode` by itself (and locks the seat sessions), logging one `warn` line. A successful owner authentication is a face `Allow`, a presence unlock, or a non-face credential success reported by a **root** PAM peer (`PasswordSucceeded` from `pam_sm_setcred`, the trust rule and the hosts of the face back-off reset, section 1.4; a screen locker running as the user and polkit do not count) for an account with an enrolled face template: the countdown is one for the whole device, so an account without a face, also one with only a security key, does not restart it by password (GitHub #925). The rule is evaluated at every face `Auth` (step 6e, before the elevation check, so the request that finds the window expired is already refused), at both kill-switch checks of every presence tick, at every remote unlock permit, and every second by the lock on arming (GitHub #908), so it arms within about a second of the deadline. The countdown is mirrored to `<socket.socket_dir>/dead-man-stamp` (`0640`, decimal boot-clock nanoseconds), so a daemon restart resumes it; a stamp that is not a regular file, is oversized or malformed counts from boot (fail closed), a stamp from the future is clamped to now, and a reboot clears both the stamp and the boot clock, so the countdown restarts at every boot (persisting it is an open owner question of GitHub #908). Once armed, the latch behaves exactly like one armed by `soos-admin lost-mode arm` or the companion: it is persistent, face `Auth` and presence stop for every account, and only root (`sudo soos-admin lost-mode clear`) clears it; a later success never disarms it, and the root clear restarts the countdown. **What the owner experiences**: after more than `N` hours without using face, presence or a root-stack password (for example a trip with the laptop suspended), the next face attempt is refused and the password is required; run `sudo soos-admin lost-mode clear` to get face back (a reboot no longer clears it). |
| `lock_screen_sign` | boolean | `false` | Lock-screen sign of lost mode (GitHub #908, owner decision 4 of 2026-12-23; `Docs/LOCKSCREEN_WIDGET.md` §16). `false` (the default, **discreet**): every `RequestKind::LostModeSign` answer says "show nothing", armed or not, so a lock screen learns nothing. `true`: while the latch is armed the answer says "show" (a steady red frame and `Lost mode: password only`, never a strobe, never the lights or the ring). Any other type is a hard config error naming the key. |
| `lock_screen_contact` | string | `""` | Optional contact line shown under the sign (only while it is shown): at most 64 characters and 256 bytes from an allow-list (printable ASCII except `<`, `>` and `&`, the Latin-1 letters and signs, Latin Extended-A and -B, Greek and Cyrillic letters, dashes, quotes, bullet, ellipsis and currency signs; so no control, combining, invisible, bidirectional or markup character; `soos_protocol::types::lost_mode_contact_is_valid`); anything else is a hard config error naming the key, never the value. |

### `[proximity]` (proximity gate and walk-away lock, GitHub #683, epic #681)

ADR 2026-12-12 "Proximity Gate and Walk-Away Lock"; full description in `Docs/PROXIMITY_CRATE.md`.
Unknown keys in this table are a hard config error (a typo must never leave the owner believing the
gate is on); every invalid value is a hard error naming the key, never the value.

| Key | Type | Default | Validation / notes |
|---|---|---|---|
| `gate` | string | `"off"` | `"off"`, `"face_and_presence"` or `"presence_only"` (ASCII case-insensitive). With `face_and_presence`, every face `Auth` (lock screens, login, `sudo`, `su`, polkit) and every presence unlock needs the paired phone `Near`; `presence_only` gates presence unlock only. `Away` or `Uncertain` with a working Bluetooth adapter refuses before any attempt or camera wake (`Unavailable`/`PolicyRefused`, the PAM module's `PAM_IGNORE`, password prompt). **Bluetooth off, missing or broken ignores the gate** (owner decision), logged once per change and shown in `soos-admin status`. No paired phone ignores the gate; a refused pairing store refuses. |
| `walk_away_lock` | boolean | `false` | Locks every seat session that is not locked yet (logind `LockSession`) once the phone has been `Away` for `walk_away_delay_s`, at most once per departure, and only after the phone was seen `Near`. `Uncertain` and an unavailable adapter never lock. |
| `walk_away_delay_s` | integer | `30` | `10`..=`600` seconds, counted from the moment the phone reads `Away` (itself at least 10 s of weak signal or 15 s of silence). |
| `tap_unlock` | boolean | `false` | Tap to unlock (GitHub #684, ADR 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired Phone", `Docs/PROXIMITY_TAP_UNLOCK.md`): while the single local seat session is locked and the paired phone is `Near`, the daemon writes a fresh signed-challenge request to the phone every 2 s and unlocks (logind `UnlockSession`) when the phone answers with a valid signature of the paired key after the owner's tap. Refused in lost mode and with `[hwkey] mode` `key_only` or `key_and_face`. Off: nothing is built and no challenge is ever written. A BLE relay can carry a genuine tap from afar (relay residual, see the doc). |
| `tap_unlock_user` | string | unset | Login name of the only account whose locked session a tap may unlock (GitHub #684); an invalid name is a hard config error. Unset with `tap_unlock = true`: every tap is refused (`owner_unset`). The candidate must be the one local `user` seat session, of this account, with its account usable (account guard of presence unlock), re-read from logind right before `UnlockSession`. |

The runner that polls the phone starts after `READY=1`, only when `gate`, `walk_away_lock` or `tap_unlock` is set
and a phone is paired, and publishes its view in `<socket.socket_dir>/proximity-status` (`0640`,
enums only), which `soos-admin status` and `soos-admin proximity status` read. Bluetooth counts as
off, missing or broken (gate ignored) only after three failed polls in a row; a reading older than
5 s, or a runner that died (watched by a supervisor task), refuses.

The phone is paired with `sudo soos-admin proximity pair` (GitHub #682, `Docs/PROXIMITY_PAIRING.md`),
which also calibrates the `Near` / `Away` thresholds at the desk; the monitor runs with the
record's thresholds (the built-in defaults for an uncalibrated v1 record). The daemon reads the
pairing only at start: restart it after `pair` or `unpair`.

### `[hwkey]` (security key unlock and lock on removal, GitHub #817)

ADR 2026-12-12 "Physical Security Key Transport and Enrolment", ADR 2026-12-12 "Physical
Security Key PIN Blind Relay and Unlock Modes" and ADR 2026-12-18 "Physical Security Key
Plain-Stick I/O"; full description in
`Docs/HWKEY_ADAPTER_CRATE.md` and `Docs/IPC_PROTOCOL.md` §15. Unknown keys in this table are a
hard config error.

| Key | Type | Default | Validation / notes |
|---|---|---|---|
| `mode` | string | `"off"` | `off`, `key_only`, `key_and_face` or `fallback`; any other value is a startup error. `off`: every `Auth` answer is byte-identical to a daemon without the feature. `key_only`: after every gate of the `Auth` path (wire, `SO_PEERCRED`, local session, lost mode, proximity, elevation, deadline) the face is not run and an enrolled FIDO2 key with its PIN and a touch decides alone. `key_and_face`: the face runs as today and only a matched face goes on to the key; both are required. `fallback`: the face runs as today and the key is accepted only when the camera is unavailable, never after a face that did not match. In every key mode the key path first passes the shadow password lock (a locked account never unlocks with its key), the per-UID attempt limit (one attempt per request, key or face, reserved before the face runs: in a key mode a face-path refusal for a foreign or other-account template, which consumes no attempt without a key mode, has therefore already cost this one; review MINOR-2 of #817 PR 3) and the presentation-attack back-off. The PIN goes through the blind relay of `pam_soos.so`, only on stacks with its `key_pin` argument; an honest daemon never sees it. The daemon never relays a PIN to a key with fewer than 3 retries left. A key mode needs `connection_timeout_ms` and the PAM `timeout_ms` raised to 5000 so the key search and the touch fit: below that the daemon logs a startup warning and `soos-admin status` flags it ("Security Key Unlock"); the PIN entry itself is bounded separately by 60 s. |
| `lock_on_removal` | boolean | `false` | Once an enrolled FIDO2 key (`soos-admin key enroll`) is plugged in and verified by a silent presence assertion (no touch, no PIN, its counter committed to the store), unplugging it locks every seat session that is not locked yet (logind `LockSession`, the walk-away lock action), exactly once per removal, after two absent polls of 500 ms. The armed key is bound to its device, not to the reused `hidrawN` name. An unreadable sysfs never locks: the key counts as present and `<socket.socket_dir>/hwkey-status` reads `lock_on_removal=unknown`. Revoking the armed key disarms it. It never unlocks. The daemon unit keeps `DevicePolicy=closed`: the hidraw access the probe needs (`DeviceAllow=char-hidraw rw`) is the drop-in `packaging/hwkey/hwkey-fido2.conf`, installed by the setup Advanced mode while a key mode or this option is on (`--key-unlock`, see section 8c); without it no key is ever verified and nothing locks. `soos-admin status` shows the state (`Key Removal Lock:`). |
| `plain_stick` | boolean | `false` | Accept a plain USB stick enrolled with `soos-admin key enroll-stick` as the key of `key_and_face`, **with the face only**: `true` with any other mode (or without a mode) is a startup error, because a plain stick can be copied (`dd`) and a copy is detected only after the genuine stick was used again. After a matched face the daemon looks for a mounted stick of the account (found by its filesystem UUID through `/dev/disk/by-uuid`, `/sys/class/block` and its own `/proc/self/mountinfo`; it never mounts anything). A stick found decides: its pad (`.soos-hwkey-pad`, read with `O_NOFOLLOW` from the enrolled filesystem only) must match, is rotated, written back and read back before the stick counts; a copy presented after a rotation is refused (`Deny`/`PolicyRefused`) and the stick is marked compromised until it is enrolled again. No PIN and no PAM conversation are involved. No stick mounted: the FIDO2 relay runs as before. The stick I/O runs on a blocking thread bounded by `connection_timeout_ms` (`Unavailable`/`Timeout` past it); that thread locates the stick first and then claims that very stick until its rotation ends: an attempt on the same stick meanwhile is refused (`Unavailable`/`RateLimited`), never run as a second rotation, while an account whose stick is not mounted (FIDO2) and any other stick are not held back (#817 PR 5). A stick that is found and refused for any reason ends the request (no FIDO2 fallback). A plugged stick needs no action: against the owner's own processes it adds nothing to the face, and on a FAT stick automounted with the owner's uid those processes can copy the pad. The unit's `ProtectSystem=strict` remounts read-only, in the daemon's namespace, a stick mounted before the daemon started: the drop-in `packaging/hwkey/hwkey-stick.conf` (`ReadWritePaths=-/run/media -/media`) makes the removable-media directories writable; the setup Advanced mode installs it with the option (`--key-plain-stick on`, section 8c). The mount point must be the root of its mount (`..` on another device and the `mnt_id` of `/proc/self/fdinfo` equal to the mount table line), else the stick is refused. Whenever the rotation cannot be written, the stick is refused (password fallback), never accepted without a rotation. A stick has no lock on removal. |

### `[camera]` and `[camera.ir_emitter]` (GitHub #378, PR 1 of #353)

The top-level `camera` table (`[camera]`) accepts a single sub-table, `[camera.ir_emitter]`, which describes the UVC
extension-unit control that switches the near-infrared emitter of an IR camera. It is parsed
by `soos_camera_v4l::ir_emitter_config::parse_camera_table` (stored in
`PipelineConfig::ir_emitter`). Inside `[camera.ir_emitter]` parsing is strict: any invalid value or
unknown key is a startup error that names the key, never the
value. Any other key under `[camera]` is ignored, like unknown keys of every other table, and
reported once at startup as a configuration warning naming the key (never its value), for
example a misplaced `[camera] idle_timeout_secs` (the key belongs to `[pipeline]`).

| Key | Type | Default | Validation / notes |
|---|---|---|---|
| `mode` | string | `"off"` | `"off"` or `"auto"` only. An absent section means `"off"`. `"auto"` is validated and reported as a startup warning but **not acted upon**: this `soos-daemon` never drives the emitter (strict IR mode, split item 4 of #353, will check the VID:PID against the resolved node before the first write). |
| `device` | string | — | USB `"vvvv:pppp"` (4 + 4 hex digits). Required with `"auto"`. |
| `unit`, `selector` | integer | — | `1..=255`. Required with `"auto"`. |
| `on`, `off` | array of integers | — | 1 to 64 bytes (`XU_MAX_PAYLOAD_BYTES`), each `0..=255`, same length, different contents. Required with `"auto"`. |

With `mode = "off"`, keys that are present are still validated. The section is normally written
by `soos-admin camera ir-emitter configure` (see `Docs/CAMERA_V4L_CRATE.md`), inside a managed
`# BEGIN soos-admin camera.ir_emitter` / `# END soos-admin camera.ir_emitter` block.

### 1.9 Checking a configuration: `--check-config` (GitHub #441)

`soos-daemon --check-config [--config <FILE>]` loads the file exactly as the daemon start does and
exits: the same `DaemonConfig::load_classified` path (`crates/daemon/src/config.rs`, which the start
path `load_or_default_with_system_path` is built on), the same bounded reader, the same bounds and
validation, and the same unknown-key policy (unknown keys are ignored and reported as warnings, so they are accepted). A file
is accepted exactly when the daemon would start with it. Without `--config`, `/etc/soos/daemon.toml`
is checked, and its absence is valid (the built-in defaults apply).

The check returns before the Tokio runtime is built: it opens no socket, camera or model, initializes
no logging, takes no memory lock, and needs no root (only read access to the file). It prints one
English line of at most 512 bytes (`MAX_CHECK_DIAGNOSTIC_BYTES`): on stdout when valid (with the
number of configuration warnings, which the daemon logs at start), on stderr when refused. Only the
first line of the error is printed, so a TOML error gives its line and column but never quotes the
file; control characters are replaced with `?`.

| Exit | sysexits name | Meaning |
|---|---|---|
| 0 | `EX_OK` | valid (or no file at `/etc/soos/daemon.toml` without `--config`) |
| 66 | `EX_NOINPUT` | the file cannot be opened or read: missing, a dangling symbolic link, a directory, FIFO or device node, permission denied |
| 78 | `EX_CONFIG` | the file is refused: larger than 1 MiB, not UTF-8, not valid TOML, a value of the wrong type, or a validation error (§1.1–§1.7) |
| 2 | (clap) | usage error, for example `--check-config` together with `--mock-camera` |

```bash
sudo /usr/libexec/soos/soos-daemon --check-config            # /etc/soos/daemon.toml
/usr/libexec/soos/soos-daemon --check-config --config ./daemon.toml
```

`scripts/setup.sh` runs `soos-daemon --check-config --config /etc/soos/daemon.toml` on the file it
has just created, before it restarts the daemon (`Docs/PACKAGING_AND_PROVISIONING.md` §3.0).

### 1.10 Changes saved from the app: `soos-admin settings apply` (GitHub #920.6)

The Settings page of soos gives its changes to `pkexec soos-admin settings apply [--lower-protection]`, as a list on standard
input (`Docs/SETTINGS_CRATE.md` section 2.6). The command is hidden from the help; the commands of this page stay the way of the
terminal. It runs as root and, under the lock `/run/soos-settings.lock`:

1. takes the account from `PKEXEC_UID` (or `SUDO_UID`), never from the list and never root;
2. compares each value shown with this PC, and refuses the whole list when one differs;
3. refuses a change that protects less without `--lower-protection`, and a mode of the security key without a registered key;
4. edits `daemon.toml`: comments and unknown keys stay, the marked blocks go through the functions of `absence-lock`, `sonar`
   and `key-unlock`, and a key written by hand beside a block refuses the list;
5. asks `soos-daemon --check-config` about the new file before it takes the place of the old one;
6. does what protects more first, then the file with one restart, then, once the service runs, what protects less;
7. puts everything back in reverse when a step fails or the service is not active after its restart.

It prints one line, `soos-settings: saved` or what kept it from saving, and ends with 0 only when everything is saved. A
service that does not run is not started. The journal gets one line for each change: the row, both values and the account; for
the contact of lost mode only "changed". `/etc/soos` and `daemon.toml` must belong to root, not be writable by others, and
not be a link: on NixOS the module owns the file and nothing is saved.

## 2. Connection Model

- One Tokio task per accepted connection, tracked in `soos_daemon::shutdown::ConnectionTasks`
  (never detached; finished handlers are reaped while the accept loop runs, see §5). `SO_PEERCRED` is read once, before any byte, and the
  connection is admitted by `PeerConnectionLimiter` (global permits, root reservation, per-UID cap,
  and — for a setuid-origin root peer — the per-invoker cap `ROOT_CONNECTIONS_PER_INVOKER`,
  GitHub #558, `Docs/IPC_PROTOCOL.md` §11); a refused peer is closed without being read (the PAM
  client sees EOF and returns `PAM_IGNORE`).
- **Persistent loop**: an admitted connection serves framed messages until the client closes it, it
  stays idle past `connection_timeout_ms`, `max_requests_per_connection` requests were served, or
  `max_connection_lifetime_ms` elapsed. A connection that times out before its first request is
  closed as an error; later idle timeouts close it gracefully.
- Each request runs in two phases: read + process + encode under `connection_timeout_ms` (no byte is
  written in this phase, so a cancelled request never leaves a partial frame), then a separate write
  with its own timeout.
- `Auth` is one-shot: the daemon closes the connection after its `Response`. `Status`,
  `PreviewFrame`, `LockState` and `Event` messages may share one connection.
- Inbound frames are bounded by `MAX_MESSAGE_SIZE` (4096 bytes); only outbound `PreviewResponse`
  frames may reach `MAX_PREVIEW_MESSAGE_SIZE` (2 MiB). The wire format is specified in
  `Docs/IPC_PROTOCOL.md`.

## 3. Authorization per Request Kind

| Message | Who may send it | Checks, in order | Refusal |
|---|---|---|---|
| `RequestKind::Status` | any peer admitted to the socket | wire validation only; returns `StatusResponse` (readiness booleans, PID, uptime; no biometric data) | `ProtocolError` on malformed request |
| `RequestKind::Auth` | root peer for any UID, or an unprivileged peer for its own UID | wire validation, `SO_PEERCRED` UID versus `uid_hint`, local-session policy (ADR 2026-09-30 "Local Session Binding"), lost mode (security review 2026-11-10, PPHY-02 / GitHub #570: an armed latch refuses before the deadline check, answering `Unavailable`/`PolicyRefused`), `[auth] elevation` (DIPC-04 / GitHub #512: with `"deny"`, a service that is neither a known login or lock screen nor listed in `extra_face_services` is refused the same way, GitHub #927), deadline, template model binding (a `Foreign` template is answered `Unavailable`/`ModelUnavailable` here, without an attempt or a camera wake; GitHub #298), template account binding (a template whose recorded account no longer owns the UID, whose UID has no account, or whose account lookup fails or exceeds `ACCOUNT_LOOKUP_TIMEOUT_MS` = 250 ms is answered `Unavailable`/`InternalError` here, without an attempt or a camera wake; a template without a recorded account is not looked up; at most `MAX_ACCOUNT_LOOKUPS_IN_FLIGHT` = 4 lookups run at once, since a lookup that outlives its timeout keeps its blocking thread until NSS returns, and past that cap the check answers `Unavailable` without starting a lookup; the unit runs with `PrivateNetwork=yes`, so an NSS backend that needs the network (direct LDAP without a local caching daemon such as `sssd` or `nslcd`) cannot answer and every bound template is then `Unavailable`; GitHub #499, `crates/daemon/src/account_binding.rs`), shadow password lock (PSTKB-01 / GitHub #579: the account's recorded or resolved name is classified against `/etc/shadow`; a `!`/`*`-locked password is refused `Unavailable`/`PolicyRefused` here, before the reservation; `Undeterminable` — no shadow line, a malformed entry, a lookup timeout — never refuses, so NSS-only and `systemd-homed` accounts keep working), rate limit, missing template, camera wake + PAD consensus + match | `ProtocolError`/`UidMismatch`, `Unavailable`, or `Deny`; never `Allow` on an error path |
| `RequestKind::PreviewFrame` | root peer, or an allow-listed UID with `[preview] enabled = true` and an active local seat session (`soos`, or `soos-remote` when `[preview] remote_view = true`) | wire validation, `SO_PEERCRED` UID versus `uid_hint`, `authorize_preview`, peer cgroup origin (once per connection, §1.5), `remote_view` for a `soos-remote.service` peer, local seat session check, per-UID rate limit | standard `Response` with `ProtocolError`/`UidMismatch`, zero pixel bytes |
| `RequestKind::LockState` | root peer for any UID (diagnostics), or an unprivileged peer for its own UID (GitHub #380) | wire validation, `SO_PEERCRED` UID versus `uid_hint`, clock, per-peer-UID quota (`LOCK_STATE_MAX_REQUESTS_PER_SEC` = 8 per second, own limiter), local seat session of `uid_hint`, then the lock-state snapshot (`crates/daemon/src/lock_state.rs`, `Docs/IPC_PROTOCOL.md` §14). Never an attempt, a camera wake, an inference or an unlock | `ProtocolError`/`UidMismatch` or `RateLimited`; no session or clock error: `LockStateResponse { Idle, 0 }` |
| `RequestKind::LockStateFace` | (GitHub #840) exactly as `RequestKind::LockState`, whose quota it shares | the `LockState` steps, then the face-in-view bit of `uid_hint` read beside the snapshot only for a local seat session (`Docs/IPC_PROTOCOL.md` §14.1). Never an attempt, a camera wake, an inference or an unlock | as `LockState`; the neutral answer is `LockStateFaceResponse { Idle, 0, face_in_view: false }` |
| `RequestKind::LostMode` (security review 2026-11-10, PPHY-02 / GitHub #570) | root peer for any UID, or an unprivileged peer declaring its own UID (same `SO_PEERCRED` rule as `Auth`; no local-seat session required — the owner must be able to arm it from a session they no longer physically hold) | wire validation, `SO_PEERCRED` UID versus `uid_hint`, then idempotently creates the persistent latch `/var/lib/soos/latch/lost-mode` (mode `0640` masked by the unit's `UMask=0077`; falls back to `<runtime_dir>/lost-mode` when the persistent directory is unusable, GitHub #908); the daemon then locks the seat sessions within about a second. Never an attempt, a camera wake or an inference | `ProtocolError`/`UidMismatch`; on success `Allow`/`PolicyRefused` (meaning "the latch is now armed", never a biometric match); `Unavailable`/`InternalError` if no latch is configured or the create fails |
| `RequestKind::RemoteUnlockPermit` (GitHub #817, owner decision of 2026-12-19) | root peer for any UID, or an unprivileged peer declaring its own UID (same `SO_PEERCRED` rule as `Auth`; sent by `soos-remote` right before its `UnlockSession`) | wire validation, `SO_PEERCRED` UID versus `uid_hint`, then lost mode (GitHub #908: an armed latch, in either location, or an expired dead-man rule refuses first, `Unavailable`/`PolicyRefused`, nothing recorded), then `[hwkey] mode` (`KeyMode::allows_remote_unlock`), then, only with `[proximity] tap_unlock = true`, the rate limit shared with the tap unlock (the row below; a permit is then recorded as an unlock attempt). Never a camera wake, an inference or an unlock; logged at `debug` only | `ProtocolError`/`UidMismatch`; `Unavailable`/`PolicyRefused` in lost mode; `Allow`/`PolicyRefused` when the mode permits a remote unlock (`off`, `fallback`; never a biometric match), `Deny`/`PolicyRefused` when it requires the key (`key_only`, `key_and_face`); with tap unlock on also the refusals of the row below |
| `RequestKind::RemoteUnlockGate` (GitHub #684, owner decision of 2026-12-23: the rate limit shared by the proximity tap unlock and the remote unlock) | as `RemoteUnlockPermit` (sent by `soos-remote` in its place) | wire validation, `SO_PEERCRED` UID versus `uid_hint`, lost mode first (as `RemoteUnlockPermit`, GitHub #908), `[hwkey] mode`, then, only with `[proximity] tap_unlock = true`, the `UnlockArbiterBoard` (clock, tap lockout of `uid_hint`, tap unlock in flight, 2 s interval since the last attempt of `uid_hint` on either path, at most 16 accounts); an `Allow` is recorded as an attempt of `uid_hint`. Never a camera wake, an inference or an unlock; logged at `debug` only | `ProtocolError`/`UidMismatch`; `Unavailable`/`PolicyRefused` (lost mode); `Deny`/`PolicyRefused` (key mode); `Allow`/`PolicyRefused`; `Deny`/`RateLimited` (interval or unlock in flight); `Unavailable`/`RateLimited` (tap lockout); `Unavailable`/`InternalError` (clock or board failure) |
| `RequestKind::LostModeSign` (lost-mode sign of the lock screen, GitHub #908) | root peer for any UID, or an unprivileged peer declaring its own UID (same `SO_PEERCRED` rule as `Auth`; sent by `soos-lockstatus --lost-mode` and `soos-lock-widget`) | wire validation, `SO_PEERCRED` UID versus `uid_hint`, the lock-screen quota (shared with `LockState`), then the latch probe and `[lost_mode] lock_screen_sign`. Read-only: never an attempt, a camera wake, an inference, an unlock or an arming; logged at `debug` only | `ProtocolError`/`UidMismatch`; `ProtocolError`/`RateLimited` beyond the quota or on a clock failure; otherwise `LostModeSignResponse` (`Docs/IPC_PROTOCOL.md` §20): `show` only while armed and the sign is on, the contact line only then. Never `Allow` |
| `RequestKind::LastUnlock` (last way of opening, GitHub #921) | root peer for any UID, or an unprivileged peer declaring its own UID (same `SO_PEERCRED` rule as `Auth`; for `soos-remote`, which does not send it yet) | wire validation, `SO_PEERCRED` UID versus `uid_hint`, the lock-screen quota (shared with `LockState` and `LostModeSign`), then the slot of the account in `UnlockGrants` (`crates/admission/src/unlock_grants.rs`). The slot is written after an `Allow` for a service that is not an elevation service was written to the client (face, security key, USB stick), after `UnlockSession` succeeded for an arrival, and after it succeeded or timed out for a tap. An older yes never replaces a newer one. One method and one time per account, at most 16 accounts, never served after 30 s; the slot stays in memory until the next opening, the next question after the 30 s, or the restart of the daemon. Read-only: never an attempt, a camera wake, an inference or an unlock, and nothing is decided from it; logged at `debug` only | `ProtocolError`/`UidMismatch`; `ProtocolError`/`RateLimited` beyond the quota or on a clock failure; otherwise `LastUnlockResponse` (`Docs/IPC_PROTOCOL.md` §21), the same whether lost mode is on or not. Never `Allow` |
| `RequestKind::TapUnlockNotice` (GitHub #684, the activity notice of a proximity tap unlock) | root peer for any UID, or an unprivileged peer declaring its own UID (same `SO_PEERCRED` rule as `Auth`; polled by `soos-remote` while its Web Push is active) | wire validation, `SO_PEERCRED` UID versus `uid_hint`, then, only with `[proximity] tap_unlock = true`: clock, per-peer-UID quota (`TAP_NOTICE_MAX_REQUESTS_PER_SEC` = 2 per second, own limiter), the one record the tap driver writes after `UnlockSession`. Read-only: never an attempt, a camera wake, an inference, an unlock or a session lookup; logged at `debug` only | `ProtocolError`/`UidMismatch`; `Deny`/`PolicyRefused` with tap unlock off (no record exists); `Unavailable`/`InternalError` on a clock failure; `ProtocolError`/`RateLimited` beyond the quota; otherwise `TapUnlockNoticeResponse` (count, newest time, phone fingerprint; all zero without a tap unlock). Never `Allow` |
| `Event` (`PasswordFailed`) | root peer for any UID, any other peer for itself from a local seat session | camera capture present (evidence enabled), remote-login service, target UID versus peer UID, event quota (per account; per service and target for root), local seat session of an unprivileged peer (GitHub #511, #514, #529) | dropped with a throttled `warn` (remote services: `debug`); events never get a response |
| Presence auto-unlock (no message; daemon-internal, GitHub #323) | nobody: the daemon itself, for the owner of one locked local session | kill switch, logind snapshot (bound + `LockedHint`), lock grace and scan interval, per-user presence opt-in (GitHub #516), template binding (model, and recorded account equal to the logind owner name, GitHub #499), account guard, lid/screen gates, PAM priority, rate-limit reserve, camera wake + PAD consensus + match, the "absence seen" arm of the lock period (GitHub #516), fresh logind re-check, fresh account check, kill-switch re-check, then `UnlockSession` (§6) | no unlock; the locker and its password path are untouched |

## 4. Startup and Swap Protection

1. Configuration is loaded (§1) and logging initialized.
2. Swap protection: `soos_daemon::mlock::enable_swap_protection` calls
   `mlockall(MCL_CURRENT | MCL_FUTURE)`. Success is logged at `info`; a refusal is logged at `warn`
   and recorded as `HealthState::memory_locked() == false` (GitHub #201). `mlockall` is the only
   page-locking layer; see `Docs/MEMORY_PROTECTION_AND_SWAP.md`. The flag is informational and does
   not change `is_healthy`.
3. The pipeline (models, camera supervisor, stores) is initialized fail-closed; any error stops the
   daemon before the socket exists.
   Its first step (GitHub #375) is `soos_inference_ort::verify_cpu_execution_provider()`: the
   linked ONNX Runtime must answer the C API handshake and list `CPUExecutionProvider`, otherwise
   `InferenceError::CpuExecutionProviderUnavailable` stops the daemon before the camera, keys,
   stores and models are touched (`Docs/INFERENCE_ORT_CRATE.md`, ADR 2026-10-13 "Distribution
   Builds: System ONNX Runtime").
   The PAD model `minifasnet_v2_pad` is always loaded and self-tested. The optional second PAD
   ensemble member `minifasnet_v1se_pad` (`SECONDARY_PAD_MODEL_ID`, crop scale 4.0, GitHub #212)
   is wired by `attach_optional_pad_members` only when the deployed `manifest.toml` attests it;
   the repository manifest does not, so the daemon is single-model by default. When the entry is
   present, a load, shape or self-test failure of the member stops the daemon (fail closed).
   Right after both stores are opened, `pipeline::sweep_orphaned_store_temp_files` removes the
   temporary files an interrupted write left behind (GitHub #291): an evidence write abandoned at
   the previous shutdown (see §5) or an interrupted `soos-enroll` template write. It runs
   `BiometricStore::sweep_orphaned_temp_files` and `EvidenceStore::sweep_orphaned_temp_files`,
   which remove only the stores' exact temporary names (regular single-link files owned by
   root, older than 60 s, at most 256 per store, never following a symlink; see
   `Docs/BIOMETRIC_STORE_CRATE.md` and `Docs/EVIDENCE_STORE_CRATE.md`). The sweep is
   housekeeping: a failure is logged at `warn` and never stops the startup; only counts are
   logged.
4. Inference warm-up (GitHub #276): `pipeline::warmed_inference_gate` runs every vision stage
   `WARMUP_PASSES` (2) times on blank inputs on the blocking pool and seeds the inference
   latency estimate with the last pass, so the first `Auth` request is admitted against a
   measured latency. A failing or panicking warm-up keeps `DEFAULT_INFERENCE_ESTIMATE_MS` and
   never stops the start-up. The estimate is clamped to `MAX_INFERENCE_ESTIMATE_MS` and, when
   a request is finalized by the estimate admission gate without evaluating any capture,
   decays toward `DEFAULT_INFERENCE_ESTIMATE_MS` (`InferenceEstimator::decay_toward_default`,
   GitHub #315), so a slow warm-up pass cannot disable face authentication for 1000 ms PAM
   stacks until a restart; that request itself still fails closed (`Unavailable` / `Timeout`).
   The estimate can be wrong, so a PAM request also stops waiting for an inference in flight at its
   deadline (`consensus::run_face_consensus`, ADR 2026-12-26 "A Face Denial Never Waits for a Late
   Inference"): the capture is not recorded, the denial leaves on time with the verdict and reason a
   spoof veto shows to a non-root peer (VPAD-01), and the inference ends in the background, keeping its slot until then. A presence scan answers
   nobody and still waits.
5. The socket is bound (§1.2). When started by systemd (`Type=notify`, `NOTIFY_SOCKET` set) the
   daemon then sends `READY=1` through `soos_daemon::sd_notify`; only then does systemd start
   units ordered after it (`display-manager.service`). A sent notification is logged once as
   `Reported readiness to systemd (ready_sent_monotonic_us=<us>)`, where `<us>` is the
   `CLOCK_MONOTONIC` time in microseconds (ASCII digits) read immediately before the `READY=1`
   datagram was sent, or as `Reported readiness to systemd (ready_sent_monotonic_us=unknown)`
   when the clock could not be read (the send is never prevented by a clock error). The value
   is in the message text, not a structured field, so ANSI styling never alters it; the systemd
   acceptance harness requires it to be no later than the unit's
   `ActiveEnterTimestampMonotonic` (GitHub #333). A notification failure is logged at
   `warn`. The accept loop starts, and `STOPPING=1` is sent on SIGTERM / SIGINT (GitHub #203).
   Under `PrivateNetwork=yes` only a filesystem `NOTIFY_SOCKET` (systemd's default) is
   reachable; an abstract `@` address belongs to the host network namespace and cannot be
   reached from the unit's private one.

## 5. Shutdown, Panic Reporting and Log Anonymization (GitHub #257, #258, #259)

- **Graceful shutdown**: on SIGINT or SIGTERM `accept_until_shutdown` returns, the listener is
  dropped (no new connection is accepted), `socket_ready` is cleared and the socket file is
  unlinked (`SocketGuard`). The remaining handlers are then drained by
  `ConnectionTasks::drain(connection_timeout)`; handlers still running when that budget expires are
  aborted (the PAM client sees EOF and returns `PAM_IGNORE`). The drain logs its start
  (`in_flight`, `budget_ms`) and its outcome (`completed`, `panicked`, `aborted`).
- **Evidence writes at shutdown** (GitHub #287, #310): the opt-in spoof evidence snapshot and the
  `PasswordFailed` evidence snapshot are written on the blocking pool (never on a Tokio worker:
  encryption, `fsync` and the retention `flock` block) without delaying the response, but they
  are tracked in
  `ConnectionDispatcher::evidence_writes()` (`soos_daemon::shutdown::BlockingTasks`) instead of
  being detached. After the connection drain, `soos-daemon` waits for the tracked writes with what
  is left of the same one-`connection_timeout` budget (`drain_budget.saturating_sub(elapsed)`); a
  write still running at the deadline is reported as abandoned (a blocking write cannot be
  cancelled). Finished writes are reaped on every spawn, so the set stays bounded. The retention
  rotation that follows every write waits at most `EVIDENCE_LOCK_TIMEOUT` (5 s) for the evidence
  base-directory lock, so a running `soos-enroll migrate` can never pin a blocking thread
  indefinitely either (`password_failed_evidence_offload_tests.rs`, rows SKE2–SKE3).
- **Bounded process exit** (GitHub #289): `soos-daemon` builds its Tokio runtime explicitly
  (no `tokio::main` attribute, whose runtime drop waits without bound for every `spawn_blocking`
  job) and ends with `soos_daemon::shutdown::shutdown_runtime(runtime, remaining)`, i.e.
  `Runtime::shutdown_timeout`, where `remaining = remaining_budget(drain_started, drain_budget,
  now)` is what is left of the same one-`connection_timeout` budget. An abandoned evidence write,
  or an inference left running by an aborted handler, is therefore not awaited: process exit
  stays bounded by the drain budget (plus the 100 ms abort reap). A startup failure shuts the
  runtime down with a zero budget (nothing was served).
- **Accept errors** (GitHub #287): a failed `accept()` (`EMFILE`, `ENFILE`, `ENOBUFS`, `ENOMEM`,
  ...) is logged at `error` level with `retry_in_ms` and retried after a bounded exponential
  `AcceptBackoff`: `ACCEPT_BACKOFF_INITIAL` (5 ms), doubled after each consecutive error, capped at
  `ACCEPT_BACKOFF_MAX` (1 s), reset by the next successful accept. The loop never stops; the
  shutdown signal interrupts a backoff sleep, and finished handlers keep being reaped during it.
- **Panics**: a panicking connection handler is reported at `error` level ("Connection handler
  panicked") when its task is joined; the `JoinError` is never formatted because its `Display`
  carries the panic payload. `install_panic_hook` replaces the default stderr hook with a `tracing`
  `error` event that records only the source file, line and thread name, never the panic message.
  `main.rs` selects the hook with `PanicMessagePolicy::for_build()` (GitHub #287, owner decision
  2026-10-01): a release build (no `debug_assertions`) installs exactly that payload-free hook; a
  debug build installs `install_panic_hook_with(PanicMessagePolicy::LogMessage)`, which also logs
  the panic message as `panic_message`, truncated to `MAX_DEBUG_PANIC_MESSAGE_CHARS` (512)
  characters. Debug builds are developer builds only; every packaging path builds release.
- **Request nonce in logs**: the 256-bit `request_id` is never logged. A log line that needs to
  correlate a request uses `request_id = %short_request_id(&req.request_id)`: the first 4 bytes of
  `SHA-256("soos.request-id.log.v1" || request_id)` as 8 hex digits, which reveals no nonce bit
  (enforced by `crates/daemon/tests/it/request_id_logging_tests.rs`).
- **Bounded client-triggered logging** (GitHub #521, ADR 2026-11-20 "Account-Keyed Admission
  Limits, a First-Frame Deadline for Root Peers and Bounded Rejection Logging"): journald drops a
  service's lines once it logged more than `RateLimitBurst` (10 000) lines in
  `RateLimitIntervalSec` (30 s). Every line that a peer can cause without a reserved
  authentication attempt of an enrolled account goes through one dispatcher-wide throttle
  (`soos_daemon::log_throttle`, `REJECTION_LOG_BURST` = 5 lines per `REJECTION_LOG_WINDOW_MS` =
  10 s, the next emitted line carries `suppressed`): admission refusals, first-frame and idle
  timeouts, malformed frames, wire-validation failures, UID mismatches, local-session refusals,
  stale deadlines, foreign or re-bound templates, per-UID rate limits, "not enrolled", template
  store errors, the missing pipeline, the per-connection request and lifetime caps, response write
  timeouts, preview refusals and event drops. A flood therefore adds at most 15 lines per journald
  window. The per-response "Rendered authentication response" line is `debug`. Security outcome
  lines are never throttled: the `Allow` consensus, the presentation-attack veto, the
  "no consensus" and "aborted" lines of a reserved attempt, evidence captures and presence unlocks;
  they are bounded by the per-UID attempt quota of enrolled accounts, the event quotas and the
  presence scanner.
- **Response timestamps**: `build_response` stamps every `Response` from the dispatcher clock
  through the pure function `soos_daemon::dispatcher::stamp_response` (GitHub #287):
  `issued_monotonic_ns > 0` and `expires_monotonic_ns = issued + RESPONSE_VALIDITY_NS` (2 s) on every
  verdict path. If the clock fails, the response carries `issued = expires = 0` (already expired)
  and an `Allow` verdict is downgraded to `Unavailable` / `InternalError`. Since GitHub #287 the
  PAM client enforces both fields against its own CLOCK_MONOTONIC reading and returns
  `PAM_IGNORE` for an unstamped, inverted, future-dated or expired response (see
  `Docs/IPC_PROTOCOL.md`, "Response Freshness").

## 6. Presence Auto-Unlock (GitHub #323)

`soos-daemon` unlocks a locked local session when the face of its owner is verified, without a
keypress and without PAM, through systemd-logind `Manager.UnlockSession` (ADR 2026-10-02
"Presence Auto-Unlock Through logind", ARCHITECTURE invariant 6). Source of truth:
`crates/daemon/src/presence/` (the logind adapter and the worker), `crates/presence-core/src/`
(the presence state: configuration, constants, lock tracker, account guard, display gate,
per-lock-period cap, the kill switch and the lost-mode latch; GitHub #671) and
`crates/daemon/src/consensus.rs`.

**Start and stop.** The worker starts after `READY=1` (startup never waits for the system bus)
when `[presence] enabled = true` and `[dispatcher] enforce_active_session = true` (the harness
mode never starts it). At shutdown it is signalled right after the accept loop returns, joined
for at most 500 ms, then aborted; no attempt and no unlock starts after the stop signal. A
worker panic is logged once (`error`) and disables presence until the next daemon start.

**One tick per second** (`LOCK_POLL_INTERVAL_MS`), each step failing closed:

1. Kill switch: `/etc/soos/disabled` (the global flag, which also disables face PAM) or
   `/etc/soos/presence.disable` (presence only), as any entry kind, or a stat error other than
   "not found", stops presence and restarts every grace. `gdm.disable` and the other
   per-service PAM flags do **not** stop presence. No restart is needed in either direction.
   The lost-mode latch (security review 2026-11-10, PPHY-02 / GitHub #570; persistent since
   GitHub #908: `/var/lib/soos/latch/lost-mode`, plus `<socket.socket_dir>/lost-mode` when it
   was armed there before the upgrade or by the fallback, both probed the same fail-closed way)
   is a third stop condition of this step, next to the two flag files above; it is cleared only
   by root (`sudo soos-admin lost-mode clear`) and survives a reboot and a daemon restart (the
   unit keeps `RuntimeDirectoryPreserve=yes` for the runtime copy and the dead-man stamp, pinned
   by `test_pphy02_runtime_directory_survives_a_daemon_restart`).
   With `[lost_mode] auto_arm_after_hours` set, this step also evaluates the opt-in dead-man
   rule (GitHub #570): an expired window arms the latch here, and a presence unlock restarts
   the countdown.
2. Enrollment probe (GitHub #325): while the biometric store holds no template file (a bounded
   listing of `/var/lib/soos/biometrics`, at most 4096 entries, nothing opened or decrypted),
   the tick ends as `not_enrolled` before any D-Bus traffic (no connection, no snapshot) and
   every grace restarts; a store listing error ends it as `template_store_error`. The probe runs
   every tick, so a new enrollment is picked up within one second, without a restart.
3. Connection: when none is held, the worker opens one over the pinned system bus
   `unix:path=/run/dbus/system_bus_socket` (`zbus`) under its own 1000 ms bound
   (`DBUS_CONNECT_TIMEOUT_MS`), outside the 500 ms call bound; only this step opens a
   connection. A failure or timeout ends the tick as `logind_unavailable` with the backoff below.
4. logind snapshot. The 500 ms bound (`DBUS_CALL_TIMEOUT_MS`) covers the whole snapshot as one
   unit (one `ListSessions` plus one `GetAll` per seat session), and separately each later
   logind step (re-check, lid read, `UnlockSession`); every single D-Bus round trip is bounded
   by the same value. It never covers opening the connection. Failures back off 1 s, doubling
   to 30 s, logged at `warn` once per outage. A session is eligible only if it passes the `Auth` binding predicate (owner UID,
   active, explicit `REMOTE=0`, seat, `CLASS=user`) and `LockedHint` is `true`.
5. Grace: no scan until `lock_grace_ms` after the lock was first observed; a session seen
   unlocked, inactive or gone ends its lock period. Scans of one session are spaced by
   `scan_interval_ms`.
6. Exactly one eligible session must belong to a user who has **opted in to presence** (the
   per-user marker below; checked before the template is read or decrypted, `presence_not_enabled`),
   have a current-model template and pass the account guard; zero or several mean no scan (no
   attempt, no camera wake).
7. Gates: no scan while logind reports the lid closed or every connected DRM connector is
   DPMS-off; an undetectable state does not gate. Screen-off detection is best effort: on
   atomic-KMS drivers the sysfs `dpms` attribute may stay `On` while the compositor blanks the
   screen, and scans then continue. Gate transitions are logged at `info`.
8. PAM priority: no scan while an `Auth` request is in progress; a running scan yields before
   its next inference.
9. One attempt is recorded in the shared per-UID rate limiter, never consuming the last 5. It
   is stamped with a clock read taken under the policy lock right before recording (GitHub
   #325); a clock error or a reading older than the start of the tick skips the tick
   (`clock_unavailable`) with no attempt, no camera wake and no unlock.
10. The unchanged pipeline (camera wake, `k = 3` consecutive passing captures, any spoof vetoes,
   `[pipeline.thresholds]`) runs; a spoof veto is logged at `warn` and never sealed as evidence.
   **Wake settle (GitHub #329)**: when the camera was not streaming before the scan (`is_ready()`
   sampled before `notify_activity`), captures stamped earlier than
   `PRESENCE_WAKE_SETTLE_MS` (1000 ms, `crates/presence-core/src/lib.rs`, not configurable) after
   the wake are never evaluated, because the sensor's auto-exposure is still converging and
   MiniFASNet classifies such frames as spoof. The bound travels in the request window
   (`RequestDeadline::with_not_before`, read by `run_face_consensus` through `not_before_ns()`);
   a skipped capture is neither a pass nor a spoof (no admission, no inference, no estimate
   decay), and the 900 ms decision budget starts after the settle. **Stream start (GitHub #331)**:
   the bound is `max(wake ? scan start + settle : 0, stream start + settle)`
   (`presence_settle_window`), where the stream start is `CameraManager::stream_started_mono_ns()`
   (the V4L supervisor's CLOCK_MONOTONIC stamp of the stream set-up; `None` by default), so a
   camera woken by a PAM request less than 1 s before the scan is settled too. A scan of a camera
   streaming for longer than the settle applies no settle. Presence only: the PAM path computes its window with `RequestDeadline::compute`
   (bound 0, nothing skipped) and keeps the instant wake (`warmup_frames` = 0); PAD rules and
   thresholds are unchanged, so any settled spoof capture still vetoes the scan.
   **Face distance gate (GitHub #685)**: every capture of a presence scan goes through
   `VisionPipeline::process_frame_with_min_face_ratio` with `[presence] min_face_ratio` (default
   `0.10`, about a 64 px face on a 640 px wide capture, roughly 1.2 m from a common 60-degree laptop
   webcam). A face whose smaller box side divided by the frame width is below it is refused after
   detection and before PAD and the embedding (`VisionError::FaceTooFar`): an unusable capture like
   a quality-gate rejection, never a pass, never a spoof veto, never an absence observation. A scan
   that sees only such faces ends as `NoMatch`, which the lock screen shows as `NotRecognized` like
   any other refusal (no new lock-screen state, so no new oracle). One value-free `info` line
   (`refusal="face_too_far"`, session ID and UID, never a size or a ratio) is logged at most once per
   lock period. **What it protects against**: an accidental unlock while the owner walks behind the
   desk or sits across the room. **What it does not**: an attacker holding a photo or a screen close
   to the lens makes a large face box and passes this gate; PAD, the consensus and the "absence
   seen" arm remain the defences. The PAM path (typing at the lock screen or a terminal)
   never applies the gate. Tuning: if presence stops unlocking at your normal seat, lower the value (for
   example `0.07`) or set `0.0`, then restart `soos-daemon`; a calibration helper is future work.
11. After an `Allow`, a fresh logind re-check of the same session ID (still bound, locked, same
   UID and same `Name`), a fresh account check, a lid re-check (a lid closed during the scan
   refuses; a read error does not) and a kill-switch re-check must pass within 1000 ms
   (`MAX_ALLOW_TO_UNLOCK_MS`), measured on both `CLOCK_MONOTONIC` and `CLOCK_BOOTTIME` (a
   suspend in between expires the `Allow`; a boot-clock error refuses); then `UnlockSession` is called once (never retried for the
   same `Allow`) and one `info` line names the session ID and the UID. A locker still locked 5 s
   later is not scanned again until its next lock period.
12. **"Absence seen" arm (GitHub #516).** Step 10's `Allow` is honoured only for a lock period
   that has first seen the room empty **in usable light**; otherwise the scan ends as
   `AwaitingAbsence` (nothing unlocked, the next scan follows the normal cadence). See "Absence
   seen" below.

**Per-user opt-in (security review 2026-11-10, DPRS-02 / GitHub #516).** Presence unlock is a
per-user choice, recorded as an empty marker `<biometrics dir>/<uid>.presence-off` next to the
template (`crates/biometric-store/src/presence.rs`, mode `0600`, never any data):

| State | Meaning |
|---|---|
| no marker | presence allowed: **every enrollment made before this feature, and every one that is later opted in** |
| marker present | presence off: **every enrollment created since this feature** (`soos-enroll enroll` and `import`, and the GUI direct-store enrollment) until `soos-enroll presence on` |
| anything else at the marker path (symlink, directory, `lstat` error other than `NotFound`) | presence off (fail closed) |

**Upgrade impact: nothing changes for a current enrollment.** A template without a marker keeps
presence after the upgrade, re-enrolling such a user keeps it, and no migration runs. Do not
"fix" this by writing markers for existing templates: it would silently remove an unlock path
the owner relies on, which the owner ruled worse than the risk it closes. Replacing an existing
template never touches the marker either, so a user's earlier choice survives re-enrollment.
`soos-enroll presence on|off|status [-i UID | -u NAME]` (root) changes or reads it; the daemon
only reads it, on every candidate selection, so a change applies within one tick without a
restart.

**Absence seen (GitHub #516).** A lock period unlocks on a verified face only after the camera
has seen the room empty in usable light during that same period: `ABSENCE_ARM_CAPTURES` (3)
consecutive captures in which the detector found zero faces **and** the frame was bright and
structured enough to have shown one (`soos_vision::frame_scene_usable`, `crates/vision/src/scene.rs`:
mean luma 40..=230 and a 10th-to-90th percentile spread of at least 12 luma levels over an 8 x 8
grid of block means, so the amplified noise of a covered lens does not count as structure). Any
other capture (a face, a quality rejection, a spoof veto, or a dark, blown-out or flat frame)
ends the run: **darkness is not absence**, so covering the lens or waiting for dusk can never arm
the signal. The arm is per lock period, in memory only, pruned every tick, and measured only on
the presence path (the PAM path is unchanged). Consequences: locking the screen while still
seated no longer unlocks it after the grace period (the owner leaves the view once, or types the
password); a camera that never shows a usable empty scene (an infrared-only sensor, a very dim
room) never unlocks by presence, the fail-safe direction. The thresholds are constants pending
hardware calibration (`tests/physical`).

**What presence does not run (accepted risk (d), security review DPRSC-01 / GitHub #518).**
Presence unlock calls `Manager.UnlockSession`; it **does not run the locker's own PAM stack, so
none of its auth modules, a second factor included** (`pam_u2f`, `pam_yubico`,
`pam_oath`, smartcard modules). A host that protects the lock screen with a security key still
gets a presence unlock from the face alone, for every user who opted in. The daemon does not try
to detect this: a name-based scan of the PAM stacks would carry the same limits as the faillock
scan below (a renamed module is not found) and would also disable presence on hosts that use U2F
only for `sudo`. The limitation is stated where the choice is made instead: here, in the
`soos` Presence auto-unlock text, in the message of `soos-enroll presence on`, and as a
warning of `scripts/setup.sh` when the selected authselect features contain
`with-pam-u2f-2fa`. A user who needs the second factor at the lock screen leaves presence off
(`soos-enroll presence off`, `soos-setup --presence off`, or `[presence] enabled = false`).

**Account guard.** Owner rule: a presence unlock respects `pam_faillock` and account / password
expiry; locked, expired **or undeterminable** means no unlock, and the password stays the only
path. Before every scan and again after the `Allow`, the guard (files re-read every time):

- refuses UID 0;
- applies the `/etc/pam.conf` rule (GitHub #325): libpam reads `/etc/pam.conf` only when none
  of `/etc/pam.d`, `/usr/lib/pam.d` and `/usr/etc/pam.d` is a directory. A present
  `/etc/pam.conf` (any type) without any of these directories is undeterminable (the guard does
  not model a `pam.conf`-only system); next to a PAM directory it is scanned like a stack file
  (a policy option, or a special, unreadable, oversized or non-UTF-8 file, is undeterminable).
  A comment-only `pam.conf`, as shipped by Debian and Ubuntu, stays usable;
- scans every file of `/etc/pam.d`, `/usr/lib/pam.d` and `/usr/etc/pam.d` (symbolic links
  followed like libpam, so authselect stacks are seen): a line holding `pam_faillock.so`
  followed anywhere later by a policy option (`deny=`, `dir=`, `fail_interval=`,
  `unlock_time=`, `root_unlock_time=`, `admin_group=`, `conf=`, `even_deny_root`) makes the
  state undeterminable. The scan is a plain substring search after the first `pam_faillock.so`
  of the line, independent of the tokenizer: it deliberately over-detects compared with libpam
  (any whitespace, Unicode included, any brackets, a `\` before a `#` comment joining the next
  line), so it can never miss an option libpam passes, and a false positive only refuses
  presence. A bracketed control field before the module such as `[success=1 default=bad]` is
  not matched. An `include`, `substack` or `@include` of a path (a target holding `/`:
  absolute, nested or `..`) is undeterminable, since the guard scans only the top level of the
  three directories; plain names (`include system-auth`) stay usable. The module is recognised
  by its name only: a renamed copy of `pam_faillock.so` is not seen. The guard assumes libpam's
  `VENDORDIR=/usr/etc`; a libpam built with another `VENDORDIR` reads `<VENDORDIR>/pam.d`
  stacks that the guard never scans. Keep faillock policy in `/etc/security/faillock.conf`,
  not on PAM lines;
- reads `faillock.conf` (`/etc/security/faillock.conf`; when absent, the built-in defaults
  3 / 900 s / 600 s **and** the vendor `/usr/etc/security/faillock.conf` are both evaluated,
  strictest wins); an unknown key or malformed value is undeterminable;
- reads the tally `/run/faillock/<user>` (or the configured `dir`) with `O_NOFOLLOW` under a
  shared non-blocking `flock` and applies the `pam_faillock` `check_tally` rule; a tally
  directory that is a symlink or group/other-writable is undeterminable, except a root-owned
  sticky directory, where the tally file itself must belong to root or to the user, as
  `pam_faillock` leaves it (another account could otherwise pre-create an empty tally for the
  victim); a configured `dir` under a path the
  unit privatises (`PrivateTmp=yes`: `/tmp`, `/var/tmp`; `ProtectHome=yes`: `/home`, `/root`,
  `/run/user`) is undeterminable, because the daemon would read an empty private copy instead
  of the directory `pam_faillock` writes (GitHub #642); with `admin_group` set, the stricter
  unlock time applies;
- reads `/etc/shadow`: account expired or inactive, password expired, forced change
  (`lastchg = 0`) or locked password (a field starting with `!` or `*`, e.g. `*LK*`) refuse; a missing or duplicated line is
  undeterminable, so NSS-only (LDAP/SSSD) and systemd-homed users never get presence unlock.

There is no tally reset: a presence unlock never writes `/run/faillock` (it is not a PAM authentication;
the guard already refused while locked). `CAP_DAC_OVERRIDE` (kept in the unit's
`CapabilityBoundingSet`) is required to read the `0660 user:root` tally and, on distributions
that ship `/etc/shadow` as `0000 root:root` (Fedora, RHEL), the shadow file; without it the
guard refuses every unlock. Other account modules (`pam_access`, `pam_time`, `pam_nologin`,
`pam_tally2`) are not consulted.

**Logging.** Users are identified by UID and session ID above `debug`, never by name; no frame,
embedding, template, score, file content or D-Bus body is logged. Skip reasons are logged at
`debug` on change only.

**Known limits.** The session owner can set `LockedHint` itself: `false` under a running locker
only denies presence to that owner, `true` while unlocked only turns the camera on (logind
refuses `SetLockedHint` on another user's session). Any user able to hold more than 1024 logind
sessions (for example over SSH) makes every tick `TooManySessions` and disables presence for
everyone until they close (fail closed; PAM is unaffected). Locking while seated unlocks again
after the grace period, by design.

### 6.1 Face Authentication Suspended After a Camera Change (GitHub #491)

Security review 2026-11-10 batch 14 (CAMV-01 #502, G302-01 #538; attack chain CH-LOCAL-04,
ADR 2026-12-02 "Camera Identity Pin and Face Suspension After a Camera Change"). Source of
truth: `crates/daemon/src/camera_trust.rs`.

- **Trigger.** `CameraManager::identity_changes()` increases: the capture supervisor re-resolved
  the camera to another node after it had accepted one, or another device (`bus_info`) answers
  the same path (`Docs/CAMERA_V4L_CRATE.md`, identity pin). The first adoption of a camera
  (nothing found at start-up, boot race) is not a change. One `warn` line marks the start of a
  suspension.
- **Effect.** For every account, PAM `Auth` returns `Unavailable / CameraUnavailable`
  (`PAM_IGNORE`, password fallback) before the attempt reservation, the camera wake and any
  capture (the refusal line goes through the rejection throttle), and presence skips the owner
  (`camera_trust_suspended`). A change during a consensus turns its `Allow` into
  `Unavailable / CameraUnavailable`; a change during a presence scan ends it with
  `CameraChanged` (no unlock).
- **Re-arm, per account.** The next unlock or login of that account that logind reports after
  the change: a session seen locked after the change and then unlocked, or a session that did not
  exist in the first snapshot after the change (a login), bound to a local seat
  (`check_local_seat_session_of`). Face authentication cannot produce it while suspended, so it
  came from the password, another non-face PAM factor, a `soos-remote` passkey unlock or root
  (`loginctl unlock-session`). The re-arm monitor reads the camera counter every
  `CAMERA_TRUST_POLL_INTERVAL_MS` (1 s) and takes one bounded logind snapshot per tick only while
  a suspension is active (connect 1000 ms, call 500 ms, reconnect backoff after failures); a
  logind failure never re-arms. It runs when `[dispatcher] enforce_active_session = true`; the
  harness mode keeps a suspension until restart. A restart of `soos-daemon` also ends it (the
  counter starts at 0).
- **Bounds.** At most `MAX_CAMERA_TRUST_SESSIONS` (64) session ids in the baseline and in the
  locked-seen set (more resets both: the suspension lasts longer), at most
  `MAX_CAMERA_TRUST_UIDS` (64) re-armed accounts per suspension (an account past the bound stays
  suspended).
- **Resolver.** In auto mode the capture supervisor asks `AutoCameraResolver` for a node of the
  pinned sensor type only: an IR camera that disappears is never replaced by the RGB webcam (or
  an `Unknown` node) at runtime; the camera stays not ready until a node of the pinned type is
  present (one `warn` when the refusal starts, `info` when it ends). Restart `soos-daemon` to
  select another camera.

### 6.2 Suspend During a Face Consensus (GitHub #532)

Security review 2026-11-10 finding G203-01 (ADR 2026-12-10 "A Face Consensus Interrupted by a
System Suspend Never Returns `Allow`"). Source of truth: `crates/daemon/src/consensus.rs`. It
applies to PAM `Auth` and to presence scans, which share `run_face_consensus`.

- **Why.** The request deadline counts `CLOCK_MONOTONIC` and `Instant` time, which stop during a
  system suspend. A run frozen after two passing captures kept its budget after resume, and an
  inference in flight at freeze time (or a stale driver buffer published after thaw) could give
  the third pass on a pre-suspend image.
- **Rule.** The run reads `CLOCK_MONOTONIC` and `CLOCK_BOOTTIME` when it starts, at the top of
  every iteration, and after every inference returns, before the capture is recorded. When the
  boot clock moved ahead of the monotonic clock by more than `MAX_SUSPEND_GAP_NS` (50 ms), the run
  ends as `Pending`: PAM gets no `Allow` (password fallback), presence reports `NoMatch` and
  unlocks nothing. A boot clock that went backwards counts as a suspend; a clock read failure
  aborts the run (`Unavailable` / `InternalError`). One `warn` line marks the detection.
- **Read order.** The start reads the monotonic clock first, then the boot clock; every later
  check reads the boot clock first, then the monotonic clock. A preemption of the worker thread
  between two reads (loaded host) then counts as monotonic time, so it shrinks the measured gap
  and never fails a legitimate login closed. It opens no bypass: a suspend between the two reads
  of a check happened after the last recorded capture, like one right after the check.
- **Scope.** This complements the presence rule that a suspend between the `Allow` and the unlock
  expires the `Allow` (`MAX_ALLOW_TO_UNLOCK_MS`, both clocks). A consensus that starts after
  resume runs normally: stale frames come in one burst and `k = 3` needs live ones. Carrying the
  V4L2 driver timestamp into the frames is deferred camera hardening.

### 6.3 Camera Ownership and Foreign Holders (GitHub #565)

Security review 2026-11-10 finding PLOC-02 (ADR 2026-12-11 "The Daemon Holds the Camera
Exclusively Only While It Streams"). Source of truth: `supervise` and `device_busy_warning` in
`crates/camera-v4l/src/v4l_impl.rs`.

- **What soos guarantees.** Among soos components the daemon is the only one that opens the
  camera while it runs (`soos-enroll` and the GUI direct mode only while it is stopped), and the
  daemon holds the device exclusively while it streams. `DevicePolicy=closed` /
  `DeviceAllow=char-video4linux rw` in `soos-daemon.service` restrict the daemon's own cgroup
  only.
- **What it does not.** soos ships no udev rule for video nodes, so the distribution defaults
  stay in force: `root:video 0660` plus the systemd `uaccess` ACL for the active seat user.
  Another local user who had the seat once (fast user switching) keeps an open descriptor after
  the ACL moves back to the owner, and members of the `video` group can open the camera at any
  time. During auto-standby (about `idle_timeout_secs`, default 10 s, after the last activity)
  the daemon releases the device, so such a process can stream it (the camera LED lights) or
  keep it busy.
- **Consequence.** When the daemon resumes from auto-standby and the open fails with `EBUSY`,
  face authentication, presence unlock, `PasswordFailed` evidence capture and the remote camera
  view fail closed until the device is released; password authentication is unaffected. No
  access is ever granted by this state.
- **Journal warning.** The first and every following busy retry of such a resume log one `warn`
  line in the journal: "could not be resumed from auto-standby: another process holds the device
  (EBUSY); another local user ...", naming the device path, the possible holders (another local user with seat access or
  a `video` group member) and the fail-closed effect. Any other `EBUSY` logs a plain line. The
  daemon does not scan `/proc` for the holder and the state is not reported to the GUI,
  `soos-admin status` or the companion (owner decision Q4 a). `sudo fuser -v /dev/video0` shows
  the holder.
- **Mitigation.** Remove other users from the `video` group and avoid leaving a second desktop
  session running in the background. No opt-in udev rule that would remove `uaccess` is shipped
  (owner decision Q1 a): it would also break the GUI direct mode and the owner's other camera
  applications.

### 6.4 Attention Gate (GitHub #686)

Source of truth: `crates/policy/src/attention.rs` (`AttentionTracker`) and
`crates/daemon/src/consensus.rs` (`run_face_consensus_gated`). ADR 2026-12-12 "Presence
Attention Gate, Level 1 (Head Pose)".

- **What it prevents.** With `[presence] attention = "head"`, presence unlock no longer opens the
  session for an owner who only walks past the desk, looks at a phone or at another screen: the
  head must face the screen (yaw within `±attention_max_yaw_deg`, pitch within
  `attention_min_pitch_deg..=attention_max_pitch_deg`) for `attention_dwell_ms` without a break.
- **How.** Every capture the presence consensus evaluates is also an attention sample: its
  capture timestamp, whether it passed (live and matching the owner's template) and the head
  pose estimated from the five detector keypoints (`soos_vision::estimate_head_pose`, no extra
  model). A sample that did not pass, has no or a non-finite pose, is outside the window, is
  not later than the previous one, or comes more than 1000 ms after the previous sample of the
  dwell resets the dwell. The run allows only when the PAD consensus (`k = 3` consecutive
  passing captures) and the tracker agree on the same capture. An `Allow` the gate never
  confirmed ends as a plain non-match (`NotRecognized` on the lock screen, never a veto, no
  back-off).
- **Timing.** A gated scan's decision budget grows by the dwell, and so does its lock-screen
  reveal floor (`LockStateBoard::begin_scan_with_extra_floor`) and the hold before the next
  scan, so an early presentation-attack veto stays unobservable (GitHub #380).
- **What it does not prevent.** Attention is an intent signal, not anti-spoofing: a photo or a
  video of the owner facing the camera passes it. Presentation attack detection stays mandatory
  and unchanged. The 5-point pose is coarse (a few degrees, worse at large angles and with
  glasses), hence the margins of the default window.
- **Scope.** Presence only: the PAM path, including a password typed at the lock screen, is
  unchanged. **Off by default**: the owner can make `"head"` the default once the real-use
  measurement exists. Not delivered yet: eye gaze (`head_and_eyes`, shared with the blink model
  of #680), a calibration step in `soos`, and the real-use measurement of false unlocks and
  added unlock time (`AI/VERIFICATION_MATRIX.md` PATN11).
- **Calibration.** `soos-enroll presence calibrate-attention` (daemon stopped, like `enroll`)
  records the owner's head pose while they look at the screen and prints a suggested window
  centred on the median pose with a margin, clamped to the bounds above (ADR 2026-12-12
  "Presence Attention Window Calibration Helper"). It never writes `daemon.toml`; the owner
  pastes the lines. It prints the suggested window to the owner, never a per-frame pose.
- **Logging.** When the gate holds back a face the PAD consensus allowed, one `info` line per
  lock period and refusal kind names the refusal (for example `OutsideWindow`); no pose, angle,
  score or frame is ever logged (`AttentionPose` has a redacting `Debug`).

### 6.5 Double-Blink Intent Gesture (GitHub #680)

Source of truth: `crates/intent` (`IntentMachine`, `Docs/INTENT_CRATE.md`),
`crates/daemon/src/intent_burst.rs` (`run_intent_burst`) and `crates/inference-ort/src/eye_state.rs`
(`EyeStateEstimator`). ADR 2026-12-12 "Deliberate Eye Gesture as the Presence Intent Signal" and
its amendment "Double Blink Wired Behind an Eye-State Trait" (owner decisions of 2026-12-12: the
gesture is a double blink, the default is `"none"`, a 1 to 4 MB eye-state model is acceptable).

- **What it prevents.** With `[presence] presence_intent = "double_blink"`, presence unlock no
  longer opens the session because the owner is merely visible (#516 `[DPRS-02]`): after the PAD
  consensus allows the owner, the owner must blink twice (two closures of both eyes whose onsets
  are 150 ms to less than 600 ms apart, then open). One natural blink never confirms.
- **How.** After the consensus `Allow` and the "absence seen" arm, the worker runs one bounded
  burst (`INTENT_BURST_BUDGET_MS` = 3 090 ms: the 3 s gesture window, one inference and one frame
  poll) at background priority. Every fresh frame goes through the unchanged vision pipeline and
  is matched against the same owner template with the presence thresholds; the eye state is read
  on the 112x112 aligned face crop by the `EyeStateEstimator` backend; the frame is fed to the pure
  `IntentMachine` (at most 192 frames, at most 100 ms between frames). Every frame must be the
  same matched owner and pass PAD: an identity change, a missing face, a frame gap, a frame without
  a capture time or an eye value that is not finite in `0.0..=1.0` rejects the burst. Only
  `Confirmed` goes on to the unchanged re-checks and the unlock (`MAX_ALLOW_TO_UNLOCK_MS` is
  measured from the end of the burst).
- **Outcomes.** `Confirmed`: the scan goes on. Expired or rejected: `ScanOutcome::IntentNotConfirmed`
  (counted like a non-match, `NotRecognized` on the lock screen, no back-off). A PAD failure
  during the burst: `SpoofVetoed`, with the same back-off and lock-period cap as a consensus veto.
  An eye-state or vision model failure: `Aborted(ModelUnavailable)`. A PAM request preempts the
  burst. No outcome ever falls back to "no intent required".
- **Eye-state model (opt-in).** The backend is Google's MediaPipe Face Landmarker v2
  (`mediapipe_face_landmarker_v2`, 3.76 MB, Apache-2.0), attested in `models/optional_models.toml`
  and converted in memory by `soos-tflite-onnx` (ADR 2026-12-19 "Eye-State Model for the
  Double-Blink Intent Signal"). `models/manifest.toml` does not ship it. At start-up, with the
  gesture configured, `soos-daemon` (`crates/daemon/src/eye_state_backend.rs`,
  `load_eye_state_backend`, off the async threads) reads the deployed manifest with the same
  checks as the pipeline (compiled pins, root-owned store), and builds the backend with
  `OrtEyeStateEstimator::from_registry` only if the manifest attests the bundle: the bundle is
  read and hashed once, both converted graphs must match their pinned SHA-256. One start-up line
  says what happened: `info` when it loaded; a `warn` naming **"double blink: model missing"**
  (the manifest does not attest it) or **"double blink: model load failed"** (attestation,
  conversion or session error). In both warning cases no backend is passed and every presence
  scan ends `Aborted(ModelUnavailable)` before the camera wakes: opting in without the model
  turns presence unlock off, never into "no intent required". Without the gesture nothing is
  read. The password and face unlock without presence are unchanged.
- **Installing the model.** `./scripts/setup.sh --eye-model on` (asked by the `soos-setup`
  wizard in its Advanced mode when `daemon.toml` already sets `presence_intent = "double_blink"`;
  GitHub #881) runs `scripts/download_models.sh --optional-only mediapipe_face_landmarker_v2`:
  HTTPS only from the official `https://storage.googleapis.com/mediapipe-models/` source,
  `curl --max-filesize` and the pinned `size_bytes`, a temporary file, the pinned SHA-256 of
  `models/optional_models.toml` (any other file is discarded), root-owned `0644` in the models
  directory. Setup then appends the opt-in table in a **managed block** (`# BEGIN soos-setup
  optional model ...` / `# END ...`) to the deployed `manifest.toml`, atomically and only after
  `download_models.sh --check-only` verified every model of the candidate manifest, and restarts
  `soos-daemon`; on any failure the manifest and the models directory are restored, nothing is
  attested and the double blink stays refused. `--eye-model off` removes the block and the file.
  A reinstall replaces the deployed manifest; setup attests its block again from the file
  already there (no download) and the system phase stays "already done" with the block. A table
  appended by hand (no managed block) is never changed by setup. By hand:
  `scripts/download_models.sh --with-optional` downloads and verifies the bundle next to the
  attested models; then append the `[models.mediapipe_face_landmarker_v2]` table of
  `models/optional_models.toml` (without its `[manifest]` header) to the deployed
  `/var/lib/soos/models/manifest.toml` and restart `soos-daemon`. An appended table whose file is
  missing or altered stops the daemon at start-up (the pipeline hashes every attested model),
  like the optional PAD member. `soos-admin` has no models subcommand, so it does not download
  the model (follow-up). `soos-admin status` prints a `Presence Intent:` line: `off`, `double blink
  (presence off: ...)` (`[presence] enabled = false`: the model is never loaded), `double blink
  (eye-state model attested; ...)`, `double blink: model missing (...)`, `double blink: model
  file missing (...)` or `unknown (...)`; it never prints a raw value of either file.
- **Cost.** One eye-state read (Face Mesh V2 then Blendshape V2 on the 112x112 aligned crop
  resized to 256x256) took about 7 ms on the development laptop, inside the burst budget; the
  thresholds of `soos-intent` (`EYE_CLOSED_BELOW` 0.3, `EYE_OPEN_ABOVE` 0.6) are not yet
  checked on recorded real frames (DBI16, owner hardware check).
- **Lock screen.** An intent scan reads `AwaitingIntent` ("Blink twice to unlock") from its start
  instead of `Scanning`, whatever the face check decides, so the prompt never reveals a match.
  Its reveal floor and the worker's post-scan hold grow by `INTENT_BURST_BUDGET_MS`, so an early
  end stays unobservable (GitHub #380; `Docs/IPC_PROTOCOL.md` §14).
- **What it does not prevent.** The gesture is an intent signal, **not an anti-spoofing
  measure**: a video replay of the owner blinking defeats it. PAD runs on every burst frame and
  stays the defence. A static photo cannot blink.
- **Scope.** Presence only: the PAM path (`pam_soos.so`, the dispatcher, `sudo`, `su`, polkit,
  the lock-screen password) never runs a burst.
- **Accessibility.** Some people cannot make a closure the model can read (ptosis, facial
  paralysis, blepharospasm, some eyewear, especially under IR light): `"none"` stays the default,
  and the password and face unlock without presence stay available (`Docs/INTENT_CRATE.md` §6).
- **Logging.** When the burst does not confirm, one `info` line per lock period and outcome names
  the `IntentOutcome` enum (for example `Rejected(FaceNotMatched)`); no frame, crop, embedding,
  similarity or eye value is ever logged (`EyeOpenness` and `IntentFrame` redact theirs in `Debug`).

### 6.6 Absence Lock: the Maximum Security Mode (GitHub #811)

Source of truth: `crates/presence-core/src/absence_lock.rs` (`AbsenceWatch`, pure) and
`crates/daemon/src/presence/worker/absence_lock.rs` (the watch step of the presence worker).
ADR 2026-12-12 "Presence Absence Lock (Maximum Security Mode)".

- **What it does.** With `[presence] absence_lock = "on"`, presence auto-unlock still unlocks the
  session when the owner's face is recognised; in addition, while the owner's local seat session
  is **unlocked**, the presence worker keeps sampling the camera, and once the owner has not been
  matched for `absence_lock_delay_s` (default 8 s) it asks logind to lock every unlocked seat
  session of that owner, once. It never unlocks: unlocking again uses the normal presence unlock
  (with the double blink if `presence_intent` is set, §6.5), face authentication or the password.
- **When it samples.** Only in the tick that would otherwise end with "no locked session": the
  unlocked, bound (`active`, local, seat, class `user`) sessions of exactly one UID who has opted
  in to presence (`soos-enroll presence on`, the per-user marker of §6) and has an enrolled
  template. A user who has not opted in is never sampled and never locked by this mode. Two owners at once (several seats) are not watched; an owner without a
  template (or with a template of another model or account) is not watched. At most one sample
  every `scan_interval_ms` (default 2 s). A sample is the unchanged PAD consensus at background
  priority, with the distance gate off (the owner anywhere in the frame counts as present) and
  without the attention gate (looking down at a phone is not absence).
- **What counts as absence (fail closed).** Every sample that does not match the owner: an empty
  room, a different face alone in the frame, several faces, a frame too dark to match
  (`absent`); a presentation-attack verdict (`presentation_attack`); a camera that does not
  become ready — missing, unplugged, covered, held by another process (§6.3) or in error
  (`camera_unavailable`); a camera change (`camera_untrusted`, §6.1); a closed lid, read from
  logind, without waking the camera (`lid_closed`); a failed sample (`error`).
- **Grace and hysteresis.** Misses shorter than the delay never lock: turning the head, looking
  down, a brief occlusion. The delay counts from the last sample that matched the owner, or from
  the start of the unlocked period (the owner counts as seen when the session is unlocked). The
  lock happens between the delay and the delay plus about one sample (about 3 s).
- **Once per absence.** After the lock decision the watch stays quiet until the owner is matched
  again in the same unlocked period (re-armed, logged once) or a new unlocked period starts. A
  failed or timed-out lock is logged and not retried for that absence; a partial lock logs the
  counts of locked and failed sessions, and a lock decision that found every session already
  locked logs that nothing needed locking. The lock action re-reads
  each session from logind and locks only the sessions still unlocked and still the owner's,
  through `ZbusLogind::lock_session` (the daemon's only `LockSession` call), the whole action
  bounded by 3 s.
- **What stops it.** The kill switches (`/etc/soos/disabled`, `/etc/soos/presence.disable`), lost
  mode and the dead-man rule stop it like every presence tick, before any camera wake: they are
  also the way out if a broken camera locks the session again after every unlock. A locked session
  ends the followed period. A PAM request has priority: the sample is skipped (the delay keeps
  running). Suspend: the delay uses `CLOCK_MONOTONIC`, so the suspended time does not count, and
  the session the screen locker locked on suspend starts a new period when unlocked.
- **Interplay.** With the walk-away lock (§8) both can only lock; whichever fires first locks, and
  the other finds the session already locked (the absence lock re-checks before its call; a
  near-simultaneous second `LockSession` on a locked session is harmless). The proximity gate
  does not apply to the watch (it restricts unlocking only). Attention (§6.4) and the double
  blink (§6.5) apply only to unlocking. The "absence seen" arm (#516) is unrelated: it is a
  condition of presence unlock.
- **Costs.** The camera stays on for the whole unlocked session: the webcam LED stays lit, the
  daemon holds the device exclusively while it streams (so video calls and other camera
  applications cannot open it in this mode, §6.3), and one PAD consensus runs every
  `scan_interval_ms` (CPU and battery drain on a laptop). False locks happen in poor light, with
  strong backlight, with the owner out of frame (standing, leaning far aside) or with a second
  person in the frame. A closed lid locks (a docked laptop
  used lid closed cannot use this mode). Raise `absence_lock_delay_s` to trade speed for fewer
  false locks.
- **Visibility.** `soos-admin status` prints an `Absence Lock:` line from `daemon.toml`: `off`, or
  `ON (locks after N s without the owner in front of the camera; ...)`. The journal carries only
  the UID, the cause enum above and session counts (`Absence lock: ...` lines at `warn` for a lock
  or a failed lock, `info` for a re-arm): never a frame, a score, a similarity or a user name. The
  lock screen shows nothing new.
- **Turning it on or off.** `sudo soos-admin absence-lock on [--delay-s N]` or
  `sudo soos-admin absence-lock off` (`--config PATH`, default `/etc/soos/daemon.toml`) writes the keys in a
  managed block (`# BEGIN soos-admin presence.absence_lock` ... `# END ...`), placed after an
  existing `[presence]` header or appended with its own; without `--delay-s` no delay is written
  and the default above applies; `off` removes the block. It refuses, without writing, keys set
  by hand outside the block with other values, `[presence]` as an inline table or dotted keys,
  `on` with `[presence] enabled = false` and any result soos-daemon would read differently. Then
  `sudo systemctl restart soos-daemon`. The setup Advanced mode asks the question (the
  `soos-setup` wizard, recommended off); `./scripts/setup.sh --absence-lock on|off
  [--absence-lock-delay <s>]` runs that command, checks the file with `soos-daemon
  --check-config`, restarts the daemon and restores the earlier file on any failure; without
  the option setup leaves the mode as it is. The mode still watches only accounts that opted in
  to presence (`sudo soos-enroll presence on --username <user>`).
- **Not done yet.** The false-lock rate and the power cost on a real laptop are measured on
  hardware.

### 6.7 Experimental Sonar of the Absence Watch (GitHub #819 PR 3)

Source of truth: `crates/presence-core/src/sonar.rs` (`SonarScheduler`, pure),
`crates/daemon/src/presence/worker/sonar.rs` (the glue in the absence watch) and
`crates/daemon/src/sonar_report.rs` (the report intake of the dispatcher); ADR 2026-12-19
"Experimental Ultrasonic Sonar Presence Sensing", amendment "PR 3".

- **What it does.** With `[presence] sonar_enabled = true` (and `absence_lock = "on"`), the
  user-level helper `soos-sonar-helper --monitor` of the owner (`Docs/SONAR_HELPER_CRATE.md`)
  sends its verdict (`present`, `absent`, `approaching`, `leaving`, `unknown`) to the daemon socket
  (`Docs/IPC_PROTOCOL.md` §16). On a due tick of the absence watch (§6.6) the camera stays off
  (skip reason `sonar_camera_off`, nothing recorded in the watch, the period kept) only when the owner's latest
  report is a `present` received at most 3 s ago (`SONAR_REPORT_STALE_MS`) **and** the camera
  matched the owner less than `sonar_max_unconfirmed_s` ago. Every other case samples the camera
  exactly as without the sonar: no report, a stale or future-dated one, `unknown`, `absent`,
  `leaving` (the camera confirms before any lock), `approaching` (the camera looks), the first
  sample of a period, a camera miss (the camera then samples on every due tick until it matches
  again), or a clock failure. The sonar replaces only the camera capture itself: it is asked
  after every non-camera check of the sample (presence opt-in, template, account, closed lid,
  PAM priority, camera trust), so a closed lid still counts as absence and locks exactly as
  without the sonar.
- **Restrict-only.** The sonar never unlocks and never locks on its own: its only output is
  "the camera may stay off this tick". Every lock still follows a camera miss of the #811 watch,
  and the presence unlock path of a locked session never reads it (the face consensus decides
  every unlock). A wrong or forged `present` from the owner's own processes can only delay an
  absence lock by at most `sonar_max_unconfirmed_s` compared with the camera-only watch. After a
  sonar-covered stretch longer than `absence_lock_delay_s`, the first camera miss locks at once
  (the delay counts from the last camera match).
- **Who may report.** A report is admitted only from an unprivileged, non-subordinate peer whose
  `SO_PEERCRED` UID owns a local seat session, at most `SONAR_MAX_REPORTS_PER_SEC` (8) per second
  per UID, with a sequence number that grows on its connection; it is kept under that UID, and
  the absence watch reads only the report of the UID it watches. Any refusal or malformed frame
  closes the connection; the daemon never answers a report. With the sonar off, every report is
  refused. A report refused because the sonar is off or because the peer is root or a
  subordinate account is logged as a (throttled) `warn` with the UID and the reason, so probing
  stays visible; the other refusals log at `debug`. The helper opens one connection per report and
  never keeps one between reports.
- **Clock.** `CLOCK_BOOTTIME`: suspended time counts, so after a resume the report is stale and
  the confirmation bound has passed; the camera samples at once.
- **Visibility.** The journal carries the UID and enum reasons only: never a level, a
  score or a time. `soos-admin status` prints a `Sonar:` line (GitHub #819 PR 4): `off
  (experimental)` (the default), `ON (experimental; the camera still confirms the owner at least
  every N s; ...)`, or `unknown (...)` when soos-daemon would refuse the settings (for example
  `sonar_enabled = true` without the absence lock); it reads `daemon.toml` only, never anything of
  the owner's session (`systemctl --user status soos-sonar-helper` as the owner shows the helper,
  whose calibration refusals are printed by `soos-sonar-helper --calibrate` and in the user
  journal). The analysis tile of Live in the app shows a read-only "Ultrasonic sensing" row while it is on.
- **Turning it on (GitHub #819 PR 4).** Experimental, off by default; some young people and most
  pets can hear the 18-21 kHz tones. `sudo soos-admin sonar on [--max-unconfirmed-s N]` (refused
  unless `absence_lock = "on"`, the startup rule; the bound is checked against `10..=300`, the
  default 60 is never written) or `sudo soos-admin sonar off` edit a managed block of
  `daemon.toml` (`# BEGIN soos-admin presence.sonar`), atomically, every other key unchanged;
  restart soos-daemon to apply. While the sonar is on, `soos-admin absence-lock` refuses any change
  (turn the sonar off first). `./scripts/setup.sh --sonar on|off` (Advanced mode of the wizard, asked
  only with the absence lock on) runs it with `--check-config`, a restart and a byte-for-byte
  restore on failure; `--absence-lock off` turns a sonar that soos-admin turned on off first. Then
  the owner, in the session and never as root, leaves the desk, runs `soos-sonar-helper
  --calibrate` (the baseline, echo magnitudes only, is kept in `~/.local/state/soos/sonar-baseline`,
  `Docs/SONAR_HELPER_CRATE.md` §5.1) and `systemctl --user enable --now
  soos-sonar-helper.service`. Neither soos-admin nor setup plays a tone or starts the helper.
- **Not done yet.** Hardware validation (PR 5).

### 6.8 Colour Cameras Only (ADR 2026-12-26 "Colour Cameras Only Until Infrared Is Proven")

- **Rule.** Only a camera classified as a colour camera may unlock, enrol or feed presence. No setting
  re-enables infrared in an installed build. No liveness or match threshold changed.
- **Infrared-only machine, or `camera_device` set to an infrared node.** Face authentication is
  unavailable, PAM returns `PAM_IGNORE` and the password is asked. The daemon logs the reason at
  start (`pipeline_camera_refusal`) and keeps looking, at most every 5 s: a colour camera plugged in later is used
  without a restart in auto mode. An explicit device is never replaced by another one.
- **Pictures without colour.** An infrared node that calls itself a colour camera, a black-and-white
  print, or the owner in very little light gives `VisionError::NoColour`: the capture is unusable, like
  a frame without a face. It never passes and is not counted as an attack. The content of `RGB24` pictures is
  not checked: a camera that streams that format has only the camera check above.
- **Absence lock.** While the machine has cameras but no usable colour one, `absence_lock = "on"` is
  held (`PresenceWorker::with_camera_refusal_check`), with a warning: the session is **not** locked when
  the owner leaves. Otherwise "camera unavailable" would lock the session again after every unlock.
  The check is repeated at each due sample until a camera has worked once, so a camera that appears after the
  start is handled. From then on a busy or unplugged camera locks as before. A laptop with a built-in
  infrared camera whose colour webcam was already absent when the daemon started is in the first case:
  the mode is off there until the webcam has worked.
- **After an upgrade.** On a machine that used to prefer its infrared camera, the enrolled face may not
  match a colour picture. With `absence_lock = "on"` the session then locks again after each unlock:
  enrol again (`sudo soos-enroll enroll`), or set `absence_lock = "off"` first. The daemon logs a
  warning at start.
- **Limits of the recognition.** A webcam that offers no picture larger than 640x400 looks like an
  infrared sensor and is refused, and so is a camera with `IR` in its name, unless a greyscale-only
  camera has the same name (the two halves of one module).
- **Existing templates** stay valid. A template that does not record a colour enrolment is counted in one
  log line at start; `soos-enroll list` names it.
- **Little measured.** One session on one PC (2026-12-27, matrix CCO20): no phone photo, phone video or
  paper print passed, and about one real picture in six was judged as an attack. This is not a calibration
  (matrix PH5, PVA9), and this rule does not change the liveness model or its threshold.

## 7. Lock-Screen State Snapshot (GitHub #380)

`soos-daemon` creates one `LockStateBoard` (`crates/daemon/src/lock_state.rs`) and hands it to the
dispatcher and to the presence worker (`with_lock_state_board`). The PAM `Auth` path publishes a scan
after the attempt reservation and the template lookup, right before the camera wake; the presence
worker publishes one after recording its attempt. `RequestKind::LockState` reads it (§3,
`Docs/IPC_PROTOCOL.md` §14). The board is a `tokio::sync::watch` value, written without `.await` and
without I/O (the read path runs its logind sessions scan on the blocking pool under
`LOCK_STATE_SESSION_CHECK_TIMEOUT_MS`), holding per UID only scan counters and `CLOCK_MONOTONIC` stamps (at most
`MAX_LOCK_STATE_UIDS` = 32 UIDs): no reason class, score, frame, embedding, template or session id,
and it logs nothing.

| Constant | Value | Meaning |
|---|---|---|
| `NOT_RECOGNIZED_REVEAL_FLOOR_MS` | 3240 (derived: camera wake 1200 + presence settle 1000 + decision budget 900 + write margin 50 + `REVEAL_FLOOR_MARGIN_MS` 90) | earliest visibility of any scan end after the scan start; the presence worker also holds its next scan until it (below) |
| `REVEAL_FLOOR_MARGIN_MS` | 90 (`DEFAULT_INFERENCE_ESTIMATE_MS` 80 + `FRAME_POLL_INTERVAL_MS` 10) | slack for one inference finishing after its admission estimate |
| `LOCK_STATE_SESSION_CHECK_TIMEOUT_MS` | 250 | bound of the blocking-pool sessions scan of one `LockState` request (expiry: neutral answer) |
| `NOT_RECOGNIZED_HOLD_MS` | 3000 | a revealed `NotRecognized` then reads `Idle` |
| `MAX_SCANNING_MS` | 10 000 | a scan still running reads `Idle` |
| `LOCK_STATE_MAX_REQUESTS_PER_SEC` / `LOCK_STATE_RATE_WINDOW_NS` / `LOCK_STATE_MAX_TRACKED_UIDS` | 8 / 1 s / 64 | per-peer-UID `LockState` quota |
| `REMOTE_VIEW_HOLD_MS` | 5000 | the remote view flag stays set this long after the last admitted `soos-remote` view request (GitHub #763) |
| `FACE_IN_VIEW_REVEAL_DELAY_MS` | 400 | the face-in-view bit of a scan becomes visible this long after the start of the inference that saw its first face, or when that result is known if later (GitHub #840, `Docs/IPC_PROTOCOL.md` §14.1) |

None of them is configurable.

**Remote view flag** (GitHub #763, ADR 2026-12-12 "On-Screen Remote View Indicator"). The board
also holds one device-wide `CLOCK_MONOTONIC` stamp: the preview path calls
`LockStateBoard::mark_remote_view` for every `PreviewFrame` request of a peer classified
`RemoteCompanion` once it passed every check (enabled `[preview] remote_view`, seat session,
placement, quota) and a pipeline exists, before any pixel is read. A local preview peer, a refused
request and a daemon without a camera pipeline never set it. `LockState` answers
`remote_view = true` while `remote_view_active(now)` holds (at most `REMOTE_VIEW_HOLD_MS` after the
last stamp, half the default 10 s camera idle timeout, so the flag clears before the LED), to every
UID that passes the local seat check, whichever UID runs the view; the neutral answer carries
`false`. The flag carries no UID, path class or passkey (those stay in the companion's journal). Publishing never changes a verdict or an attempt; a dropped
(abandoned) scan reads `Idle`.

**Presence cadence after a failed scan** (candid review of 2026-10-13). After every presence scan
that did not unlock, `PresenceWorker::run` waits until that scan's start plus
`NOT_RECOGNIZED_REVEAL_FLOOR_MS` before its usual `LOCK_POLL_INTERVAL_MS` pause
(`PresenceWorker::post_scan_hold`), so the next scan starts about floor + 1 s after the previous
start whatever the previous end, and an early presentation-attack veto cannot be read from the scan
cadence at the locked screen. Effect: with the defaults the retry cadence of a failing presence scan
goes from "end + 1 s" (about 2 to 3.3 s) to about 4.24 s from start to start; an unlock is never
delayed, PAM requests are unaffected, and `scan_interval` still applies on top.

## 8. BLE Proximity Gate and Walk-Away Lock (GitHub #682, #683)

`crates/daemon/src/proximity/` holds the BlueZ adapter seam (`BluezAdapter`, production
`ZbusBluez` on the pinned system bus), the `ProximityMonitor` that runs every BlueZ call under a
deadline of at most 500 ms and turns any failure into `Uncertain`, the `PairingStore`
(`/var/lib/soos/proximity/device`, `0600` in a `0700` directory, symlinks refused, atomic writes),
the shared `ProximityGate`, the walk-away `SessionLocker` and the `ProximityRunner`. With
`[proximity]` set and a phone paired, the runner polls the phone every second and feeds the gate;
the dispatcher asks the gate at step 6e'' (after the lost-mode latch, before the elevation policy,
the deadline, the reservation and any camera wake) and the presence worker before the lid check
and again right before `UnlockSession`. Off by default: without `[proximity]` nothing changes. The
monitor uses the thresholds calibrated by `soos-admin proximity pair` (`gate::load_pairing_record`,
read once at start; GitHub #682). The runtime status file `/run/soos/proximity-status` takes the
group of `/run/soos` (`root:soos 0640`), so `soos` and `soos-admin status` read it without
root. The device lookup finds the phone's BlueZ object by its address with the pairing side's
ambiguity rule and caches a miss for 3 s (`DEVICE_LOOKUP_RETRY_MS`). See `Docs/PROXIMITY_CRATE.md`, `Docs/PROXIMITY_PAIRING.md`, ADR 2026-12-12 "BLE Proximity Adapter Seam and Pairing Store" and ADR
2026-12-12 "Proximity Gate and Walk-Away Lock".

## 8b. Security Key Unlock Modes (GitHub #817 PR 3)

With `[hwkey] mode` other than `off`, `main.rs` builds `hwkey_unlock::KeyUnlock` (the credential
store `/var/lib/soos/hwkey/credentials`, the FIDO hidraw devices of `/sys/class/hidraw`) and hands
it to the dispatcher; `mode = off` builds nothing. For an `Auth` request the dispatcher runs the
existing gates first, then in step 7a the key path's own gates for every key mode (shadow password
lock, one attempt reserved in the per-UID limit, which step 8c then skips, presentation-attack
back-off), then: `key_only` stops after the gates (step 7b, no camera wake); `key_and_face`
continues to the key only on a face `Allow`, whose lock-screen "recognized" end and dead-man
success record wait for the key's `Allow`; `fallback` only on `Unavailable` /
`CameraUnavailable`. Every other answer is sent unchanged. A key `Allow` restarts the dead-man
countdown in every mode. The key step (`KeyUnlock::run`, one ceremony at a time per account; the
key I/O phases are serialized, each bounded, and never held while the PAM module is asked for
the PIN) finds the plugged key that proves it holds one of the account's credentials: a silent
assertion over a fresh challenge, verified against the public key of the store (at most 4 devices,
each opened by identity; one that does not verify is passed over before anything about the PIN is
exchanged, GitHub #928, and when no key qualifies the answer is then `Deny` / `PolicyRefused` without a prompt). A key without PIN protocol 2 ends here: no PIN is asked, the answer is `Unavailable` /
`InternalError` and the journal says that the key only serves lock on removal (GitHub #931). It then reads the key's PIN retries (never relayed below 3; read again
under the key lock right before the PIN hash reaches the key, review MINOR-1 of #817 PR 3), relays the PIN protocol 2 messages of
`Docs/IPC_PROTOCOL.md` §15, issues a single-use unlock challenge, runs the assertion (touch and PIN
required), verifies it, commits its counter, and only then calls `soos_hwkey::decide`. A key `Allow`
is rendered as `Allow` / `FaceMatch`; a wrong PIN, a blocked key or no enrolled key is `Deny` /
`PolicyRefused`, a key timeout `Unavailable` / `Timeout`, a malformed relay message
`ProtocolError` / `MalformedRequest`. Logs carry enums only.

**Presence auto-unlock in a key mode** (review of PR #864): presence verifies the face only and
can neither ask for a touch nor relay a PIN, so `key_only` and `key_and_face` never let it unlock
(`soos_hwkey::KeyMode::allows_presence_unlock`). `main.rs` passes `[hwkey] mode` to the presence
worker (`with_key_mode`): a tick with a locked session is skipped with `key_mode_requires_key`
before the template read, the attempt and any camera wake, and the mode is checked again right
before the single `UnlockSession` call (`ScanOutcome::KeyModeRefused`). The refusal is logged
once, with the mode name only. The lock side is unchanged: the absence lock of an unlocked
session and the walk-away lock keep locking. `off` and `fallback` unlock as before. This closes a
gap that predates the GUI row branch: since #817 PR 3, a key mode gated only the PAM path.

**Companion remote unlock in a key mode** (owner decision of 2026-12-19 on #817: "key required"
means required everywhere): the phone never touches the key, so `key_only` and `key_and_face`
refuse the companion's opt-in remote unlock too. `soos-remote` cannot read `daemon.toml`; right
before its `UnlockSession` it sends `RequestKind::RemoteUnlockPermit` (§3), and the dispatcher
answers from `[hwkey] mode` alone (`soos_hwkey::KeyMode::allows_remote_unlock`, the same rule as
presence: `off` and `fallback` permit). `main.rs` wires the mode with `with_key_mode` for every
mode, independently of the key unlock of the PAM path. The companion answers `403 key_required`
on a refusal and `503 unavailable` when the daemon gives no answer (`Docs/REMOTE_COMPANION.md`
section 2a). Remote lock is unchanged. The daemon decides, the companion obeys: the check is cooperative: it covers the phone path through the companion, not the owner's account; code running as the owner (a compromised `soos-remote` included) can still call logind `UnlockSession` directly, as it always could.

**Activity notice of a proximity tap unlock** (GitHub #684, `Docs/PROXIMITY_TAP_UNLOCK.md` section
2): with `[proximity] tap_unlock = true`, `main.rs` creates one `TapNoticeBoard`
(`crates/daemon/src/proximity/tap_notice.rs`) and hands it to the tap driver
(`TapUnlockDriver::with_notice_board`) and to the dispatcher (`with_tap_notice_board`). The driver
records an accepted tap unlock after its `UnlockSession` call returned; the dispatcher answers
`RequestKind::TapUnlockNotice` (§3) from it, and `soos-remote` polls that kind to send the notice.
The daemon never contacts `soos-remote` and never waits for it. With `tap_unlock = false` no board
exists and the kind is answered with a refusal.

**Rate limit shared by the tap unlock and the remote unlock** (GitHub #684, owner decision of
2026-12-23, option A; `Docs/PROXIMITY_TAP_UNLOCK.md` section 2, "Rate limit"): with
`[proximity] tap_unlock = true`, `main.rs` creates one `UnlockArbiterBoard`
(`crates/daemon/src/proximity/unlock_arbiter.rs`, a `std` mutex around the pure
`soos_proximity::UnlockArbiter`) and hands it to the tap driver
(`TapUnlockDriver::with_unlock_arbiter`) and to the dispatcher (`with_unlock_arbiter`). The driver
verifies each phone answer under the board's lock (`UnlockArbiter::verify_tap`: the owner's newest
remote permit counts as an attempt, then `TapUnlock::verify`, then the tap limiter is mirrored), marks
a grant "unlock in flight" until its `UnlockSession` call returned (`end_tap_unlock`, at most 15 s),
and reads `CLOCK_MONOTONIC` like the dispatcher. The dispatcher answers `RemoteUnlockPermit` and
`RemoteUnlockGate` (§3) from the board after the key mode. With `tap_unlock = false` no board exists
and both kinds answer from the key mode alone.

## 8c. Setting the Security Key Unlock Up (GitHub #817 PR 5)

`sudo soos-admin key-unlock <mode> [--plain-stick on|off] [--config <daemon.toml>]` is the only
writer of `[hwkey] mode` and `plain_stick`: a managed block of `daemon.toml` (`# BEGIN soos-admin
hwkey.mode` … `# END soos-admin hwkey.mode`), with the mode names and the plain-stick rule of
`soos-hwkey` (the daemon's own), only non-default keys written, `lock_on_removal` never written
(a value set by hand is kept), and the plain stick kept as it is without `--plain-stick`. It
prints the resulting settings and `drop-ins: fido2=on|off stick=on|off`. Restart soos-daemon to
apply. The setup Advanced mode (`./scripts/setup.sh --key-unlock <mode> [--key-plain-stick
on|off]`, also with `--only-phase presence`) runs it, checks the file with
`soos-daemon --check-config`, installs `packaging/hwkey/hwkey-fido2.conf` and `hwkey-stick.conf` as
`/etc/systemd/system/soos-daemon.service.d/50-soos-hwkey-fido2.conf` and
`50-soos-hwkey-stick.conf` only while their option is on (and removes them otherwise), runs
`systemctl daemon-reload`, restarts the daemon and restores all three files byte for byte on any
failure (a failed restore is reported `NOT restored` and retried by the rollback). An existing
drop-in of either name without the packaged marker line `# soos-daemon drop-in: ` is an
administrator's own file: setup never overwrites or removes it and reports the step `not
applied`. With `key_only` or `key_and_face` the face alone no longer unlocks (`KeyMissing`) and
presence auto-unlock is off (section 8b); until a key is enrolled for the account only the
password unlocks, and setup says so. Both modes also refuse the companion's remote unlock
(section 8b, `403 key_required` on the phone); remote lock still works. Setup never asks for a PIN and never writes a pad: enrol the keys yourself with
`sudo soos-admin key enroll --user <user> --label <name>` (PIN, then touch; the key must support a
PIN and `credProtect`, and PIN protocol 2 to unlock: a key with protocol 1 only is enrolled with a
warning and only serves `lock_on_removal`) and, with the plain
stick, `sudo soos-admin key enroll-stick --user <user> --label usb --uuid <filesystem UUID>
--accept-copy-risk`. A key mode needs `[dispatcher] connection_timeout_ms` of at least 5000 and the
PAM `timeout_ms` raised to match (`soos-admin status` flags it). **The plain stick can always be
copied** (a copy is detected only after the genuine stick was used again), counts only together
with the face, and once plugged needs no action: against the owner's own processes it is no
stronger than the face alone. The rotation lock of a plain stick is keyed on its volume
(`.stick-lock-<digest of the UUID>` in the store directory), so an enrolment and an unlock of the
same volume never interleave (ADR 2026-12-18 "Physical Security Key Sandbox Drop-ins and Review
Follow-ups", amendment of the second part).

## 8a. Security Key Lock on Removal (GitHub #817)

`crates/daemon/src/hwkey.rs` runs `soos_hwkey_adapter::RemovalMonitor` on its own thread every
500 ms when `[hwkey] lock_on_removal = true`: each step scans `/sys/class/hidraw` (bounded), probes a
newly plugged FIDO key once with a silent CTAP2 assertion (bounded by 1.5 s), and, once armed, polls
the armed device's presence as `present`, `absent` or `unknown`. A confirmed removal sends one lock
request to an async task that calls the shared `SessionLocker` (bounded by 3 s); `unknown` never
locks. State changes are logged once with enums only, and the view is written to
`<socket.socket_dir>/hwkey-status` (`0640`, the group of the runtime directory: `root:soos`, so the
socket group reads it). Off by default: without `[hwkey]` no thread starts and
every path is unchanged. See `Docs/HWKEY_ADAPTER_CRATE.md` and ADR 2026-12-12 "Physical Security Key
Transport and Enrolment".

## 9. Integration Test Binaries (GitHub #671, PR 6 of the split)

Every integration test suite of `crates/daemon/tests` is a module of one test target,
`tests/it/main.rs` (`mod <old_file_stem>;`), which includes the shared helpers of
`tests/common/mod.rs` once. The test build links the daemon and its dependency graph (tokio,
`zbus`, ONNX Runtime, the camera stack and both stores) once for these suites instead of once
per file. A test is named `<old_file_stem>::<test name>`; run one suite with
`cargo test --locked -p soos-daemon --all-features --test it dispatcher_tests::`.

A suite of `tests/it` that captures logs installs its subscriber through
`common::scoped_subscriber` (or `common::capture_logs`), never `tracing::subscriber::set_default`
directly. `tracing` caches one interest per callsite for the whole process: without a global
subscriber, a callsite first reached by a concurrent test on a thread with no capture could be
cached as `never`, and the capture missed its event (a flaky
`preview_remote_view_tests::test_rlc_remote_first_frame_logged_once_per_connection` on `main`).
The helper installs once a global subscriber that is interested in every callsite but records
nothing, then rebuilds the interest cache after the scoped subscriber is set.

The suites below stay their own test binaries, a closed allow-list pinned by
`soos-invariants::crate_split_contract::test_spl16_daemon_test_binaries_match_the_allow_list`
(ADR 2026-12-12 "Daemon Test-Binary Allow-List"). A new suite goes into `tests/it`; one leaves
it only by amending that ADR. `presence_account_tests`, the twentieth suite of that ADR, moved
to the `tests/it` target of `soos-presence-core` with PR 10 of the split (ADR 2026-12-12
"Extraction of `soos-presence-core` From `soos-daemon`"): it holds no process-global state.

| Suite | Why it keeps its own process |
|---|---|
| `core_dump_protection_tests` | lowers `RLIMIT_CORE` and clears the dumpable flag of the process |
| `hardening_tests`, `swap_protection_tests`, `status_memory_locked_tests` | lock and unlock the address space of the whole process (`mlockall`/`munlockall`) |
| `panic_hook_tests`, `panic_hook_build_policy_tests` | install and remove the process panic hook |
| `pad_evidence_tests`, `pipeline_integration_tests` | install a global `tracing` subscriber (`try_init`) |
| `presence_logging_tests`, `presence_period_logging_tests` | thread-local log captures that need every test of the process to install a subscriber (`tracing` callsite interest is process-wide) |
| `account_lookup_cap_tests` | fills the process-wide account lookup cap of `soos_daemon::account_binding` |
| `template_account_binding_tests` | holds one slot of that cap for about 650 ms (`lookup_slow`), which could make concurrent lookups of other suites fail closed |
| `pad_wiring_tests`, `pad_startup_validation_tests`, `pad_ensemble_wiring_tests`, `pad_v1se_real_model_tests` | ONNX Runtime sessions, which made timing-sensitive dispatcher tests flaky in the same process |
| `pad_nonface_pipeline_real_model_tests`, `system_onnxruntime_startup_tests` | named as `--test` targets by `tests/docker/system_onnxruntime_test.sh` |
| `pcx_wire_routing_tests` | named as a `--test` target by `Docs/DEVELOPMENT_WORKFLOW.md` (armv7 check) |

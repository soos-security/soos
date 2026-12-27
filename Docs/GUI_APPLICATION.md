# `soos-gui` — Responsiveness, Privileged Operations and Diagnostics

`soos-gui` (crate `crates/gui`) is the eframe/egui desktop application for live model
diagnostics, guided enrollment and profile management. This page documents its threading model,
how it reports failures and its visual design system (§5). Camera device selection and the daemon preview proxy are covered by
`Docs/IPC_PROTOCOL.md` and `Docs/CAMERA_V4L_CRATE.md`.

**Program name** (GitHub #832 PR 1; ADR 2026-12-18
"Two User-Facing Entry Points: `soos` and `soos-cli`"): the app is installed as **`soos`** and listed as **soos** in the applications menu
(desktop entry `Exec=soos`, AppStream `<binary>soos</binary>`). The package keeps its name
`soos-gui` (crate `soos_gui`, `cargo test -p soos-gui`), and so do its thread names, its IPC
`service` string and its audit `SYSLOG_IDENTIFIER`: only the program is renamed. Every
packaging path installs `soos-gui` as a deprecated alias, a relative symbolic link to `soos`,
for at least one release; started through it the app logs one warning ("soos-gui is a
deprecated alias of soos ...") and otherwise behaves the same. Removing the alias is a later,
separate decision. The rest of this page says `soos-gui` for the crate and its internals.

## 1. Threading Model (GitHub #154, review finding CAM-06)

The UI thread (`SoosApp::ui`) runs once per repaint, and the vision worker requests a repaint for
every camera frame (about 30 per second). The UI thread therefore never spawns a process and never
waits on I/O it does not own.

| Work | Thread | Module |
|---|---|---|
| Camera capture / daemon preview polling | `soos-v4l-capture` or `soos-gui-ipc-cam` | `soos-camera-v4l`, `ipc_camera` |
| Face detection, PAD, embedding | `soos-gui-worker` | `worker` |
| `systemctl show --property=ActiveState --value soos-daemon.service` | `soos-gui-daemon-monitor` | `daemon_control` |
| `pkexec` (pause/resume daemon, list/import/delete templates) | `soos-gui-privileged` | `privileged` |
| Camera-source probing, switching and device release | `soos-gui-camera-source` | `camera_source` |
| Feature probes and switches of the onboarding tour (`pkexec`, `systemctl --user`, `remote.toml` edit) | `soos-gui-features` | `feature_control` |
| Tour state write (`gui-tour.json`) | `soos-gui-tour-state` | `onboarding` |
| Remote camera view flag (`LockState` through the `soos-lockstatus` poller) | `soos-gui-remote-view` | `remote_view` |

- **Daemon state polling**: `DaemonMonitor` probes through the `DaemonStatusProbe` trait
  (production: `SystemctlProbe`) at most once per `DAEMON_POLL_INTERVAL` (2 s), gated by the
  clock-injectable `PollThrottle`, and publishes `DaemonState::{Unknown, Active, Inactive}` in an
  atomic. `SystemctlProbe` reads the unit's `ActiveState` (`/usr/bin/systemctl show
  --property=ActiveState --value`) and maps it with `active_state_means_running`: only
  `inactive` and `failed` are `Inactive`; `active`, `reloading`, `refreshing`, `activating`
  (start-up, `auto-restart`) and `deactivating`, an unknown value and a `systemctl` that cannot
  be run all count as `Active`, so the GUI never opens the device directly while the daemon is
  restarting (EBUSY fight; GitHub #314, CAM-NEW-7). The header reads it lock-free. Pause and
  Resume are driven by the daemon toggle switch of the header (§5.3), which submits the same
  `PrivilegedAction::PauseDaemon` / `ResumeDaemon`; after either the UI calls
  `request_refresh()` so the new state appears within one monitor tick (50 ms) instead of the
  next interval.
- **Privileged operations**: the UI submits a `PrivilegedAction` to `TaskRunner`, which runs it on
  a worker thread through the `PrivilegedExecutor` trait (production: `PkexecExecutor`, fixed
  argument vectors, no shell, stdin closed) and returns immediately. Programs are named by
  absolute path, never resolved through the caller's `PATH` (GitHub #314, CAM-NEW-7):
  `PKEXEC_PROGRAM` (`/usr/bin/pkexec`), `SYSTEMCTL_PROGRAM` (`/usr/bin/systemctl`) and
  `SOOS_ENROLL_PROGRAM` (`/usr/bin/soos-enroll`, where `scripts/install.sh` with its default
  prefix, the Debian, Arch and RPM packages install it). Since GitHub #318 the `soos-enroll`
  directory comes from the build-time `SOOS_BINDIR` (unset or `/usr/bin`: the default above;
  `scripts/install.sh --build --prefix <P>` exports `<P>/bin`): `crates/gui/build.rs` validates it
  (normalized absolute directory of `[A-Za-z0-9._+-]` components, otherwise the build fails) and
  enables `cfg(soos_custom_bindir)`, which selects `concat!(env!("SOOS_BINDIR"), "/soos-enroll")`
  (contract `crates/gui/tests/it/program_path_tests.rs`). Package builders export `/usr/bin`. The template import passes the same
  absolute `SOOS_ENROLL_PROGRAM` from `privileged::import_helper_args` (pinned by the
  `import_privacy_tests` contract, owner-approved 2026-10-02, walkthrough 168). The `PrivilegedOutcome` comes
  back over an `mpsc` channel that `SoosApp::handle_task_outcomes` drains each frame; the worker
  wakes the UI with `request_repaint`. Only one privileged action runs at a time
  (`TaskRunnerError::Busy`), so the user never faces stacked Polkit dialogs; the daemon switch
  is disabled and replaced by the pending star with "Waiting for authorization..." meanwhile ("Daemon
  status unknown" while the daemon state is not yet known).
- **Direct-mode store mutations (GitHub #291)**: with a local store (`GuiStore::System` or
  `GuiStore::Developer`) the UI never calls `BiometricStore::enroll` / `delete` itself: both
  take the store lock and may wait up to `STORE_LOCK_TIMEOUT` (5 s) while `soos-enroll` holds
  it. The UI submits a `store_tasks::StoreTask` (`Enroll(template)` or `Delete { uid }`) to
  `StoreTaskRunner`, which runs it on the `soos-gui-store` thread and returns immediately; the
  `StoreTaskOutcome` is drained each frame by `SoosApp::handle_store_task_outcomes` and the
  worker wakes the UI with `request_repaint`. One store task runs at a time
  (`StoreTaskSubmitError::Busy`). A lock timeout is shown as `StoreTaskError::Busy`, whose
  message is `STORE_BUSY_MESSAGE` ("another soos operation is using the template store; try
  again"); nothing is written or removed. `StoreTask`'s `Debug` output prints only the UID and
  embedding dimension. A separate runner (rather than new `PrivilegedAction` variants) keeps
  local saves independent of a pending Polkit dialog (Pause/Resume) and leaves the
  `PrivilegedExecutor` contract unchanged.
- **Template import (GitHub #156, review findings CAM-08 / STO-12)**: the fused embedding is
  serialized to JSON in a zeroizing buffer and piped to the standard input of
  `pkexec /usr/bin/soos-enroll import --uid <uid> --file -` (`privileged::import_helper_args`,
  `import_template_with`). No file is created, under the temporary directory or anywhere else;
  the child is always reaped, even if it exits before reading its stdin (denied Polkit prompt).
  The fused embedding is held in `Zeroizing<Vec<f32>>` from the enrollment session to the
  pipe. `PrivilegedAction`'s `Debug` output prints only the UID and embedding dimension, never
  embedding values.
- The `soos-enroll list` output accepted from the helper is bounded by
  `MAX_PROFILE_LIST_BYTES` (1 MiB) while it is read (`read_bounded`, `Read::take`); an oversized
  output kills the helper.

- **Frame pacing (walkthrough 184)**: the daemon preview worker keeps a fixed cadence of
  `PREVIEW_POLL_INTERVAL` (33 ms) from one request to the next (`ipc_camera::frame_cadence_delay`
  subtracts the exchange time; a slow exchange polls again at once), which stays below the
  daemon default of 40 preview requests per second. The vision worker polls again immediately
  after it analyzed a frame and waits `WORKER_IDLE_POLL` (5 ms) only when no new frame was
  available (`worker::worker_idle_delay`). Both used to sleep a fixed time after each frame,
  which added to the 25 ms analysis and capped the live view at about 27 analyzed frames per
  second in release builds (30 now, the camera rate).
- **Debug builds**: `[profile.dev]` optimizes the preview hot path (`soos-vision`,
  `soos-inference-ort`, `jpeg-decoder`, `zeroize`). Unoptimized, `cargo run -p soos-gui`
  analyzed about 6 frames per second; it now reaches about 23. Packages and `scripts/install.sh`
  build the release profile.

## 1a. Runtime Camera Source (GitHub #154 / #150)

The camera source is not chosen once at startup. `camera_source::CameraSourceSupervisor` follows
the `DaemonMonitor` state and installs the source in the `SwitchableCamera` read by the vision
worker:

| Daemon state | Source |
|---|---|
| Unknown (no probe yet) | none: the device is never opened (fail-closed) |
| Active, preview authorized | daemon IPC preview (`IpcCameraManager`) |
| Active, preview refused / socket unreachable | blocked notice (`CameraBlockReason`) |
| Inactive (paused) | direct V4L2 through the shared resolver (`resolve_camera_device_from_config`) |

Since GitHub #345 (ADR 2026-10-07 "Live Camera View in `soos-remote` Through the Daemon Preview
Channel") the daemon serves preview frames to an unprivileged peer only while that UID owns an
**active local seat session** (`CLASS=user`, non-empty `SEAT`, `REMOTE=0`, active; a locked seat
session still qualifies; `Docs/DAEMON.md` §1.5). Running `soos` from an SSH session, from a
lingering user manager or after a full logout therefore shows the "not authorized" notice instead
of a preview. The GUI is no longer the only preview consumer: `soos-remote` may read the same
stream when `[preview] remote_view = true`, and both share the per-UID
`[preview] max_requests_per_sec` quota and `[peer_limits] max_connections_per_uid` connections.

The previous source is always stopped and dropped (device closed) before the next one is opened.
**Resume** first releases a direct V4L2 manager on the privileged worker thread
(`HandoverExecutor`) and keeps direct mode disabled until the daemon is seen active, so the daemon
never meets `EBUSY` because of the GUI; a failed Resume re-enables direct mode. Transient blocks
(rate limit, I/O, daemon starting) are re-probed every second, at most
`MAX_TRANSIENT_PROBE_RETRIES` times; permanent ones (not authorized, not in the `soos` group) only
when the daemon state changes. The decision logic is the pure `CameraSourcePlanner`.

## 1b. Biometric Store Selection (GitHub #156)

`store_mode::resolve_gui_store` picks the store once at startup; there is no implicit fallback
location (the former silent `soos-gui-master.key` / `soos-gui-biometrics` store in the system
temporary directory is gone):

| Mode | When | Templates |
|---|---|---|
| `GuiStore::System` | `--key-file` and `--biometrics-dir` are accessible (root session) | written directly to the system store |
| `GuiStore::Polkit` | the system store is not accessible (unprivileged session) | no local store at all; list / import / delete go through `pkexec /usr/bin/soos-enroll` |
| `GuiStore::Developer` | explicit `--dev-store <DIR>` (absolute path) | `<DIR>/master.key` and `<DIR>/biometrics` (created `0700`); never used by PAM |

The developer mode shows a persistent amber warning banner at the top of the page body, right
under the header band, on every tab ("DEVELOPER STORE:
templates are saved in `<DIR>` and are NOT used by PAM") and logs it at startup; it never
imports into the system store. In Polkit mode the Profiles tab lists the system templates but
the in-process match test needs a readable template (root session or `--dev-store`).

```bash
soos                                  # system store (root) or Polkit mode (user)
soos --mock --dev-store "$HOME/.local/share/soos-dev"   # hardware-free development
```

`--mock` requires `--dev-store` (clap `requires`, GitHub #314 CAM-NEW-5): templates computed by
the mock models carry the production model id, so they must never be imported into the system
store; `soos --mock` alone is a usage error.

`--dev-store` must be separate from the system store (GitHub #551, GUI-06): a directory that is,
contains or lies inside the directory of `--key-file` or `--biometrics-dir` is refused with
`GuiStoreError::DevStoreOverlapsSystemStore` before anything is created or opened. Paths are
compared after resolving symbolic links, `.` and `..` component by component, as the kernel will
once the missing directories are created (a `..` after a missing component, such as
`<dir>/missing/../var/lib/soos`, resolves to the directory it will really name), and existing
directories also by device and inode. The check runs again on the created directory, before the
key is opened. So `--dev-store /var/lib/soos`, `/var/lib/soos/.`, a `..` detour or a link to it
cannot turn the developer store into the system store.

Verification: `crates/gui/tests/it/import_privacy_tests.rs` (matrix rows ISE1–ISE4),
`crates/gui/tests/it/enrollment_target_tests.rs` (row EAB10).

### Enrollment target (GitHub #547, GUI-01)

The guided enrollment card has a single target input, **Account to enroll**: the typed name is
resolved through the account database (`getpwnam_r`) and the line under the field shows the
result read-only (`Template for <name> (UID <n>)`, or why it cannot be used). There is no typed
UID. At Save the name is resolved again and the template is written for that UID only
(`crates/gui/src/enrollment_target.rs`):

- an empty field, an unknown account or an unreadable account database refuses the Save;
- a name that is not the primary name of its UID (an alias or a duplicate passwd entry: the name
  `getpwuid_r` returns differs) refuses the Save and names the primary account
  (`require_primary_name`): the daemon compares a bound template with that primary name, so a
  template bound to an alias would always be refused;
- the field starts with the invoking user under the `soos-enroll` rule (`resolve_default_target_uid`:
  the real UID of a normal session, `SUDO_UID` / `PKEXEC_UID` in a root session); in a root session
  without an invoking user it starts empty, so root is never an implicit target (typing `root` is
  an explicit choice);
- when the resolved UID already has a listed template, the first Save only warns (naming the
  account) and the button becomes **Replace the Existing Template**; the second click replaces it.
  Changing the name cancels the confirmation. The check uses the listed profiles: a template
  created after the last refresh is still replaced (the Polkit import always passes `--yes`), and
  the write is audited;
- the direct (system or developer store) path binds the template to the resolved account name;
  the Polkit path imports with `--uid <resolved UID>` and `soos-enroll import` binds the name;
- a direct system-store save sends the same value-free journal record as `soos-enroll`
  (`SYSLOG_IDENTIFIER=soos-gui`, `Docs/ENROLLMENT_CLI.md` "Audit record of template writes").

Verification: `crates/gui/tests/it/enrollment_target_tests.rs` (row EAB9).

### No administrator prompt at start-up (GitHub #553, GUI-08, part A)

soos-gui never submits a privileged action from its constructor. In Polkit mode, listing the
profiles runs `pkexec soos-enroll list --format json` (an administrator password dialog); it now
runs the first time the **Profiles** tab is opened (`profiles_load::ProfilesLoadGate`), never at
launch, because the GUI opens on Live Model Diagnostic. A root session or `--dev-store` still
reads its local store in process at start-up (no prompt).

- The automatic load happens once: later frames on the tab, or reopening it, never submit it
  again, so a dismissed Polkit dialog does not come back on its own. **Refresh** and the empty
  state's **Load Profiles via System Authorization** button stay available. A load already
  requested elsewhere (Refresh, the reload after an import or a delete) cancels the automatic one.
- If the privileged runner is busy at the first open, the load is not retried; the Profiles tab
  says why and Refresh loads the list.
- Until a list was received, a guided-enrollment Save cannot know whether the account already
  has a template, so the first Save always warns ("The enrolled profiles are not loaded yet ...")
  and the button becomes **Replace the Existing Template**; the second click saves
  (`profiles_load::save_needs_confirmation`). With a list, the #547 rule above is unchanged. No
  extra Polkit prompt is needed to decide.
- Until the list is loaded, the live verification combo on Live Model Diagnostic shows no profile.

### Dedicated polkit actions (GitHub #758, GUI-08, part B)

The packages install `packaging/polkit/org.soos.policy` as
`/usr/share/polkit-1/actions/org.soos.policy` (Arch and RPM recipes; the Debian package and
`scripts/install.sh` with the default `/usr` prefix). It declares one action per soos binary
(owner decision Q5 of 2026-12-10 on #553):

| Action | `org.freedesktop.policykit.exec.path` | Used by soos-gui for |
|---|---|---|
| `org.soos.admin` | `/usr/bin/soos-admin` | face unlock and presence switches, Wi-Fi lock |
| `org.soos.enroll` | `/usr/bin/soos-enroll` | listing, importing and deleting face profiles |

`pkexec` matches an action by the absolute program path, so the dialog shows a soos message
("Authentication is required to change a soos system setting ...") instead of the generic "run
a program as the super user". Every action is `auth_admin` for any, inactive and active
subjects, never `auth_admin_keep`: each use asks for the administrator password again.

The face and presence switches no longer run `pkexec /usr/bin/touch` or `pkexec /usr/bin/rm`
(assumption AS-2 of ADR 2026-10-13, now closed): they run `soos-admin face disable|enable` and
`soos-admin presence disable|enable`, root-only subcommands with no path option that create
(mode 0644, never through a symbolic link) or remove exactly `/etc/soos/disabled` and
`/etc/soos/presence.disable`. An administrator can run the same commands with `sudo`, for
example `sudo soos-admin face disable` or `sudo soos-admin presence enable`.

Limits: the daemon pause switch still runs `pkexec /usr/bin/systemctl` and keeps the generic
dialog, because a dedicated action cannot be bound to `systemctl` without changing the dialog of
every `pkexec systemctl`. Under an install prefix other than `/usr` the policy is not
installed (polkit reads only `/usr/share/polkit-1/actions`, and the binaries are not at the
annotated paths): the GUI then keeps the generic dialog.

Verification: `crates/gui/tests/it/profiles_lazy_load_tests.rs` (rows GLP1–GLP6).

## 1c. Guided Enrollment Liveness (GitHub #217 / #218)

The worker feeds every analyzed frame to the guided enrollment session through
`worker::feed_guided_enrollment`, and the session is created by
`worker::new_guided_enrollment_session` with `LivenessPolicy::strict()`:

- a sample needs 3 consecutive live frames (PAD live and score >= `pad_threshold`, NaN rejects);
- a spoof or below-threshold frame discards the current step; the third one aborts the session
  ("Enrollment aborted: repeated spoof detections. Cancel and restart.");
- a frame rejected by the pre-PAD quality gate (`VisionAnalysis::quality_rejection`) shows
  "Face too small or blurred: move closer and hold still." and is never sampled;
- a frame with a face but no PAD verdict, or with no face, breaks the live streak without counting
  as a spoof;
- a spoof PAD verdict is counted even when the frame yields no pose or no embedding
  (`GuidedEnrollmentSession::record_presentation_attack`, GitHub #285);
- only a frame with exactly one face is ever sampled (GitHub #304): `VisionPipeline::analyze_frame`
  reports every detection (`VisionAnalysis::face_count`) but runs PAD, alignment and embedding
  only for a single face, `feed_guided_enrollment` breaks the live streak and returns `None` for
  any other count, and `worker::guided_enrollment_feedback` shows "One face only: make sure
  nobody else is in view of the camera." (`GuiEnrollmentFeedback::OneFaceOnly`) for a frame
  with several faces. This is the rule of the CLI enrollment (`process_frame` rejects more than
  one detection).

## 1d. Live Verification Reference (GitHub #278 / #298)

Selecting a profile in the live-verification panel calls `worker::select_match_reference` with
the stored template (or `None` when the store lookup fails or finds nothing):

- only a template of the loaded embedding model (`template_matches_model`: same id, same
  dimension) becomes the match reference;
- a foreign template (for example a pre-SFace `arcface_w600k_mbf` 512-D one) clears the reference
  and shows "Re-enrollment required: this template was enrolled with model '<id>' (<n>-D)";
- a failed or empty lookup clears the reference and the note;
- in every case the score computed against the previous reference is withdrawn in the same
  critical section that installs the new reference. The worker publishes scores through
  `worker::update_live_match_score`, which holds the reference lock while it writes the score,
  so no stale score is ever displayed for the new selection.
- the reference is a `Zeroizing<Vec<f32>>` cloned straight from the template's zeroized vector,
  so the template copy is wiped when it is replaced, cleared or dropped (row SGF5).

## 1e. First-Run Tour and Feature Switches (GitHub #379, PR 1 of #363)

On the first launch for a user, `soos-gui` opens a tour window (`egui::Modal`, brand modal frame)
that explains every soos feature, shows its current state and offers its on/off control. The
installer turns every feature on (owner decision on #362) except remote unlock and the camera view
over Funnel, which it asks about (GitHub #480); the tour is where the user learns
what each one does and can turn it off. The tour can be skipped, and the **Features** button in
the header band reopens it at any time on its overview page (every feature with its switch, and
"Replay the tour").

- **Per-user state**: `$XDG_CONFIG_HOME/soos/gui-tour.json` (else `~/.config/soos/gui-tour.json`),
  `{"version":1,"seen":true}`, mode 0600 in a 0700 directory, written atomically (temporary file,
  `fsync`, rename) on the `soos-gui-tour-state` thread when the tour is closed. Reading is bounded
  (`MAX_TOUR_STATE_BYTES` = 4096), non-blocking (`O_NONBLOCK`, a FIFO is refused by `fstat`) and
  never follows a symbolic link (`O_NOFOLLOW`). A missing, malformed or oversized file shows the
  tour; an unreadable one (symbolic link, directory, permission error) never shows it
  automatically. Nothing is written, and the tour is not shown automatically, when the deepest
  existing entry of the path belongs to another user (a root session that kept the user's
  `HOME`). Raising `TOUR_VERSION` shows the tour again after new features.
- **Pages**: introduction, one page per feature (face unlock, presence auto-unlock, phone
  companion, remote lock and unlock, Internet access, push alerts, live camera view, Wi-Fi lock,
  offline alerts), overview. Plain English, no exclamation marks, no emoji (pinned by
  `onboarding_feature_tests.rs`).
- **State shown** (`FeatureSnapshot`, probed on the `soos-gui-features` thread, never written):
  the flag files `/etc/soos/disabled` and `/etc/soos/presence.disable` (any entry counts, the
  daemon's rule), `[presence] enabled` and `[preview]` of `/etc/soos/daemon.toml` (through the
  daemon's own bounded reader `read_daemon_config_text`), `systemctl --user show` of
  `soos-remote.service` (3 s deadline), the keys of `~/.config/soos/remote.toml` (bounded,
  non-blocking, no symbolic link), and the Wi-Fi lock rule files (polkit rule and the optional
  rfkill udev rule). An unknown fact is shown as "Unknown", never guessed.
  The daemon run state is not probed again: the app feeds the state of its `DaemonMonitor`
  (`FeatureSnapshot::with_daemon_state`, field `daemon_running`). Face unlock, presence
  auto-unlock and the live camera view, which `soos-daemon` provides, show "Paused" instead of
  "On" while the daemon is known to be stopped (paused from the header, failed or not started),
  with a note pointing to the header switch; a feature turned off stays "Off", an unknown run
  state changes nothing, and the switch of a paused feature still turns it off
  (`FeatureState::configured_on`; GitHub #550, GUI-05).
- **Switches** (`onboarding::toggle_route`):

| Feature | Off | On |
|---|---|---|
| Face unlock | `pkexec soos-admin face disable` (creates `/etc/soos/disabled`) | `pkexec soos-admin face enable` (removes `/etc/soos/disabled`) |
| Presence auto-unlock | `pkexec soos-admin presence disable` (creates `/etc/soos/presence.disable`) | `pkexec soos-admin presence enable` (removes `/etc/soos/presence.disable`); shown command when `daemon.toml` disables it; unavailable while face unlock is off |
| Phone companion | `systemctl --user disable --now soos-remote.service` | `systemctl --user enable --now soos-remote.service` (masked unit: unmask command) |
| Remote unlock, Internet access, push alerts, camera view, offline alerts | `remote.toml` key set to `false` (with `camera_view_funnel` when it depends on it, and `offline_alerts` when push alerts are turned off, because `soos-remote` refuses offline alerts without push), then `systemctl --user try-restart soos-remote.service`; a file ending with an `[android]` table is edited above it (see below) | shown key and restart command, with the prerequisites `soos-remote` checks |
| Wi-Fi lock | `pkexec soos-admin network-lock uninstall` | `pkexec soos-admin network-lock install` only when the rfkill rule is known to be absent; otherwise the `--rfkill` command is shown |

  **`remote.toml` with an `[android]` table** (GitHub #429): the edit
  (`feature_control::disable_remote_keys`) changes only top-level `key = true` lines and copies
  one `[android]` table (header optionally spaced inside the brackets, optional `#` comment) byte
  for byte; the TOML verification also checks that `[android]` is unchanged. Remote unlock, push
  alerts, offline alerts, the camera view and Internet access (with their dependent keys) can
  therefore be turned off: `[android]` is an optional override of the built-in Android app and
  no longer requires `allow_funnel` (ADR 2026-12-11, GitHub #735). Any other table, a sub-table, an array of
  tables, a quoted header or a key of the switch inside a table is still refused
  (`RemoteEditError::UnsupportedLayout`), and nothing is written or restarted on a refusal.

  Internet access off sets `allow_funnel = false`, so every Funnel request is refused with
  `403`, but Tailscale keeps the public Funnel listener published and the request head is still
  read and parsed before that refusal. The GUI never runs `tailscale`: when Internet access is off,
  the tour shows `onboarding::FUNNEL_LISTENER_OFF_COMMANDS` (`Feature::off_follow_up`) in a
  copyable block, `tailscale funnel --https=443 off` and the `tailscale serve --bg unix:...`
  command that restores the tailnet-only handler (security review 2026-11-10, GitHub #480 GUI-03).

  The GUI process never writes a root-owned file: root changes run under `pkexec` (Polkit
  administrator authentication) with fixed argument vectors and absolute programs
  (`TOUCH_PROGRAM`, `RM_PROGRAM`, `SOOS_ADMIN_PROGRAM`, which follows `SOOS_BINDIR` like
  `SOOS_ENROLL_PROGRAM`), over a closed set of two flag paths. Running as root, user-level
  switches are shown as commands. Only one Polkit dialog is open at a time across the
  `TaskRunner` and the `FeatureRunner` (`SoosApp::submit_task`); the tour cannot be closed while
  an action is pending.
- **Restart confirmation** (GitHub #398): `soos-remote.service` is `Type=exec`, so
  `try-restart` returns as soon as the new process runs, before `soos-remote` reads
  `remote.toml`; a refused configuration exits 78 and is never restarted
  (`RestartPreventExitStatus=78`). The GUI builds its executor with
  `SystemFeatureExecutor::for_desktop` (`RestartCheck::DEFAULT`): before the restart it reads
  `systemctl --user show --property=ActiveState --property=SubState soos-remote.service`; when
  the unit was inactive, failed or stopping, `try-restart` restarts nothing and the edit applies at
  the next start. Otherwise it reads the state again 3 times, 500 ms apart (500 ms per call), on
  the feature worker thread. `failed`, `inactive` or an automatic restart (`SubState=auto-restart…`)
  is reported at once as "Saved, but soos-remote stopped after the restart (…): see journalctl
  --user -u soos-remote"; a unit not `active` at the last read is reported as "Saved, but
  soos-remote was not confirmed running after the restart". A failed first read still leads to
  the confirmation reads, so a stopped unit may then be reported as stopped. Messages carry only
  a fixed state word, never `systemctl` output. Bounds: at most `MAX_RESTART_CHECK_POLLS` (10)
  reads, `MAX_RESTART_CHECK_INTERVAL` (1 s) between them, each call within the 3 s user-manager
  deadline; the default worst case is 6.5 s including `try-restart`.
- **Unconfirmed restart shows Unknown** (GitHub #549, review finding GUI-04): when the executor
  writes a `remote.toml` edit it records the write time on `CLOCK_MONOTONIC`. A successful
  restart (confirmed by the restart check when there is one, or a unit that was not running)
  clears that mark; any "Saved, but …" error keeps it, because the old `soos-remote` process may
  still hold the previous keys in memory. While the mark is set, every probe (the refresh after
  the action, a reopened tour, the Refresh button) also reads `systemctl --user show
  --property=ActiveState --property=SubState --property=ExecMainStartTimestampMonotonic
  soos-remote.service` (3 s deadline, 1 KiB): the mark is cleared when the unit is inactive,
  failed or in an automatic restart, or when its main process started after the write
  (systemd's monotonic timestamps use the same `CLOCK_MONOTONIC`, so wall-clock steps do not
  matter). Otherwise the keys are reported as `RemoteConfigState::Unconfirmed` and remote
  unlock, Internet access, push alerts, camera view and offline alerts show "Unknown", never the
  file value. Turning a marked switch off again runs `try-restart` (and its confirmation) even
  though the file already says `false`. Turning the camera view on with unconfirmed keys whose
  file value already enables `camera_view` shows only the daemon `[preview]` command, exactly as
  with confirmed keys. The mark lives in the executor: it survives closing and
  reopening the tour, not a restart of `soos-gui`. The GUI still reads the `remote.toml`
  resolved from its own `XDG_CONFIG_HOME`/`HOME`, as setup and `scripts/install_remote.sh` do;
  the review's mismatched-environment scenario needs a hand-installed unit and is not handled.
  Since GitHub #533 the unit itself runs with the explicit `--config` of its drop-in, and setup
  refuses to run the companion when the user manager's environment differs from its own; the
  GUI reading the effective path from the unit was left to GUI-04 (#549, owner decision of
  2026-12-10, #533 Q3 a).
- **Motion**: no animation yet. The page content is keyed by `Tour::generation`, the hook the
  motion system of #358 / #377 will use; reduced-motion preferences are therefore respected.

### Intruder alarm switch (GitHub #743)

`crates/gui/src/intruder_switch.rs`, spec `AI/architect_spec_intruder_alarm.md` §1b.9, matrix ITA17,
user-facing description `Docs/REMOTE_COMPANION.md` section 2n. An **Intruder alarm** row with a switch
is shown above the tab content only while `intruder_alarm = true` in `remote.toml`; the GUI never turns
that key on or off, and `RemoteKeys`, `FeatureSnapshot`, `REMOTE_KEY_NAMES` and `RemoteSwitch` are
unchanged.

- **Probe**: `probe_intruder` runs with every feature refresh (never per frame): `remote.toml` through
  the bounded `read_user_file_bounded` (`intruder_alarm`, and `intruder_alarm_threshold` in 1..=10,
  otherwise 3) and the state file `remote-intruder-alarm.json` next to it through
  `soos_intruder::read_state` (`O_NOFOLLOW`, `O_NONBLOCK`, owner and mode checks). An unreadable file
  shows as off. The snapshot's threshold is the **effective** one (GitHub #839): the phone value of
  `remote-intruder-threshold.json` while that file is valid, else `intruder_alarm_threshold`, else 3,
  through `soos_intruder::read_threshold` and `effective_threshold` (the rule `soos-remote` applies).
- **Threshold line** (GitHub #839): `probe_intruder_threshold` runs in the same refresh and the row
  shows `threshold_line` as a second detail line: "Threshold: {n} wrong passwords, set from the phone
  (remote.toml: {c})."; "Threshold: {n} wrong passwords, from remote.toml."; "Threshold: {n} wrong
  passwords (default)." (with "1 wrong password" for 1); and, when the threshold file exists but
  cannot be used, "The threshold saved from the phone could not be read; remote.toml applies ({n})."
  The GUI only reads the threshold file, never writes it or `remote.toml`. It reads `remote.toml`
  live, while `soos-remote` uses the value read at its start: after an edit of
  `intruder_alarm_threshold` without a restart of `soos-remote`, the two can differ until that
  restart. To go back to `remote.toml`, delete the threshold file.
- **Switch**: `FeatureAction::SetIntruderAlarm(bool)` (not privileged, no Polkit) runs on the feature
  worker thread and only writes the state file through `soos_intruder::write_state` (`by: pc`, mode
  0600, atomic rename, a group- or world-writable directory refused). It never opens `remote.toml`
  for writing and runs no program. Turning it off while the alarm rings stops the ring within a
  second (the local stop when #706 hides the unlock).
- **Root**: when `soos` runs as root the row is shown disabled with "Run soos as your own user
  to arm the intruder alarm."; no write happens and root's own state file is never created.
- **Texts**: off "Rings at full volume after {n} wrong passwords on the lock screen."; on "Armed.
  Disarm it here or from your phone."; unreadable "The saved setting could not be read; it is treated
  as off."; on with the kill switch "Armed, but soos is turned off on this PC (/etc/soos/disabled).";
  a failed write "Could not save the setting." The `engine_failed` state is not visible to the GUI,
  which reads only files and never calls the service; the phone card and the audit line show it.
- **Flashing** (GitHub #743 part 2b): while armed and the runtime alarm signal file
  `$XDG_RUNTIME_DIR/soos-intruder-alarm.json` is live (signal v2, `Docs/LOCKSCREEN_WIDGET.md` §12.1),
  the subtitle is "The alarm went off: the lock screen flashes until you disarm it here or from your
  phone, or unlock the PC. Disarming never unlocks the PC." (after the root refusal, the unreadable
  state and the kill switch). `probe_intruder_in` reads the file at each feature refresh (never per
  frame) with a bounded read (at most 257 bytes, no symbolic link followed, a regular file owned by
  the GUI user and not group- or other-writable), and only from an absolute `XDG_RUNTIME_DIR` that is a
  real directory owned by the user with mode `0700` or stricter, never as root; any error means not
  flashing. The subtitle may lag the end of a flash until the next refresh; turning the switch off
  ends the flash within one engine tick.

### Lock-screen eyes switch (GitHub #840)

`crates/gui/src/lock_eyes_switch.rs`, spec `AI/architect_spec_lock_eyes.md` §3.4, matrix LEY5,
user-facing description `Docs/LOCKSCREEN_WIDGET.md` section 14, crate `Docs/LOCK_EYES_CRATE.md`. A
**Lock-screen eyes** row with a switch is shown above the tab content, under the intruder alarm row,
once the first feature refresh has probed the setting. Owner ruling of 2026-12-14: this switch and
the file are the only toggles of the eyes.

- **File**: `lock-eyes.toml` next to `remote.toml` (the same rule as `soos_lock_eyes::setting_path`;
  the two must stay equal). No configuration directory shows the switch off.
- **Probe**: `probe_lock_eyes` runs with every feature refresh (never per frame) through
  `soos_lock_eyes::read_setting` (bounded, `O_NOFOLLOW | O_NONBLOCK`, owner and mode checks); it
  never writes. An invalid or insecure file shows the switch off with the detail line "The settings
  file is invalid; turning the eyes on rewrites it."
- **Switch**: `FeatureAction::SetLockEyes(bool)` (not privileged, no Polkit, no program run) runs on
  the feature worker thread through `soos_lock_eyes::set_enabled`: the density is read under
  `lock-eyes.toml.lock` (a valid one is kept, else 124), and the file is written atomically with
  mode 0600 (the GUI's `getrandom` seam names the temporary file). Turning off writes
  `enabled = false` and keeps the density. An open lock screen follows within 500 ms.
- **Root**: refused with "Run soos as your own user to change the lock-screen eyes."; nothing is
  written.
- **Relevance**: with every refresh `quickshell_on_path` looks for an executable `quickshell` in the
  absolute `PATH` entries (metadata only, at most 64 entries, no program run). Without one the row
  keeps its switch (the setting applies once quickshell is installed) and adds the dimmed note
  "quickshell was not found: the eyes only show on a quickshell lock screen."
- **Texts**: title "Lock-screen eyes"; subtitle "Animated eyes on the quickshell lock screen. Off by
  default."; a failed write (a held lock, an insecure directory, no configuration directory) "Could
  not save the lock-screen eyes setting." Fixed English strings only, never a path or an OS error.

## 1f. Remote Camera View Notice (GitHub #763)

While a `soos-remote` live camera view of this PC is served, the daemon raises a device-wide
remote view flag (`Docs/DAEMON.md` §7, ADR 2026-12-12 "On-Screen Remote View Indicator"). The
lock-screen adapters show it while the session is locked; `soos-gui` shows it while it runs, so the
person at an unlocked PC sees it too (a view of an unlocked session needs
`camera_view_unlocked = true` in `remote.toml`).

- **Monitor**: `RemoteViewMonitor::system` starts the `soos-gui-remote-view` thread at start-up. It
  polls through `soos_lockstatus::poll::Poller` every `REMOTE_VIEW_POLL_INTERVAL_MS` (1 s), so it
  shares the per-user lock file and 250 ms answer cache of `$XDG_RUNTIME_DIR/soos-lockstatus.lock`
  with the lock-screen clients (`Docs/LOCKSCREEN_WIDGET.md` §7) and backs off 1 s, 2 s, 4 s while the
  daemon fails. It has no socket code of its own. It publishes the flag in an atomic and requests a
  repaint only when the flag changes. Dropping the monitor stops the thread within one
  50 ms tick, or after the poll in flight (at most 250 ms).
- **Notice**: while the flag is set, an amber Warning banner "Remote camera view: soos-remote is
  showing this PC's camera on another device right now." is the first notice of the window, on
  every tab, drawn at full opacity on the frame it arrives. It says only that a view is served:
  never who views, from where, or what the camera sees. There is no option to hide it (owner
  decision #591 Q2 a).
- **Coverage**: when the session is unlocked and neither `soos-gui` nor a status-bar module running
  `soos-lockstatus --once --format text` is open, nothing on screen shows the view by default; the
  lock screen indicator covers the locked session.
- **Failures**: a stopped daemon, a missing or non-private `XDG_RUNTIME_DIR`, `soos-gui` run as root
  (no local seat session for UID 0) or a monitor thread that cannot start all read `false`: no
  notice, as on the lock screen. The notice appears within about 1 s of the view start (one poll
  plus the shared cache) and disappears at most `REMOTE_VIEW_HOLD_MS` (5 s) plus one poll after the
  last frame.

## 1g. Proximity State Rows (GitHub #682)

While the daemon publishes `/run/soos/proximity-status` (the proximity gate or the walk-away lock
is enabled; `Docs/PROXIMITY_CRATE.md` "Runtime status"), the Live Inspection telemetry card shows
two rows under "Inference Time":

- **Proximity Phone:** `paired, near (Bluetooth working)` (the phone state is `near`,
  `not detected` or `away`; Bluetooth `starting`, `working`, `off`, `no adapter` or `errors`),
  `not paired`, or `INVALID pairing` (red).
- **Proximity Gate:** `open` (green), `IGNORED: Bluetooth off`, `IGNORED: no Bluetooth adapter`,
  `IGNORED: Bluetooth errors`, `IGNORED: no phone paired` (amber: face and presence work without
  the phone), `closed: phone away`, `closed: phone not detected`, `closed: pairing invalid` (red),
  or `off`.

Without the file (the feature is off, or the daemon is stopped) no proximity row is shown. A user
outside the socket group cannot open `/run/soos` (`0750 root:soos`) or the file (`root:soos
0640`): the read fails with `EACCES`, which the GUI treats like a missing file, so that user sees
no proximity row at all (the feature cannot be told apart from absent there; `soos-admin status`
says "permission denied"). A file that is not a valid record, a symlink or a FIFO shows
`unknown (invalid status)`. The module
(`proximity_status`) rereads the file at most every 2 s on the UI thread: one read of at most
257 bytes from tmpfs, `O_NOFOLLOW | O_NONBLOCK`, regular files only. The labels come from
`soos-proximity`; no row ever shows the Bluetooth address, the key or a signal value. The README
capture never reads the file (`ProximityPoll::disabled`).

## 1h. Security Key Rows (GitHub #817)

While a security key unlock mode or the lock on removal is set, or the daemon publishes
`/run/soos/hwkey-status`, the Live Inspection telemetry card shows two rows under the proximity
rows:

- **Key Unlock:** `[hwkey] mode` of `/etc/soos/daemon.toml`: `off`, `key only (face not used to
  unlock; no presence unlock)`, `key and face (no presence unlock)`, `fallback (key when the camera is unavailable)` (green while a mode is
  set), or `unknown` (unreadable file, invalid TOML, a value this version does not name).
- **Key Removal Lock:** the daemon's live state when it publishes one: `on, armed (key present)`
  (green), `on, armed (key removed: locking)` (red), `on, disarmed (no enrolled key verified
  yet)` or `on, key state unknown (never locks)` (amber); otherwise the configured
  `lock_on_removal`: `off`, `unknown`, or, while it is on, `unknown (no status: soos-daemon
  stopped?)`, `unknown (no access)` or `unknown (invalid status)`.

With both settings off and no status file, no key row is shown. The daemon writes the status file
`root:soos 0640` (the group of `/run/soos`), so the socket group reads it; a user outside that
group cannot open `/run/soos` and sees `unknown (no access)` while the lock on removal is on. The
module (`hwkey_status`)
depends on neither `soos-hwkey` nor `soos-admin-cli`: it maps the four mode names and the one-line
record to display enums and validates nothing (soos-daemon refuses a bad setting at start). It
rereads `daemon.toml` (the GUI's shared bounded reader) and the status file (at most 64 bytes,
`O_NOFOLLOW | O_NONBLOCK`, regular files only) at most every 2 s on the UI thread. No row ever
shows a key id, a credential, a filesystem UUID, a device path or a raw value of either file. The
README capture never reads them (`HwkeyPoll::disabled`). Matrix HWG1–HWG4.

## 2. Camera Error States (GitHub #155, review finding CAM-07)

Every `CameraManager` exposes `status() -> CameraStatus` (see `Docs/CAMERA_V4L_CRATE.md`). When no
analyzed frame is available, the central panel renders `camera_status::camera_status_banner`
instead of a generic spinner (a centered brand status card, `render_status_banner`), and the
header band shows the banner title (with a frame: FPS, latency and resolution). When the band is
too narrow for that text next to the tabs, it is hidden and shown instead as the tooltip of the
wordmark; the status card always carries the title. Each `CameraErrorKind` has a
distinct title and an actionable hint, plus the consecutive failure count and whether the source
retries automatically (`error_is_retried`: every kind except `SourceUnauthorized`, where the IPC
preview worker stops):

| Kind | Title | Typical cause |
|---|---|---|
| `DeviceNotFound` | Camera not found | Wrong `camera_device`, unplugged camera |
| `DeviceBusy` | Camera is busy | `soos-daemon` owns the device (`EBUSY`) |
| `PermissionDenied` | Camera permission denied | User not in `video` group (`EACCES`) |
| `UnsupportedDevice` | Camera format unsupported | No decodable capture format |
| `NotColour` | Not a colour camera | `camera_device` names an infrared camera, or one of unknown type (ADR 2026-12-26) |
| `Starved` | Camera stopped sending frames | Privacy shutter, cable |
| `Io` | Camera I/O error | Other V4L2 failure |
| `SourceUnreachable` | Daemon preview unreachable | Daemon paused or stopped |
| `SourceUnauthorized` | Daemon preview not authorized | UID not in `[preview] allowed_uids`, or no active local seat session (GUI started from SSH, under a lingering user manager, or after a full logout) |
| `SourceRateLimited` | Daemon preview rate-limited | `[preview] max_requests_per_sec` |
| `SourceUnavailable` | Daemon camera unavailable | Daemon has no camera frame to serve (`Verdict::Unavailable`, or an empty preview after the first frame) |
| `SourceProtocol` | Daemon preview protocol error | GUI/daemon version mismatch, stale or unstamped daemon `Response` |

`IpcCameraManager` maps each `IpcPreviewError` to the matching `Source*` kind
(`IpcPreviewError::kind`). Every preview reply goes through `ipc_camera::frame_from_preview`
(GitHub #305, #306, #314 S2):

| Reply | Before the first frame | After a frame was shown |
|---|---|---|
| Empty preview (no data, `format = 255`) | `Starting` ("Connecting to camera"), keep polling | frame and overlays withdrawn, not ready, `SourceUnavailable` until frames resume |
| Known format, payload length equal to the geometry (any non-empty length for MJPEG) | frame shown, `Ready` | frame shown, `Ready`, error cleared |
| Unknown format code, `255` with data, zero dimension with data, length mismatch | `SourceProtocol`, reconnect | `SourceProtocol`, reconnect |
| Greyscale (`format = 1`, how a developer build sends an infrared frame) | shown, but no liveness verdict and no match (`FaceQualityRejection::NoColour`) | same |

Unknown format codes used to be decoded as RGB24 and an empty preview used to leave the last
frame frozen on screen as `Ready`. The reply buffer and the published frame copies
(`LatestFrameData::rgb`, `aligned_crop`) are `Zeroizing`, and `LatestFrameData`'s `Debug`
prints only lengths (GitHub #314, CAM-NEW-6). That wiping covers only those buffers: every rendered frame is also copied by `egui::ColorImage::from_rgb` into an ordinary `Vec<Color32>` and uploaded with `ctx.load_texture` (the full frame and the 112x112 aligned crop). These `ColorImage` buffers and the GPU textures holding face frames cannot be zeroized and are freed normally, so a swapped page of the GUI process can still contain recent face frames (residual, GitHub #552). Core dumps are closed off at start-up: `soos-gui` is not dumpable and its `RLIMIT_CORE` is zero (§3a). A daemon refusal (`Response` echoing the request nonce) is trusted
only after `Response::check_freshness` with the shared `MAX_RESPONSE_FUTURE_SKEW_NS` against
CLOCK_MONOTONIC, exactly like `pam_soos.so` and `soos-admin test-pam`: a stale, unstamped or
future-dated `Response` is `IpcPreviewError::Protocol`, and no `Response` is ever an authorized
preview (GitHub #289, `Docs/IPC_PROTOCOL.md` §9). In direct mode the device comes from the shared
`daemon.toml` reader (`Docs/CAMERA_V4L_CRATE.md`); its notes (unusable file, ignored key, never a
value) are logged as warnings. Non-error states render as "Connecting to camera" (`Starting`),
"Camera ready" (`Ready`), "Camera in standby" (`Suspended`) and "Camera stopped" (`Stopped`).

## 3. Logging

`main.rs` calls `soos_gui::logging::init()` before anything else. It installs a
`tracing_subscriber::fmt` subscriber writing to **stderr**, filtered by `RUST_LOG`
(`build_env_filter`; unset, empty or invalid directives fall back to `info`). Initialization is
idempotent and never panics. Logged events carry error kinds, failure counts, device paths and
service state only: camera status transitions (UI thread, logged once per transition), preview
failures and recoveries (`ipc_camera`, once per transition), daemon state changes and privileged
operation failures. Frames, embeddings and credentials are never logged.

Example: `RUST_LOG=soos_gui=debug,soos_camera_v4l=debug soos`.

## 3a. Core-Dump Protection (GitHub #552, review finding GUI-07)

The `ColorImage` and texture copies of §2 cannot be wiped, so the first statement of `main.rs`,
before the logger, the argument parser, the store, the camera and the window, is
`soos_gui::process_guard::disable_core_dumps()`. It uses the safe `nix` wrappers only (the crate
stays `#![forbid(unsafe_code)]`):

- `setrlimit(RLIMIT_CORE, 0, 0)` lowers the soft and hard limits to zero, so a crash writes no
  core file and systemd-coredump stores nothing, even under `fs.suid_dumpable=2`. The hard limit
  is inherited by every helper the GUI starts (`pkexec`, `soos-enroll import`).
- `prctl(PR_SET_DUMPABLE, 0)` clears the dumpable flag. Besides dumps, this blocks same-user
  `ptrace` under the default Yama scope 1 and makes `/proc/<pid>` of the GUI unreadable to other
  processes of the same user; the GUI's own `/proc/self/fd` reopening is unaffected.

A refusal of either call is logged once at `warn` level
(`Core dump protection incomplete: a crash may write camera frames to disk`) and never stops the
GUI. Residuals: swap (use encrypted swap) and hibernation images, as for the daemon
([MEMORY_PROTECTION_AND_SWAP.md](MEMORY_PROTECTION_AND_SWAP.md)); code already running as root
can still read the process.

## 4. Verification

Matrix rows GRE1–GRE6 and ISE1–ISE4 in `AI/VERIFICATION_MATRIX.md`; tests in
`crates/gui/tests/it/responsiveness_tests.rs`, `crates/gui/tests/camera_status_tests.rs`,
`crates/gui/tests/it/import_privacy_tests.rs` and `crates/camera-v4l/tests/camera_status_tests.rs`.
Direct-mode store mutations off the UI thread: rows SGU1–SGU2, `crates/gui/tests/it/store_task_tests.rs`.
Its `wait_outcome` helper polls once more after its 10 s deadline, so a descheduled test process
is not reported as a missing outcome (rows DGS1–DGS2, walkthrough 226).
Live verification reference selection: rows SGF1–SGF2, `crates/gui/tests/it/match_reference_selection_tests.rs`;
wipe-on-drop reference: row SGF5, `crates/gui/tests/it/match_reference_zeroize_tests.rs`.
Failure paths without a daemon or camera (oversized, zero-length and truncated preview replies,
daemon without camera, `EACCES` socket, direct-mode `EACCES` / `EBUSY`) are covered by
`crates/gui/tests/it/ipc_camera_failure_tests.rs` (matrix CHT5–CHT6, GitHub #198).
Visual design system: rows GUX1–GUX13, `crates/gui/tests/it/theme_tests.rs` and
`crates/gui/tests/it/brand_layout_tests.rs`. Frame pacing and stable card ids: rows GFP1–GFP3,
`crates/gui/tests/it/ipc_preview_cadence_tests.rs`, `crates/gui/tests/it/worker_pacing_tests.rs` and
`crates/gui/tests/it/card_id_stability_tests.rs`.
Core-dump protection: rows GND1–GND3, `crates/gui/tests/process_guard_tests.rs`.
README screenshots: rows RAC1–RAC6, `crates/gui/tests/readme_snapshots.rs` (dev-only
`readme-capture` feature; synthetic scenes from `soos_gui::app::capture`, headless CPU rendering,
drift check against `Docs/assets/screenshots/gui-*.png`; see [README_ASSETS.md](README_ASSETS.md)).

Integration test binaries (GitHub #671, ADR 2026-12-18 "Consolidation of the `soos-gui` and
`soos-admin-cli` Integration Test Binaries"): every suite of `crates/gui/tests` is a module of one
test target, `tests/it/main.rs` (`mod <old_file_stem>;`), which includes the shared helpers of
`tests/common/mod.rs` once (`wait_until`, `stamps`, and `bindir`, the build-script code of
`build_support/bindir.rs` that `program_path_tests` checks). The test build links the GUI stack
(`eframe`, ONNX Runtime, the camera and both stores) once for these suites instead of once per
file. A test is named `<old_file_stem>::<test name>`; run one suite with
`cargo test --locked -p soos-gui --all-features --test it theme_tests::`. Three suites stay their
own binaries, a closed allow-list pinned by
`soos-invariants::crate_split_contract::test_spl16_gui_test_binaries_match_the_allow_list`:
`process_guard_tests` (lowers `RLIMIT_CORE` and clears the dumpable flag of its process),
`camera_status_tests` (`soos_gui::logging::init` installs the process-global `tracing`
subscriber, and the suite asserts that the first call does) and `readme_snapshots` (the
`readme-capture` harness, run as `--test readme_snapshots` by `scripts/capture_readme_assets.sh`).

## 5. Visual Design System (brand redesign, walkthrough 183)

The GUI follows the soos design direction (mockup `New_Gui_Interface.png`, 1512x982, Live Model
Diagnostic page). The redesign is presentation only: threading, privileged flows, store tasks,
fail-closed camera logic and every documented message are unchanged. No crate was added; text
uses the egui default fonts (nothing is downloaded or bundled) and the brand marks are drawn
with the egui painter (no image or SVG loader).

### 5.1 Palette

| Token (`theme`) | Hex | Name | Use |
|---|---|---|---|
| `BLUE` | `#0047BB` | Pantone 2728 C | Header band, card borders, primary buttons, stat and star tiles |
| `PALE` | `#EDF1FF` | Brilliant White | Page body, cards, active tab, text on blue |
| `INK` | `#101820` | Pantone Black 6 C | Primary text, video placeholder |
| `PINK` | `#E59BDC` | Pantone 244 C | Brand accent: star mark, overlay chip dots, guidance arrows, rejected-sample reticle |

Every other tone is a tint of these four (`PALE_2..4`, `LINE`, `INK_MUTED`, `INK_WEAK`,
`BLUE_HOVER`, `BLUE_PRESSED`) or a semantic state set (`SUCCESS*`, `DANGER*`, `WARN*`) and
the video overlay colors (`FACE_LIVE`, `FACE_SPOOF`, `EYE`, `NOSE`, `MOUTH`). `theme::apply`
installs the light brand visuals for both system theme preferences (blue selection, rounded
widgets, thin floating scroll bars).

### 5.2 Modules

| Module | Role |
|---|---|
| `theme` | Palette tokens, sizes, `Metrics::for_width` (responsive paddings and the 250–300 pt right column), `split_columns`, `content_rect`, `fit_video`, `apply`, and `paint_faux_bold` (the default font has one weight; passes are snapped to whole physical pixels by `faux_bold_offsets` so headings render with the same weight everywhere) |
| `brand` | SVG path data of the "SOOS" wordmark (one welded shape, view box 512 x 64; the source of every other copy, ADR 2026-12-26 "The SOOS Logo Is One Welded Shape") and the star mark, a small anti-aliased rasterizer (each mark is rasterized once into a texture, re-rasterized only when its size or color changes), `paint_wordmark`, `paint_star` and `window_icon` (the four-quadrant logo used as the window icon) |
| `widgets` | Cards (`card_in_rect`, `card_in_rect_with_footer`), card and section titles, inner tables, stat and star tiles, `column_stack` / `column_stack_card_first`, banners with vector icons, `BrandButton` (primary, secondary, danger, danger outline), `progress_bar`, overlay chips, the enrollment checklist (`step_list`) and the toggle switch |
| `header` | Header band and tabs ("Live Model Diagnostic", "Guided Enrollment", "Biometric Profiles", with painted icons; inactive tabs collapse to their icon on narrow windows), the sliding active-tab shape (`tab_pill`) and the daemon panel |
| `motion` | Motion helpers (§5.5): closed-form `SpringState`, `cubic_bezier`, `Tween`, entrances and stagger, the pending-star angle, `MotionPrefs` / `resolve_motion_prefs`, the egui glue (`spring_value`, `tween_value`, `entrance`, `fade_in_on_change`, `fade_in_on_stable_change`, `pending_star_rotation`) and `MotionControl`; `motion::portal` reads the desktop reduced-motion preference once |
| `overlay` | Face overlay of the live video (boxes, PAD crop area, landmarks), drawn from the painted frame only |

Symbols missing from the default fonts (check, cross, warning, info) are painted as shapes.

### 5.3 Header and Daemon Switch

A 44-point blue band holds the wordmark, the tabs (the active tab is a pale folder shape joined
to the body) and, aligned with the right column, the daemon panel. The panel replaces the old
Pause/Resume buttons with a toggle switch (`header::DaemonSwitch`):

| `DaemonState` | Switch | Click |
|---|---|---|
| `Active` | on (green track) | `PrivilegedAction::PauseDaemon` |
| `Inactive` | off | `PrivilegedAction::ResumeDaemon` |
| `Unknown` | no knob, inert | nothing |
| `Active` / `Inactive`, privileged action pending | pending star, "Waiting for authorization..." | nothing |
| `Unknown`, privileged action pending | pending star, "Daemon status unknown" | nothing |

The action goes through `submit_privileged` exactly as the buttons did, followed by
`request_refresh()`. The result of a daemon action is shown as a success or error banner at
the top of the body, under the developer-store banner when present.

**Pause lifetime** (GitHub #550, GUI-05). `PauseDaemon` is `pkexec systemctl stop`, which lasts
until the next boot or a manual start, not until soos-gui exits. `daemon_pause::DaemonPauseGuard`
(a pure state machine on the UI thread) remembers a pause made by this session, from its
submission until `DaemonPaused(Err)` or a successful `DaemonResumed`. When the window is asked to
close while that pause is pending, or holds and the daemon is not seen running again, the close
is cancelled (`ViewportCommand::CancelClose`) and a "Resume soos-daemon?" modal names what stays
off (face unlock, presence auto-unlock, failed-password evidence, the phone camera view):

| Choice | Effect |
|---|---|
| Resume and close | submits exactly `PrivilegedAction::ResumeDaemon`; the window closes only after `DaemonResumed(Ok)`; a refused submission or a failed resume shows the modal again with the error |
| Keep paused and close | closes with no privileged action |
| Cancel, Escape or a click outside | keeps the window open; the next close asks again |

"Running again" needs the `DaemonMonitor` to have reported the daemon not running at least once
since `DaemonPaused(Ok)` (`DaemonPauseGuard::observe_daemon`, fed every frame): the monitor still
publishes the pre-pause `Active` until its next probe, which must not release the close. If the
pause fails, or a resume from the header succeeds, while the modal is shown, nothing is left to
resume and the requested close goes ahead. A close without a pause by this session, or after the
daemon was started again (from the header or outside the GUI), is never delayed. The guard does
not cover a GUI killed by a signal.

### 5.4 Page Layout

The body below the band is `theme::content_rect` (padding `Metrics::pad`, 40 pt at 1512 pt and
at least 20 pt) and is split by `Metrics::split_columns` into a main area and a right column of
`(259 * k).clamp(250, 300)` points, separated by `Metrics::gap_main`. These formulas replace the
former Live sidebar `(x * 0.32).clamp(280, 380)`, Enrollment sidebar `(x * 0.35).clamp(300, 420)`
and 16-point gap; the CLP4 / GARP3 minimum canvas sizes still hold with the developer banner
(`brand_layout_tests::test_gux12_*`). `crates/gui/tests/it/layout_tests.rs` is unchanged.

- **Live Model Diagnostic**: the video keeps the frame aspect, centered horizontally at the top
  of the main area with 16-point corners and rule-of-thirds guides. The five overlay toggles are
  pill chips floating over the video (compact size when one row does not fit), so they never
  shrink the canvas. Face and inset captions sit on a translucent ink backing. The right column
  stacks the "Telemetry & Analysis" card (all telemetry rows and the "Live 1-to-1 Match Test"),
  a stat tile (match score while a listed profile is selected, otherwise PAD liveness) and, when
  the height allows, the pink star tile. A selected profile that leaves the list clears the match
  reference.
- **Guided Enrollment**: same video panel with the oval reticle (pale idle, blue capturing, pink
  on a rejected sample, green when complete) and the guidance message in a caption pill. The
  enrollment card holds the target fields, a brand progress bar (no fill at 0 %, label always
  readable), the four-step checklist (compact 30-point rows on short columns, hint in the
  tooltip) and the feedback banner; Start / Cancel / Save stay in a fixed footer.
- **Biometric Profiles**: one main card with the title, Refresh, a store notice (Info for the
  system and Polkit stores, Warning for the developer store) and the table (blue header row,
  40-point rows, red outline Delete). The right column holds the "TEMPLATES" count tile and a
  star tile filling the rest of the height. "Confirm Deletion" is an `egui::Modal`: the backdrop
  blocks every click behind it, and Escape or a backdrop click cancels.

In the right column (`column_stack_card_first`), the card first gets the height its content
needs (measured on the previous frame), the stat tile shrinks toward 140 points, and the tiles
are dropped entirely before the card would have to scroll. Because a second egui pass in the
same frame can read the new measurement and show or hide a tile above the card, each card's
content runs in an explicit id scope (`widgets::card_scope_id`: the parent's stable id and the
card's `id_salt`, never the parent's auto-id counter), so its widget ids never shift between
passes (no "Widget rect changed id between passes" warning, no lost hover or scroll state).

### 5.5 Motion

**Start-up brand reveal** (GitHub #709 PR 2, ADR 2026-12-07, walkthrough 294): the owner-chosen V17
sequence plays once on every launch; the normative text is [`UI_MOTION.md`](UI_MOTION.md) section 12, the
spec `AI/architect_spec_brand_reveal.md` section 2. The pure timeline and geometry live in the
`soos-brand-reveal` crate ([`BRAND_REVEAL_CRATE.md`](BRAND_REVEAL_CRATE.md)); `crates/gui/src/reveal.rs`
(`RevealDriver`, held by `SoosApp`) drives it in egui.

- **Order in `SoosApp::ui()`**: `MotionControl::apply` returns `(MotionPrefs, pending)`;
  `RevealDriver::begin_frame(ctx, prefs, pending)` runs right after it, before any widget; the whole app
  (state reads, banners, header, tabs, first-run tour) is then built exactly as without the reveal (security
  truth first); `RevealDriver::paint(ctx, layout)` runs after `render_tour` and paints the overlay on an
  `Area` on `Order::Tooltip`.
- **Motion preference**: while the preference is pending (at most the 200 ms portal deadline) only the static
  splash colour `SPLASH_LIGHT` (`#0047BB`, the GUI is light-only) covers the window; full motion starts the
  reveal, reduced motion cancels it before anything moves (no cover, no texture, no repaint). The README
  capture scenes run with reduced motion, so the committed screenshots are unchanged.
- **Skip**: a click, a tap or any key press (bare modifiers, releases and hover do not skip) ends the reveal at
  once. While the reveal is up the driver strips key, text, pointer-button, paste, copy, cut and IME events
  before any widget runs, and the interactable overlay `Area` holds the pointer, so the skipping press never
  reaches a button, a field or the first-run tour modal (the tour stays open and unseen). The button of a
  pointer skip is held back until its release, bounded by `SKIP_HOLD_MAX_S` (1 s), pointer gone or focus lost.
- **Drawing**: two white masks (wordmark union and star) are rasterized once on the first running frame,
  sized `[MASK_MIN_SIDE_PX, min(MASK_MAX_SIDE_PX, max_texture_side)]` (8 to 2048 px), tinted with vertex
  colours and freed on every end path; laser trails, CRT switch-off, the four-blade star window as polar
  rings, the pink rim and the centre glow are meshes and polylines from fixed buffers.
- **Step 12**: while the reveal is running (never in `Waiting` or `Finished`), `SoosApp` records the shape
  ranges of the header blocks (wordmark, tab band, band between the tabs and the daemon panel, daemon panel)
  and of the opening tab (video panel or the status card shown instead, right column; the whole content
  area on the other tabs), and scales each with the guarded `transform_range` by
  `depth_scale(block_settle(t, d))` about the window centre (uniform scale, owner answer Q1).
- **Step 13**: the GUI opens on Live Model Diagnostic, so step 13 is the header daemon switch, drawn
  undetermined (track, no knob) until 7.85 s and then easing into its real state
  (`toggle_switch(.., reveal_knob)`; never "off" for an active daemon, never "on" for an inactive one), and
  the glint round the main card (the video panel, or the status card shown instead). The Refresh turn and the
  first-row sweep are computed by the timeline (`RevealFrame::refresh_turn_deg`, `row_sweep`) but not wired:
  they belong to the Profiles tab, which is never the opening screen.
- **Budget**: `request_repaint()` every pass while waiting or running; while the window is minimised or
  occluded the reveal pauses and repaints at most every 100 ms; `REVEAL_HARD_CAP_S` (12 s of visible
  wall-clock time) ends it on a slow or stalled renderer; once `Finished` (natural end, skip, cap or
  cancel) there is no overlay, no texture, no recorded range and no repaint request (BRV6). The reveal is
  never replayed in the same session.

Motion follows [`UI_MOTION.md`](UI_MOTION.md) (ADR "[2026-10-13] Motion System for soos-gui and
soos-remote"; GitHub #438, walkthrough 234). The tokens (durations, exits, stagger, easings, spring,
`MAX_MOTION_DT`, `AMBIENT_REPAINT_MS`, `PORTAL_READ_DEADLINE_MS`, `RISE_PX`, `SLIDE_PX`,
`STAR_TURN_DEG`) live in `theme.rs`; `motion.rs` holds the pure maths and the egui glue (one small
state per animated widget in egui temp storage, stepped at most once per pass with `stable_dt`
clamped to 0.05 s).

| Element | Motion |
|---|---|
| Daemon switch | the thumb moves on the spring (overshoot at most 4 %, retargetable), the track colour cross-fades over `T_SHORT`; while a privileged action is pending the star mark (blue on the pale panel) turns a quarter turn per 1.2 s in place of the old spinner and "Waiting for authorization..." stays visible |
| Tabs | the pale active-tab shape slides to the newly active tab (`T_MEDIUM`, standard easing) and follows its tab at once on a window resize; icon and label colours cross-fade over `T_FAST` |
| Right column | on a tab change the card, the stat tile and the star tile fade in and rise 6 pt, 30 ms apart; a stat tile fades its value in when what it shows changes (caption, or em dash / value) after being stable for 2 × `T_SHORT`, never on live numeric updates; a caption flickering with face detection never restarts the fade, so the value is fully opaque at most `T_SHORT` after the first change |
| Banners | a banner that appears fades in and slides 8 pt (`T_SHORT`); a kind change cross-fades its colours; the daemon result leaves over `T_SHORT_EXIT` when it is cleared; nothing auto-dismisses |
| Progress bar | the fill eases over `T_MEDIUM` |
| Camera status card | the new state is drawn at once; an Info state fades in over `T_SHORT` (title colour cross-fading from the previous severity), a Warning or Error is at full opacity in its own colour on the frame it arrives; Info states show the pending star |
| Star tiles | the star turns 45° on the spring while the daemon is confirmed paused (`DaemonState::Inactive`) |
| Face overlay | never animated: boxes, landmarks and live/spoof colours come from the frame being painted |
| Windows and popups | egui's built-in fade with `Style::animation_time` = `T_SHORT` |

**Reduced motion** (`MotionPrefs`), in this order: `soos --reduce-motion`; `SOOS_REDUCE_MOTION=1`
(reduce) or `=0` (full motion, overriding the desktop; any other value or more than 8 bytes is ignored);
the XDG desktop portal (`org.freedesktop.portal.Settings.ReadOne`, fallback `Read`, for
`org.freedesktop.appearance` `reduced-motion`, then `org.gnome.desktop.interface` `enable-animations`),
read once at start-up by one background thread with its own current-thread Tokio runtime and one zbus
session connection, under a 200 ms deadline (no portal, an error, an invalid value, the deadline or a
dead reader = no preference = full motion; no retry); otherwise full motion. The portal is not contacted
when the switch or the variable decides. Until the answer arrives the GUI counts motion as reduced, and
a desktop setting changed while the GUI runs applies at the next launch. With reduced motion every
helper returns its target on the first frame, `Style::animation_time` is 0, the pending star is static
and nothing requests a motion repaint.

**Repaint budget**: motion code calls `request_repaint()` only while something is unsettled and stops on
the frame it settles; the pending star uses `request_repaint_after(33 ms)` (at most 30 Hz); once every
animation has settled, motion requests no repaint (GMO6, GMO7). The README capture scenes run with
reduced motion, and every widget at rest paints exactly what it painted before this change (RAC1).
The GUI dark variant is out of scope.

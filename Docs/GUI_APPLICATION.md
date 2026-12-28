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
| Feature probes and switches of Settings and of the tour (`pkexec`, `systemctl --user`, `remote.toml` edit) | `soos-gui-features` | `feature_control` |
| The code that links a phone (`soos-remote phone`, then `passkeys list` every 2 s while it is shown) | `soos-gui-phone-link` | `phone_link` |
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
  restarting (EBUSY fight; GitHub #314, CAM-NEW-7). The status line reads it lock-free. Pause and
  Resume are the buttons of the service menu under the logo (§5.2), which submit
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
  `scripts/install.sh --build --prefix <P>` exports `<P>/bin`): `crates/gui-onboarding/build.rs` validates it
  (normalized absolute directory of `[A-Za-z0-9._+-]` components, otherwise the build fails) and
  enables `cfg(soos_custom_bindir)`, which selects `concat!(env!("SOOS_BINDIR"), "/soos-enroll")`
  (contract `crates/gui/tests/it/program_path_tests.rs`). Package builders export `/usr/bin`. The template import passes the same
  absolute `SOOS_ENROLL_PROGRAM` from `privileged::import_helper_args` (pinned by the
  `import_privacy_tests` contract, owner-approved 2026-10-02, walkthrough 168). The `PrivilegedOutcome` comes
  back over an `mpsc` channel that `SoosApp::handle_task_outcomes` drains each frame; the worker
  wakes the UI with `request_repaint`. Only one privileged action runs at a time
  (`TaskRunnerError::Busy`), so the user never faces stacked Polkit dialogs: the menu of the service
  then has no button and says "Waiting for the administrator password.". A worker that ends without
  an outcome gives the failure of its own action, so no page waits for ever.
- **Direct-mode store mutations (GitHub #291)**: with a local store (`GuiStore::System` or
  `GuiStore::Developer`) the UI never calls `BiometricStore::enroll` / `delete` itself: both
  take the store lock and may wait up to `STORE_LOCK_TIMEOUT` (5 s) while `soos-enroll` holds
  it. The UI submits a `store_tasks::StoreTask` (`Enroll(template)` or `Delete { uid }`) to
  `StoreTaskRunner`, which runs it on the `soos-gui-store` thread and returns immediately; the
  `StoreTaskOutcome` is drained each frame by `SoosApp::handle_store_task_outcomes` and the
  worker wakes the UI with `request_repaint`. One store task runs at a time
  (`StoreTaskSubmitError::Busy`). A lock timeout is shown as `StoreTaskError::Busy`, whose
  message is `STORE_BUSY_MESSAGE` ("Another soos operation is using the profiles. Try again.");
  nothing is written or removed. `StoreTask`'s `Debug` output prints only the UID and embedding
  dimension. A separate runner (rather than new `PrivilegedAction` variants) keeps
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

The developer mode shows a notice on every page that cannot be closed ("Developer store: profiles are
saved in `<DIR>` and do not unlock this PC.") and logs "DEVELOPER STORE: templates are saved in
`<DIR>` and are NOT used by PAM" at startup; it never imports into the system store. In Polkit mode the Profiles tab lists the system templates but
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

The Enrollment page has a single target input, **Account on this PC**: the typed name is resolved
through the account database (`getpwnam_r`) when it changes, and the line under the field shows the
result read-only (`Profile for <name>, user <n>`, or why it cannot be used). There is no typed
UID. The field is locked from Start until the profile is saved or the session is cancelled. At Save
the name is resolved again and the template is written for that UID only
(`crates/gui/src/enrollment_target.rs`):

- an empty field, an unknown account or an unreadable account database refuses Start and Save. The
  answers that `getpwnam_r(3)` documents for a name it does not know (`ENOENT`, `ESRCH`, `EBADF`,
  `EPERM`) count as an unknown account;
- a name that is not the primary name of its UID (an alias or a duplicate passwd entry: the name
  `getpwuid_r` returns differs) refuses Start and Save and names the primary account
  (`require_primary_name`): the daemon compares a bound template with that primary name, so a
  template bound to an alias would always be refused;
- the field starts with the invoking user under the `soos-enroll` rule (`resolve_default_target_uid`:
  the real UID of a normal session, `SUDO_UID` / `PKEXEC_UID` in a root session); in a root session
  without an invoking user it starts empty, so root is never an implicit target (typing `root` is
  an explicit choice);
- when the resolved UID already has a listed template, Save first asks "Replace the profile of
  <name>?"; only **Replace profile** writes it. Cancelling the session cancels the answer. The check
  uses the listed profiles: a template created after the last refresh is still replaced (the Polkit
  import always passes `--yes`), and the write is audited;
- the direct (system or developer store) path binds the template to the resolved account name;
  the Polkit path imports with `--uid <resolved UID>` and `soos-enroll import` binds the name;
- a direct system-store save sends the same value-free journal record as `soos-enroll`
  (`SYSLOG_IDENTIFIER=soos-gui`, `Docs/ENROLLMENT_CLI.md` "Audit record of template writes").

Verification: `crates/gui/tests/it/enrollment_target_tests.rs` (row EAB9).

### No administrator prompt at start-up (GitHub #553, GUI-08, part A)

soos-gui never submits a privileged action from its constructor. In Polkit mode, listing the
profiles runs `pkexec soos-enroll list --format json` (an administrator password dialog); it runs
only after a click on **Show profiles** or **Refresh** (`profiles_load::ProfilesLoadGate`), never
at launch and never because the **Profiles** page opens. A root session or `--dev-store` still
reads its local store in process at start-up (no prompt).

- One click asks one question: another click while it is open asks nothing, and a dismissed Polkit
  dialog does not come back on its own. The next click asks again. After an import or a delete the
  list on screen follows without a second question.
- While a privileged action is open or running, both buttons are off.
- Until a list was received the page says "Profiles are protected", never that nobody is enrolled.
- Until a list was received, a guided-enrollment Save cannot know whether the account already
  has a template, so it always asks first ("Save the profile of <name>?"), and only **Save profile**
  in the question writes it (`profiles_load::save_needs_confirmation`). With a list, the #547 rule
  above is unchanged. No extra Polkit prompt is needed to decide.
- Until the list is loaded, "Compare with" on Live offers no profile and says why.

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

**The password is asked for in a window, never in a terminal** (GitHub #1047, matrix DUI164). Every `pkexec` starts with
`--disable-internal-agent` (`privileged::pkexec_command`): without a polkit agent it would ask in the terminal that the
app was started from. The app then says "The window that asks for the administrator password is not available in this
session" (`NO_PASSWORD_WINDOW`) and to log out and in again or to start a polkit agent. The cause is read from the standard error of `pkexec`, of
which only the first 512 bytes are looked at; nothing of it is shown or logged. Two reasons for a missing window: the
desktop starts no agent (Hyprland and Sway start none by themselves), or polkit was restarted after the agent had
registered, as a system update can do; restarting the agent is then enough.

Verification: `crates/gui/tests/it/profiles_lazy_load_tests.rs` (rows GLP1–GLP6) and `password_window_tests.rs` (DUI164).

## 1c. Guided Enrollment Liveness (GitHub #217 / #218)

The worker gives the analyzed frames to the guided enrollment session through
`worker::guide_enrollment`, and the session is created by
`worker::new_guided_enrollment_session` with `LivenessPolicy::strict()`:

- a frame reaches the session only when the person saw the one before it: the Enrollment page
  writes the number of the frame it has drawn whole in `WorkerSharedInput::enrollment_seen`, and
  the worker compares it with the number of the frame it published last. While the window is hidden
  or another page is open the session waits: no sample, no refusal, nothing lost. A frame that
  nobody saw still breaks the live streak when it does not hold exactly one live face;

- a sample needs 3 consecutive live frames (PAD live and score >= `pad_threshold`, NaN rejects);
- a spoof or below-threshold frame discards the current step; the third one aborts the session
  ("Enrollment stopped"). The page says each refusal for 1.5 s ("A live face is required") and the
  session waits meanwhile, so one photo in front of the camera is one refusal, not three;
- a frame rejected by the pre-PAD quality gate (`VisionAnalysis::quality_rejection`) shows
  "Come closer and hold still" (too small, blurred) or "Move back a little" (too close) and is
  never sampled;
- a frame with a face but no PAD verdict, or with no face, breaks the live streak without counting
  as a spoof;
- a spoof PAD verdict is counted even when the frame yields no pose or no embedding
  (`GuidedEnrollmentSession::record_presentation_attack`, GitHub #285);
- only a frame with exactly one face is ever sampled (GitHub #304): `VisionPipeline::analyze_frame`
  reports every detection (`VisionAnalysis::face_count`) but runs PAD, alignment and embedding
  only for a single face, `feed_guided_enrollment` breaks the live streak and returns `None` for
  any other count, and the page shows "Only one person at a time"
  (`GuiEnrollmentFeedback::OneFaceOnly`) for a frame with several faces. This is the rule of the
  CLI enrollment (`process_frame` rejects more than one detection).

The worker holds the session lock for one frame only while it feeds the session and copies its
numbers into `WorkerSharedInput::enrollment_reading` (`EnrollmentReading`, nothing biometric); the
page reads that copy, so the window never waits for an analysis. What the session said of one frame
is shown only while that frame is on screen.

## 1d. Live Verification Reference (GitHub #278 / #298)

Choosing a profile under "Compare with" on Live calls `worker::select_match_reference` with
the stored template (or `None` when the store lookup fails or finds nothing):

- only a template of the loaded embedding model (`template_matches_model`: same id, same
  dimension) becomes the match reference;
- a foreign template (for example a pre-SFace `arcface_w600k_mbf` 512-D one) clears the reference
  and the score tile says "Enroll again" with the name of the person;
- a failed or empty lookup clears the reference and the note;
- in every case the score computed against the previous reference is withdrawn in the same
  critical section that installs the new reference. The worker publishes scores through
  `worker::update_live_match_score`, which holds the reference lock while it writes the score,
  so no stale score is ever displayed for the new selection.
- the reference is a `Zeroizing<Vec<f32>>` cloned straight from the template's zeroized vector,
  so the template copy is wiped when it is replaced, cleared or dropped (row SGF5).

## 1e. First-Run Tour and Feature Switches (GitHub #379, PR 1 of #363)

On the first launch of a new version of the tour, the app opens it over the window
(`crates/gui/src/interface/tour.rs`): four pages that say what soos is, show what is on with its
switches, and lead to Enrollment and to the phone. The installer turns every feature on (owner
decision on #362) except remote unlock and the camera view over Funnel, which it asks about (GitHub
#480); the tour is where the user learns that and can turn a feature off. It can be skipped, and
Settings, About, "Guided tour" opens it again. The long explanation of each feature, what turning it
off changes and its commands are behind "More" and "Show command" on its row in Settings (matrix
DUI67); the texts themselves stay in `onboarding::Feature`, shared with the phone page.

- **Per-user state**: `$XDG_CONFIG_HOME/soos/gui-tour.json` (else `~/.config/soos/gui-tour.json`),
  `{"version":2,"seen":true}`, mode 0600 in a 0700 directory, written atomically (temporary file,
  `fsync`, rename) on the `soos-gui-tour-state` thread when the tour is closed. Reading is bounded
  (`MAX_TOUR_STATE_BYTES` = 4096), non-blocking (`O_NONBLOCK`, a FIFO is refused by `fstat`) and
  never follows a symbolic link (`O_NOFOLLOW`). A missing, malformed or oversized file shows the
  tour; an unreadable one (symbolic link, directory, permission error) never shows it
  automatically. Nothing is written, and the tour is not shown automatically, when the deepest
  existing entry of the path belongs to another user (a root session that kept the user's
  `HOME`). Raising `TOUR_VERSION` shows the tour again after new features.
- **Pages** (`TourPage`): "Welcome to soos"; "What is on", with eight switches that show the same
  states and make the same changes as their rows in Settings; "Enroll your face"; "Add your phone".
  Plain English, no exclamation marks, no emoji (matrix DUI100, `onboarding_feature_tests.rs`). A
  question or a command to copy takes the place of the tour, which comes back afterwards.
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
  "On" while the daemon is known to be stopped (paused from this app, failed or not started);
  a feature turned off stays "Off", an unknown run
  state changes nothing, and the switch of a paused feature still turns it off
  (`FeatureState::configured_on`; GitHub #550, GUI-05).
- **Switches** (`onboarding::toggle_route`). In the tour each one acts at once. In Settings the ones that need the
  administrator password wait for one Save (below):

| Feature | Off | On |
|---|---|---|
| Face unlock | `pkexec soos-admin face disable` (creates `/etc/soos/disabled`) | `pkexec soos-admin face enable` (removes `/etc/soos/disabled`) |
| Presence auto-unlock | `pkexec soos-admin presence disable` (creates `/etc/soos/presence.disable`) | `pkexec soos-admin presence enable` (removes `/etc/soos/presence.disable`); when `daemon.toml` or the choice of the account keeps it off, `pkexec soos-admin settings apply` turns on all three; unavailable while face unlock is off |
| Phone companion | `systemctl --user disable --now soos-remote.service` | `systemctl --user enable --now soos-remote.service` (masked unit: unmask command) |
| Remote unlock, Internet access, push alerts, camera view, offline alerts, and every other key of `remote.toml` and `lights.toml` with a row in Settings | written by the app with what depends on it, checked by `soos-remote check-config`, then `systemctl --user try-restart` (`Docs/GUI_ONBOARDING_CRATE.md` section 3.1) | the same, after a question when it lowers a protection; for Internet access the Tailscale commands come first |
| Lights of the alarm | `systemctl --user disable --now soos-lights.service` | `systemctl --user enable --now soos-lights.service` |
| Wi-Fi lock | `pkexec soos-admin network-lock uninstall` | `pkexec soos-admin network-lock install` only when the rfkill rule is known to be absent; otherwise the `--rfkill` command is shown |

  **Save** (GitHub #920.6, ADR 2026-12-28 "One Save and One Administrator Password for the Settings of the PC"): every row of
  `/etc/soos` takes its new value on the page and says "Not saved yet"; a bar at the bottom counts the changes, with
  "Discard" and "Save". "Save" shows each change, from and to, what protects less first, then the system asks for the password
  once and the service starts again if it must. When it cannot start, everything is put back and the app says so. Closing the
  window with changes that wait asks first. Lost mode acts at once. These still show a command: turning the ultrasonic
  sensing on, adding or revoking a security key, pairing over Bluetooth, the login file of GNOME and the location
  service (`Docs/GUI_ONBOARDING_CRATE.md` section 3.2).

  **`remote.toml` with an `[android]` table** (GitHub #429): the edit (`soos_settings::edit`) moves
  only the asked top-level keys; the table and everything else stay byte for byte (GitHub #920.6: the
  editor before worked on lines and refused any other table). `soos-remote check-config` says
  whether the companion accepts the file, before it is written.

  Internet access off sets `allow_funnel = false`, so every Funnel request is refused with
  `403`, but Tailscale keeps the public Funnel listener published and the request head is still
  read and parsed before that refusal. The GUI never runs `tailscale`: "More" on the row "Reach this
  PC from anywhere" says so and gives `onboarding::FUNNEL_LISTENER_OFF_COMMANDS`, `tailscale funnel --https=443 off` and the `tailscale serve --bg unix:...`
  command that restores the tailnet-only handler (security review 2026-11-10, GitHub #480 GUI-03).

  The GUI process never writes a root-owned file: root changes run under `pkexec` (Polkit
  administrator authentication) with fixed argument vectors and absolute programs
  (`TOUCH_PROGRAM`, `RM_PROGRAM`, `SOOS_ADMIN_PROGRAM`, which follows `SOOS_BINDIR` like
  `SOOS_ENROLL_PROGRAM`), over a closed set of two flag paths. Running as root, the settings of
  the person say "Open soos as your own user to change this.". Only one Polkit dialog is open at a time across the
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
  though the file already says `false`. A change that opens something and stops the companion is put
  back (GitHub #920.6); "Saved, but …" is then said only of a change that closes something. The mark lives in the executor: it survives closing and
  reopening the tour, not a restart of `soos-gui`. The GUI still reads the `remote.toml`
  resolved from its own `XDG_CONFIG_HOME`/`HOME`, as setup and `scripts/install_remote.sh` do;
  the review's mismatched-environment scenario needs a hand-installed unit and is not handled.
  Since GitHub #533 the unit itself runs with the explicit `--config` of its drop-in, and setup
  refuses to run the companion when the user manager's environment differs from its own; the
  GUI reading the effective path from the unit was left to GUI-04 (#549, owner decision of
  2026-12-10, #533 Q3 a).
- **Motion**: a page fades in when it changes (`Tour::generation`); with reduced motion it is there
  at once. A failure is never faded.

### Intruder alarm switch (GitHub #743)

`crates/gui-onboarding/src/intruder_switch.rs`, spec `AI/architect_spec_intruder_alarm.md` §1b.9, matrix ITA17,
user-facing description `Docs/REMOTE_COMPANION.md` section 2n. The row **Arm the alarm** of Settings,
Protection has a switch that works only while `intruder_alarm = true` in `remote.toml`; the GUI never turns
that key on; it goes off with the wrong passwords or the ring, which it needs.

- **Probe**: `probe_intruder` runs with every feature refresh (never per frame): `remote.toml` through
  the bounded `read_user_file_bounded` (`intruder_alarm`, and `intruder_alarm_threshold` in 1..=10,
  otherwise 3) and the state file `remote-intruder-alarm.json` next to it through
  `soos_intruder::read_state` (`O_NOFOLLOW`, `O_NONBLOCK`, owner and mode checks). An unreadable file
  shows as off. The snapshot's threshold is the **effective** one (GitHub #839): the phone value of
  `remote-intruder-threshold.json` while that file is valid, else `intruder_alarm_threshold`, else 3,
  through `soos_intruder::read_threshold` and `effective_threshold` (the rule `soos-remote` applies).
- **Threshold** (GitHub #839): `probe_intruder_threshold` runs in the same refresh. The row "Wrong
  passwords before it rings" shows the effective number and who said so (`Reading::threshold_note`):
  "Set from the phone", "From the settings file", "Default", or, when the threshold file exists but
  cannot be used, "The value saved from the phone could not be read".
  The GUI only reads the threshold file, never writes it or `remote.toml`. It reads `remote.toml`
  live, while `soos-remote` uses the value read at its start: after an edit of
  `intruder_alarm_threshold` without a restart of `soos-remote`, the two can differ until that
  restart. To go back to `remote.toml`, delete the threshold file.
- **Switch**: `FeatureAction::SetIntruderAlarm(bool)` (not privileged, no Polkit) runs on the feature
  worker thread and only writes the state file through `soos_intruder::write_state` (`by: pc`, mode
  0600, atomic rename, a group- or world-writable directory refused). It never opens `remote.toml`
  for writing and runs no program. Turning it off while the alarm rings stops the ring within a
  second (the local stop when #706 hides the unlock).
- **Root**: when `soos` runs as root the row has no switch and says
  "Open soos as your own user to change this."; no write happens and root's own state file is never created.
- **Texts**: they are those of the row in the catalogue (`crates/settings/src/sections/protection.rs`):
  unreadable "The saved setting could not be read; it is treated as off"; on with the kill switch
  "Armed, but soos is turned off on this PC"; otherwise what the alarm still needs. A failed write says
  "Could not save the setting." The `engine_failed` state is not visible to the GUI, which reads only
  files and never calls the service; the phone card and the audit line show it.
- **Flashing** (GitHub #743 part 2b): while armed and the runtime alarm signal file
  `$XDG_RUNTIME_DIR/soos-intruder-alarm.json` is live (signal v2, `Docs/LOCKSCREEN_WIDGET.md` §12.1),
  a notice says "The alarm went off. The lock screen flashes until you disarm it here or from your
  phone, or unlock this PC. Disarming never unlocks this PC." on every page (`app::tests`).
  `probe_intruder_in` reads the file at each feature refresh (never per
  frame) with a bounded read (at most 257 bytes, no symbolic link followed, a regular file owned by
  the GUI user and not group- or other-writable), and only from an absolute `XDG_RUNTIME_DIR` that is a
  real directory owned by the user with mode `0700` or stricter, never as root; any error means not
  flashing. The notice may lag the end of a flash until the next refresh; turning the switch off
  ends the flash within one engine tick.

### Lock-screen eyes switch (GitHub #840)

`crates/gui-onboarding/src/lock_eyes_switch.rs`, spec `AI/architect_spec_lock_eyes.md` §3.4, matrix LEY5,
user-facing description `Docs/LOCKSCREEN_WIDGET.md` section 14, crate `Docs/LOCK_EYES_CRATE.md`. The
row **Animated eyes** of Settings, Lock screen has the switch, once the first feature refresh has
probed the setting. Owner ruling of 2026-12-14: this switch and
the file are the only toggles of the eyes.

- **File**: `lock-eyes.toml` next to `remote.toml` (the same rule as `soos_lock_eyes::setting_path`;
  the two must stay equal). No configuration directory shows the switch off.
- **Probe**: `probe_lock_eyes` runs with every feature refresh (never per frame) through
  `soos_lock_eyes::read_setting` (bounded, `O_NOFOLLOW | O_NONBLOCK`, owner and mode checks); it
  never writes. An invalid or insecure file (`file_refused`) shows the switch off with "The settings
  file is not valid. Turning the eyes on writes it again."
- **Switch**: `FeatureAction::SetLockEyes(bool)` (not privileged, no Polkit, no program run) runs on
  the feature worker thread through `soos_lock_eyes::set_enabled`: the density is read under
  `lock-eyes.toml.lock` (a valid one is kept, else 124), and the file is written atomically with
  mode 0600 (the GUI's `getrandom` seam names the temporary file). Turning off writes
  `enabled = false` and keeps the density. An open lock screen follows within 500 ms.
- **Root**: refused with "Run soos as your own user to change the lock-screen eyes."; nothing is
  written.
- **Relevance**: with every refresh `quickshell_on_path` looks for an executable `quickshell` in the
  absolute `PATH` entries (metadata only, at most 64 entries, no program run). Without one the row
  keeps its switch (the setting applies once quickshell is installed) and eyes that are on say
  "quickshell was not found. The eyes show only on a quickshell lock screen."
- **Texts**: title "Animated eyes"; sentence "They follow the scan. Only on a quickshell lock
  screen."; a failed write (a held lock, an insecure directory, no configuration directory) "Could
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
is enabled; `Docs/PROXIMITY_CRATE.md` "Runtime status"), the analysis tile of Live shows two rows,
each with a note under the pointer:

- **Nearby phone:** `Near`, `Not detected`, `Away`, `Not paired`, `Bluetooth is off`, `No Bluetooth
  adapter`, `Bluetooth error`, or `Pairing not valid` (red).
- **Phone needed to unlock:** `Yes, phone near` (green), `Yes, phone away`, `Yes, phone not detected`,
  `Yes, pairing not valid` (red), `Ignored: Bluetooth is off`, `Ignored: no Bluetooth adapter`,
  `Ignored: Bluetooth error`, `Ignored: no phone paired` (amber, "Your face unlocks without the
  phone."), or `No`.

Without the file (the feature is off, or the daemon is stopped) no proximity row is shown. A user
outside the socket group cannot open `/run/soos` (`0750 root:soos`) or the file (`root:soos
0640`): the read fails with `EACCES`, which the GUI treats like a missing file, so that user sees
no proximity row at all (the feature cannot be told apart from absent there; `soos-admin status`
says "permission denied"). A file that is not a valid record, a symlink or a FIFO shows
`Not known` in both rows. The module
(`proximity_status`) rereads the file at most every 2 s on the UI thread: one read of at most
257 bytes from tmpfs, `O_NOFOLLOW | O_NONBLOCK`, regular files only. The labels come from
`crates/gui-onboarding/src/proximity_status.rs`; no row ever shows the Bluetooth address, the key or a signal value. The README
capture never reads the file (`ProximityPoll::disabled`).

## 1h. Security Key Rows (GitHub #817)

While a security key unlock mode or the lock on removal is set, or the daemon publishes
`/run/soos/hwkey-status`, the analysis tile of Live shows two rows under those of the phone:

- **Security key:** `[hwkey] mode` of `/etc/soos/daemon.toml`: `Off`, `Key only`, `Key and face`,
  `Backup` (the key takes over when the camera is not available; green while a mode is set), or
  `Not known` (unreadable file, invalid TOML, a value this version does not name).
- **Lock when the key is unplugged:** the daemon's live state when it publishes one: `On, key present`
  (green), `On, no key` (red), `On, no key used yet` or `On, key not readable` (amber); otherwise the
  configured `lock_on_removal`: `Off`, or `Not known` with the reason in its note.

With both settings off and no status file, no key row is shown. The daemon writes the status file
`root:soos 0640` (the group of `/run/soos`), so the socket group reads it; a user outside that
group cannot open `/run/soos` and sees `Not known` while the lock on removal is on. The
module (`hwkey_status`)
depends on neither `soos-hwkey` nor `soos-admin-cli`: it maps the four mode names and the one-line
record to display enums and validates nothing (soos-daemon refuses a bad setting at start). It
rereads `daemon.toml` (the GUI's shared bounded reader) and the status file (at most 64 bytes,
`O_NOFOLLOW | O_NONBLOCK`, regular files only) at most every 2 s on the UI thread. No row ever
shows a key id, a credential, a filesystem UUID, a device path or a raw value of either file. The
README capture never reads them (`HwkeyPoll::disabled`). Matrix HWG1–HWG4.

## 2. Camera Error States (GitHub #155, review finding CAM-07)

Every `CameraManager` exposes `status() -> CameraStatus` (see `Docs/CAMERA_V4L_CRATE.md`). When no
analyzed frame is available, the tile of the picture shows a card (`interface::camera::card`, drawn by
`interface::feed`): a title, one or two sentences with what to do, "Try again" when it can help, and
"Details" with the exact words of `camera_status::camera_status_banner`. Each `CameraErrorKind` has a
distinct title and an actionable hint, plus the consecutive failure count and whether the source
retries automatically (`error_is_retried`: every kind except `SourceUnauthorized`, where the IPC
preview worker stops). A problem is drawn whole on the frame it arrives (GMO22). The exact words:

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
| `SourceUnavailable` | Daemon camera unavailable | Daemon has no camera frame to serve (`Verdict::Unavailable`, an empty preview after the first frame, or 5 s of empty previews before it) |
| `SourceProtocol` | Daemon preview protocol error | GUI/daemon version mismatch, stale or unstamped daemon `Response` |

`IpcCameraManager` maps each `IpcPreviewError` to the matching `Source*` kind
(`IpcPreviewError::kind`). Every preview reply goes through `ipc_camera::frame_from_preview`
(GitHub #305, #306, #314 S2):

| Reply | Before the first frame | After a frame was shown |
|---|---|---|
| Empty preview (no data, `format = 255`) | `Starting` ("Connecting to camera"), keep polling; `SourceUnavailable` after 5 s without a picture (DUI121) | frame and overlays withdrawn, not ready, `SourceUnavailable` until frames resume |
| Known format, payload length equal to the geometry (any non-empty length for MJPEG) | frame shown, `Ready` | frame shown, `Ready`, error cleared |
| Unknown format code, `255` with data, zero dimension with data, length mismatch | `SourceProtocol`, reconnect | `SourceProtocol`, reconnect |
| Greyscale (`format = 1`, how a developer build sends an infrared frame) | shown, but no liveness verdict and no match (`FaceQualityRejection::NoColour`) | same |

`soos-daemon` ends every connection after 30 s. `IpcCameraManager` then connects again at once and keeps the picture on
screen: it says a failure only when the new connection fails too. A service that hangs instead of hanging up is a
failure after 2.5 s, the time given to one answer.

A picture that arrives and has no light in it (at most one pixel in a hundred reaches
`soos_vision::ir_liveness::IR_MIN_MEAN_LUMA`, the darkest face the infrared rule accepts) and no face, for 0.3 s or more,
is said to be black, in Live and in Enrollment, as a warning: "Black picture. Check the cover and the light of the camera."

Unknown format codes used to be decoded as RGB24 and an empty preview used to leave the last
frame frozen on screen as `Ready`. The reply buffer and the published frame copies
(`LatestFrameData::rgb`, `aligned_crop`) are `Zeroizing`, and `LatestFrameData`'s `Debug`
prints only lengths (GitHub #314, CAM-NEW-6). That wiping covers only those buffers: every analysed frame is also copied by `egui::ColorImage::from_rgb` into an ordinary `Vec<Color32>` (the full frame by the analysis thread, which keeps the last one until the window takes it or lets it go, DUI123) and uploaded with `ctx.load_texture` (the full frame and the 112x112 aligned crop). These `ColorImage` buffers and the GPU textures holding face frames cannot be zeroized and are freed normally, so a swapped page of the GUI process can still contain recent face frames (residual, GitHub #552). Core dumps are closed off at start-up: `soos-gui` is not dumpable and its `RLIMIT_CORE` is zero (§3a). A daemon refusal (`Response` echoing the request nonce) is trusted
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
Interface: rows GUX1–GUX13, `crates/gui/tests/it/theme_tests.rs` and
`crates/gui/tests/it/brand_layout_tests.rs`, and rows DUI30–DUI128 (§5.5). Frame pacing and stable card ids: rows GFP1–GFP3,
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

## 5. Interface (GitHub #920)

Since ADR "[2026-12-25] New Interface of the soos App" the window has the look of [`UI_DESIGN.md`](UI_DESIGN.md): a
cascade of light behind clear glass tiles, on one grid. The movements are in [`UI_MOTION.md`](UI_MOTION.md) (section 13
for this interface, the tokens and the reduced motion rules in its other sections), the drawings in the pure crate
`soos-scene` ([`SCENE_CRATE.md`](SCENE_CRATE.md)). The rework changes what is drawn and where; the threads, the
privileged actions, the store tasks, the camera rules and the feature switches of the sections above are the same code.

### 5.1 Modules

| Module | Role |
|---|---|
| `interface` | the enum `Ask`: everything a person can ask for with the mouse or the keyboard. A page is a function of the state that draws and returns an `Ask`; it reads no file, starts no thread and submits no task |
| `interface::grid` | the grid for any window: unit, tabs, tiles of each page, place of the picture (pure) |
| `interface::stage`, `interface::glass` | the background, its repaint rate and its pause, the start-up; one glass tile |
| `interface::shell` | bar, tabs, status line, service menu, notices, message, dialog, the veil of a change of page |
| `interface::controls`, `interface::icons` | buttons, switch, segments, stepper, field, menu, chip, tag: one look, one keyboard mark and one name each; the icons as strokes |
| `interface::feed`, `interface::camera` | the picture of the camera, shared by Live and Enrollment, or the card that says why there is none |
| `interface::{live, enrollment, profiles, settings, tour}`, `interface::head`, `interface::dialogs` | the pages, the avatar tile and the questions |
| `theme` | colours, durations, easings, fonts and the egui style. Older tokens keep their value: the phone page and the lock screens are tested against this file |
| `brand` | the "SOOS" wordmark (one welded shape, view box 512 x 64; the source of every other copy, ADR 2026-12-26 "The SOOS Logo Is One Welded Shape") and the star, rasterized once per size and colour (`paint_wordmark`, `paint_star`), and `window_icon` |
| `motion` | springs, tweens, fades and the reduced-motion preference; `motion::portal` reads the one of the desktop once |
| `overlay` | box, liveness area and landmarks over the picture, from the painted frame only |
| `reveal` | the start-up: the logo, then the opening of the interface |

`app.rs` wires them: it holds the state, builds the views, draws the open page and carries out the `Ask` it returns.
Nothing else submits a task or starts an administrator prompt.

### 5.2 Bar and service

The bar holds the four tabs, the logo and, under it, the status line of the service: green when it runs, amber when it
is stopped, dotted and pale when its state was not read. A click on the logo opens the menu of the service, which
replaces the old switch of the header:

| `DaemonState` | Menu | Button |
|---|---|---|
| `Active` | "soos is active", and what the face opens: turned on, turned off, with the security key, or not used. Never "ready": lost mode, which only an administrator can read, may still refuse the face | "Pause": `PrivilegedAction::PauseDaemon` |
| `Inactive` | "soos is paused" after a pause made by this window, "soos is not running" otherwise | "Resume": `PrivilegedAction::ResumeDaemon` |
| `Unknown` | "The state of soos is not known yet." | none |
| any, administrator prompt open | "Waiting for the administrator password." | none |

The action goes through `submit_privileged` and is followed by `request_refresh()`. A success is said by a short
message at the bottom of the window; a failure stays as a notice at the top until it is closed or the same action
succeeds, and "Try again" repeats the action that was refused, also when the change of a setting ran beside it (DUI37).
While an administrator prompt is open for more than 0.4 s a dialog says so. It has no "Cancel": the app cannot close the
window of the system.

**Pause lifetime** (GitHub #550, GUI-05). `PauseDaemon` is `pkexec systemctl stop`, which lasts
until the next boot or a manual start, not until soos-gui exits. `daemon_pause::DaemonPauseGuard`
(a pure state machine on the UI thread) remembers a pause made by this session, from its
submission until `DaemonPaused(Err)` or a successful `DaemonResumed`. When the window is asked to
close while that pause is pending, or holds and the daemon is not seen running again, the close
is cancelled (`ViewportCommand::CancelClose`) and a question names what stays off (face unlock,
auto-lock, the alerts for wrong passwords, the camera view on the phone):

| Choice | Effect |
|---|---|
| Resume and close | submits exactly `PrivilegedAction::ResumeDaemon`; the window closes only after `DaemonResumed(Ok)`; a refused submission or a failed resume shows the question again with the error |
| Close and stay paused | closes with no privileged action |
| Cancel, Escape or a click outside | keeps the window open; the next close asks again |

"Running again" needs the `DaemonMonitor` to have reported the daemon not running at least once
since `DaemonPaused(Ok)` (`DaemonPauseGuard::observe_daemon`, fed every frame): the monitor still
publishes the pre-pause `Active` until its next probe, which must not release the close. If the
pause fails, or a resume from the menu succeeds, while the question is shown, nothing is left to
resume and the requested close goes ahead. A close without a pause by this session, or after the
daemon was started again (from the menu or outside the GUI), is never delayed. The guard does
not cover a GUI killed by a signal.

### 5.3 Pages

The size of every tile comes from `interface::grid` and follows the window. The guarantees of the older layout hold
(CLP4, GARP3, GUX11, GUX12): the picture keeps its least size in the smallest window with a notice, and the decoration
gets smaller, then leaves, before a function loses its place.

- **Live**: the picture with four layers over it ("Face box", "Landmarks", "Liveness area", "Aligned face"), the
  analysis of the frame on screen in rows, the score and the avatar. The score is the likeness with the profile chosen
  in "Compare with", or the liveness when this account cannot read the templates. It belongs to the face in view: it
  goes with it. One second after the last new picture the score, the values, the box and the pose are gone.
- **Enrollment**: the picture with one pipe per sample that the session holds, the account to enrol with its live
  check, the four angles, and the avatar that builds itself with the samples.
- **Profiles**: nothing is read before "Show profiles". Then the list, the details of one person with "Test live",
  "Enroll again" and "Delete", and one pipe per face on this PC.
- **Settings**: eleven sections with a search field ([`SETTINGS_CRATE.md`](SETTINGS_CRATE.md)). Every value that was
  read is shown, with what it needs. What the app can change has its control; the rest names the command.
  In "Phone", "Show the code" asks `soos-remote` for a one-time code and draws it to scan. The picture leaves with the
  dialog, on a change of page, once a phone is linked, and after five minutes (DUI125 to DUI127). Closing the dialog
  does not take the code back: it can be used once, from the tailnet, until its five minutes are over.
  Each linked phone has a row with its date, its fingerprint and where its passkey is. "Unlink" asks first, then
  removes that passkey with `soos-remote`; "Remove" ends the alerts of a device, and "Sign out" every Internet session
  (DUI129 to DUI131). "Lock screen design" chooses Curtain, Banner, Eyes or None (LKD13).
- **The drawn phone** (`interface::phone`) shows its edge at the bottom right of every page. It rises when the pointer
  stays on it, or after a click or Enter, and leaves with the pointer, on Escape, on a click elsewhere and on a change of
  page. Without a phone it holds the code; with one it says since when, has the four switches Unlock, Alerts, Live camera
  and From anywhere, and "Unlink". It makes the same changes as the rows of Settings, with the same questions. The code
  goes with it; a code whose modules would be smaller than four pixels is shown in the dialog instead (DUI132, DUI133).

Deleting and replacing a profile ask first, with the name of the person, and "Cancel" has the keyboard.

**The camera belongs to Live and Enrollment.** On the two other pages the analysis stops and no picture is asked for.
After `REST_AFTER` (2 s) the preview thread closes its connection to the service and keeps no picture, so the service
puts the camera in standby after its own `idle_timeout_secs` (10 s by default). The camera that the app opens itself
while the service is paused has the same default standby (`direct_camera_config`).

### 5.4 Start-up and motion

`crates/gui/src/reveal.rs` (`RevealDriver`, held by `SoosApp`) plays the logo of `soos-brand-reveal` up to the opening of
the star, then `soos_scene::Opening` ([`UI_MOTION.md`](UI_MOTION.md) section 13.3). The page is drawn from the first
frame on, under it, exactly as without it, so a state is never late.

- **Preference**: while the reduced-motion preference is not known yet (200 ms at most) only the plain colour of the
  start covers the window. Reduced motion never starts it. The preference "Opening animation" turns it off and "Play
  now" plays it again, unless a notice or a problem of the camera would end it at once: the row then says which.
- **Skip**: a click, a tap or any key ends it. While it plays, the driver strips key, text, pointer-button, paste, copy,
  cut and IME events before any control runs, so the press that skips never reaches the page or the first-run tour. The
  button of a pointer skip is held back until its release, `SKIP_HOLD_MAX_S` (1 s) at most.
- **Warnings**: a notice that is known ends it at once.
- **Budget**: `REVEAL_HARD_CAP_S` (12 s of visible time) ends it on a slow machine; while the window is minimised or
  covered it pauses. Once it is over there is no overlay, no texture of it and no repaint request left (BRV6).

**Reduced motion** (`MotionPrefs`), in this order: `soos --reduce-motion`; `SOOS_REDUCE_MOTION=1`
(reduce) or `=0` (full motion, overriding the desktop; any other value or more than 8 bytes is ignored);
the choice "Reduce motion" of the page Settings (`gui-preferences.json`,
[`GUI_ONBOARDING_CRATE.md`](GUI_ONBOARDING_CRATE.md) section 4);
the XDG desktop portal (`org.freedesktop.portal.Settings.ReadOne`, fallback `Read`, for
`org.freedesktop.appearance` `reduced-motion`, then `org.gnome.desktop.interface` `enable-animations`),
read once at start-up by one background thread with its own current-thread Tokio runtime and one zbus
session connection, under a 200 ms deadline (no portal, an error, an invalid value, the deadline or a
dead reader = no preference = full motion; no retry); otherwise full motion. The portal is not contacted
when the switch or the variable decides. Until the answer arrives the GUI counts motion as reduced, and
a desktop setting changed while the GUI runs applies at the next launch. With reduced motion every
helper returns its target on the first frame, `Style::animation_time` is 0, the pending star is static, the cascade
stands still and nothing requests a motion repaint.

**Repaint budget** ([`UI_MOTION.md`](UI_MOTION.md) section 13.4): the cascade is the one thing that moves at rest, at
most 20 times per second and only while the window has the focus; the pictures of the camera carry it on Live and
Enrollment; everything else asks for frames only until it has arrived (GMO6, GMO7). What opaque tiles hide of the cascade is not
painted, and the glass takes a new picture at every second step of the light (DUI122, DUI124).

### 5.5 Fonts, screen readers, tests

The default proportional family is Geist 400 and `soos-medium` Geist 500 (`crates/gui/fonts/`, 95 kB together, built by
`scripts/build_fonts.py`), with the fonts of egui behind them. Geist is drawn without its hinting program, which took 15 ms of the first
picture. Every control and every drawing has its name for assistive tools, but eframe
is built without `accesskit`, so no screen reader hears them yet.

The pages are tested without a window: `crates/gui/tests/common/page_bench.rs` draws a page, moves the pointer, types,
and reads the texts and the `Ask`. With `SOOS_PAGE_PICTURES=<folder>` it also writes what was drawn as PNG files. Matrix
rows DUI30 to DUI128.

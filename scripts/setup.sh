#!/usr/bin/env bash
# =============================================================================
# scripts/setup.sh — One-command setup of soos from a source checkout
# =============================================================================
# GitHub #372 (PR 1 of #362); ADR 2026-10-13 "One-Command Setup `scripts/setup.sh`
# and Default-On Installer Profile"; Docs/PACKAGING_AND_PROVISIONING.md §3.0.
# Packages later ship this script as /usr/bin/soos-setup.
#
# Orchestrates the existing hardened scripts, never replaces them:
#   detect      distribution (os-release parsed, never sourced), package manager,
#               init, display manager, Tailscale version, session (local seat or
#               not), camera nodes, build user and target user
#   plan        every phase with "will run", "already done" or "skipped"
#   packages    missing packages of check_build_deps.sh --print-packages
#               build|models|gui (and companion when the companion runs), through the
#               native package manager (root); every command setup runs is declared in
#               REQUIRED_TOOLS and checked before it is needed (preflight, then again
#               after the package step and after the toolchain step)
#   toolchain   scripts/install_rustup.sh when cargo is missing (build user)
#   build       cargo build --release --locked --workspace (build user, never root)
#   system      scripts/install.sh --start (root; its own journal and rollback)
#   access      soos-admin add-user <user> (root)
#   presence    --presence on|off: <sysconfdir>/soos/presence.disable (root)
#   lock widget --lock-widget on|off: <sysconfdir>/soos/lockwidget.disable (root)
#   verify      scripts/wait_daemon_ready.sh and soos-admin camera list (root)
#   enrollment  daemon stopped, soos-enroll enroll --username <user>, daemon
#               started again; from a local seat only (root)
#   pam         --pam on|off, on by default: scripts/pam_activate.sh activates the
#               family's PAM profile once the daemon is healthy and the user has a
#               face template (snapshot first, rollback on any failure; root)
#   state       <localstatedir>/lib/soos/state/setup.json, bounded, no secret (root)
#   preview     camera view, daemon side: <sysconfdir>/soos/daemon.toml [preview]
#               created only when the file is absent (root)
#   companion   phone companion as the session owner (never root): remote.toml
#               written with the owner's default-on features, remote unlock and the
#               camera view over Funnel only when asked (GitHub #480) (a remote.toml setup did
#               not write is first saved as remote.toml.bak-<UTC>), scripts/install_remote.sh,
#               user units, verification; Tailscale steps are printed, never run
#   lock screen the adapters install.sh installed (GitHub #432, PR 6 of #352):
#               swaylock-plugin, hyprlock, gnome-shell and plasmashell detected
#               read-only; gnome-extensions enable soos-lockscreen@soos as the session
#               owner from a local GNOME seat only; the swaylock-plugin, hyprlock and
#               KDE Plasma lines are printed, a user locker configuration is never edited
#
# Started as a normal user, it escalates with sudo (or doas) twice at most: once for
# the package manager, once to re-execute itself with --system-phase (sudo resets
# the environment, so everything the root half needs is passed as an argument).
# Started as root, it needs the invoking user (sudo/doas/pkexec) or --user, and
# builds as a normal user through runuser. --dry-run prints the plan, writes nothing.
#
# The phone companion (GitHub #400, PR 2 of #362; ADR 2026-10-15 "Setup User Phase:
# Phone Companion Profile With Default-On Features") runs after the root half, as the
# session owner, only when setup was started as that user. It never changes the Tailscale
# configuration. The PAM stack is read through scripts/pam_stack_probe.sh (GitHub #623) and
# edited only by scripts/pam_activate.sh in the pam phase (owner decision of 2026-12-13,
# ADR 2026-12-18 "Setup Activates the Distribution PAM Profile by Default"): the shared stack
# of the family only, never the GDM stack or another service file.
# =============================================================================

set -euo pipefail
umask 022
export LC_ALL=C

readonly SETUP_STATE_FORMAT=1
readonly MAX_STATE_BYTES=4096
readonly READY_TIMEOUT_S=30
readonly CAMERA_TIMEOUT_S=15
readonly LOGINCTL_TIMEOUT_S=5
# Bound of the read-only PAM stack probe (scripts/pam_stack_probe.sh, GitHub #623).
readonly PAM_PROBE_TIMEOUT_S=5
readonly MAX_USER_LEN=32
readonly QUERY_TIMEOUT_S=10
# Bound of every systemctl enable|disable|stop of the push sender socket
# soos-push-sender@<uid>.socket (ADR 2026-10-23): a socket unit starts no process.
readonly SENDER_UNIT_TIMEOUT_S=30
# Bound of every systemctl start|restart|stop|try-restart of soos-daemon.service
# (GitHub #437): TimeoutStartSec=60 of packaging/soos-daemon.service plus a 30 s
# margin for a graceful stop (the first half of a restart) and the job hand-off,
# so a slow but legitimate start (model verification and warm-up before READY=1)
# is never cut by the 10 s query bound. Tied to the unit by invariant SET40.
readonly UNIT_START_TIMEOUT_S=90

readonly EXIT_FAILURE=1
readonly EXIT_USAGE=2
readonly EXIT_INCOMPLETE=3
readonly EXIT_REFUSED=4
readonly EXIT_COMPANION=5
readonly EXIT_PAM=6
# Face and companion installed, but the Tailscale exposure the run planned is not verified
# (connection down, handler not configured, Funnel not answering from the Internet, or Funnel
# requested without the node attribute; spec AI/architect_spec_one_command_setup.md section 4.1,
# 6 there, renumbered because 6 is the PAM activation).
readonly EXIT_FUNNEL=8
readonly EXIT_BUILD=40
readonly EXIT_NOT_READY=70

# Phone companion (user phase).
readonly MIN_TAILSCALE_VERSION="1.102.4"
readonly MAX_REMOTE_CONFIG_BYTES=16384
readonly MAX_DAEMON_TOML_SCAN_BYTES=65536
readonly MAX_LOGIN_LEN=254
readonly MAX_HOST_LEN=253
readonly COMPANION_SETTLE_S=2
readonly REMOTE_CONFIG_MARKER="# Managed by scripts/setup.sh (soos-setup): re-running setup rewrites this file."
# The only daemon configuration soos-daemon reads (crates/daemon/src/config.rs
# DEFAULT_CONFIG_PATH; packaging/soos-daemon.service passes no --config). The camera-view
# daemon side is written, and reported done, only when <sysconfdir>/soos/daemon.toml is
# this file; with another --sysconfdir it is a printed manual step.
readonly DAEMON_READ_CONFIG="/etc/soos/daemon.toml"
# The only lock-widget kill switch the GNOME extension reads (packaging/gnome-shell/
# soos-lockscreen@soos/extension.js KILL_SWITCH_PATH; no other component reads it). The
# lock-widget step is reported done only when <sysconfdir>/soos/lockwidget.disable is this
# file; otherwise setup still records the request there but reports it "not applied" and
# prints the command for this file (GitHub #451, same rule as DAEMON_READ_CONFIG).
readonly LOCK_WIDGET_READ_FLAG="/etc/soos/lockwidget.disable"
# The only global kill switch pam_soos.so reads (crates/pam/src/config.rs DEFAULT_FLAG_DIR
# joined with "disabled"; flag_dir takes no module argument) and soos-daemon reads
# (crates/presence-core/src/lib.rs DEFAULT_KILL_SWITCH_DIR and GLOBAL_DISABLE_FLAG; main.rs
# takes no path option for it). Setup never writes it; the summary's rescue command always
# names this file, whatever --sysconfdir says (GitHub #455).
readonly KILL_SWITCH_READ_FLAG="/etc/soos/disabled"
readonly DAEMON_PREVIEW_MARKER="# Written by scripts/setup.sh (soos-setup): live camera view of the phone companion."
# The boolean keys of remote.toml, in the order setup writes them (prerequisites first).
readonly COMPANION_KEYS=(allow_funnel allow_unlock password_alerts push_notifications offline_alerts camera_view camera_view_funnel ring)
declare -A FEATURE_OPTION=([allow_funnel]=--funnel [allow_unlock]=--remote-unlock
    [password_alerts]=--password-alerts [push_notifications]=--push
    [offline_alerts]=--offline-alerts [camera_view]=--camera-view
    [camera_view_funnel]=--camera-view-funnel)
declare -A FEATURE_LABEL=([allow_funnel]="Funnel" [allow_unlock]="remote unlock"
    [password_alerts]="password alerts" [push_notifications]="push"
    [offline_alerts]="offline alerts" [camera_view]="camera view"
    [camera_view_funnel]="camera view over Funnel")
# Find my PC (GitHub #678): on like every other key, needs rp_id, which this script always
# writes beside it; not an asked key and no FEATURE_PREREQS entry.
FEATURE_OPTION[ring]=--ring
FEATURE_LABEL[ring]="ring"
readonly FEATURE_OPTION FEATURE_LABEL
readonly RING_ON_TEXT="ring: on (the phone can ring this PC with an alarm; a passkey check is asked every time)"
# soos-remote refuses a key whose prerequisite is off (exit 78).
declare -rA FEATURE_PREREQS=([push_notifications]="password_alerts"
    [offline_alerts]="push_notifications" [camera_view_funnel]="camera_view allow_funnel")
# The features setup leaves off unless asked (security review 2026-11-10, GitHub #480 SETB-01):
# unlocking the session from the phone and the live camera view from the Internet. Each is on
# only through its --<feature> on option, an explicit `true` already in remote.toml, or a yes
# to its own question in an interactive run (default no); an absent key is never turned on.
readonly ASKED_KEYS=(allow_unlock camera_view_funnel)
declare -rA FEATURE_QUESTION=(
    [allow_unlock]="Allow unlocking this PC from the phone? A passkey check (Face ID, fingerprint or screen lock) is asked every time, also from the Internet when Funnel is on. [y/N] "
    [camera_view_funnel]="Allow the live camera view of this PC from the Internet through Funnel? A passkey check is asked for every view. [y/N] ")
# Keys of soos-remote that only narrow its exposure or keep a privacy choice (GitHub #480
# RCFG-02): setup carries them over, validated by a strict grammar, when it rewrites
# remote.toml, in this order after the feature keys. allowed_hosts is always written pinned to
# the node name (rp_id must be a member of a non-empty list, so that list is the narrowest).
# The intruder alarm keys (GitHub #743 part 1c F-1) are carried too: setup never adds them and
# never turns the alarm on; `intruder_alarm = true` is written only while ring and password
# alerts resolve on (intruder_alarm_prereqs_on), soos-remote refusing it otherwise (exit 78).
readonly CARRIED_KEYS=(allowed_hosts push_previews battery_status lock_screen_programs credentials_path intruder_alarm intruder_alarm_threshold)
# Owner settings without a security effect, the push contact and the polling interval (GitHub
# #597 RCFG-02, owner decision Q3): carried the same way, after CARRIED_KEYS; setup never adds
# them. unlock_history (GitHub #921) is the choice of the owner to keep a history of locks and
# unlocks in memory: kept as it is, never turned on by setup. ALL_CARRIED_KEYS is the render order.
readonly CARRIED_SETTING_KEYS=(vapid_subject poll_interval_ms unlock_history)
# The choices of the owner that the desktop app writes (GitHub #920): kept as they are, protections
# (device_bound_actions, a lock that was turned off) included; setup never adds one. locate_funnel
# is written on only while locate and allow_funnel are, soos-remote refusing it otherwise (exit 78).
readonly CARRIED_APP_KEYS=(allow_lock allow_lock_funnel camera_view_unlocked camera_max_view_s camera_fps camera_width camera_quality locate locate_funnel device_bound_actions)
readonly ALL_CARRIED_KEYS=("${CARRIED_KEYS[@]}" "${CARRIED_SETTING_KEYS[@]}" "${CARRIED_APP_KEYS[@]}")
# The carried keys whose loss would lift a restriction of the owner or move the passkeys (GitHub
# #935): a spelling setup cannot carry stops the preflight instead of being dropped (carry_stops).
readonly KEPT_OR_STOP_KEYS=(credentials_path device_bound_actions allow_lock allow_lock_funnel camera_max_view_s)
# soos-remote bounds of the carried values (crates/remote/src/lib.rs MAX_LOCK_SCREEN_PROGRAMS,
# MAX_CREDENTIALS_PATH_LEN, MAX_VAPID_SUBJECT_LEN, MIN_POLL_INTERVAL_MS, MAX_POLL_INTERVAL_MS;
# crates/remote/src/config.rs MAX_LOCK_SCREEN_PROGRAM_LEN).
readonly MAX_CARRIED_PROGRAMS=4
readonly MAX_CARRIED_PATH_LEN=4096
readonly MAX_CARRIED_SUBJECT_LEN=256
readonly MIN_CARRIED_POLL_MS=250
readonly MAX_CARRIED_POLL_MS=10000
# A remote.toml that setup did not write is saved as <config dir>/remote.toml.bak-<UTC>
# (suffixes -1..-9 when the name exists) before setup writes its own (owner decision of
# 2026-10-23; spec AI/architect_spec_one_command_setup.md section 6).
readonly REMOTE_BACKUP_PREFIX="remote.toml.bak-"
readonly MAX_BACKUP_SUFFIX=9
# Key names (never values) reported from a user file are capped.
readonly MAX_REPORTED_KEYS=32
# Every external command setup.sh runs, with the scope in which preflight checks it (spec
# section 5.2): base (every run, before any change), family:<f> (the detected package family),
# escalate (sudo or doas, checked with the escalation), root-start (started as root), toolchain
# (after scripts/install_rustup.sh), companion (package group, after the package step; a
# missing companion tool only keeps the Tailscale steps printed), optional (never
# checked: every call site is guarded by command -v). Invariant SDP3 fails on any external
# command without an entry; package names stay in scripts/check_build_deps.sh.
declare -rA REQUIRED_TOOLS=(
    [bash]=base [env]=base [id]=base [getent]=base [cat]=base [cut]=base [head]=base
    [wc]=base [stat]=base [find]=base [cmp]=base [cksum]=base [mktemp]=base [chmod]=base
    [mv]=base [cp]=base [rm]=base [mkdir]=base [install]=base [ln]=base [rmdir]=base [readlink]=base
    [basename]=base [dirname]=base [date]=base [grep]=base [sleep]=base [sort]=base
    [systemctl]=base
    [pacman]=family:arch [apt-get]=family:debian [dpkg-query]=family:debian
    [dnf]=family:fedora [rpm]=family:fedora
    [sudo]=escalate [doas]=escalate [runuser]=root-start [cargo]=toolchain
    [jq]=companion [dig]=companion [curl]=companion
    [timeout]=optional [loginctl]=optional [gnome-extensions]=optional
    [gpasswd]=optional [deluser]=optional
)

if [[ -t 1 ]]; then
    readonly GREEN='\033[0;32m'
    readonly RED='\033[0;31m'
    readonly YELLOW='\033[1;33m'
    readonly BLUE='\033[0;34m'
    readonly NC='\033[0m'
else
    readonly GREEN=''
    readonly RED=''
    readonly YELLOW=''
    readonly BLUE=''
    readonly NC=''
fi

# Messages are printed with %s: variable content (os-release, paths) is never
# interpreted as escape sequences.
info()    { printf '%b[INFO]%b  %s\n' "${BLUE}" "${NC}" "$*"; }
success() { printf '%b[OK]%b    %s\n' "${GREEN}" "${NC}" "$*"; }
warn()    { printf '%b[WARN]%b  %s\n' "${YELLOW}" "${NC}" "$*"; }
error()   { printf '%b[ERROR]%b %s\n' "${RED}" "${NC}" "$*" >&2; }
detected() { printf '[DETECT] %s\n' "$*"; }

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WORKSPACE_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
PAM_PROBE="${SCRIPT_DIR}/pam_stack_probe.sh"
# The only script that edits the shared PAM stack (pam phase, GitHub #707).
PAM_HELPER="${SCRIPT_DIR}/pam_activate.sh"
# The USB install of the Android app (GitHub #735, owner decision of 2026-12-13).
ANDROID_HELPER="${SCRIPT_DIR}/setup_android_app.sh"
SCRIPT_PATH="${SCRIPT_DIR}/$(basename "${BASH_SOURCE[0]}")"

ASSUME_YES=false
DRY_RUN=false
TARGET_USER=""
ENROLL=true
ENROLL_OTHER_USER=false
PRESENCE=""
# --absence-lock on|off and --absence-lock-delay <s> (GitHub #811, ADR 2026-12-12 "Presence
# Absence Lock (Maximum Security Mode)", amendment of 2026-12-18): empty means "not given", the
# mode is then neither read nor changed. The delay range is soos-admin's (soos-daemon's), never
# copied here.
ABSENCE_LOCK=""
ABSENCE_LOCK_DELAY=""
# --sonar on|off (GitHub #819 PR 4, ADR 2026-12-19 "Experimental Ultrasonic Sonar Presence
# Sensing", amendment "PR 4"): the experimental sonar of the absence lock, off by default; empty
# means "not given", the mode is then neither read nor changed (except that --absence-lock off
# also turns off a sonar that soos-admin turned on, since the sonar needs the watch). Setup only
# writes the daemon side through soos-admin sonar; the user helper is never started by setup.
SONAR=""
# --eye-model on|off (GitHub #881, ADR 2026-12-19 "Eye-State Model for the Double-Blink Intent
# Signal", amendment "Setup download"): the opt-in MediaPipe eye-state model of the double blink;
# empty means "not given": the model is neither downloaded nor removed (a model setup attested is
# attested again after a reinstall replaced the deployed manifest, from the file already there).
EYE_MODEL=""
# --key-unlock <mode> and --key-plain-stick on|off (GitHub #817 PR 5, ADR 2026-12-18 "Physical
# Security Key Sandbox Drop-ins and Review Follow-ups"): empty means "not given", the settings
# are then neither read nor changed. The mode names and the plain-stick rule are soos-admin's
# (soos-daemon's), never copied here.
KEY_UNLOCK=""
KEY_PLAIN_STICK=""
LOCK_WIDGET=""
# --pam on|off (GitHub #707): empty means "not given": on, unless the state file records off.
PAM_OPT=""
SKIP_PACKAGES=false
REINSTALL=false
# --progress (GitHub #901), set by ./setup.sh: cargo's counter for its progress bar; also read by
# the escalation and the pam phase.
CARGO_PROGRESS=()
# --only-phase (GitHub #707 third slice, #707.8): one phase retried alone; allow-list in the
# parser (spec AI/architect_spec_setup_phase_model.md).
ONLY_PHASE=""
DISTRO_OVERRIDE=""
PREFIX="/usr"
SYSCONFDIR="/etc"
LOCALSTATEDIR="/var"
RUNSTATEDIR="/run"
PAM_DIR=""
ARTIFACT_DIR_ARG=""
LOCAL_SEAT_ARG=""
SYSTEM_PHASE=false
PUSH_SENDER_ARG=""
NO_REMOTE=false
TS_LOGIN=""
RP_ID=""
COMPANION_OPTS=false
declare -A FEATURE_FLAG=()
# Tailscale exposure (GitHub #362/#707 PR B; ADR 2026-12-18 "Setup Exposes the Phone Companion
# Through Tailscale"): --no-tailscale keeps every step printed, --no-tailscale-recover forbids
# the one reconnection of a stuck Funnel. The internal --tailscale-* options carry the user
# half's decisions to the root half (never the login or the node name).
NO_TAILSCALE=false
NO_TS_RECOVER=false
TS_SETUP_ARG=""
TS_SIGN_IN_ARG=""
TS_KEY_ARG=""
TS_EXPOSE_ARG=""
TS_RECOVER_ARG=""

usage() {
    cat <<EOF
Usage: $(basename "$0") [OPTIONS]

Installs soos from this checkout in one command: build dependencies, verified Rust
toolchain, release build, system install (scripts/install.sh --start), socket access
for the user, presence auto-unlock state, daemon health and camera check, and face
enrollment when run from a local seat, then activation of the distribution's PAM
profile (--pam off skips it). Re-running it is safe: finished phases are reported
as "already done". The PAM step checks first, records a snapshot of the PAM
stack, keeps the password prompt and restores the stack on any failure.

Options:
  -y, --yes                Non-interactive: do not ask for confirmation (required
                           when stdin or stdout is not a terminal)
  --dry-run                Detect the host and print the plan; change nothing
  --user <NAME>            Account to give socket access and to enroll (default:
                           the invoking user; required when started as root
                           without sudo, doas or pkexec)
  --no-enroll              Skip face enrollment (the command is printed)
  --enroll-other-user      Enroll the --user account even when it is not the user
                           of this session: that person must be in front of the
                           camera (without it, enrollment of another account is
                           skipped and the command is printed)
  --presence <on|off>      Presence auto-unlock: off creates
                           <sysconfdir>/soos/presence.disable, on removes it;
                           without it the current state is kept and reported
                           (the daemon default is on); applied only when
                           <sysconfdir> is /etc (soos-daemon reads
                           /etc/soos/presence.disable), otherwise the exact
                           command is printed and reported not applied
  --absence-lock <on|off>  Presence absence lock (maximum security mode), off by
                           default: on locks the session when the owner's face has
                           been out of the camera frame for the delay; the camera
                           and its LED stay on while the session is unlocked (CPU
                           and battery), and it can lock by mistake in poor light;
                           it watches only accounts with presence on (soos-enroll
                           presence on --username <user>). Written through
                           soos-admin absence-lock into daemon.toml, checked with
                           soos-daemon --check-config, then soos-daemon restarts;
                           without it the mode is kept as it is; applied only when
                           <sysconfdir> is /etc, otherwise the exact command is
                           printed and reported not applied
  --absence-lock-delay <s> Delay of --absence-lock on in seconds (1 to 3 digits;
                           soos-admin checks the daemon's range); without it the
                           daemon default applies
  --sonar <on|off>         Experimental ultrasonic sonar of the absence lock, off
                           by default (on needs the absence lock on): the speaker
                           plays near-ultrasonic tones (18-21 kHz) that some young
                           people and most pets can hear, so the camera may stay
                           off while someone is in front of the screen; it never
                           unlocks or locks and the camera still confirms the
                           owner at least every minute. Written through soos-admin
                           sonar into daemon.toml, checked with soos-daemon
                           --check-config, then soos-daemon restarts; setup never
                           plays a tone and never starts the user helper: it prints
                           the calibration and user unit steps to run in your
                           session; applied only when <sysconfdir> is /etc
  --eye-model <on|off>     Optional eye-state model of the double blink
                           ([presence] presence_intent = "double_blink" in
                           daemon.toml), not installed by default: on downloads
                           Google's MediaPipe Face Landmarker v2 bundle (about
                           3.8 MB) from its official HTTPS source with
                           scripts/download_models.sh --optional-only, checks the
                           pinned size and SHA-256 of models/optional_models.toml
                           (any other file is refused), installs it root-owned
                           0644 in the models directory, attests it in a managed
                           block of the deployed manifest.toml and restarts
                           soos-daemon; off removes the block and the file.
                           Without it nothing is downloaded or removed; on any
                           failure nothing is attested and the double blink stays
                           refused (presence never unlocks)
  --key-unlock <mode>      Physical security key unlock ([hwkey] mode), off by
                           default: off, key_only, key_and_face or fallback
                           (soos-admin checks the name against soos-daemon's own
                           list). Written through soos-admin key-unlock into
                           daemon.toml, checked with soos-daemon --check-config;
                           the sandbox drop-ins of packaging/hwkey are installed
                           in /etc/systemd/system/soos-daemon.service.d only
                           while their option is on and removed otherwise, then
                           systemctl daemon-reload and soos-daemon restarts.
                           Setup never asks for a PIN: it prints the soos-admin
                           key enroll commands to run. Without it the settings
                           are kept as they are; applied only when <sysconfdir>
                           is /etc, otherwise the exact commands are printed
  --key-plain-stick <on|off>
                           With --key-unlock key_and_face: a plain USB stick may
                           stand for the key, together with the face only. It
                           can always be copied (a copy is detected only after
                           the genuine stick was used again), and once plugged
                           it needs no touch and no PIN, so against your own
                           processes it is no stronger than the face alone.
                           Without it the current value is kept
  --lock-widget <on|off>   Lock-screen face-scan widget, on by default: off
                           creates <sysconfdir>/soos/lockwidget.disable (the
                           GNOME card is off for every user and setup enables
                           and prints no locker adapter), on removes it; without
                           it the current state is kept and reported; applied
                           only when <sysconfdir> is /etc (the GNOME extension
                           reads /etc/soos/lockwidget.disable), otherwise the
                           exact command is printed and reported not applied
  --pam <on|off>           Activate the distribution's PAM profile, on by default
                           (no question): after the enrollment, when the daemon
                           is healthy, the user has a face template and
                           pam_soos.so and the family's template are installed.
                           Arch: the documented system-auth edit (stock pambase
                           stack only); Debian/Ubuntu: the soos and soos-notify
                           pam-configs profiles enabled; Fedora/RHEL: the
                           custom/soos profile selected with the current
                           features (local profile only); the exact commands
                           are in scripts/pam_activate.sh. A snapshot is taken first, the result
                           is checked, and any failure restores the stack (exit
                           6). The password prompt stays; the GDM stack and
                           other service files are never touched. off skips the
                           step and is recorded: later runs keep it until --pam
                           on is given
  --skip-packages          Do not install missing packages (the command is printed)
  --reinstall              Run scripts/install.sh even when the install looks complete
  --only-phase <PHASE>     Run one phase alone on an installed soos, to retry it;
                           PHASE is enrollment, companion, lockscreen, access,
                           presence, lock-widget or pam. No package, toolchain,
                           build or system install step runs, and no phase
                           other than PHASE. enrollment: the daemon check and
                           the face enrollment only (one escalation); it also
                           takes --enroll-other-user. companion: the phone
                           companion only, as you, never as root (no
                           escalation); it also takes the phone companion
                           options, and needs the soos group, cargo, and the
                           push sender socket and camera view daemon side that
                           a full run sets up. lockscreen: the lock-screen step
                           only, as you, never as root (no escalation); it reads
                           the lock widget state the system phase recorded.
                           access, presence, lock-widget, pam: that root step
                           only (one escalation), on an installed and verified
                           system; a failure rolls back that step only.
                           presence also takes --presence, --absence-lock,
                           --sonar, --eye-model and --key-unlock, lock-widget also
                           takes --lock-widget, pam also takes --pam. Each also takes --yes,
                           --dry-run, --user, --distro and the directory
                           options, nothing else
  --distro <FAMILY>        Package family: debian, fedora or arch (default:
                           detected from os-release)
  --prefix <DIR>           Installation prefix (default: /usr)
  --sysconfdir <DIR>       Configuration directory (default: /etc)
  --localstatedir <DIR>    State directory (default: /var)
  --runstatedir <DIR>      Runtime directory (default: /run)
  --pam-dir <DIR>          PAM module directory (default: same rule as install.sh)
                           Every <DIR> is absolute and normalised by text, never
                           through a symbolic link: repeated and trailing slashes
                           and "." components are dropped (/etc/ and /etc// are
                           /etc); a ".." component is refused

Phone companion (soos-remote; set up as the session owner after the system phase,
only when setup is started as that user, never as root). Every feature below is on
by default (owner decision), with two exceptions. Remote unlock and the camera view
over Funnel stay off unless their option says on, remote.toml already sets them true,
or you answer yes to their own question in an interactive run (default no); a key
absent from remote.toml is never turned on for them. All of them can be turned off
and on later in the soos desktop app (Settings; command soos), which also turns off
the features that need them. Without the app, for example for the failed-password
alerts: --password-alerts off, or set password_alerts, push_notifications and
offline_alerts to false in remote.toml. A feature already turned off in a
setup-managed remote.toml stays off unless its option says on. A remote.toml that
setup did not write is saved as remote.toml.bak-<UTC> (mode 0600, never through a
link) and replaced by setup's own when the login and node name are known (options,
else the file itself; its explicit false values are kept, its tables, the Android
app override included, are not); without them it is left as it is:
  --no-remote              Do not set up the phone companion
  --tailscale-login <LOGIN>
                           Your Tailscale login (allowed_logins); asked
                           interactively when missing, never read from the
                           Tailscale client
  --rp-id <HOST>           This PC's Tailscale node name <pc>.<tailnet>.ts.net
                           (rp_id, the passkey domain); asked interactively when
                           missing. Without both, a --yes run skips the companion
                           and prints the steps
  --funnel <on|off>        Internet access through Tailscale Funnel (allow_funnel)
  --remote-unlock <on|off> Unlock from the phone with a passkey (allow_unlock)
  --password-alerts <on|off>
                           Failed-password alerts from the journal (password_alerts)
  --push <on|off>          Push notifications (push_notifications and the
                           soos-push-sender@<uid>.socket system service;
                           needs password alerts)
  --offline-alerts <on|off>
                           Back-online notification (offline_alerts; needs push)
  --camera-view <on|off>   Live camera view (camera_view; the daemon [preview]
                           section is created when daemon.toml is absent)
  --camera-view-funnel <on|off>
                           Camera view over Funnel (camera_view_funnel; needs the
                           camera view and Funnel)
  --ring <on|off>          Ring this PC from the phone (ring); on writes ring = true,
                           and a passkey check is asked for every ring
  --no-tailscale
                           Never change Tailscale: the serve or funnel command is
                           printed for you to run (only the version is read)
  --no-tailscale-recover   Never reconnect Tailscale (down, then up) when the
                           Funnel address closes every connection
  Tailscale (scripts/setup_exposure.sh, in the system phase): setup reads this PC's
  Tailscale name and account (they become the login and node name when no option or
  managed remote.toml gives them), installs Tailscale with the distribution's official
  method and runs the first sign-in when it is missing (Arch package; the pinned and
  fingerprint-checked repository of pkgs.tailscale.com on Debian, Ubuntu and Fedora),
  then publishes the companion socket on the tailnet (serve), or on the Internet with
  Funnel when --funnel is on (an interactive run asks first; --yes does not), checks the
  public address from outside through Tailscale's own name servers, and reconnects a
  stuck Funnel once. It never replaces another handler on HTTPS port 443. An
  interactive run from a local seat ends by showing the passkey enrollment code.
  --tailscale-setup <install|start|login>, --tailscale-sign-in <yes|no>,
  --tailscale-key <FILE>, --tailscale-expose <funnel|serve>, --tailscale-recover <yes|no>
                           Internal: the Tailscale decisions of the user half for
                           --system-phase
  --progress               Internal: for ./setup.sh: cargo reports its done/total counter,
                           root is never asked for under the progress bar, and the pam step
                           needs no face template (the soos app adds the face later)
  --system-phase           Internal: root half, run by the user half through sudo
  --artifact-dir <DIR>     Internal: release artifacts for --system-phase
  --local-seat <yes|no>    Internal: local-seat verdict of the user half for
                           --system-phase
  --push-sender on         Internal: enable soos-push-sender@<uid>.socket of
                           --user in --system-phase (decided by the user half)
  -h, --help               Display this help message and exit

Lock screen (Docs/LOCKSCREEN_WIDGET.md): install.sh installs soos-lockstatus,
soos-lock-widget, the GNOME Shell system extension soos-lockscreen@soos and the
hyprlock snippet and the KDE Plasma lock screen wallpaper org.soos.lockscreen.
After the system phase, as the session owner from a local GNOME seat, setup runs
gnome-extensions enable soos-lockscreen@soos (GNOME Shell reads a new system
extension at login: log out and back in if it is not loaded yet). For
swaylock-plugin, hyprlock and KDE Plasma it prints the exact line to add or the
setting to pick; it never edits a locker configuration.

The build always runs as a normal user (never root). Enrollment runs only from a
local seat (loginctl: Remote=no and a seat); from an SSH or remote session it is
skipped and the command to run at the PC is printed. soos-daemon owns the camera,
so setup stops it for the enrollment and starts it again on every exit path.

Exit codes:
  0   done (every phase done, already done or skipped)
  1   runtime failure (setup's own changes of this run were rolled back)
  2   usage or preflight error (nothing was changed)
  3   installed, but enrollment failed (nothing rolled back; retry command printed)
  4   system phase refused before any system change (packages, toolchain and
      build of this run are kept)
  5   installed, but the phone companion setup failed (its changes of this run
      were rolled back; the face install is kept)
  6   installed, but the PAM activation failed (the PAM stack was restored to
      its content before the step; nothing else rolled back); a failed
      enrollment of the same run keeps exit 3
  8   installed with the phone companion, but the Tailscale exposure is not
      verified (connection down, handler missing, or the Funnel address does not
      answer from the Internet); the steps are printed; codes 3, 5 and 6 win
  40  build failed (nothing installed)
  70  installed, but the daemon is not ready (nothing rolled back)
  129 hangup (HUP), 131 quit (QUIT): as 130 and 143
  130 interrupted (INT): setup's own changes of this run rolled back, daemon restarted
  143 terminated (TERM): same as 130
EOF
}

usage_error() {
    error "$*"
    usage >&2
    exit "${EXIT_USAGE}"
}

require_value() {
    if [[ $# -lt 2 || -z "$2" || "$2" == -* ]]; then
        usage_error "Option $1 requires a value"
    fi
}

# Validates a path option and prints it normalised once, lexically and without following any
# symbolic link (GitHub #455): repeated and trailing slashes collapse, `.` components are
# dropped and a `..` component is refused (resolving it by text could disagree with the
# kernel behind a link). /etc/, /etc// and //etc/./ are then /etc for every read-path
# comparison (DAEMON_READ_CONFIG, LOCK_WIDGET_READ_FLAG and the paths derived from SYSCONFDIR).
absolute_dir() {
    local opt="$1" value="$2" rest part out=""
    if [[ "${value}" != /* || "${value}" == *$'\n'* ]]; then
        usage_error "${opt} needs an absolute path: '${value}'"
    fi
    rest="${value}"
    while [[ -n "${rest}" ]]; do
        part="${rest%%/*}"
        if [[ "${rest}" == */* ]]; then
            rest="${rest#*/}"
        else
            rest=""
        fi
        case "${part}" in
            ""|.) ;;
            ..) usage_error "${opt} must not contain a '..' component: '${value}'" ;;
            *) out+="/${part}" ;;
        esac
    done
    printf '%s' "${out:-/}"
}

valid_user_name() {
    local name="$1"
    [[ ${#name} -ge 1 && ${#name} -le ${MAX_USER_LEN} ]] || return 1
    [[ "${name}" =~ ^[a-z_][a-z0-9_-]*[$]?$ ]] || return 1
    [[ "${name}" != "root" ]]
}

# A Tailscale login (the Tailscale-User-Login value): a strict subset of what soos-remote
# accepts, so it can never break out of a TOML string.
valid_login() {
    local login="$1"
    [[ ${#login} -ge 1 && ${#login} -le ${MAX_LOGIN_LEN} ]] || return 1
    [[ "${login}" =~ ^[A-Za-z0-9._%+@-]+$ ]]
}

# The full node name <node>.<tailnet>.ts.net (lowercase; at least two labels before
# .ts.net, the rule of soos-remote rp_id).
valid_rp_id() {
    local host="$1" prefix label count=0
    [[ ${#host} -ge 1 && ${#host} -le ${MAX_HOST_LEN} && "${host}" == *.ts.net ]] || return 1
    prefix="${host%.ts.net}"
    [[ -n "${prefix}" && "${prefix}" != .* && "${prefix}" != *. && "${prefix}" != *..* ]] || return 1
    local -a labels=()
    IFS=. read -r -a labels <<< "${prefix}"
    for label in "${labels[@]}"; do
        [[ "${label}" =~ ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$ ]] || return 1
        count=$((count + 1))
    done
    [[ ${count} -ge 2 ]]
}

# The remote.toml key of a feature option.
feature_of_option() {
    local key
    for key in "${COMPANION_KEYS[@]}"; do
        if [[ "${FEATURE_OPTION[${key}]}" == "$1" ]]; then
            printf '%s' "${key}"
            return 0
        fi
    done
    return 1
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        -y|--yes)
            ASSUME_YES=true
            shift
            ;;
        --dry-run)
            DRY_RUN=true
            shift
            ;;
        --user)
            require_value "$@"
            valid_user_name "$2" || usage_error "Invalid --user '$2': a local account name (not root, at most ${MAX_USER_LEN} characters)"
            TARGET_USER="$2"
            shift 2
            ;;
        --no-enroll)
            ENROLL=false
            shift
            ;;
        --enroll-other-user)
            ENROLL_OTHER_USER=true
            shift
            ;;
        --presence)
            require_value "$@"
            case "$2" in
                on|off) PRESENCE="$2" ;;
                *) usage_error "--presence takes on or off: '$2'" ;;
            esac
            shift 2
            ;;
        --absence-lock)
            require_value "$@"
            case "$2" in
                on|off) ABSENCE_LOCK="$2" ;;
                *) usage_error "--absence-lock takes on or off: '$2'" ;;
            esac
            shift 2
            ;;
        --sonar)
            require_value "$@"
            case "$2" in
                on|off) SONAR="$2" ;;
                *) usage_error "--sonar takes on or off: '$2'" ;;
            esac
            shift 2
            ;;
        --eye-model)
            require_value "$@"
            case "$2" in
                on|off) EYE_MODEL="$2" ;;
                *) usage_error "--eye-model takes on or off: '$2'" ;;
            esac
            shift 2
            ;;
        --key-unlock)
            require_value "$@"
            [[ "$2" =~ ^[a-z_]{1,32}$ ]] \
                || usage_error "--key-unlock takes a mode name (off, key_only, key_and_face or fallback; soos-admin checks it): '$2'"
            KEY_UNLOCK="$2"
            shift 2
            ;;
        --key-plain-stick)
            require_value "$@"
            case "$2" in
                on|off) KEY_PLAIN_STICK="$2" ;;
                *) usage_error "--key-plain-stick takes on or off: '$2'" ;;
            esac
            shift 2
            ;;
        --absence-lock-delay)
            require_value "$@"
            [[ "$2" =~ ^[1-9][0-9]{0,2}$ ]] \
                || usage_error "--absence-lock-delay takes a number of seconds (1 to 3 digits): '$2'"
            ABSENCE_LOCK_DELAY="$2"
            shift 2
            ;;
        --lock-widget)
            require_value "$@"
            case "$2" in
                on|off) LOCK_WIDGET="$2" ;;
                *) usage_error "--lock-widget takes on or off: '$2'" ;;
            esac
            shift 2
            ;;
        --pam)
            require_value "$@"
            case "$2" in
                on|off) PAM_OPT="$2" ;;
                *) usage_error "--pam takes on or off: '$2'" ;;
            esac
            shift 2
            ;;
        --skip-packages)
            SKIP_PACKAGES=true
            shift
            ;;
        --progress)
            CARGO_PROGRESS=(env CARGO_TERM_PROGRESS_WHEN=always CARGO_TERM_PROGRESS_WIDTH=80)
            shift
            ;;
        --reinstall)
            REINSTALL=true
            shift
            ;;
        --only-phase)
            require_value "$@"
            # The allow-list: the phases that can run alone (spec
            # AI/architect_spec_setup_phase_model.md section 1,
            # AI/architect_spec_setup_root_phase_retry.md section 1).
            case "$2" in
                enrollment|companion|lockscreen|access|presence|lock-widget|pam) ONLY_PHASE="$2" ;;
                *) usage_error "--only-phase takes enrollment, companion, lockscreen, access, presence, lock-widget or pam: '$2'" ;;
            esac
            shift 2
            ;;
        --distro)
            require_value "$@"
            case "$2" in
                debian|fedora|arch) DISTRO_OVERRIDE="$2" ;;
                *) usage_error "--distro takes debian, fedora or arch: '$2'" ;;
            esac
            shift 2
            ;;
        --prefix|--sysconfdir|--localstatedir|--runstatedir|--pam-dir|--artifact-dir)
            require_value "$@"
            value="$(absolute_dir "$1" "$2")"
            case "$1" in
                --prefix) PREFIX="${value}" ;;
                --sysconfdir) SYSCONFDIR="${value}" ;;
                --localstatedir) LOCALSTATEDIR="${value}" ;;
                --runstatedir) RUNSTATEDIR="${value}" ;;
                --pam-dir) PAM_DIR="${value}" ;;
                --artifact-dir) ARTIFACT_DIR_ARG="${value}" ;;
            esac
            shift 2
            ;;
        --local-seat)
            require_value "$@"
            case "$2" in
                yes|no) LOCAL_SEAT_ARG="$2" ;;
                *) usage_error "--local-seat takes yes or no: '$2'" ;;
            esac
            shift 2
            ;;
        --system-phase)
            SYSTEM_PHASE=true
            shift
            ;;
        --push-sender)
            require_value "$@"
            case "$2" in
                on) PUSH_SENDER_ARG="$2" ;;
                *) usage_error "--push-sender takes on: '$2'" ;;
            esac
            shift 2
            ;;
        --no-remote)
            NO_REMOTE=true
            shift
            ;;
        --no-tailscale)
            NO_TAILSCALE=true
            shift
            ;;
        --no-tailscale-recover)
            NO_TS_RECOVER=true
            shift
            ;;
        --tailscale-setup|--tailscale-sign-in|--tailscale-expose|--tailscale-recover)
            require_value "$@"
            case "$1 $2" in
                "--tailscale-setup install"|"--tailscale-setup start"|"--tailscale-setup login") TS_SETUP_ARG="$2" ;;
                "--tailscale-sign-in yes"|"--tailscale-sign-in no") TS_SIGN_IN_ARG="$2" ;;
                "--tailscale-expose funnel"|"--tailscale-expose serve") TS_EXPOSE_ARG="$2" ;;
                "--tailscale-recover yes"|"--tailscale-recover no") TS_RECOVER_ARG="$2" ;;
                *) usage_error "Invalid value for $1: '$2'" ;;
            esac
            shift 2
            ;;
        --tailscale-key)
            require_value "$@"
            [[ "$2" == /* && "/$2/" != */../* && "$2" =~ ^[A-Za-z0-9._/@+-]+$ ]] || usage_error "--tailscale-key takes an absolute path"
            TS_KEY_ARG="$2"
            shift 2
            ;;
        --tailscale-login)
            require_value "$@"
            valid_login "$2" || usage_error "Invalid --tailscale-login: letters, digits and . _ % + @ - only, at most ${MAX_LOGIN_LEN} characters"
            TS_LOGIN="$2"
            COMPANION_OPTS=true
            shift 2
            ;;
        --rp-id)
            require_value "$@"
            value="${2,,}"
            value="${value%.}"
            valid_rp_id "${value}" || usage_error "Invalid --rp-id: the full node name <pc>.<tailnet>.ts.net, without scheme or port"
            RP_ID="${value}"
            COMPANION_OPTS=true
            shift 2
            ;;
        --funnel|--remote-unlock|--password-alerts|--push|--offline-alerts|--camera-view|--camera-view-funnel|--ring)
            require_value "$@"
            case "$2" in
                on|off) ;;
                *) usage_error "$1 takes on or off: '$2'" ;;
            esac
            FEATURE_FLAG[$(feature_of_option "$1")]="$2"
            COMPANION_OPTS=true
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            usage_error "Unknown option: $1"
            ;;
    esac
done

if [[ -n "${ABSENCE_LOCK_DELAY}" && "${ABSENCE_LOCK}" != on ]]; then
    usage_error "--absence-lock-delay needs --absence-lock on"
fi
if [[ "${SONAR}" == on && "${ABSENCE_LOCK}" == off ]]; then
    usage_error "--sonar on needs the absence lock on (--absence-lock on, or already on)"
fi
if [[ -n "${KEY_PLAIN_STICK}" && -z "${KEY_UNLOCK}" ]]; then
    usage_error "--key-plain-stick needs --key-unlock"
fi

IS_ROOT=false
[[ "$(id -u)" == "0" ]] && IS_ROOT=true

# True for the root flag phases run alone (GitHub #707.8 second PR, spec
# AI/architect_spec_setup_root_phase_retry.md): access, presence and lock widget, each with a
# rollback journal of its own, and pam (GitHub #707), whose rollback is its helper's own.
phase_root_flag() {
    case "${ONLY_PHASE}" in
        access|presence|lock-widget|pam) return 0 ;;
        *) return 1 ;;
    esac
}

# True for the phases run alone that have a root half and build nothing: the enrollment and the
# root flag phases. Their root half takes no --artifact-dir.
phase_root_only() {
    [[ "${ONLY_PHASE}" == enrollment ]] || phase_root_flag
}

if [[ "${SYSTEM_PHASE}" == true ]]; then
    # --only-phase enrollment, access, presence and lock-widget build and install nothing: their
    # root half takes no --artifact-dir. The user phases have no root half (refused below).
    if [[ "${IS_ROOT}" != true || -z "${TARGET_USER}" || -z "${LOCAL_SEAT_ARG}" \
            || "${DRY_RUN}" == true \
            || ( -n "${ONLY_PHASE}" && -n "${ARTIFACT_DIR_ARG}" ) \
            || ( -z "${ONLY_PHASE}" && -z "${ARTIFACT_DIR_ARG}" ) ]]; then
        usage_error "--system-phase is internal: it runs as root with --user, --artifact-dir and --local-seat, without --dry-run"
    fi
elif [[ -n "${ARTIFACT_DIR_ARG}" || -n "${LOCAL_SEAT_ARG}" || -n "${PUSH_SENDER_ARG}" ]]; then
    usage_error "--artifact-dir, --local-seat and --push-sender are internal to --system-phase"
fi

# Feature values: the option, else an explicit value of the existing remote.toml (FILE_BOOL,
# filled by classify_remote_config or parse_user_remote_config), else the default: on (owner
# default) for every key except ASKED_KEYS, which are on only after a yes to their question in
# an interactive run (FEATURE_ANSWER) and otherwise off, so an absent key is never turned on
# (GitHub #480). A feature whose prerequisite resolves off is off too, unless its own option
# says on: then the run is refused before any change (soos-remote would refuse the file with
# exit 78).
declare -A FILE_BOOL=()
declare -A FEATURE_VALUE=()
declare -A FEATURE_NOTE=()
declare -A FEATURE_ANSWER=()
RESOLVE_CONFLICT=""

# The key is one of ASKED_KEYS.
asked_key() {
    local key
    for key in "${ASKED_KEYS[@]}"; do
        [[ "${key}" == "$1" ]] && return 0
    done
    return 1
}

# Version a.b.c of the detected Tailscale daemon is at least MIN_TAILSCALE_VERSION.
tailscale_recent_enough() {
    local have="$1" min="${MIN_TAILSCALE_VERSION}" i
    [[ "${have}" =~ ^([0-9]+)\.([0-9]+)\.([0-9]+) ]] || return 1
    local -a a=("${BASH_REMATCH[1]}" "${BASH_REMATCH[2]}" "${BASH_REMATCH[3]}")
    [[ "${min}" =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)$ ]] || return 1
    local -a b=("${BASH_REMATCH[1]}" "${BASH_REMATCH[2]}" "${BASH_REMATCH[3]}")
    for i in 0 1 2; do
        (( 10#${a[i]} > 10#${b[i]} )) && return 0
        (( 10#${a[i]} < 10#${b[i]} )) && return 1
    done
    return 0
}

# GitHub #628 (SETB-04): an installed tailscaled older than MIN_TAILSCALE_VERSION, or one whose
# version cannot be read, was not verified to strip forged identity headers, so setup does not
# turn Funnel on by default. Tailscale not installed yet is not gated (the guide asks for a
# current release), nor is the early option check that runs before detection.
tailscale_below_floor() {
    [[ -n "${TAILSCALE_VERSION:-}" && "${TAILSCALE_VERSION}" != "not installed" ]] || return 1
    ! tailscale_recent_enough "${TAILSCALE_VERSION}"
}

resolve_features() {
    local use_file="$1" key flag prereq value file_value
    FEATURE_VALUE=()
    FEATURE_NOTE=()
    RESOLVE_CONFLICT=""
    for key in "${COMPANION_KEYS[@]}"; do
        flag="${FEATURE_FLAG[${key}]:-}"
        file_value=""
        [[ "${use_file}" == true ]] && file_value="${FILE_BOOL[${key}]:-}"
        value=true
        if [[ "${flag}" == on ]]; then
            value=true
        elif [[ "${flag}" == off ]]; then
            value=false
            FEATURE_NOTE[${key}]="${FEATURE_OPTION[${key}]} off"
        elif [[ "${file_value}" == false ]]; then
            value=false
            FEATURE_NOTE[${key}]="kept off"
        elif [[ "${file_value}" == true ]]; then
            value=true
        elif asked_key "${key}"; then
            if [[ "${FEATURE_ANSWER[${key}]:-}" == on ]]; then
                value=true
                FEATURE_NOTE[${key}]="you answered yes"
            else
                value=false
                FEATURE_NOTE[${key}]="${FEATURE_OPTION[${key}]} on to turn it on"
            fi
        fi
        # GitHub #628: Funnel is off by default behind a too old or silent tailscaled; an
        # explicit --funnel on, or allow_funnel = true already in the file, still wins.
        if [[ "${key}" == allow_funnel && "${value}" == true && "${flag}" != on \
              && "${file_value}" != true ]] && tailscale_below_floor; then
            value=false
            FEATURE_NOTE[${key}]="Tailscale daemon ${TAILSCALE_VERSION} is older than ${MIN_TAILSCALE_VERSION} or unknown: upgrade it, or --funnel on to force"
        fi
        # ./setup.sh asks about the Internet: without its answer, on the command line or in the
        # file, Funnel stays off (GitHub #934).
        if [[ "${key}" == allow_funnel && ${#CARGO_PROGRESS[@]} -gt 0 && -z "${flag}${file_value}" ]]; then
            value=false
            FEATURE_NOTE[${key}]="not asked yet"
        fi
        # Upgrade (GitHub #678): a setup-managed file written before the key existed gets
        # `ring = true`; it is never silent (the summary says so).
        if [[ "${key}" == ring && "${CONFIG_STATE:-}" == managed && -z "${flag}" \
                && -z "${FILE_BOOL[ring]:-}" && "${value}" == true ]]; then
            FEATURE_NOTE[ring]="new"
        fi
        for prereq in ${FEATURE_PREREQS[${key}]:-}; do
            [[ "${FEATURE_VALUE[${prereq}]}" == true ]] && continue
            if [[ "${flag}" == on ]]; then
                RESOLVE_CONFLICT="${FEATURE_OPTION[${key}]} on needs ${FEATURE_LABEL[${prereq}]}: add ${FEATURE_OPTION[${prereq}]} on"
                return 1
            fi
            if [[ "${value}" == true ]]; then
                value=false
                FEATURE_NOTE[${key}]="needs ${FEATURE_LABEL[${prereq}]}"
            fi
        done
        FEATURE_VALUE[${key}]="${value}"
    done
}

# Interactive run only: one yes/no question (default no) for each key of ASKED_KEYS that no
# option and no explicit value of the existing file decides and whose prerequisites are on.
ask_features() {
    local use_file="$1" key prereq ready answer
    resolve_features "${use_file}" || return 0
    for key in "${ASKED_KEYS[@]}"; do
        [[ -z "${FEATURE_FLAG[${key}]:-}" ]] || continue
        [[ "${use_file}" == true && -n "${FILE_BOOL[${key}]:-}" ]] && continue
        ready=true
        for prereq in ${FEATURE_PREREQS[${key}]:-}; do
            [[ "${FEATURE_VALUE[${prereq}]}" == true ]] || ready=false
        done
        [[ "${ready}" == true ]] || continue
        answer=""
        read -r -p "${FEATURE_QUESTION[${key}]}" answer || answer=""
        case "${answer}" in
            y|Y|yes|YES|Yes) FEATURE_ANSWER[${key}]=on ;;
            *) ;;
        esac
        resolve_features "${use_file}" || return 0
    done
}

# --only-phase changes no other phase: an option that would is refused (spec
# AI/architect_spec_setup_phase_model.md section 3.2, AI/architect_spec_setup_root_phase_retry.md
# section 2). The companion options belong to the companion, --enroll-other-user to the
# enrollment, --presence, --absence-lock and --key-unlock (the daemon.toml settings that restart
# soos-daemon) to the presence phase, --lock-widget to the lock widget phase, --pam to the pam
# phase.
if [[ -n "${ONLY_PHASE}" ]]; then
    if [[ "${ENROLL}" != true || "${REINSTALL}" == true || "${SKIP_PACKAGES}" == true \
            || ( "${ONLY_PHASE}" != presence && -n "${PRESENCE}${ABSENCE_LOCK}${SONAR}${EYE_MODEL}${KEY_UNLOCK}${KEY_PLAIN_STICK}" ) \
            || ( "${ONLY_PHASE}" != lock-widget && -n "${LOCK_WIDGET}" ) \
            || ( "${ONLY_PHASE}" != pam && -n "${PAM_OPT}" ) \
            || "${NO_REMOTE}" == true \
            || ( "${ONLY_PHASE}" != companion && "${COMPANION_OPTS}" == true ) \
            || ( "${ONLY_PHASE}" != enrollment && "${ENROLL_OTHER_USER}" == true ) \
            || -n "${PUSH_SENDER_ARG}" || -n "${ARTIFACT_DIR_ARG}" ]]; then
        case "${ONLY_PHASE}" in
            enrollment) usage_error "--only-phase ${ONLY_PHASE} only takes --yes, --dry-run, --user, --enroll-other-user, --distro and the directory options" ;;
            companion) usage_error "--only-phase ${ONLY_PHASE} only takes --yes, --dry-run, --user, --distro, the directory options and the phone companion options" ;;
            presence) usage_error "--only-phase ${ONLY_PHASE} only takes --yes, --dry-run, --user, --presence, --absence-lock, --absence-lock-delay, --sonar, --eye-model, --key-unlock, --key-plain-stick, --distro and the directory options" ;;
            lock-widget) usage_error "--only-phase ${ONLY_PHASE} only takes --yes, --dry-run, --user, --lock-widget, --distro and the directory options" ;;
            pam) usage_error "--only-phase ${ONLY_PHASE} only takes --yes, --dry-run, --user, --pam, --distro and the directory options" ;;
            *) usage_error "--only-phase ${ONLY_PHASE} only takes --yes, --dry-run, --user, --distro and the directory options" ;;
        esac
    fi
    # The user phases run as the session owner and have no root half.
    if ! phase_root_only && [[ "${IS_ROOT}" == true || "${SYSTEM_PHASE}" == true ]]; then
        usage_error "--only-phase ${ONLY_PHASE} runs as the session owner, never as root: run it as that user, without sudo"
    fi
fi

# True when this run builds with cargo as the build user: a full run, or --only-phase companion
# (scripts/install_remote.sh builds soos-remote). The build-side preflight runs exactly then.
phase_builds() {
    [[ -z "${ONLY_PHASE}" || "${ONLY_PHASE}" == companion ]]
}

# True when this run has a root half: a full run, --only-phase enrollment, or a root flag phase.
phase_escalates() {
    [[ -z "${ONLY_PHASE}" ]] || phase_root_only
}

# The Tailscale decisions are internal to the root half of a full run.
if [[ -n "${TS_SETUP_ARG}${TS_SIGN_IN_ARG}${TS_KEY_ARG}${TS_EXPOSE_ARG}${TS_RECOVER_ARG}" ]] \
        && [[ "${SYSTEM_PHASE}" != true || -n "${ONLY_PHASE}" ]]; then
    usage_error "--tailscale-setup, --tailscale-sign-in, --tailscale-key, --tailscale-expose and --tailscale-recover are internal to --system-phase"
fi
if [[ "${SYSTEM_PHASE}" == true ]]; then
    # The root half only receives the daemon side of the camera view.
    if [[ "${NO_REMOTE}" == true || -n "${TS_LOGIN}" || -n "${RP_ID}" ]]; then
        usage_error "--system-phase only takes --camera-view of the companion options"
    fi
    for key in "${!FEATURE_FLAG[@]}"; do
        [[ "${key}" == camera_view ]] || usage_error "--system-phase only takes --camera-view of the companion options"
    done
elif [[ "${NO_REMOTE}" == true && "${COMPANION_OPTS}" == true ]]; then
    usage_error "--no-remote cannot be combined with phone companion options"
elif ! resolve_features false; then
    usage_error "${RESOLVE_CONFLICT}"
fi

# Paths derived from the options (the same layout as scripts/install.sh).
PRESENCE_FLAG="${SYSCONFDIR}/soos/presence.disable"
# The only presence kill switch soos-daemon reads (crates/presence-core/src/lib.rs
# DEFAULT_KILL_SWITCH_DIR and PRESENCE_DISABLE_FLAG; main.rs takes no path option for it),
# also the file soos-gui reads and toggles (crates/gui-onboarding/src/feature_control.rs SOOS_ETC_DIR).
# The presence step is reported done only when PRESENCE_FLAG is this file; otherwise setup
# still records the request in PRESENCE_FLAG but reports it "not applied" and prints the
# command for this file (GitHub #453, same rule as DAEMON_READ_CONFIG).
readonly PRESENCE_READ_FLAG="/etc/soos/presence.disable"
# Lock-screen adapters (GitHub #432, PR 6 of #352): the paths scripts/install.sh writes.
LOCK_WIDGET_FLAG="${SYSCONFDIR}/soos/lockwidget.disable"
readonly GNOME_EXTENSION_UUID="soos-lockscreen@soos"
readonly GNOME_EXTENSION_FILES=(metadata.json extension.js stylesheet.css)
GNOME_EXT_SRC="${WORKSPACE_ROOT}/packaging/gnome-shell/${GNOME_EXTENSION_UUID}"
GNOME_EXT_DIR="${PREFIX}/share/gnome-shell/extensions/${GNOME_EXTENSION_UUID}"
HYPRLOCK_SNIPPET_SRC="${WORKSPACE_ROOT}/packaging/lockscreen/hyprlock-soos.conf"
HYPRLOCK_SNIPPET="${PREFIX}/share/soos/lockscreen/hyprlock-soos.conf"
# KDE Plasma 6 lock screen wallpaper (GitHub #352 item 5; Docs/LOCKSCREEN_WIDGET.md section 15).
readonly KDE_WALLPAPER_ID="org.soos.lockscreen"
readonly KDE_WALLPAPER_FILES=(metadata.json contents/ui/main.qml contents/ui/SoosCard.qml contents/ui/SoosFeed.qml contents/ui/once.js)
KDE_WALLPAPER_SRC="${WORKSPACE_ROOT}/packaging/kde/${KDE_WALLPAPER_ID}"
KDE_WALLPAPER_DIR="${PREFIX}/share/plasma/wallpapers/${KDE_WALLPAPER_ID}"
LOCK_EYES_SRC="${WORKSPACE_ROOT}/packaging/quickshell/SoosLockEyes"
LOCK_EYES_DIR="${PREFIX}/share/soos/quickshell/SoosLockEyes"
LOCK_DESIGNS_SRC="${WORKSPACE_ROOT}/packaging/quickshell/SoosLockDesigns"
LOCK_DESIGNS_DIR="${PREFIX}/share/soos/quickshell/SoosLockDesigns"
LOCK_WIDGET_BIN="${PREFIX}/bin/soos-lock-widget"
KILL_SWITCH="${SYSCONFDIR}/soos/disabled"
STATE_DIR="${LOCALSTATEDIR}/lib/soos/state"
STATE_FILE="${STATE_DIR}/setup.json"
SOOS_STATE_ROOT="${LOCALSTATEDIR}/lib/soos"
BIOMETRICS_DIR="${SOOS_STATE_ROOT}/biometrics"
MODELS_DIR="${SOOS_STATE_ROOT}/models"
MASTER_KEY="${SOOS_STATE_ROOT}/master.key"
ADMIN_BIN="${PREFIX}/bin/soos-admin"
DAEMON_BIN="${PREFIX}/libexec/soos/soos-daemon"
ENROLL_BIN="${PREFIX}/bin/soos-enroll"
UNIT="soos-daemon.service"

# Runs a command bounded by coreutils timeout when it is available.
run_bounded() {
    local secs="$1"
    shift
    if command -v timeout >/dev/null 2>&1; then
        timeout --kill-after=2 "${secs}" "$@"
    else
        "$@"
    fi
}

unit_query() {
    command -v systemctl >/dev/null 2>&1 || return 1
    run_bounded "${QUERY_TIMEOUT_S}" systemctl "$1" --quiet "${UNIT}" 2>/dev/null
}

# Read-only query of a system unit other than the daemon (no root needed).
system_unit_query() {
    command -v systemctl >/dev/null 2>&1 || return 1
    run_bounded "${QUERY_TIMEOUT_S}" systemctl "$1" --quiet "$2" 2>/dev/null
}

# =============================================================================
# Detection (read-only)
# =============================================================================
PREFLIGHT_ERRORS=0
preflight_fail() {
    error "$*"
    PREFLIGHT_ERRORS=$((PREFLIGHT_ERRORS + 1))
}

# The REQUIRED_TOOLS keys of one scope, sorted (stable messages).
tools_of_scope() {
    local scope="$1" tool
    for tool in "${!REQUIRED_TOOLS[@]}"; do
        [[ "${REQUIRED_TOOLS[${tool}]}" == "${scope}" ]] && printf '%s\n' "${tool}"
    done | sort
}

# Preflight of a scope checked before any change (base, family:<f>): read-only, command -v only.
check_scope_tools() {
    local scope="$1" tool
    local -a tools=()
    mapfile -t tools < <(tools_of_scope "${scope}")
    for tool in "${tools[@]}"; do
        if ! command -v "${tool}" >/dev/null 2>&1; then
            preflight_fail "Required command not found: ${tool} (needed by setup, scope ${scope}); install it and re-run setup."
        fi
    done
}

# The packages of each requested group (filled by detect_packages).
declare -A GROUP_PACKAGES=()
REQUESTED_GROUPS=()

# After the package step, before the build: every tool of a requested package group must now
# resolve (spec section 5.2). A missing tool of the companion group only keeps the Tailscale
# steps printed (R1-3); any other group fails the run before anything is built (exit 1; the
# packages installed by this run are kept).
check_group_tools() {
    local group tool failed=false
    local -a tools=()
    for group in "${REQUESTED_GROUPS[@]}"; do
        mapfile -t tools < <(tools_of_scope "${group}")
        for tool in "${tools[@]}"; do
            command -v "${tool}" >/dev/null 2>&1 && continue
            if [[ "${group}" == companion ]]; then
                printf '[SKIP] preflight: %s (package group companion) not found after the package step; the Tailscale steps stay printed only\n' "${tool}"
            else
                printf '[FAIL] preflight: %s (package group %s) not found after installing %s\n' \
                    "${tool}" "${group}" "${GROUP_PACKAGES[${group}]:-the group}"
                failed=true
            fi
        done
    done
    [[ "${failed}" == false ]]
}

# Strips quotes and every non-printable character; bounds the length.
clean_value() {
    local v="$1"
    v="${v//[\"\']/}"
    v="${v//[^[:print:]]/}"
    printf '%s' "${v:0:80}"
}

OS_ID=""
OS_ID_LIKE=""
OS_PRETTY=""
OS_CODENAME=""
# os-release is parsed line by line, never sourced or evaluated.
parse_os_release() {
    local file="$1" line
    while IFS= read -r line || [[ -n "${line}" ]]; do
        case "${line}" in
            ID=*) OS_ID="$(clean_value "${line#ID=}")" ;;
            ID_LIKE=*) OS_ID_LIKE="$(clean_value "${line#ID_LIKE=}")" ;;
            PRETTY_NAME=*) OS_PRETTY="$(clean_value "${line#PRETTY_NAME=}")" ;;
            VERSION_CODENAME=*) OS_CODENAME="$(clean_value "${line#VERSION_CODENAME=}")" ;;
        esac
    done < "${file}"
}

# Package family of an os-release token (same table as check_build_deps.sh).
family_of_token() {
    case "$1" in
        debian|ubuntu|linuxmint|pop) echo debian ;;
        fedora|rhel|centos|rocky|almalinux) echo fedora ;;
        arch|archlinux|manjaro|endeavouros) echo arch ;;
        *) return 1 ;;
    esac
}

FAMILY=""
detect_family() {
    local file="" candidate token
    for candidate in "${SYSCONFDIR}/os-release" "/usr/lib/os-release"; do
        if [[ -f "${candidate}" ]]; then
            file="${candidate}"
            break
        fi
    done
    if [[ -n "${file}" ]]; then
        parse_os_release "${file}"
    fi
    if [[ -n "${DISTRO_OVERRIDE}" ]]; then
        FAMILY="${DISTRO_OVERRIDE}"
        return 0
    fi
    # read -a splits on blanks only: no pathname expansion.
    local -a tokens=()
    read -r -a tokens <<< "${OS_ID} ${OS_ID_LIKE}"
    for token in "${tokens[@]}"; do
        if FAMILY="$(family_of_token "${token}")"; then
            return 0
        fi
    done
    FAMILY=""
}

PKG_MANAGER=""
PKG_INSTALL_CMD=()
PKG_REFRESH_CMD=()
PKG_REFRESH_HINT=""
set_package_manager() {
    case "${FAMILY}" in
        debian)
            PKG_MANAGER="apt-get"
            # apt waits for another package run (a new Ubuntu updates itself at start-up).
            PKG_INSTALL_CMD=(env DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends -oDPkg::Lock::Timeout=600)
            PKG_REFRESH_CMD=(env DEBIAN_FRONTEND=noninteractive apt-get update -oDPkg::Lock::Timeout=600)
            PKG_REFRESH_HINT="sudo apt-get update"
            ;;
        fedora)
            PKG_MANAGER="dnf"
            PKG_INSTALL_CMD=(dnf install -y)
            PKG_REFRESH_CMD=(dnf makecache --refresh)
            PKG_REFRESH_HINT="sudo dnf makecache"
            ;;
        arch)
            PKG_MANAGER="pacman"
            PKG_INSTALL_CMD=(pacman -S --needed --noconfirm)
            PKG_REFRESH_HINT="sudo pacman --sync --refresh --sysupgrade"
            ;;
    esac
}

# shellcheck disable=SC2016 # ${db:Status-Status} is a dpkg-query field, not a shell expansion.
package_installed() {
    local pkg="$1"
    case "${FAMILY}" in
        debian) [[ "$(dpkg-query -W -f='${db:Status-Status}' "${pkg}" 2>/dev/null)" == "installed" ]] ;;
        fedora) rpm -q --quiet "${pkg}" >/dev/null 2>&1 ;;
        arch) pacman -Q "${pkg}" >/dev/null 2>&1 ;;
        *) return 1 ;;
    esac
}

MISSING_PACKAGES=()
declare -A PACKAGE_SEEN=()
# Queries the packages of the given groups (deduplicated across calls); the query tool of the
# family is a family:<f> entry of REQUIRED_TOOLS, checked by check_scope_tools.
detect_packages() {
    local group list pkg query_tool
    case "${FAMILY}" in
        debian) query_tool="dpkg-query" ;;
        fedora) query_tool="rpm" ;;
        arch) query_tool="pacman" ;;
        *) return 0 ;;
    esac
    command -v "${query_tool}" >/dev/null 2>&1 || return 0
    local -a pkgs=()
    for group in "$@"; do
        if ! list="$(bash "${SCRIPT_DIR}/check_build_deps.sh" --distro "${FAMILY}" --print-packages "${group}")"; then
            preflight_fail "scripts/check_build_deps.sh could not list the ${group} packages for ${FAMILY}"
            return 0
        fi
        REQUESTED_GROUPS+=("${group}")
        GROUP_PACKAGES[${group}]="${list}"
        read -r -a pkgs <<< "${list}"
        for pkg in "${pkgs[@]}"; do
            [[ -n "${PACKAGE_SEEN[${pkg}]:-}" ]] && continue
            PACKAGE_SEEN[${pkg}]=1
            package_installed "${pkg}" || MISSING_PACKAGES+=("${pkg}")
        done
    done
}

# Classifies one logind session id: 0 local (Remote=no and a seat), 1 positively not
# local (logind answered Remote=yes, or no seat), 2 unknown (invalid id or the query
# failed, e.g. a terminal that is not a logind session).
session_is_local() {
    local session="$1" out="" line remote="" seat=""
    [[ "${session}" =~ ^[A-Za-z0-9]{1,32}$ ]] || return 2
    out="$(run_bounded "${LOGINCTL_TIMEOUT_S}" loginctl show-session "${session}" \
        --property=Remote --property=Seat 2>/dev/null)" || return 2
    while IFS= read -r line; do
        case "${line}" in
            Remote=*) remote="${line#Remote=}" ;;
            Seat=*) seat="${line#Seat=}" ;;
        esac
    done <<< "${out}"
    [[ -n "${remote}" ]] || return 2
    [[ "${remote}" == "no" && "${seat}" =~ ^[A-Za-z0-9_-]{1,64}$ ]] || return 1
    return 0
}

# Local-seat verdict (fail safe: any doubt means "not local"). The user half may
# fall back to the operator's own graphical session (`id -un`, never the --user
# target's) ONLY when logind does not know the shell's own session (a terminal
# started by the user service manager) AND the run is attended (a terminal on
# stdin, so soos-enroll asks [y/N] before it saves a face). An unattended run
# (--yes without a terminal) never borrows the desk session: it prints the
# enrollment command instead (GitHub #624). A positive answer (Remote=yes, or no
# seat; e.g. an operator over SSH running `su - alice` while Alice sits at the
# desk) is final: remote. A root start never falls back (a root shell over SSH
# must not borrow the desk session).
LOCAL_SEAT=false
SEAT_NOTE=""
detect_local_seat() {
    local allow_display="$1" session="self" display="" line operator=""
    LOCAL_SEAT=false
    SEAT_NOTE=""
    if [[ -n "${SSH_CONNECTION:-}" || -n "${SSH_CLIENT:-}" || -n "${SSH_TTY:-}" ]]; then
        return 0
    fi
    command -v loginctl >/dev/null 2>&1 || return 0
    [[ -n "${XDG_SESSION_ID:-}" ]] && session="${XDG_SESSION_ID}"
    local verdict=0
    session_is_local "${session}" || verdict=$?
    if [[ "${verdict}" -eq 0 ]]; then
        LOCAL_SEAT=true
        return 0
    fi
    # Positively remote or seatless: final. Only an unknown own session may fall back.
    [[ "${verdict}" -eq 2 && "${allow_display}" == true ]] || return 0
    if [[ ! -t 0 ]]; then
        SEAT_NOTE="own session unknown to logind; an unattended run never borrows the desk session"
        return 0
    fi
    operator="$(id -un 2>/dev/null)" || return 0
    valid_user_name "${operator}" || return 0
    line="$(run_bounded "${LOGINCTL_TIMEOUT_S}" loginctl show-user "${operator}" \
        --property=Display 2>/dev/null)" || return 0
    display="${line#Display=}"
    if [[ -n "${display}" ]] && session_is_local "${display}"; then
        LOCAL_SEAT=true
    fi
    return 0
}

camera_node_count() {
    local n=0 node
    for node in /dev/video*; do
        if [[ -c "${node}" ]]; then
            n=$((n + 1))
        fi
    done
    printf '%s' "${n}"
}

display_manager() {
    local link="${SYSCONFDIR}/systemd/system/display-manager.service" target name
    if [[ -L "${link}" ]]; then
        target="$(readlink -- "${link}")" || target=""
        name="$(clean_value "$(basename -- "${target}" .service)")"
        printf '%s' "${name:-unknown}"
    else
        printf 'none'
    fi
}

tailscale_version() {
    local out="" line daemon="" first=""
    if ! command -v tailscale >/dev/null 2>&1; then
        printf 'not installed'
        return 0
    fi
    # Read-only: `tailscale version` is the only Tailscale command setup ever runs. The
    # `--daemon` form also reports the running tailscaled, which is what strips the forged
    # identity headers (GitHub #630): its version is the one compared with the floor. The
    # whole (short) output is read: an early-closing pipe reader would turn a SIGPIPE into a
    # lost version under pipefail.
    out="$(run_bounded "${QUERY_TIMEOUT_S}" tailscale version --daemon 2>/dev/null)" || out=""
    while IFS= read -r line; do
        [[ -z "${first}" ]] && first="${line}"
        case "${line}" in
            Daemon:*)
                daemon="${line#Daemon:}"
                daemon="${daemon#"${daemon%%[![:space:]]*}"}"
                daemon="$(clean_value "${daemon}")"
                ;;
        esac
    done <<< "${out}"
    if [[ -n "${daemon}" ]]; then
        printf '%s' "${daemon}"
    elif [[ -n "${first}" && "${first}" != Client:* ]]; then
        # A bare version line: a client that prints no Client/Daemon split.
        printf '%s' "$(clean_value "${first}")"
    else
        # The daemon did not answer: its version is unknown (the guide warns).
        printf 'unknown'
    fi
}

# The user who invoked a root shell through sudo, doas or pkexec (same rule as
# scripts/install.sh, GitHub #308), or nothing.
invoking_user() {
    local name=""
    if [[ -n "${SUDO_USER:-}" ]]; then
        name="${SUDO_USER}"
    elif [[ -n "${DOAS_USER:-}" ]]; then
        name="${DOAS_USER}"
    elif [[ -n "${PKEXEC_UID:-}" && "${PKEXEC_UID}" =~ ^[0-9]+$ ]]; then
        name="$(run_bounded "${QUERY_TIMEOUT_S}" getent passwd "${PKEXEC_UID}" | cut -d: -f1)" || name=""
    fi
    [[ "${name}" == "root" ]] && name=""
    printf '%s' "${name}"
}

# Prints "<uid>:<home>" of an account, or fails.
account_info() {
    local name="$1" entry uid home
    entry="$(run_bounded "${QUERY_TIMEOUT_S}" getent passwd "${name}" 2>/dev/null)" || return 1
    uid="$(id -u -- "${name}" 2>/dev/null)" || return 1
    home="$(printf '%s' "${entry}" | cut -d: -f6)"
    [[ "${uid}" =~ ^[0-9]+$ && "${home}" == /* ]] || return 1
    printf '%s:%s' "${uid}" "${home}"
}

TARGET_UID=""
resolve_target_user() {
    if [[ -z "${TARGET_USER}" ]]; then
        if [[ "${IS_ROOT}" == true ]]; then
            TARGET_USER="$(invoking_user)"
            if [[ -z "${TARGET_USER}" ]]; then
                preflight_fail "Started as root without an invoking user (no SUDO_USER, DOAS_USER or PKEXEC_UID): pass --user <name>, or run setup as that user."
                return 0
            fi
        else
            TARGET_USER="$(id -un)"
        fi
        if ! valid_user_name "${TARGET_USER}"; then
            preflight_fail "The target account '${TARGET_USER}' is not a valid non-root account name: pass --user <name>."
            TARGET_USER=""
            return 0
        fi
    fi
    local info=""
    if ! info="$(account_info "${TARGET_USER}")"; then
        preflight_fail "Unknown account: ${TARGET_USER}"
        return 0
    fi
    TARGET_UID="${info%%:*}"
    if [[ "${TARGET_UID}" == "0" ]]; then
        preflight_fail "The target account must not be root (uid 0): ${TARGET_USER}"
        TARGET_UID=""
    fi
}

# Build user: the current user when not root; when root, the invoking user, else the
# owner of the checkout. Never root.
BUILD_USER=""
BUILD_UID=""
BUILD_HOME=""
resolve_build_user() {
    local info=""
    # --only-phase enrollment, lockscreen and the root flag phases build nothing: no build user
    # is needed or checked.
    phase_builds || return 0
    if [[ "${IS_ROOT}" != true ]]; then
        BUILD_USER="$(id -un)"
    else
        BUILD_USER="$(invoking_user)"
        if [[ -z "${BUILD_USER}" ]]; then
            BUILD_USER="$(stat -c '%U' -- "${WORKSPACE_ROOT}" 2>/dev/null)" || BUILD_USER=""
        fi
        if ! command -v runuser >/dev/null 2>&1; then
            preflight_fail "runuser is required to build as a normal user when setup runs as root."
        fi
    fi
    if [[ -z "${BUILD_USER}" || "${BUILD_USER}" == "root" ]] || ! info="$(account_info "${BUILD_USER}")"; then
        preflight_fail "No normal account to build with (the build never runs as root): run setup as the checkout owner, or through sudo from that account."
        BUILD_USER=""
        return 0
    fi
    BUILD_UID="${info%%:*}"
    BUILD_HOME="${info#*:}"
    if [[ "${BUILD_UID}" == "0" ]]; then
        preflight_fail "The build never runs as root."
        BUILD_USER=""
    fi
}

# The cargo target directory as cargo sees it from the checkout (same rule as
# scripts/install.sh resolve_cargo_target_dir, GitHub #331).
resolve_target_dir() {
    local dir="${CARGO_TARGET_DIR:-}"
    if [[ -z "${dir}" ]]; then
        printf '%s' "${WORKSPACE_ROOT}/target"
    elif [[ "${dir}" == /* ]]; then
        printf '%s' "${dir}"
    else
        printf '%s' "${WORKSPACE_ROOT}/${dir}"
    fi
}

# Read-only (same rule as install.sh check_build_target_dir): every entry of the
# target directory must belong to the build user, or cargo fails late.
check_target_dir_owner() {
    local hit=""
    phase_builds || return 0
    [[ -n "${BUILD_UID}" && -d "${TARGET_DIR}" ]] || return 0
    local q_target
    q_target="$(printf '%q' "${TARGET_DIR}")"
    hit="$(find -H "${TARGET_DIR}" ! -uid "${BUILD_UID}" -print -quit 2>/dev/null)" || hit=""
    if [[ -n "${hit}" ]]; then
        preflight_fail "The cargo target directory ${q_target} holds files not owned by the build user '${BUILD_USER}' (first: $(printf '%q' "${hit}")). Fix it with: sudo chown -R ${BUILD_USER}: ${q_target}"
        return 0
    fi
    hit="$(find -H "${TARGET_DIR}" \( \( -type d ! -perm -u+rwx \) -o \( ! -type d ! -type l ! -perm -u+rw \) \) -print -quit 2>/dev/null)" || hit=""
    if [[ -n "${hit}" ]]; then
        preflight_fail "The cargo target directory ${q_target} holds an entry the build user '${BUILD_USER}' cannot read or write (first: $(printf '%q' "${hit}")). Fix it with: chmod -R u+rwX ${q_target}"
    fi
}

# Read-only (GitHub #621): cargo loads .cargo/config and .cargo/config.toml from the
# checkout and from every parent directory, then from CARGO_HOME (the build user's ~/.cargo),
# so a file planted above the checkout could set build.rustc-wrapper, a linker, rustflags or
# [env] for the build that root installs. Any such file is refused. The build user's own
# ~/.cargo configuration is allowed, wherever the checkout is, only while the directory and the
# file belong to the build user or root and are not group- or other-writable.
check_cargo_config_ancestors() {
    local dir name file cargo_dir own_home="" owned
    # --only-phase enrollment, lockscreen and the root flag phases run no cargo.
    phase_builds || return 0
    # Cargo walks up from its physical working directory (getcwd), so the physical paths of
    # the checkout and of ~/.cargo are the ones compared.
    dir="$(cd -P -- "${WORKSPACE_ROOT}" && pwd -P)" || dir="${WORKSPACE_ROOT}"
    if [[ -n "${BUILD_HOME}" && -n "${BUILD_UID}" && -d "${BUILD_HOME%/}/.cargo" ]]; then
        own_home="$(cd -P -- "${BUILD_HOME%/}/.cargo" && pwd -P)" || own_home=""
    fi
    if [[ -n "${own_home}" ]]; then
        for name in config config.toml; do
            file="${own_home}/${name}"
            [[ -e "${file}" || -L "${file}" ]] || continue
            # Both the directory and the file must match (two lines printed).
            owned="$(find -H "${own_home}" "${file}" -maxdepth 0 \( -uid "${BUILD_UID}" -o -uid 0 \) ! -perm /022 -print 2>/dev/null)" || owned=""
            if [[ -L "${file}" || "${owned}" != *$'\n'* ]]; then
                preflight_fail "The cargo configuration file $(printf '%q' "${file}") of the build user '${BUILD_USER}' is a symbolic link, is not owned by that user or root, or is group- or other-writable; cargo would load it for the build. Fix its owner and mode (chmod go-w) or remove it."
            fi
        done
    fi
    while :; do
        cargo_dir="${dir%/}/.cargo"
        if [[ -z "${own_home}" || "${cargo_dir}" != "${own_home}" ]]; then
            for name in config config.toml; do
                file="${cargo_dir}/${name}"
                [[ -e "${file}" || -L "${file}" ]] || continue
                preflight_fail "The cargo configuration file $(printf '%q' "${file}") would be loaded by the build (cargo reads .cargo/config* of the checkout and of every parent directory). Move the checkout or remove that file; setup never builds under a foreign cargo configuration."
            done
        fi
        [[ "${dir}" == "/" || -z "${dir}" ]] && break
        dir="${dir%/*}"
        [[ -n "${dir}" ]] || dir="/"
    done
}

# PAM module directory with the rule of scripts/install.sh (live install).
resolve_pam_dir() {
    local candidate
    if [[ -n "${PAM_DIR}" ]]; then
        return 0
    fi
    for candidate in /lib/x86_64-linux-gnu/security /lib/aarch64-linux-gnu/security \
            /usr/lib64/security /lib64/security /usr/lib/security /lib/security; do
        if [[ -d "${candidate}" ]]; then
            PAM_DIR="${candidate}"
            return 0
        fi
    done
    if [[ -d /usr/lib64 ]]; then
        PAM_DIR="/usr/lib64/security"
    else
        PAM_DIR="/lib/security"
    fi
}

# The PAM template install.sh writes for the family is in place.
pam_template_present() {
    local file
    case "${FAMILY}" in
        arch)
            cmp -s -- "${WORKSPACE_ROOT}/packaging/pam/arch/system-auth.snippet" \
                "${PREFIX}/share/soos/pam/system-auth.snippet"
            ;;
        fedora)
            for file in "${WORKSPACE_ROOT}/packaging/pam/fedora/soos/"*; do
                [[ -f "${file}" ]] || continue
                cmp -s -- "${file}" "${SYSCONFDIR}/authselect/custom/soos/$(basename -- "${file}")" || return 1
            done
            ;;
        debian)
            cmp -s -- "${WORKSPACE_ROOT}/packaging/pam/debian/soos" /usr/share/pam-configs/soos \
                && cmp -s -- "${WORKSPACE_ROOT}/packaging/pam/debian/soos-notify" /usr/share/pam-configs/soos-notify
            ;;
        *) return 1 ;;
    esac
}

# Read-only PAM stack probe (GitHub #623, review finding SETAB-03): scripts/pam_stack_probe.sh
# parses, never runs, the family's shared auth stack and the GDM service file below
# --sysconfdir, bounded in time here and in bytes there. PAM_STACK_STATUS: active (a face rule
# of pam_soos.so is in PAM_STACK_FILE, a shared stack file), gdm-active (the only face rule is
# in PAM_STACK_FILE, the GDM service file that the soos-admin gdm subcommand edits),
# notify-only (only the password-failure notification rule), unreadable (no verdict), inactive,
# or unchecked (no family, the probe is missing or failed, or its answer is not one line of the
# documented grammar). Setup never edits the PAM stack.
PAM_STACK_STATUS="unchecked"
PAM_STACK_FILE=""
probe_pam_stack() {
    local out="" status file=""
    PAM_STACK_STATUS="unchecked"
    PAM_STACK_FILE=""
    [[ -n "${FAMILY}" && -f "${PAM_PROBE}" ]] || return 0
    out="$(run_bounded "${PAM_PROBE_TIMEOUT_S}" bash "${PAM_PROBE}" --sysconfdir "${SYSCONFDIR}" --family "${FAMILY}" 2>/dev/null)" || return 0
    status="${out%%$'\t'*}"
    [[ "${out}" == *$'\t'* ]] && file="${out#*$'\t'}"
    [[ "${file}" != *[[:cntrl:]]* ]] || return 0
    case "${status}" in
        active|gdm-active|notify-only|unreadable) [[ "${file}" == /* ]] || return 0 ;;
        inactive) [[ "${out}" == "inactive" ]] || return 0 ;;
        *) return 0 ;;
    esac
    PAM_STACK_STATUS="${status}"
    PAM_STACK_FILE="${file}"
}

# One line on the PAM stack for the detection block.
pam_stack_detected() {
    case "${PAM_STACK_STATUS}" in
        active) printf 'active in %s' "${PAM_STACK_FILE}" ;;
        gdm-active) printf 'active for the GDM login only in %s (set up by soos-admin gdm; the shared %s stack has no pam_soos.so rule)' "${PAM_STACK_FILE}" "${FAMILY}" ;;
        notify-only) printf 'not activated (only the password-failure notification of soos is in %s)' "${PAM_STACK_FILE}" ;;
        unreadable) printf 'unknown (cannot read %s; setup never edits the PAM stack)' "${PAM_STACK_FILE}" ;;
        inactive) printf 'not activated (no pam_soos.so rule in the shared %s stack or in the GDM stack)' "${FAMILY}" ;;
        *) printf 'not checked (%s did not answer)' "${PAM_PROBE#"${WORKSPACE_ROOT}"/}" ;;
    esac
}

# The push sender drop-in matches what scripts/install.sh leaves for this --prefix (review of
# PR #473): another prefix needs <sysconfdir>/systemd/system/soos-push-sender@.service.d/
# prefix.conf, a regular file (never a link) with install.sh's marker line for this prefix
# and the ExecStart of <prefix>/libexec/soos/soos-push-sender; /usr needs no file of install.sh
# (a marked one is stale and removed by install.sh). Read-only.
push_sender_drop_in_current() {
    local file="${SYSCONFDIR}/systemd/system/soos-push-sender@.service.d/prefix.conf" first=""
    local marker="# Written by scripts/install.sh for --prefix "
    if [[ "${PREFIX}" == /usr ]]; then
        [[ -f "${file}" && ! -L "${file}" ]] || return 0
        IFS= read -r first < "${file}" || first=""
        [[ "${first}" != "${marker}"* ]]
        return
    fi
    [[ -f "${file}" && ! -L "${file}" ]] || return 1
    IFS= read -r first < "${file}" || return 1
    [[ "${first}" == "${marker}${PREFIX} "* ]] || return 1
    grep -Fxq -- "ExecStart=${PREFIX}/libexec/soos/soos-push-sender --system-instance %i" "${file}"
}

# True when every file install.sh installs equals its source, the key and the group
# exist, the deployed models verify, and the unit is enabled and active.
system_up_to_date() {
    local artifacts="$1" name
    [[ -d "${artifacts}" ]] || return 1
    cmp -s -- "${artifacts}/soos-daemon" "${PREFIX}/libexec/soos/soos-daemon" || return 1
    for name in soos-admin soos-enroll soos; do
        cmp -s -- "${artifacts}/${name}" "${PREFIX}/bin/${name}" || return 1
    done
    # The deprecated alias of the app (ADR 2026-12-18): a link to soos, not an older program.
    [[ -L "${PREFIX}/bin/soos-gui" && "$(readlink -- "${PREFIX}/bin/soos-gui")" == "soos" ]] || return 1
    cmp -s -- "${artifacts}/libpam_soos.so" "${PAM_DIR}/pam_soos.so" || return 1
    # The terminal entry point (GitHub #832 PR 2): compared when this build has it (install.sh
    # installs it only then).
    if [[ -f "${artifacts}/soos-cli" && -s "${artifacts}/soos-cli" ]]; then
        cmp -s -- "${artifacts}/soos-cli" "${PREFIX}/bin/soos-cli" || return 1
    fi
    # Lock-screen adapters: compared when this build or checkout has them (install.sh
    # installs them only then).
    for name in soos-lockstatus soos-lock-widget; do
        if [[ -f "${artifacts}/${name}" && -s "${artifacts}/${name}" ]]; then
            cmp -s -- "${artifacts}/${name}" "${PREFIX}/bin/${name}" || return 1
        fi
    done
    # Push sender system service (ADR 2026-10-23): compared when this build has the sender and
    # this checkout has both template units (install.sh installs them only then).
    if [[ -f "${artifacts}/soos-push-sender" && -s "${artifacts}/soos-push-sender" \
            && -f "${WORKSPACE_ROOT}/packaging/soos-push-sender@.socket" \
            && -f "${WORKSPACE_ROOT}/packaging/soos-push-sender@.service" ]]; then
        cmp -s -- "${artifacts}/soos-push-sender" "${PREFIX}/libexec/soos/soos-push-sender" || return 1
        for name in soos-push-sender@.socket soos-push-sender@.service; do
            cmp -s -- "${WORKSPACE_ROOT}/packaging/${name}" "${SYSCONFDIR}/systemd/system/${name}" || return 1
        done
        push_sender_drop_in_current || return 1
    fi
    if gnome_extension_in_checkout; then
        for name in "${GNOME_EXTENSION_FILES[@]}"; do
            cmp -s -- "${GNOME_EXT_SRC}/${name}" "${GNOME_EXT_DIR}/${name}" || return 1
        done
    fi
    if [[ -f "${HYPRLOCK_SNIPPET_SRC}" ]]; then
        cmp -s -- "${HYPRLOCK_SNIPPET_SRC}" "${HYPRLOCK_SNIPPET}" || return 1
        cmp -s -- "${HYPRLOCK_SNIPPET_SRC%/*}/soos-banner.png" "${HYPRLOCK_SNIPPET%/*}/soos-banner.png" || return 1
    fi
    # The KDE Plasma lock screen wallpaper: compared when this checkout has it.
    if kde_wallpaper_in_checkout; then
        for name in "${KDE_WALLPAPER_FILES[@]}"; do
            cmp -s -- "${KDE_WALLPAPER_SRC}/${name}" "${KDE_WALLPAPER_DIR}/${name}" || return 1
        done
    fi
    # The quickshell lock-screen eyes module (GitHub #840).
    if [[ -d "${LOCK_EYES_SRC}" ]]; then
        for name in LockEyesFeed.qml LockEyesEyes.qml; do
            cmp -s -- "${LOCK_EYES_SRC}/${name}" "${LOCK_EYES_DIR}/${name}" || return 1
        done
        for name in "${LOCK_EYES_SRC}"/core/*.mjs; do
            cmp -s -- "${name}" "${LOCK_EYES_DIR}/core/${name##*/}" || return 1
        done
    fi
    # The lock-screen designs of KDE Plasma and quickshell (GitHub #1008).
    if [[ -d "${LOCK_DESIGNS_SRC}" ]]; then
        for name in "${LOCK_DESIGNS_SRC}"/*; do
            cmp -s -- "${name}" "${LOCK_DESIGNS_DIR}/${name##*/}" || return 1
        done
    fi
    cmp -s -- "${WORKSPACE_ROOT}/scripts/provision_master_key.sh" \
        "${PREFIX}/libexec/soos/provision-master-key" || return 1
    cmp -s -- "${WORKSPACE_ROOT}/packaging/soos-daemon.service" \
        "${SYSCONFDIR}/systemd/system/${UNIT}" || return 1
    # The deployed manifest is the repository one, or that one with the managed block of the
    # opt-in eye-state model (GitHub #881): the model never makes the system phase run again.
    eye_model_manifest_current "${WORKSPACE_ROOT}/models/manifest.toml" "${MODELS_DIR}/manifest.toml" || return 1
    [[ -e "${MASTER_KEY}" ]] || return 1
    run_bounded "${QUERY_TIMEOUT_S}" getent group soos >/dev/null 2>&1 || return 1
    pam_template_present || return 1
    bash "${SCRIPT_DIR}/download_models.sh" --check-only \
        --manifest "${MODELS_DIR}/manifest.toml" --target-dir "${MODELS_DIR}" >/dev/null 2>&1 || return 1
    unit_query is-enabled || return 1
    unit_query is-active
}

user_in_group() {
    local groups
    groups="$(id -nG -- "${TARGET_USER}" 2>/dev/null)" || return 1
    [[ " ${groups} " == *" soos "* ]]
}

cargo_path() {
    if [[ -x "${BUILD_HOME}/.cargo/bin/cargo" ]]; then
        printf '%s' "${BUILD_HOME}/.cargo/bin/cargo"
    else
        command -v cargo 2>/dev/null
    fi
}

template_path() {
    printf '%s' "${BIOMETRICS_DIR}/${TARGET_UID}.cbor.enc"
}

# The user of this session: `id -un` in the user half, the invoking user (sudo, doas,
# pkexec) in a root start and in --system-phase; empty when unknown (GitHub #620).
session_user() {
    if [[ "${IS_ROOT}" == true ]]; then
        invoking_user
    else
        id -un 2>/dev/null || true
    fi
}

# True when the target account is not the user of this session and --enroll-other-user was
# not given: setup must not capture whoever sits at this PC as another account (GitHub #620).
enroll_other_user_refused() {
    [[ "${ENROLL_OTHER_USER}" != true && "$(session_user)" != "${TARGET_USER}" ]]
}

enroll_command() {
    printf 'sudo systemctl stop soos-daemon && sudo soos-enroll enroll --username %s; sudo systemctl start soos-daemon' \
        "${TARGET_USER}"
}

# True when <sysconfdir>/soos/presence.disable is not the file soos-daemon reads (a
# non-default --sysconfdir): the presence step is then never reported as applied.
presence_flag_elsewhere() {
    [[ "${PRESENCE_FLAG}" != "${PRESENCE_READ_FLAG}" ]]
}

# "not applied: ..." with the exact administrator command that makes soos-daemon see the
# requested state ($1: off or on).
presence_not_applied() {
    local cmd="sudo rm -f ${PRESENCE_READ_FLAG}"
    [[ "$1" == off ]] && cmd="sudo touch ${PRESENCE_READ_FLAG}"
    printf 'not applied: soos-daemon reads %s, not %s (--sysconfdir); as an administrator run: %s' \
        "${PRESENCE_READ_FLAG}" "${PRESENCE_FLAG}" "${cmd}"
}

# The presence state requested for this run: off or on (without --presence, the state the
# flag records now).
presence_requested() {
    case "${PRESENCE}" in
        off|on) printf '%s' "${PRESENCE}" ;;
        *)
            if [[ -e "${PRESENCE_FLAG}" || -L "${PRESENCE_FLAG}" ]]; then
                printf 'off'
            else
                printf 'on'
            fi
            ;;
    esac
}

# The presence state. With a non-default --sysconfdir no component reads the flag files
# below it, so only the state recorded there is named, followed by the "not applied" note.
presence_report() {
    if presence_flag_elsewhere; then
        if [[ -e "${PRESENCE_FLAG}" || -L "${PRESENCE_FLAG}" ]]; then
            printf 'off recorded in %s (--presence on records on), %s' "${PRESENCE_FLAG}" "$(presence_not_applied off)"
        else
            printf 'on recorded (no %s; --presence off records off), %s' "${PRESENCE_FLAG}" "$(presence_not_applied on)"
        fi
        return 0
    fi
    presence_state
}

presence_state() {
    if [[ -e "${KILL_SWITCH}" || -L "${KILL_SWITCH}" ]]; then
        printf 'kill switch on (%s present: face PAM, presence auto-unlock, phone unlock and camera view stopped)' "${KILL_SWITCH}"
    elif [[ -e "${PRESENCE_FLAG}" || -L "${PRESENCE_FLAG}" ]]; then
        printf 'auto-unlock off (%s present; --presence on enables it)' "${PRESENCE_FLAG}"
    else
        printf 'auto-unlock on (daemon default; --presence off disables it)'
    fi
}

# True when <sysconfdir>/soos/lockwidget.disable is not the file the GNOME extension reads
# (a non-default --sysconfdir): the flag step is then never reported as applied.
lock_widget_flag_elsewhere() {
    [[ "${LOCK_WIDGET_FLAG}" != "${LOCK_WIDGET_READ_FLAG}" ]]
}

# "not applied: ..." with the exact administrator command that makes the extension see
# the requested state ($1: off or on).
lock_widget_not_applied() {
    local cmd="sudo rm -f ${LOCK_WIDGET_READ_FLAG}"
    [[ "$1" == off ]] && cmd="sudo touch ${LOCK_WIDGET_READ_FLAG}"
    printf 'not applied: the GNOME extension reads %s, not %s (--sysconfdir); as an administrator run: %s' \
        "${LOCK_WIDGET_READ_FLAG}" "${LOCK_WIDGET_FLAG}" "${cmd}"
}

# The state requested for this run: off or on (an existing flag is kept without an option).
lock_widget_requested() {
    if lock_widget_will_be_off; then printf 'off'; else printf 'on'; fi
}

lock_widget_report() {
    if lock_widget_flag_elsewhere; then
        if [[ -e "${LOCK_WIDGET_FLAG}" || -L "${LOCK_WIDGET_FLAG}" ]]; then
            printf 'off (%s present; --lock-widget on turns it on), %s' "${LOCK_WIDGET_FLAG}" "$(lock_widget_not_applied off)"
        else
            printf 'on (default; --lock-widget off turns it off), %s' "$(lock_widget_not_applied on)"
        fi
    elif [[ -e "${LOCK_WIDGET_FLAG}" || -L "${LOCK_WIDGET_FLAG}" ]]; then
        printf 'off (%s present: no GNOME card; --lock-widget on turns it on)' "${LOCK_WIDGET_FLAG}"
    else
        printf 'on (default; --lock-widget off turns it off)'
    fi
}

# The lock widget is off after the root half: --lock-widget off, or an existing flag kept.
lock_widget_will_be_off() {
    [[ "${LOCK_WIDGET}" == off ]] && return 0
    [[ "${LOCK_WIDGET}" == on ]] && return 1
    [[ -e "${LOCK_WIDGET_FLAG}" || -L "${LOCK_WIDGET_FLAG}" ]]
}

gnome_extension_in_checkout() {
    local name
    for name in "${GNOME_EXTENSION_FILES[@]}"; do
        [[ -f "${GNOME_EXT_SRC}/${name}" ]] || return 1
    done
}

kde_wallpaper_in_checkout() {
    local name
    for name in "${KDE_WALLPAPER_FILES[@]}"; do
        [[ -f "${KDE_WALLPAPER_SRC}/${name}" ]] || return 1
    done
}

# Supported lockers found on this host (read-only: command -v only, nothing is run). KDE
# Plasma is found through plasmashell (its locker, kscreenlocker_greet, lives in libexec).
LOCKERS=()
detect_lockers() {
    local locker
    LOCKERS=()
    for locker in swaylock-plugin hyprlock gnome-shell plasmashell; do
        if command -v "${locker}" >/dev/null 2>&1; then
            LOCKERS+=("${locker}")
        fi
    done
}

# The session desktop is GNOME (XDG_CURRENT_DESKTOP, for example ubuntu:GNOME).
gnome_desktop() {
    local token
    local -a tokens=()
    IFS=: read -r -a tokens <<< "${XDG_CURRENT_DESKTOP:-}"
    for token in "${tokens[@]}"; do
        [[ "${token,,}" == gnome ]] && return 0
    done
    return 1
}

# Why gnome-extensions enable cannot run from this shell (empty: it can).
gnome_enable_blocker() {
    if [[ "${IS_ROOT}" == true ]]; then
        printf 'started as root'
    elif [[ "$(session_user)" != "${TARGET_USER}" ]]; then
        # gnome-extensions acts on the session of this shell, not on another account's.
        printf '%s is not the user of this session' "${TARGET_USER}"
    elif [[ "${LOCAL_SEAT}" != true ]]; then
        printf 'remote session or no local seat'
    elif ! gnome_desktop; then
        printf 'not a GNOME session'
    elif ! command -v gnome-extensions >/dev/null 2>&1; then
        printf 'gnome-extensions not found'
    fi
}

swaylock_line() {
    printf "swaylock-plugin --command '%s'" "${LOCK_WIDGET_BIN}"
}

hyprlock_line() {
    printf 'cat %s >> ~/.config/hypr/hyprlock.conf' "${HYPRLOCK_SNIPPET}"
}

# The KDE Plasma lock screen wallpaper is a per-user choice: setup only prints it.
kde_line() {
    printf 'kwriteconfig6 --file kscreenlockerrc --group Greeter --key WallpaperPlugin %s' "${KDE_WALLPAPER_ID}"
}

print_lockscreen_plan() {
    local locker blocker
    if [[ ${#LOCKERS[@]} -eq 0 ]]; then
        plan "lock screen" "skipped (no supported locker found)" "swaylock-plugin, hyprlock, gnome-shell and plasmashell were not found; install.sh still installs the adapters (Docs/LOCKSCREEN_WIDGET.md)"
        return 0
    fi
    if lock_widget_will_be_off; then
        if lock_widget_flag_elsewhere; then
            plan "lock screen" "skipped (lock widget off)" "setup enables and prints no locker adapter; the GNOME card: $(lock_widget_not_applied off)"
        else
            plan "lock screen" "skipped (lock widget off)" "${LOCK_WIDGET_FLAG}: no GNOME card, and setup enables and prints no locker adapter"
        fi
        return 0
    fi
    for locker in "${LOCKERS[@]}"; do
        case "${locker}" in
            gnome-shell)
                blocker="$(gnome_enable_blocker)"
                if [[ -z "${blocker}" ]]; then
                    plan "lock screen (GNOME)" "will run" "gnome-extensions enable ${GNOME_EXTENSION_UUID} as ${TARGET_USER} after the system phase (log out and back in if GNOME Shell has not loaded it yet)"
                else
                    plan "lock screen (GNOME)" "printed only (${blocker})" "in ${TARGET_USER:-the user}'s local GNOME session: gnome-extensions enable ${GNOME_EXTENSION_UUID}"
                fi
                ;;
            swaylock-plugin)
                plan "lock screen (swaylock-plugin)" "printed only" "start the locker with: $(swaylock_line); setup never edits a locker configuration"
                ;;
            hyprlock)
                plan "lock screen (hyprlock)" "printed only" "append the label: $(hyprlock_line); setup never edits hyprlock.conf"
                ;;
            plasmashell)
                plan "lock screen (KDE Plasma)" "printed only" "pick the wallpaper type \"soos lock screen\" in System Settings, Screen Locking, Appearance, or run as the user: $(kde_line); setup never edits kscreenlockerrc"
                ;;
        esac
    done
}

# Printed after the system phase: the locker lines (never written by setup).
print_lockscreen_lines() {
    local locker
    if lock_widget_will_be_off; then
        info "  Lock screen: off (${LOCK_WIDGET_FLAG}); the swaylock-plugin widget and the hyprlock label do not read it: remove the --command argument or the label to turn them off."
        if [[ " ${LOCKERS[*]} " == *" plasmashell "* ]]; then
            info "  Lock screen (KDE Plasma): the soos lock screen wallpaper reads it too and shows only its background while it exists."
        fi
        if lock_widget_flag_elsewhere; then
            warn "  Lock screen (GNOME card): $(lock_widget_not_applied off)"
        fi
        return 0
    fi
    if [[ "${LOCK_WIDGET}" == on ]] && lock_widget_flag_elsewhere; then
        warn "  Lock screen (GNOME card): $(lock_widget_not_applied on)"
    fi
    for locker in "${LOCKERS[@]}"; do
        case "${locker}" in
            swaylock-plugin)
                info "  Lock screen (swaylock-plugin): start the locker with: $(swaylock_line)"
                info "    for example in the SetLockedHint wrapper of Docs/DISTRIBUTION_DEPLOYMENT.md section 5.5 (setup never edits it)."
                ;;
            hyprlock)
                info "  Lock screen (hyprlock): append the label once: $(hyprlock_line) (setup never edits it)."
                ;;
            plasmashell)
                info "  Lock screen (KDE Plasma): pick the wallpaper type \"soos lock screen\" in System Settings, Screen Locking, Appearance,"
                info "    or run as ${TARGET_USER:-the user}: $(kde_line) (setup never edits it; it applies at the next lock)."
                ;;
            gnome-shell)
                if [[ -n "$(gnome_enable_blocker)" ]]; then
                    info "  Lock screen (GNOME): in ${TARGET_USER:-the user}'s local GNOME session run: gnome-extensions enable ${GNOME_EXTENSION_UUID}"
                fi
                ;;
        esac
    done
}

# User phase (session owner, local GNOME seat only): enables the system extension for this
# user. Never fatal: the face install is committed; a failure prints the command.
run_gnome_enable_step() {
    local enabled="" cmd="gnome-extensions enable ${GNOME_EXTENSION_UUID}"
    if [[ ! -f "${GNOME_EXT_DIR}/metadata.json" ]]; then
        printf '[SKIP] lock screen (GNOME): %s is not installed (scripts/install.sh installs it)\n' "${GNOME_EXT_DIR}"
        return 0
    fi
    enabled="$(run_bounded "${QUERY_TIMEOUT_S}" gnome-extensions list --enabled 2>/dev/null)" || enabled=""
    if grep -Fxq -- "${GNOME_EXTENSION_UUID}" <<< "${enabled:0:65536}"; then
        printf '[DONE] lock screen (GNOME): already done (%s enabled)\n' "${GNOME_EXTENSION_UUID}"
        return 0
    fi
    if run_bounded "${QUERY_TIMEOUT_S}" gnome-extensions enable "${GNOME_EXTENSION_UUID}" >/dev/null 2>&1; then
        printf '[DONE] lock screen (GNOME): %s enabled for %s; the card shows from the next lock once GNOME Shell has loaded it (if it does not, log out and back in)\n' \
            "${GNOME_EXTENSION_UUID}" "${TARGET_USER}"
    else
        printf '[SKIP] lock screen (GNOME): GNOME Shell has not loaded %s yet (it reads system extensions at login): log out and back in, then run: %s\n' \
            "${GNOME_EXTENSION_UUID}" "${cmd}"
    fi
}

run_lockscreen_step() {
    local locker
    [[ ${#LOCKERS[@]} -gt 0 ]] || return 0
    echo ""
    if ! lock_widget_will_be_off && [[ -z "$(gnome_enable_blocker)" ]]; then
        for locker in "${LOCKERS[@]}"; do
            if [[ "${locker}" == gnome-shell ]]; then
                run_gnome_enable_step
            fi
        done
    fi
    print_lockscreen_lines
}

# =============================================================================
# Phone companion: detection, renders and plan (read-only)
# =============================================================================
DAEMON_TOML="${SYSCONFDIR}/soos/daemon.toml"
CAMERA_DAEMON="off"
COMPANION_RUN=false
COMPANION_SKIP_SHORT=""
COMPANION_SKIP=""
CONFIG_HOME=""
CONFIG_DIR=""
REMOTE_CONFIG=""
REMOTE_BACKUP=""
BIN_DIR=""
USER_UNIT_DIR=""
REMOTE_DROPIN=""
MANAGER_MISMATCH=""
REMOTE_SOCKET=""
CONFIG_STATE=""
CONFIG_ACTION=""
CONFIG_FINGERPRINT=""
FILE_LOGIN=""
FILE_RP_ID=""
# A remote.toml setup did not write (spec section 6): its size bound, the names of the boolean
# keys it sets, of those whose value is not recognized (kept off), and of the keys and tables
# setup does not carry over (an [android] override included: setup never renders a table,
# ADR 2026-12-11, GitHub #735). Names only, never values.
CONFIG_OVERSIZE=false
declare -A USER_BOOL_PRESENT=()
USER_UNRECOGNIZED=()
USER_DROPPED_KEYS=()
# Whether the reader met a construct it cannot model (every feature is then kept off).
USER_UNMODELED=false
USER_BACKUP=""
COMPANION_LOGIN=""
COMPANION_RP_ID=""
UNITS_CURRENT=false
REMOTE_UNIT_KEPT_OFF=false
SENDER_UNIT_KEPT_OFF=false
# Push sender (ADR 2026-10-23 "Push Sender as a Sandboxed System Service"): the system socket
# soos-push-sender@<uid>.socket, enabled by the root half when PUSH_SENDER_PLAN is on; the
# user unit of earlier versions is migrated (disabled), never enabled.
readonly LEGACY_SENDER_UNIT="soos-push-sender.service"
SENDER_SOCKET_UNIT=""
PUSH_SENDER_PLAN=""
DAEMON_PREVIEW_STATE=""
# Tailscale exposure (spec AI/architect_spec_one_command_setup.md section 7): the read-only
# detection of scripts/setup_exposure.sh (the login only in memory, never printed, logged or
# passed to root), the decision of this run and the outcome after the companion phase.
EXPOSURE_HELPER="${SCRIPT_DIR}/setup_exposure.sh"
EXPOSURE_HELPER_OK=false
[[ -f "${EXPOSURE_HELPER}" && -r "${EXPOSURE_HELPER}" ]] && EXPOSURE_HELPER_OK=true
TSD_STATE=""
TSD_HOST=""
TSD_LOGIN=""
TSD_TAGGED=no
TSD_HTTPS=unknown
TSD_FUNNEL_CAP=unknown
TSD_HANDLER=unknown
TSD_FUNNEL=off
IDENTITY_DETECTED=false
COMPANION_DECLINED=false
INTERACTIVE=false
EXPOSE=""
EXPOSE_REASON=""
TS_SETUP=""
TS_SIGN_IN=no
TS_KEY_DIR=""
TS_KEY_FILE=""
TS_RECOVER=no
TS_RECOVER_NOTE=""
FUNNEL_UNAVAILABLE=false
FUNNEL_FAILED=false

# The daemon.toml setup creates when none exists (camera view, daemon side).
render_daemon_preview() {
    printf '%s\n# Docs/DAEMON.md section 1.5; edit or remove it as an administrator.\n[preview]\nenabled = true\nallowed_uids = [%s]\nremote_view = true\n' \
        "${DAEMON_PREVIEW_MARKER}" "${TARGET_UID}"
}

# The setup-managed remote.toml for the resolved features (no secret: the login is an
# account name and the node name is public once Funnel is on).
render_remote_config() {
    local key
    printf '%s\n' "${REMOTE_CONFIG_MARKER}"
    printf '%s\n' "# A feature turned off later (for example in the soos desktop app feature tour) stays off until"
    printf '%s\n' "# setup runs with its --<feature> on flag. Reference: Docs/REMOTE_COMPANION.md section 5."
    printf 'allowed_logins = ["%s"]\n' "${COMPANION_LOGIN}"
    printf 'rp_id = "%s"\n' "${COMPANION_RP_ID}"
    for key in "${COMPANION_KEYS[@]}"; do
        printf '%s = %s\n' "${key}" "${FEATURE_VALUE[${key}]}"
    done
    # The hardening and privacy keys carried over from the existing file (GitHub #480 RCFG-02);
    # allowed_hosts is pinned to the node name.
    for key in "${ALL_CARRIED_KEYS[@]}"; do
        [[ -n "${FILE_CARRIED[${key}]:-}" ]] || continue
        if [[ "${key}" == allowed_hosts ]]; then
            printf 'allowed_hosts = ["%s"]\n' "${COMPANION_RP_ID}"
        elif [[ "${key}" == intruder_alarm ]] && ! intruder_alarm_prereqs_on; then
            printf 'intruder_alarm = false\n'
        elif [[ "${key}" == locate_funnel ]] && ! locate_funnel_prereqs_on; then
            printf 'locate_funnel = false\n'
        else
            printf '%s = %s\n' "${key}" "${FILE_CARRIED[${key}]}"
        fi
    done
}

# A key or table name of a user file reduced to [A-Za-z0-9_.-] (reported, never a value).
report_name() {
    local name="${1//[^A-Za-z0-9_.-]/}"
    printf '%s' "${name:0:64}"
}

# Lexical state of the TOML being read, carried from line to line (GitHub #480 SETB-02,
# SETBB-01): LEX_ML is the delimiter of an open multi-line string (""" or '''), LEX_DEPTH the
# number of open [ and { of a multi-line array or inline table, LEX_BAD true once a construct
# TOML refuses was met (a one-line string never closed, a closing bracket without an opening
# one, a backslash outside a string, more than five quotes closing a multi-line string).
LEX_ML=""
LEX_DEPTH=0
LEX_BAD=false

# Scans one line in the state left by the previous one: comments end the line, basic strings
# honour backslash escapes, literal strings have none, a multi-line string ends only at its own
# delimiter (up to two quotes of content may precede it), brackets and braces count only outside
# strings and comments. Nothing is evaluated.
toml_scan_line() {
    local s="$1" n i=0 c run
    n=${#s}
    while (( i < n )); do
        c="${s:i:1}"
        if [[ -n "${LEX_ML}" ]]; then
            if [[ "${LEX_ML}" == '"""' && "${c}" == "\\" ]]; then
                i=$((i + 2))
                continue
            fi
            if [[ "${c}" == "${LEX_ML:0:1}" ]]; then
                run=0
                while (( i < n )) && [[ "${s:i:1}" == "${c}" ]]; do
                    run=$((run + 1))
                    i=$((i + 1))
                done
                if (( run >= 3 )); then
                    (( run <= 5 )) || LEX_BAD=true
                    LEX_ML=""
                fi
                continue
            fi
            i=$((i + 1))
            continue
        fi
        case "${c}" in
            '#')
                return 0
                ;;
            '"'|"'")
                if [[ "${s:i:3}" == "${c}${c}${c}" ]]; then
                    LEX_ML="${c}${c}${c}"
                    i=$((i + 3))
                    continue
                fi
                i=$((i + 1))
                while (( i < n )) && [[ "${s:i:1}" != "${c}" ]]; do
                    [[ "${c}" == '"' && "${s:i:1}" == "\\" ]] && i=$((i + 1))
                    i=$((i + 1))
                done
                if (( i >= n )); then
                    LEX_BAD=true
                    return 0
                fi
                ;;
            '['|'{')
                LEX_DEPTH=$((LEX_DEPTH + 1))
                ;;
            ']'|'}')
                if (( LEX_DEPTH > 0 )); then
                    LEX_DEPTH=$((LEX_DEPTH - 1))
                else
                    LEX_BAD=true
                fi
                ;;
            "\\")
                LEX_BAD=true
                ;;
        esac
        i=$((i + 1))
    done
}

# Carried keys read from the existing remote.toml (key -> the value setup writes; allowed_hosts
# -> "pinned"); CARRY_REFUSED names the key of KEPT_OR_STOP_KEYS that it sets in a form setup
# cannot write back, empty when there is none (the run is then refused).
declare -A FILE_CARRIED=()
CARRY_REFUSED=""

# A path soos-remote accepts that setup can write back verbatim: absolute, at most
# MAX_CARRIED_PATH_LEN bytes, letters, digits and . _ / @ + - only, no trailing / and no ..
# component.
carry_path_ok() {
    local p="$1"
    [[ ${#p} -ge 2 && ${#p} -le ${MAX_CARRIED_PATH_LEN} ]] || return 1
    [[ "${p}" =~ ^/[A-Za-z0-9._/@+-]+$ ]] || return 1
    [[ "${p}" != */ && "${p}/" != */../* ]]
}

# A vapid_subject setup can write back verbatim, a strict subset of what soos-remote accepts:
# at most MAX_CARRIED_SUBJECT_LEN bytes, `mailto:<local>@<domain>` or `https://<host>[/<path>]`,
# letters, digits and a few punctuation marks only (no space, quote, backslash, ? or #).
carry_subject_ok() {
    local s="$1"
    local re_mailto='^mailto:[A-Za-z0-9._%+-]{1,64}@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)+$'
    local re_https='^https://[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)+(/[A-Za-z0-9._~/%+-]*)?$'
    [[ ${#s} -le ${MAX_CARRIED_SUBJECT_LEN} ]] || return 1
    [[ "${s}" =~ ${re_mailto} || "${s}" =~ ${re_https} ]]
}

# True when the features the intruder alarm needs resolve on (GitHub #743 part 1c F-1): the
# ring and the failed-password alerts. Without them a carried `intruder_alarm = true` is
# written `false`.
intruder_alarm_prereqs_on() {
    [[ "${FEATURE_VALUE[ring]:-}" == true && "${FEATURE_VALUE[password_alerts]:-}" == true ]]
}

# True when a carried `locate_funnel = true` can stay: the position is on and so is Funnel.
locate_funnel_prereqs_on() {
    [[ "${FEATURE_VALUE[allow_funnel]:-}" == true && "${FILE_CARRIED[locate]:-}" == '"on_request"' ]]
}

# The plan notes of a carried `intruder_alarm = true` or `locate_funnel = true` turned off (only
# then; a carried false is written silently).
carried_off_note() {
    if [[ "${FILE_CARRIED[intruder_alarm]:-}" == true ]] && ! intruder_alarm_prereqs_on; then
        printf ', intruder_alarm: off (needs ring and password_alerts)'
    fi
    if [[ "${FILE_CARRIED[locate_funnel]:-}" == true ]] && ! locate_funnel_prereqs_on; then
        printf ', locate_funnel: off (needs locate and allow_funnel)'
    fi
    return 0
}

# Prints the value setup writes for the carried key $1 whose TOML value is $2 (the text after
# `=`, a trailing comment allowed); fails when $2 is outside the strict grammar. Any value of
# allowed_hosts is written pinned to the node name.
carried_value() {
    local key="$1" value="$2" rest path list="" n=0
    local re_bool='^[[:space:]]*(true|false)[[:space:]]*(#.*)?$'
    local re_threshold='^[[:space:]]*(10|[1-9])[[:space:]]*(#.*)?$'
    local re_interval='^[[:space:]]*([1-9][0-9]{0,4})[[:space:]]*(#.*)?$'
    local re_previews="^[[:space:]]*(\"(detailed|generic)\"|'(detailed|generic)')[[:space:]]*(#.*)?$"
    local re_locate="^[[:space:]]*(\"(off|on_request)\"|'(off|on_request)')[[:space:]]*(#.*)?$"
    local re_path="^[[:space:]]*(\"([^\"]*)\"|'([^']*)')[[:space:]]*(#.*)?$"
    local re_list='^[[:space:]]*\[(.*)\][[:space:]]*(#.*)?$'
    local re_item="^[[:space:]]*(\"([^\"]*)\"|'([^']*)')[[:space:]]*(,(.*))?$"
    case "${key}" in
        allowed_hosts)
            printf 'pinned'
            ;;
        push_previews)
            [[ "${value}" =~ ${re_previews} ]] || return 1
            printf '"%s"' "${BASH_REMATCH[2]}${BASH_REMATCH[3]}"
            ;;
        battery_status|intruder_alarm|unlock_history|allow_lock|allow_lock_funnel|camera_view_unlocked|locate_funnel)
            [[ "${value}" =~ ${re_bool} ]] || return 1
            printf '%s' "${BASH_REMATCH[1]}"
            ;;
        # The bounds of soos-remote (crates/remote/src/lib.rs, MIN_CAMERA_* and MAX_CAMERA_*).
        camera_max_view_s)
            [[ "${value}" =~ ${re_interval} ]] || return 1
            n="${BASH_REMATCH[1]}"
            (( n >= 10 && n <= 300 )) || return 1
            printf '%s' "${n}"
            ;;
        camera_width)
            [[ "${value}" =~ ${re_interval} ]] || return 1
            n="${BASH_REMATCH[1]}"
            (( n == 320 || n == 640 )) || return 1
            printf '%s' "${n}"
            ;;
        camera_quality)
            [[ "${value}" =~ ${re_interval} ]] || return 1
            n="${BASH_REMATCH[1]}"
            (( n >= 50 && n <= 85 )) || return 1
            printf '%s' "${n}"
            ;;
        locate)
            [[ "${value}" =~ ${re_locate} ]] || return 1
            printf '"%s"' "${BASH_REMATCH[2]}${BASH_REMATCH[3]}"
            ;;
        device_bound_actions)
            [[ "${value}" =~ ${re_list} ]] || return 1
            rest="${BASH_REMATCH[1]}"
            while [[ "${rest}" =~ [^[:space:]] ]]; do
                [[ "${rest}" =~ ${re_item} ]] || return 1
                path="${BASH_REMATCH[2]}${BASH_REMATCH[3]}"
                rest="${BASH_REMATCH[5]}"
                [[ -n "${BASH_REMATCH[4]}" || ! "${rest}" =~ [^[:space:]] ]] || return 1
                [[ "${path}" == unlock || "${path}" == camera ]] || return 1
                [[ "${list}" != *"\"${path}\""* ]] || return 1
                list+="${list:+, }\"${path}\""
            done
            printf '[%s]' "${list}"
            ;;
        intruder_alarm_threshold|camera_fps)
            [[ "${value}" =~ ${re_threshold} ]] || return 1
            printf '%s' "${BASH_REMATCH[1]}"
            ;;
        credentials_path)
            [[ "${value}" =~ ${re_path} ]] || return 1
            path="${BASH_REMATCH[2]}${BASH_REMATCH[3]}"
            carry_path_ok "${path}" || return 1
            printf '"%s"' "${path}"
            ;;
        vapid_subject)
            [[ "${value}" =~ ${re_path} ]] || return 1
            path="${BASH_REMATCH[2]}${BASH_REMATCH[3]}"
            carry_subject_ok "${path}" || return 1
            printf '"%s"' "${path}"
            ;;
        poll_interval_ms)
            [[ "${value}" =~ ${re_interval} ]] || return 1
            n="${BASH_REMATCH[1]}"
            (( n >= MIN_CARRIED_POLL_MS && n <= MAX_CARRIED_POLL_MS )) || return 1
            printf '%s' "${n}"
            ;;
        lock_screen_programs)
            [[ "${value}" =~ ${re_list} ]] || return 1
            rest="${BASH_REMATCH[1]}"
            while [[ "${rest}" =~ [^[:space:]] ]]; do
                [[ "${rest}" =~ ${re_item} ]] || return 1
                path="${BASH_REMATCH[2]}${BASH_REMATCH[3]}"
                rest="${BASH_REMATCH[5]}"
                [[ -n "${BASH_REMATCH[4]}" || ! "${rest}" =~ [^[:space:]] ]] || return 1
                carry_path_ok "${path}" || return 1
                n=$((n + 1))
                (( n <= MAX_CARRIED_PROGRAMS )) || return 1
                list+="${list:+, }\"${path}\""
            done
            printf '[%s]' "${list}"
            ;;
        *)
            return 1
            ;;
    esac
}

# True when dropping the key $1, whose value $2 carried_value refused, could lose a restriction
# (GitHub #935). The exceptions are plain values that soos-remote refuses too (exit 78), so they
# were never in force: "true" as a string (the default), a number outside the range, a list of
# unknown or repeated actions.
carry_stops() {
    local item='[[:space:]]*"[a-z_]*"[[:space:]]*'
    local re_true='^[[:space:]]*"true"[[:space:]]*(#.*)?$'
    local re_number='^[[:space:]]*[1-9][0-9]*[[:space:]]*(#.*)?$'
    local re_actions="^[[:space:]]*\\[${item}(,${item})*\\][[:space:]]*(#.*)?\$"
    [[ " ${KEPT_OR_STOP_KEYS[*]} " == *" $1 "* ]] || return 1
    case "$1" in
        allow_lock|allow_lock_funnel) [[ ! "$2" =~ ${re_true} ]] ;;
        camera_max_view_s) [[ ! "$2" =~ ${re_number} ]] ;;
        device_bound_actions) [[ ! "$2" =~ ${re_actions} ]] ;;
        *) return 0 ;;
    esac
}

# The form of the key $1 that setup carries over, for the preflight refusal (never the value).
carry_form() {
    case "$1" in
        credentials_path) printf 'one absolute path in double quotes, letters, digits and . _ / @ + - only, no .. component' ;;
        device_bound_actions) printf 'one line, a list of "unlock" and "camera", each at most once' ;;
        camera_max_view_s) printf 'one line, a whole number from 10 to 300' ;;
        *) printf 'one line, true or false without quotes' ;;
    esac
}

# Reads a remote.toml that setup did not write (spec section 6.1, R2-1, R2-9, R1-9, R2-11; candid
# review B1; GitHub #480 SETB-02, SETBB-01): top-level lines only (up to the first table header,
# a line starting with `[` outside any string, array or inline table, as toml_scan_line tracks
# them across lines), each line matched on its own, bounded by MAX_REMOTE_CONFIG_BYTES; nothing
# is sourced or evaluated. Keys may be bare, "double" or 'single' quoted (TOML). Fills
# FILE_LOGIN and FILE_RP_ID (exactly one valid login, a valid node name), FILE_BOOL (an explicit
# true or false; fail-safe: a value the rule does not recognize is false, and so is a feature
# key named by any other top-level line that is not parsed, such as a line inside a multi-line
# string or array; a top-level construct TOML refuses, or a string or array still open at the
# end, turns every feature key off and sets USER_UNMODELED), FILE_CARRIED and CARRY_REFUSED
# (ALL_CARRIED_KEYS), USER_BOOL_PRESENT, USER_UNRECOGNIZED (each key once) and USER_DROPPED_KEYS
# (every table, [android] included, is named there). Keys below a real table header are ignored.
parse_user_remote_config() {
    local line norm key value inner carried top=true name
    local re_key="^[[:space:]]*(\"([A-Za-z0-9_-]+)\"|'([A-Za-z0-9_-]+)'|([A-Za-z0-9_-]+))[[:space:]]*=(.*)$"
    local re_login='^[[:space:]]*\[[[:space:]]*"([^"]*)"[[:space:]]*\][[:space:]]*(#.*)?$'
    local re_rp='^[[:space:]]*"([^"]*)"[[:space:]]*(#.*)?$'
    local re_bool='^[[:space:]]*(true|false)[[:space:]]*(#.*)?$'
    local -A dropped=()
    local -A unrecognized=()
    local -A carried_seen=()
    FILE_LOGIN=""
    FILE_RP_ID=""
    FILE_BOOL=()
    FILE_CARRIED=()
    CARRY_REFUSED=""
    USER_BOOL_PRESENT=()
    USER_UNRECOGNIZED=()
    USER_DROPPED_KEYS=()
    USER_UNMODELED=false
    LEX_ML=""
    LEX_DEPTH=0
    LEX_BAD=false
    # Fail-safe: every feature key named by a top-level line that was not parsed as that key's
    # boolean is off ($2: the key this line set, if any).
    fail_safe_line() {
        local text="$1" except="$2" k
        for k in "${COMPANION_KEYS[@]}"; do
            [[ "${k}" == "${except}" ]] && continue
            if [[ "${text}" =~ (^|[^A-Za-z0-9_])${k}([^A-Za-z0-9_]|$) ]]; then
                FILE_BOOL[${k}]=false
                USER_BOOL_PRESENT[${k}]=1
                unrecognized[${k}]=1
            fi
        done
    }
    # A key of KEPT_OR_STOP_KEYS named by a key $1 that is not read as a plain key (GitHub #935).
    stop_if_named() {
        local k
        for k in "${KEPT_OR_STOP_KEYS[@]}"; do
            [[ "$1" =~ (^|[^A-Za-z0-9_])${k}([^A-Za-z0-9_]|$) ]] && CARRY_REFUSED="${k}"
        done
        return 0
    }
    while IFS= read -r line || [[ -n "${line}" ]]; do
        if [[ "${top}" == true && ( -n "${LEX_ML}" || "${LEX_DEPTH}" -gt 0 ) ]]; then
            fail_safe_line "${line}" ""
            toml_scan_line "${line}"
            continue
        fi
        # A table header is reported by its name without a trailing comment and blanks; every
        # line below it belongs to a table and is not carried over.
        if [[ "${line}" =~ ^[[:space:]]*\[ ]]; then
            norm="${line%%[[:space:]]#*}"
            top=false
            name="[$(report_name "${norm}")]"
            dropped[${name}]=1
            continue
        fi
        [[ "${line}" =~ ^[[:space:]]*(#.*)?$ ]] && continue
        [[ "${top}" == true ]] || continue
        # Every top-level line is scanned whole (key, value and comment), so a string, array or
        # inline table it opens is tracked whatever the key looks like (dotted keys included).
        toml_scan_line "${line}"
        # A key spelled with a TOML escape (a backslash before the first `=`) may be any of the
        # feature keys for soos-remote: every feature key is turned off (lead review round 2).
        if [[ "${line}" == *=* && "${line%%=*}" == *\\* ]]; then
            for key in "${COMPANION_KEYS[@]}"; do
                FILE_BOOL[${key}]=false
                USER_BOOL_PRESENT[${key}]=1
                unrecognized[${key}]=1
            done
            printf -v name '%b' "${line%%=*}"
            stop_if_named "${name}"
            continue
        fi
        if [[ ! "${line}" =~ ${re_key} ]]; then
            stop_if_named "${line%%=*}"
            fail_safe_line "${line}" ""
            continue
        fi
        key="${BASH_REMATCH[2]}${BASH_REMATCH[3]}${BASH_REMATCH[4]}"
        value="${BASH_REMATCH[5]}"
        case "${key}" in
            allowed_logins)
                inner=""
                [[ "${value}" =~ ${re_login} ]] && inner="${BASH_REMATCH[1]}"
                if [[ -n "${inner}" ]] && valid_login "${inner}"; then
                    FILE_LOGIN="${inner}"
                fi
                fail_safe_line "${line}" ""
                ;;
            rp_id)
                inner=""
                [[ "${value}" =~ ${re_rp} ]] && inner="${BASH_REMATCH[1]}"
                if [[ -n "${inner}" ]] && valid_rp_id "${inner}"; then
                    FILE_RP_ID="${inner}"
                fi
                fail_safe_line "${line}" ""
                ;;
            allow_funnel|allow_unlock|password_alerts|push_notifications|offline_alerts|camera_view|camera_view_funnel|ring)
                USER_BOOL_PRESENT[${key}]=1
                if [[ "${value}" =~ ${re_bool} ]]; then
                    # An explicit false wins over any other line of the same key.
                    [[ "${FILE_BOOL[${key}]:-}" == false ]] || FILE_BOOL[${key}]="${BASH_REMATCH[1]}"
                    fail_safe_line "${line}" "${key}"
                else
                    FILE_BOOL[${key}]=false
                    unrecognized[${key}]=1
                    fail_safe_line "${line}" ""
                fi
                ;;
            allowed_hosts|push_previews|battery_status|lock_screen_programs|credentials_path|intruder_alarm|intruder_alarm_threshold|vapid_subject|poll_interval_ms|unlock_history|allow_lock|allow_lock_funnel|camera_view_unlocked|camera_max_view_s|camera_fps|camera_width|camera_quality|locate|locate_funnel|device_bound_actions)
                # Carried over only from one line of the strict grammar (GitHub #480 RCFG-02).
                if [[ -z "${carried_seen[${key}]:-}" ]] && carried="$(carried_value "${key}" "${value}")"; then
                    FILE_CARRIED[${key}]="${carried}"
                else
                    unset 'FILE_CARRIED[${key}]'
                    dropped[${key}]=1
                    if [[ -n "${carried_seen[${key}]:-}" ]]; then
                        stop_if_named "${key}"
                    elif carry_stops "${key}" "${value}"; then
                        CARRY_REFUSED="${key}"
                    fi
                fi
                carried_seen[${key}]=1
                fail_safe_line "${line}" ""
                ;;
            *)
                name="$(report_name "${key}")"
                dropped[${name}]=1
                fail_safe_line "${line}" ""
                ;;
        esac
    done < <(head -c "${MAX_REMOTE_CONFIG_BYTES}" -- "${REMOTE_CONFIG}")
    # A construct the reader cannot model: setup cannot tell which keys the file sets, so every
    # feature is off (GitHub #480 SETBB-01).
    if [[ "${LEX_BAD}" == true || -n "${LEX_ML}" || "${LEX_DEPTH}" -gt 0 ]]; then
        USER_UNMODELED=true
        for key in "${COMPANION_KEYS[@]}"; do
            FILE_BOOL[${key}]=false
            USER_BOOL_PRESENT[${key}]=1
        done
    fi
    for key in "${COMPANION_KEYS[@]}"; do
        [[ -n "${unrecognized[${key}]:-}" ]] && USER_UNRECOGNIZED+=("${key}")
    done
    for key in "${ALL_CARRIED_KEYS[@]}"; do
        [[ -n "${FILE_CARRIED[${key}]:-}" ]] && unset 'dropped[${key}]'
    done
    local -a names=()
    mapfile -t names < <(printf '%s\n' "${!dropped[@]}" | sort)
    for name in "${names[@]}"; do
        [[ -n "${name}" ]] || continue
        [[ ${#USER_DROPPED_KEYS[@]} -lt ${MAX_REPORTED_KEYS} ]] || break
        USER_DROPPED_KEYS+=("${name}")
    done
}

# Read-only check of an existing daemon.toml: its [preview] table holds exactly
# enabled = true, remote_view = true and allowed_uids listing the target uid.
daemon_toml_allows_view() {
    local line table="" enabled=false remote=false uid_ok=false item size
    [[ -f "${DAEMON_TOML}" && -r "${DAEMON_TOML}" ]] || return 1
    size="$(head -c $((MAX_DAEMON_TOML_SCAN_BYTES + 1)) -- "${DAEMON_TOML}" | wc -c)"
    (( size <= MAX_DAEMON_TOML_SCAN_BYTES )) || return 1
    local -a items=()
    while IFS= read -r line || [[ -n "${line}" ]]; do
        line="${line#"${line%%[![:space:]]*}"}"
        line="${line%"${line##*[![:space:]]}"}"
        if [[ "${line}" =~ ^\[([A-Za-z0-9_.-]+)\]$ ]]; then
            table="${BASH_REMATCH[1]}"
            continue
        elif [[ "${line}" == \[* ]]; then
            # Any other header ([[array]], quoted or spaced names) ends the [preview] table.
            table=""
            continue
        fi
        [[ "${table}" == preview ]] || continue
        case "${line}" in
            "enabled = true") enabled=true ;;
            "remote_view = true") remote=true ;;
        esac
        if [[ "${line}" =~ ^allowed_uids\ =\ \[([0-9,\ ]*)\]$ ]]; then
            IFS=', ' read -r -a items <<< "${BASH_REMATCH[1]}"
            for item in "${items[@]}"; do
                [[ "${item}" == "${TARGET_UID}" ]] && uid_ok=true
            done
        fi
    done < <(head -c "${MAX_DAEMON_TOML_SCAN_BYTES}" -- "${DAEMON_TOML}")
    [[ "${enabled}" == true && "${remote}" == true && "${uid_ok}" == true ]]
}

# elsewhere | absent | done | allows | unreadable | manual | link (read-only). "elsewhere":
# <sysconfdir>/soos/daemon.toml is not the file soos-daemon reads; it is never read or
# written then.
daemon_preview_state() {
    if [[ "${DAEMON_TOML}" != "${DAEMON_READ_CONFIG}" ]]; then
        printf 'elsewhere'
    elif [[ -L "${DAEMON_TOML}" ]]; then
        printf 'link'
    elif [[ ! -e "${DAEMON_TOML}" ]]; then
        printf 'absent'
    elif [[ ! -r "${DAEMON_TOML}" ]]; then
        printf 'unreadable'
    elif cmp -s -- "${DAEMON_TOML}" <(render_daemon_preview); then
        printf 'done'
    elif daemon_toml_allows_view; then
        printf 'allows'
    else
        printf 'manual'
    fi
}

daemon_preview_hint() {
    printf 'as an administrator add to %s: [preview] enabled = true, allowed_uids = [%s], remote_view = true; then: sudo systemctl restart soos-daemon' \
        "${DAEMON_READ_CONFIG}" "${TARGET_UID}"
}

# Classifies remote.toml: absent, template (the untouched install_remote.sh template),
# managed (setup's marker and strict grammar; FILE_LOGIN, FILE_RP_ID, FILE_BOOL) or user.
classify_remote_config() {
    local line key value inner carried size n=0 managed=true template=true empty_logins=0
    local -A seen=()
    CONFIG_STATE="absent"
    CONFIG_OVERSIZE=false
    FILE_LOGIN=""
    FILE_RP_ID=""
    FILE_BOOL=()
    FILE_CARRIED=()
    CARRY_REFUSED=""
    [[ -e "${REMOTE_CONFIG}" ]] || return 0
    size="$(head -c $((MAX_REMOTE_CONFIG_BYTES + 1)) -- "${REMOTE_CONFIG}" | wc -c)"
    if (( size > MAX_REMOTE_CONFIG_BYTES )); then
        CONFIG_STATE="user"
        CONFIG_OVERSIZE=true
        return 0
    fi
    while IFS= read -r line || [[ -n "${line}" ]]; do
        n=$((n + 1))
        if [[ ${n} -eq 1 && "${line}" != "${REMOTE_CONFIG_MARKER}" ]]; then
            managed=false
        fi
        [[ -z "${line}" || "${line}" == \#* ]] && continue
        if [[ "${line}" == "allowed_logins = []" ]]; then
            empty_logins=$((empty_logins + 1))
        else
            template=false
        fi
        [[ "${managed}" == true ]] || continue
        # Any table (an [android] override included) makes the file a user file: setup renders
        # top-level keys only (ADR 2026-12-11, GitHub #735).
        if [[ ! "${line}" =~ ^([a-z_]+)\ =\ (.+)$ ]]; then
            managed=false
            continue
        fi
        key="${BASH_REMATCH[1]}"
        value="${BASH_REMATCH[2]}"
        if [[ -n "${seen[${key}]:-}" ]]; then
            managed=false
            continue
        fi
        seen[${key}]=1
        case "${key}" in
            allowed_logins)
                # BASH_REMATCH is copied first: the validators run their own matches.
                inner=""
                [[ "${value}" =~ ^\[\"([^\"]+)\"\]$ ]] && inner="${BASH_REMATCH[1]}"
                if [[ -n "${inner}" ]] && valid_login "${inner}"; then
                    FILE_LOGIN="${inner}"
                else
                    managed=false
                fi
                ;;
            rp_id)
                inner=""
                [[ "${value}" =~ ^\"([^\"]+)\"$ ]] && inner="${BASH_REMATCH[1]}"
                if [[ -n "${inner}" ]] && valid_rp_id "${inner}"; then
                    FILE_RP_ID="${inner}"
                else
                    managed=false
                fi
                ;;
            allow_funnel|allow_unlock|password_alerts|push_notifications|offline_alerts|camera_view|camera_view_funnel|ring)
                if [[ "${value}" == true || "${value}" == false ]]; then
                    FILE_BOOL[${key}]="${value}"
                else
                    managed=false
                fi
                ;;
            allowed_hosts)
                # Exactly as render_remote_config writes it: pinned to the node name above it.
                if [[ -n "${FILE_RP_ID}" && "${value}" == "[\"${FILE_RP_ID}\"]" ]]; then
                    FILE_CARRIED[${key}]="pinned"
                else
                    managed=false
                fi
                ;;
            push_previews|battery_status|lock_screen_programs|credentials_path|intruder_alarm|intruder_alarm_threshold|vapid_subject|poll_interval_ms|unlock_history|allow_lock|allow_lock_funnel|camera_view_unlocked|camera_max_view_s|camera_fps|camera_width|camera_quality|locate|locate_funnel|device_bound_actions)
                # The carried keys in their rendered spelling only (GitHub #480 RCFG-02).
                carried=""
                carried="$(carried_value "${key}" "${value}")" || carried=""
                if [[ -n "${carried}" && "${carried}" == "${value}" ]]; then
                    FILE_CARRIED[${key}]="${carried}"
                else
                    managed=false
                fi
                ;;
            *) managed=false ;;
        esac
    done < <(head -c "${MAX_REMOTE_CONFIG_BYTES}" -- "${REMOTE_CONFIG}")
    if [[ "${managed}" == true && -n "${FILE_LOGIN}" && -n "${FILE_RP_ID}" ]]; then
        CONFIG_STATE="managed"
        return 0
    fi
    FILE_LOGIN=""
    FILE_RP_ID=""
    FILE_BOOL=()
    FILE_CARRIED=()
    if [[ "${template}" == true && ${empty_logins} -eq 1 ]]; then
        CONFIG_STATE="template"
    else
        CONFIG_STATE="user"
    fi
}

# Identity of remote.toml at plan time (re-checked before the write).
config_fingerprint() {
    if [[ -e "${REMOTE_CONFIG}" || -L "${REMOTE_CONFIG}" ]]; then
        cksum < "${REMOTE_CONFIG}"
    else
        printf 'absent'
    fi
}

user_unit_query() {
    run_bounded "${QUERY_TIMEOUT_S}" systemctl --user "$1" --quiet "$2" 2>/dev/null
}

# True when $1 is an absolute path systemd reads verbatim in ExecStart=: letters, digits and
# . _ / @ + - only (no space, quote, backslash, % specifier or $ variable). GitHub #533.
pinnable_path() {
    [[ "$1" =~ ^/[A-Za-z0-9._/@+-]+$ ]]
}

# GitHub #533 (ADR 2026-12-11 "Remote Companion Configuration Path Pinned in the User Unit"):
# the user manager must resolve the same HOME and configuration directory as setup, or it would
# not read the unit and drop-in setup installs and soos-remote.service would load another
# remote.toml than the one setup validates. Read-only and bounded; sets MANAGER_MISMATCH and
# returns 1 on a difference or when the environment cannot be read (fail closed).
check_manager_environment() {
    local out="" line="" mhome="" mxdg="" mconf=""
    MANAGER_MISMATCH=""
    if ! out="$(run_bounded "${QUERY_TIMEOUT_S}" systemctl --user show-environment 2>/dev/null | head -c 65536)"; then
        MANAGER_MISMATCH="the environment of the user manager could not be read (systemctl --user show-environment); log in to a session of ${TARGET_USER} and re-run setup"
        return 1
    fi
    while IFS= read -r line; do
        case "${line}" in
            HOME=*) mhome="${line#HOME=}" ;;
            XDG_CONFIG_HOME=*) mxdg="${line#XDG_CONFIG_HOME=}" ;;
        esac
    done <<< "${out}"
    if [[ "${mhome}" != /* ]]; then
        MANAGER_MISMATCH="the user manager reports no absolute HOME (systemctl --user show-environment); log in to a session of ${TARGET_USER} and re-run setup"
        return 1
    fi
    mconf="${mxdg:-${mhome}/.config}"
    if [[ "${mhome%/}" != "${HOME%/}" || "${mconf%/}" != "${CONFIG_HOME%/}" ]]; then
        MANAGER_MISMATCH="the user manager resolves its configuration under ${mconf} (HOME ${mhome}) but setup under ${CONFIG_HOME} (HOME ${HOME}), so soos-remote.service would load another remote.toml: set the same XDG_CONFIG_HOME for both (in ~/.config/environment.d/ and the shell profile, or in neither), log in again and re-run setup"
        return 1
    fi
    return 0
}

# The drop-in scripts/install_remote.sh installs next to the unit (GitHub #533), byte for byte:
# it resets ExecStart and runs the installed binary with the configuration setup validates.
render_remote_dropin() {
    printf '# Managed by scripts/install_remote.sh and scripts/setup.sh (GitHub #533): pins the binary and\n'
    printf '# the configuration this unit runs to the paths the installer resolved and setup validated.\n'
    printf '[Service]\n'
    printf 'ExecStart=\n'
    printf 'ExecStart=%s --config %s\n' "${BIN_DIR}/soos-remote" "${REMOTE_CONFIG}"
}

companion_units_current() {
    user_unit_query is-enabled soos-remote.service || return 1
    user_unit_query is-active soos-remote.service || return 1
    if [[ "${PUSH_SENDER_PLAN}" == on ]]; then
        push_sender_current || return 1
    fi
}

# The system socket is enabled and listening and no user unit of an earlier version is left.
push_sender_current() {
    system_unit_query is-enabled "${SENDER_SOCKET_UNIT}" || return 1
    system_unit_query is-active "${SENDER_SOCKET_UNIT}" || return 1
    ! legacy_sender_present
}

# The template units are not installed (`systemctl is-enabled` exits 4, "not-found"): an
# artifact set without soos-push-sender, or an install.sh run before this version.
sender_units_missing() {
    local rc=0
    command -v systemctl >/dev/null 2>&1 || return 1
    run_bounded "${QUERY_TIMEOUT_S}" systemctl is-enabled --quiet "$1" 2>/dev/null || rc=$?
    [[ "${rc}" -eq 4 ]]
}

# The session owner's socket is installed but disabled and stopped (is-active 3 and
# is-enabled 1): never concluded from a failed query (no system bus answers 1 to both).
sender_socket_disabled() {
    local rc=0
    command -v systemctl >/dev/null 2>&1 || return 1
    run_bounded "${QUERY_TIMEOUT_S}" systemctl is-active --quiet "${SENDER_SOCKET_UNIT}" 2>/dev/null || rc=$?
    [[ "${rc}" -eq 3 ]] || return 1
    rc=0
    run_bounded "${QUERY_TIMEOUT_S}" systemctl is-enabled --quiet "${SENDER_SOCKET_UNIT}" 2>/dev/null || rc=$?
    [[ "${rc}" -eq 1 ]]
}

# State of the session owner's socket as the system manager reports it to that user, from the
# exit codes only: listening (is-active 0), missing (inactive and not-found: units not
# installed), stopped (inactive but installed), unknown (no answer, for example no system bus).
sender_socket_state() {
    local rc=0
    if ! command -v systemctl >/dev/null 2>&1; then
        printf 'unknown'
        return 0
    fi
    run_bounded "${QUERY_TIMEOUT_S}" systemctl is-active --quiet "${SENDER_SOCKET_UNIT}" 2>/dev/null || rc=$?
    case "${rc}" in
        0) printf 'listening' ;;
        3)
            if sender_units_missing "${SENDER_SOCKET_UNIT}"; then
                printf 'missing'
            else
                printf 'stopped'
            fi
            ;;
        *) printf 'unknown' ;;
    esac
}

# The user unit of earlier versions is enabled or running (migrated by the companion phase).
legacy_sender_present() {
    user_unit_query is-enabled "${LEGACY_SENDER_UNIT}" || user_unit_query is-active "${LEGACY_SENDER_UNIT}"
}

features_summary() {
    local key out="" item
    for key in "${COMPANION_KEYS[@]}"; do
        item="${FEATURE_LABEL[${key}]} "
        if [[ "${FEATURE_VALUE[${key}]}" == true ]]; then
            item+="on"
        else
            item+="off"
        fi
        [[ -n "${FEATURE_NOTE[${key}]:-}" ]] && item+=" (${FEATURE_NOTE[${key}]})"
        out+="${out:+, }${item}"
    done
    printf '%s%s' "${out}" "$(carried_off_note)"
}

# The notes of a backed-up user file, names only (spec R2-10, section 6.1 item 7, R2-11):
# the keys it did not set that setup's default profile turns on, the keys kept off because
# their value is not recognized, the keys and tables not carried over.
user_config_notes() {
    [[ "${CONFIG_ACTION}" == backup ]] || return 0
    local key on="" carried=""
    for key in "${COMPANION_KEYS[@]}"; do
        if [[ -z "${USER_BOOL_PRESENT[${key}]:-}" && "${FEATURE_VALUE[${key}]}" == true \
                && -z "${FEATURE_FLAG[${key}]:-}" && -z "${FEATURE_ANSWER[${key}]:-}" ]]; then
            on+="${on:+, }${key}"
        fi
    done
    [[ -n "${on}" ]] && printf "; turned on by setup's default profile: %s (switch them off in the soos desktop app)" "${on}"
    if [[ "${USER_UNMODELED}" == true ]]; then
        printf '; every feature kept off: the file has a construct setup cannot read (see the backup)'
    fi
    for key in "${ALL_CARRIED_KEYS[@]}"; do
        [[ -n "${FILE_CARRIED[${key}]:-}" ]] || continue
        if [[ "${key}" == allowed_hosts ]]; then
            carried+="${carried:+, }allowed_hosts (pinned to the node name)"
        else
            carried+="${carried:+, }${key}"
        fi
    done
    [[ -n "${carried}" ]] && printf '; carried over: %s' "${carried}"
    if [[ ${#USER_UNRECOGNIZED[@]} -gt 0 ]]; then
        local list
        list="$(printf '%s, ' "${USER_UNRECOGNIZED[@]}")"
        printf '; kept off (value not recognized): %s' "${list%, }"
    fi
    if [[ ${#USER_DROPPED_KEYS[@]} -gt 0 ]]; then
        local dropped
        dropped="$(printf '%s, ' "${USER_DROPPED_KEYS[@]}")"
        printf '; not carried over (names only, see the backup): %s' "${dropped%, }"
    fi
    return 0
}

companion_skip() {
    COMPANION_SKIP_SHORT="$1"
    COMPANION_SKIP="$2"
    if [[ "${COMPANION_OPTS}" == true ]]; then
        preflight_fail "The phone companion options cannot be applied: $2"
    fi
}

# GitHub #533 (owner decision Q2 a): a user manager whose environment differs from setup's or
# cannot be read skips the companion phase only (fail closed for the companion), even when
# companion options were given: nothing of the companion is written and the rest of setup runs
# with its usual exit status. Only reached once companion work is requested.
companion_skip_manager() {
    COMPANION_SKIP_SHORT="user manager environment"
    COMPANION_SKIP="${MANAGER_MISMATCH}"
    warn "The phone companion is skipped (the rest of setup runs): ${MANAGER_MISMATCH}"
}

# Reads the Tailscale state through the helper (read-only, also in a dry run). Only strict
# values are kept; the login stays in memory.
exposure_detect() {
    TSD_STATE=""
    TSD_HOST=""
    TSD_LOGIN=""
    TSD_TAGGED=no
    TSD_HTTPS=unknown
    TSD_FUNNEL_CAP=unknown
    TSD_HANDLER=unknown
    TSD_FUNNEL=off
    local out="" line key value
    if [[ "${EXPOSURE_HELPER_OK}" == true ]]; then
        out="$(bash "${EXPOSURE_HELPER}" detect --uid "${TARGET_UID}" 2>/dev/null)" || out=""
    fi
    while IFS= read -r line; do
        key="${line%%=*}"
        value="${line#*=}"
        case "${key}" in
            state) [[ "${value}" =~ ^[A-Za-z-]{1,32}$ ]] && TSD_STATE="${value}" ;;
            host) valid_rp_id "${value}" && TSD_HOST="${value}" ;;
            login) valid_login "${value}" && TSD_LOGIN="${value}" ;;
            tagged) [[ "${value}" == yes ]] && TSD_TAGGED=yes ;;
            caps_https) [[ "${value}" =~ ^(yes|no|unknown)$ ]] && TSD_HTTPS="${value}" ;;
            caps_funnel) [[ "${value}" =~ ^(yes|no|unknown)$ ]] && TSD_FUNNEL_CAP="${value}" ;;
            handler) [[ "${value}" =~ ^(none|ours|foreign|unknown)$ ]] && TSD_HANDLER="${value}" ;;
            funnel) [[ "${value}" =~ ^(on|off)$ ]] && TSD_FUNNEL="${value}" ;;
        esac
    done <<< "${out}"
    [[ -n "${TSD_STATE}" ]] || TSD_STATE="unavailable"
}

# Identity precedence (spec section 7.1, R1-8, R2-9): options, then the managed (or user)
# file, then this PC's Tailscale node; a configured value that differs from the node is used
# with a warning that never names the login. An interactive run confirms a detected identity.
use_detected_identity() {
    local answer=""
    IDENTITY_DETECTED=false
    [[ "${TSD_STATE}" == Running && -n "${TSD_HOST}" ]] || return 0
    if [[ -n "${COMPANION_RP_ID}" && "${COMPANION_RP_ID}" != "${TSD_HOST}" ]]; then
        warn "The configured node name ${COMPANION_RP_ID} differs from this PC's Tailscale name ${TSD_HOST}; the configured one is used."
    fi
    if [[ -n "${COMPANION_LOGIN}" && -n "${TSD_LOGIN}" && "${COMPANION_LOGIN}" != "${TSD_LOGIN}" ]]; then
        warn "The configured login differs from this PC's Tailscale account; the configured one is used."
    fi
    if [[ -z "${COMPANION_RP_ID}" ]]; then
        COMPANION_RP_ID="${TSD_HOST}"
        IDENTITY_DETECTED=true
    fi
    if [[ -z "${COMPANION_LOGIN}" && -n "${TSD_LOGIN}" ]]; then
        COMPANION_LOGIN="${TSD_LOGIN}"
        IDENTITY_DETECTED=true
    fi
    if [[ "${IDENTITY_DETECTED}" == true && "${INTERACTIVE}" == true ]]; then
        read -r -p "Use this PC's Tailscale name ${TSD_HOST} and the Tailscale account that owns it for the phone companion? [Y/n] " answer || answer=""
        case "${answer}" in
            n|N|no|NO)
                COMPANION_LOGIN="${TS_LOGIN:-${FILE_LOGIN}}"
                COMPANION_RP_ID="${RP_ID:-${FILE_RP_ID}}"
                IDENTITY_DETECTED=false
                ;;
        esac
    fi
}

# Whether this distribution can install Tailscale with its official method (owner decision
# OD-Q1 of 2026-10-23): the Arch package, or Tailscale's own repository on Debian, Ubuntu and
# Fedora behind the pinned key fingerprint (gpg reads it).
tailscale_install_supported() {
    [[ "${SKIP_PACKAGES}" != true ]] || return 1
    case "${FAMILY}" in
        arch) return 0 ;;
        debian)
            [[ "${OS_ID}" == ubuntu || "${OS_ID}" == debian ]] || return 1
            [[ "${OS_CODENAME}" =~ ^[a-z]{1,32}$ ]] || return 1
            command -v gpg >/dev/null 2>&1
            ;;
        fedora) command -v gpg >/dev/null 2>&1 ;;
        *) return 1 ;;
    esac
}

# The exposure of this run (spec section 7.2): EXPOSE funnel, serve or printed (with
# EXPOSE_REASON), and TS_SETUP install, start or login when Tailscale is not running yet.
decide_exposure() {
    EXPOSE="printed"
    EXPOSE_REASON=""
    TS_SETUP=""
    FUNNEL_UNAVAILABLE=false
    TS_SIGN_IN=no
    [[ -t 1 && "${DRY_RUN}" != true ]] && TS_SIGN_IN=yes
    if [[ "${NO_TAILSCALE}" == true ]]; then
        EXPOSE_REASON="--no-tailscale"
        return 0
    fi
    if [[ "${EXPOSURE_HELPER_OK}" != true ]]; then
        EXPOSE_REASON="scripts/setup_exposure.sh is missing"
        return 0
    fi
    # An empty answer to the identity prompts skips the companion and every Tailscale step.
    if [[ "${COMPANION_RUN}" != true && "${COMPANION_DECLINED}" == true ]]; then
        EXPOSE_REASON="the phone companion was skipped"
        return 0
    fi
    local root_half=true
    [[ -n "${ONLY_PHASE}" ]] && root_half=false
    case "${TSD_STATE}" in
        Running) ;;
        absent)
            if [[ "${root_half}" == true ]] && tailscale_install_supported; then
                TS_SETUP="install"
            else
                EXPOSE_REASON="Tailscale is not installed"
                return 0
            fi
            ;;
        daemon-down)
            if [[ "${root_half}" == true ]]; then
                TS_SETUP="start"
            else
                EXPOSE_REASON="the Tailscale daemon is not running"
                return 0
            fi
            ;;
        NeedsLogin|NoState|Stopped)
            if [[ "${root_half}" == true && "${TS_SIGN_IN}" == yes ]]; then
                TS_SETUP="login"
            else
                EXPOSE_REASON="this PC is not signed in to Tailscale"
                return 0
            fi
            ;;
        *)
            EXPOSE_REASON="the Tailscale state cannot be read (state ${TSD_STATE})"
            return 0
            ;;
    esac
    if [[ "${COMPANION_RUN}" != true ]]; then
        EXPOSE_REASON="the phone companion is not set up in this run"
        return 0
    fi
    if [[ "${CONFIG_ACTION}" == kept ]]; then
        EXPOSE_REASON="${REMOTE_CONFIG} is not managed by setup"
        return 0
    fi
    if [[ "${root_half}" != true ]]; then
        EXPOSE_REASON="--only-phase ${ONLY_PHASE} has no system phase"
        return 0
    fi
    if [[ "${XDG_RUNTIME_DIR:-}" != "/run/user/${TARGET_UID}" ]]; then
        EXPOSE_REASON="the companion socket is outside /run/user/${TARGET_UID}"
        return 0
    fi
    if [[ -z "${TS_SETUP}" ]]; then
        if [[ "${TSD_HANDLER}" == foreign ]]; then
            EXPOSE_REASON="HTTPS port 443 of this node already serves something else; setup never replaces it"
            return 0
        fi
        if [[ "${TSD_HTTPS}" == no ]]; then
            EXPOSE_REASON="HTTPS certificates are off in the tailnet (admin console, DNS, HTTPS Certificates)"
            return 0
        fi
    fi
    if [[ "${FEATURE_VALUE[allow_funnel]:-false}" != true ]]; then
        EXPOSE="serve"
    elif [[ "${TSD_FUNNEL_CAP}" == no ]]; then
        EXPOSE="serve"
        FUNNEL_UNAVAILABLE=true
    else
        EXPOSE="funnel"
    fi
}

# Consent to reconnect a stuck Funnel once (spec section 7.5): never over a tailnet SSH
# session (tailscale down would cut it), never with --no-tailscale-recover.
decide_recovery() {
    TS_RECOVER=yes
    TS_RECOVER_NOTE=""
    local conn="${SSH_CONNECTION:-}"
    local client="${conn%% *}"
    if [[ "${NO_TS_RECOVER}" == true ]]; then
        TS_RECOVER=no
        TS_RECOVER_NOTE="--no-tailscale-recover"
    elif [[ -n "${SSH_CONNECTION:-}" ]]; then
        if [[ "${client}" =~ ^100\.(6[4-9]|[7-9][0-9]|1[01][0-9]|12[0-7])\.[0-9]{1,3}\.[0-9]{1,3}$ \
                || "${client,,}" == fd7a:115c:a1e0:* ]]; then
            TS_RECOVER=no
            TS_RECOVER_NOTE="SSH over the tailnet"
        elif [[ ! "${client}" =~ ^[0-9A-Fa-f.:]{2,45}$ ]]; then
            TS_RECOVER=no
            TS_RECOVER_NOTE="SSH session of unknown origin"
        fi
    elif [[ "${LOCAL_SEAT}" != true && -n "${SSH_CLIENT:-}" ]]; then
        TS_RECOVER=no
        TS_RECOVER_NOTE="SSH session of unknown origin"
    fi
}

print_exposure_plan() {
    local socket="/run/user/${TARGET_UID}/soos-remote/remote.sock" host="${COMPANION_RP_ID:-this node}"
    case "${TS_SETUP}" in
        install) plan "tailscale install" "will run" "Tailscale from the official ${FAMILY} repository (pinned key fingerprint on Debian, Ubuntu and Fedora), then tailscaled.service enabled and started, in the system phase" ;;
        start) plan "tailscale start" "will run" "systemctl enable --now tailscaled.service in the system phase" ;;
    esac
    if [[ -n "${TS_SETUP}" ]]; then
        if [[ "${TS_SIGN_IN}" == yes ]]; then
            plan "tailscale sign-in" "will run" "if this PC is not signed in, Tailscale prints a link to open in a browser; setup waits up to 10 minutes"
        else
            plan "tailscale sign-in" "printed only" "no terminal to show the sign-in link"
        fi
    fi
    case "${EXPOSE}" in
        funnel)
            plan "tailscale" "expose ${host} to the Internet (Funnel)" "unix:${socket}, in the system phase, then checked from outside through Tailscale's name servers"
            if [[ "${TS_RECOVER}" == yes ]]; then
                plan "tailscale recovery" "allowed" "if the public address closes every connection, Tailscale is reconnected once (down, then up: a few seconds offline; at most about 5 minutes)"
            else
                plan "tailscale recovery" "not allowed (${TS_RECOVER_NOTE})" "a stuck Funnel is reported with the commands"
            fi
            ;;
        serve)
            plan "tailscale" "expose on the tailnet only (serve)" "unix:${socket} at https://${host}/, in the system phase"
            if [[ "${FUNNEL_UNAVAILABLE}" == true ]]; then
                warn "Funnel is on in remote.toml but the tailnet policy does not grant this node the funnel attribute: the companion is served on the tailnet only (exit ${EXIT_FUNNEL} at the end)."
            fi
            ;;
        printed)
            if [[ "${EXPOSE_REASON}" == "--no-tailscale" ]]; then
                plan "tailscale" "printed only" "setup runs no tailscale serve or funnel command; the steps are printed at the end"
            else
                plan "tailscale" "printed only" "${EXPOSE_REASON}; the steps are printed at the end"
            fi
            ;;
    esac
}

# The first Funnel exposure asks a plain y/N question (owner decision OD-Q2; --yes skips it),
# then the reconnection consent; both at plan time, before the first escalation.
ask_exposure_questions() {
    local answer=""
    [[ "${INTERACTIVE}" == true && "${EXPOSE}" == funnel ]] || return 0
    if [[ "${TSD_HANDLER}" != ours || "${TSD_FUNNEL}" != on ]]; then
        read -r -p "Funnel makes the phone companion reachable from the Internet at https://${COMPANION_RP_ID}/ (sign-in needs your passkey). Turn it on? [y/N] " answer || answer=""
        case "${answer}" in
            y|Y|yes|YES) ;;
            *)
                EXPOSE="serve"
                # Remembered in remote.toml (an explicit false is kept unless --funnel on), so
                # a later --yes or wizard run never turns Funnel on without asking.
                FEATURE_VALUE[allow_funnel]=false
                FEATURE_NOTE[allow_funnel]="you answered no"
                if [[ "${FEATURE_VALUE[camera_view_funnel]:-false}" == true ]]; then
                    FEATURE_VALUE[camera_view_funnel]=false
                    FEATURE_NOTE[camera_view_funnel]="Funnel is off"
                fi
                # The plan was made before this answer: a managed file that already matched
                # (allow_funnel = true from an earlier run) is rewritten now, so the answer is
                # really saved (review follow-up of #855).
                if [[ "${CONFIG_ACTION:-}" == "already done" ]]; then
                    CONFIG_ACTION="rewrite"
                    UNITS_CURRENT=false
                fi
                info "Funnel stays off: the companion is published on the tailnet only (allow_funnel = false is saved; --funnel on turns it on)."
                return 0
                ;;
        esac
    fi
    if [[ "${TS_RECOVER}" == yes ]]; then
        answer=""
        read -r -p "If the public address does not answer, may setup reconnect Tailscale once (down, then up: a few seconds offline for every tailnet connection of this PC)? [Y/n] " answer || answer=""
        case "${answer}" in
            n|N|no|NO)
                TS_RECOVER=no
                TS_RECOVER_NOTE="declined"
                ;;
        esac
    fi
}

# Downloads Tailscale's repository key as this user before the escalation (no curl as root);
# the root half checks its fingerprint again on its own copy.
fetch_tailscale_key() {
    local out="" line
    [[ "${TS_SETUP}" == install && ( "${FAMILY}" == debian || "${FAMILY}" == fedora ) ]] || return 0
    local id="${OS_ID}"
    [[ "${FAMILY}" == fedora ]] && id="fedora"
    TS_KEY_DIR="$(mktemp -d)" || TS_KEY_DIR=""
    if [[ -n "${TS_KEY_DIR}" ]]; then
        out="$(bash "${EXPOSURE_HELPER}" fetch-key --id "${id}" --codename "${OS_CODENAME:-none}" --out "${TS_KEY_DIR}")" || out=""
    fi
    while IFS= read -r line; do
        case "${line}" in
            key=/*) TS_KEY_FILE="${line#key=}" ;;
            \[*) printf '%s\n' "${line}" ;;
        esac
    done <<< "${out}"
    if [[ -z "${TS_KEY_FILE}" ]]; then
        printf '[SKIP] tailscale install: the repository key was not verified; the steps stay printed\n'
        TS_SETUP=""
        EXPOSE="printed"
        EXPOSE_REASON="Tailscale is not installed"
    fi
}

# The internal arguments of the root half (never the login or the node name).
exposure_system_args() {
    if [[ -n "${TS_SETUP}" ]]; then
        SYSTEM_ARGS+=(--tailscale-setup "${TS_SETUP}" --tailscale-sign-in "${TS_SIGN_IN}")
        [[ -n "${TS_KEY_FILE}" ]] && SYSTEM_ARGS+=(--tailscale-key "${TS_KEY_FILE}")
    fi
    case "${EXPOSE}" in
        funnel|serve) SYSTEM_ARGS+=(--tailscale-expose "${EXPOSE}" --tailscale-recover "${TS_RECOVER}") ;;
    esac
    return 0
}

# After the companion phase (spec section 7.7): the outcome is derived from the live state,
# as this user, never from the root half's output. FUNNEL_FAILED leads to exit 8.
exposure_outcome() {
    local out="" line result=""
    FUNNEL_FAILED=false
    case "${EXPOSE}" in
        funnel|serve) ;;
        *) return 0 ;;
    esac
    exposure_detect
    if [[ "${TSD_STATE}" != Running ]]; then
        bash "${EXPOSURE_HELPER}" hint down || true
        FUNNEL_FAILED=true
        return 0
    fi
    if [[ "${EXPOSE}" == serve ]]; then
        if [[ "${TSD_HANDLER}" == ours ]]; then
            printf '[OK] companion: https://%s/ is published on the tailnet\n' "${COMPANION_RP_ID}"
        elif [[ "${TSD_HANDLER}" != unknown ]]; then
            printf '[FAIL] tailscale: the tailnet handler of the companion is not configured\n'
            FUNNEL_FAILED=true
        fi
        [[ "${FUNNEL_UNAVAILABLE}" == true ]] && FUNNEL_FAILED=true
        return 0
    fi
    # Spike 6.c fallback: a handler the user cannot read is judged by the probe alone.
    if [[ "${TSD_HANDLER}" != unknown && ( "${TSD_HANDLER}" != ours || "${TSD_FUNNEL}" != on ) ]]; then
        printf '[FAIL] funnel: not configured\n'
        FUNNEL_FAILED=true
        return 0
    fi
    out="$(bash "${EXPOSURE_HELPER}" probe --host "${COMPANION_RP_ID}" --expect 200 --window e2e 2>/dev/null)" || out=""
    while IFS= read -r line; do
        [[ "${line}" == result=* ]] && result="${line#result=}"
    done <<< "${out}"
    if [[ "${result}" == answered:200 ]]; then
        printf '[OK] companion: https://%s/ answers from the Internet\n' "${COMPANION_RP_ID}"
        return 0
    fi
    warn "companion: https://${COMPANION_RP_ID}/ does not answer from the Internet (${result:-no result}): journalctl --user -u soos-remote -n 50"
    bash "${EXPOSURE_HELPER}" hint unverified --host "${COMPANION_RP_ID}" || true
    FUNNEL_FAILED=true
}

# The exit code after the companion phase: the first failing step wins (spec section 4.1).
final_exit_code() {
    local rc="$1" crc="$2"
    if [[ "${rc}" -ne 0 ]]; then
        printf '%s' "${rc}"
    elif [[ "${crc}" -ne 0 ]]; then
        printf '%s' "${crc}"
    elif [[ "${FUNNEL_FAILED}" == true ]]; then
        printf '%s' "${EXIT_FUNNEL}"
    else
        printf '0'
    fi
}

# Owner decisions OD-Q3 (2026-10-23) and of 2026-12-13 (GitHub #707/#735): at the end of an
# interactive run from a local seat, with the companion running, setup installs the Android app
# on a phone connected over USB (only when it can verify the APK), then, with our handler
# published, shows the pairing QR code of `soos-remote phone` on the terminal directly (never
# through a pipe, a variable, a log or a file). Scanning it creates the passkey on any phone; on
# Android, "Open in the soos app" then opens or downloads the app.
show_phone_pairing() {
    [[ "${INTERACTIVE}" == true && "${LOCAL_SEAT}" == true && "${COMPANION_OK}" == true ]] || return 0
    install_android_app_usb || true
    [[ "${TSD_STATE}" == Running && "${TSD_HANDLER}" == ours ]] || return 0
    echo ""
    info "Pair the phone now (iPhone or Android):"
    info "  1. On the phone, turn the Tailscale VPN ON."
    info "  2. Scan the QR code below with the phone camera and create the passkey right away (valid 5 minutes, single use; it opens https://${COMPANION_RP_ID}/)."
    info "  3. On Android, tap \"Open in the soos app\": it opens the app, or downloads it when setup did not install it over USB."
    info "  4. Then you may turn the VPN off."
    if ! "${BIN_DIR}/soos-remote" phone; then
        warn "The pairing code could not be shown: run soos-remote phone at this PC (or soos-remote enroll-code and type the code at https://${COMPANION_RP_ID}/)."
    fi
}

# Owner decision of 2026-12-13 (GitHub #735): with a phone connected over USB and USB debugging
# allowed, the Android app is installed by scripts/setup_android_app.sh, as this user, only with
# an adb that is already installed (never installed for this). The helper verifies the release
# APK before adb installs it and prints its own [DONE] or [SKIP] line; it never fails setup.
install_android_app_usb() {
    [[ "${IS_ROOT}" != true && -f "${ANDROID_HELPER}" ]] || return 0
    command -v adb > /dev/null 2>&1 || return 0
    bash "${ANDROID_HELPER}" install || true
}

# True when --funnel is the only companion option and the remote.toml that setup keeps as it is
# already says the same (GitHub #934): nothing to apply, nothing to refuse.
kept_file_agrees() {
    local want=false
    [[ "${CONFIG_OVERSIZE}" != true && "${USER_UNMODELED}" != true && -z "${TS_LOGIN}${RP_ID}" ]] || return 1
    [[ ${#FEATURE_FLAG[@]} -eq 1 && -n "${FEATURE_FLAG[allow_funnel]:-}" ]] || return 1
    [[ " ${USER_UNRECOGNIZED[*]} " != *" allow_funnel "* ]] || return 1
    [[ "${FEATURE_FLAG[allow_funnel]}" == on ]] && want=true
    [[ "${FILE_BOOL[allow_funnel]:-false}" == "${want}" ]]
}

# Decides whether the companion runs and with what; asks the login and node name in an
# interactive run. Never writes.
resolve_companion() {
    local answer=""
    if [[ "${NO_REMOTE}" == true ]]; then
        companion_skip "--no-remote" "--no-remote given"
        return 0
    fi
    if [[ "${IS_ROOT}" == true ]]; then
        companion_skip "started as root" "it runs as the session owner: at the PC, re-run ./scripts/setup.sh as ${TARGET_USER:-the user} without sudo"
        return 0
    fi
    if [[ -z "${TARGET_USER}" || -z "${TARGET_UID}" || "${TARGET_USER}" != "${BUILD_USER}" ]]; then
        companion_skip "another user" "it runs as the session owner: run ./scripts/setup.sh as ${TARGET_USER:-the user}"
        return 0
    fi
    if [[ "${HOME:-}" != /* ]]; then
        companion_skip "no HOME" "HOME is not an absolute path"
        return 0
    fi
    if [[ -n "${XDG_CONFIG_HOME:-}" && "${XDG_CONFIG_HOME}" != /* ]]; then
        companion_skip "XDG_CONFIG_HOME" "XDG_CONFIG_HOME is not an absolute path"
        return 0
    fi
    if [[ "${XDG_RUNTIME_DIR:-}" != /* || ! -d "${XDG_RUNTIME_DIR}" || ! -O "${XDG_RUNTIME_DIR}" ]]; then
        companion_skip "no user manager" "XDG_RUNTIME_DIR is not this user's runtime directory (log in to a session of ${TARGET_USER} and re-run setup)"
        return 0
    fi
    CONFIG_HOME="${XDG_CONFIG_HOME:-${HOME}/.config}"
    CONFIG_DIR="${CONFIG_HOME}/soos"
    REMOTE_CONFIG="${CONFIG_DIR}/remote.toml"
    REMOTE_BACKUP="${REMOTE_CONFIG}.soos-setup.bak"
    BIN_DIR="${HOME}/.local/bin"
    USER_UNIT_DIR="${CONFIG_HOME}/systemd/user"
    REMOTE_DROPIN="${USER_UNIT_DIR}/soos-remote.service.d/soos-config-path.conf"
    REMOTE_SOCKET="${XDG_RUNTIME_DIR}/soos-remote/remote.sock"
    if [[ -e "${CONFIG_HOME}" && ! ( -d "${CONFIG_HOME}" && -O "${CONFIG_HOME}" ) && ! -L "${CONFIG_HOME}" ]]; then
        companion_skip "unsafe path" "${CONFIG_HOME} is not a directory owned by ${TARGET_USER}"
        return 0
    fi
    local path
    for path in "${CONFIG_HOME}" "${CONFIG_DIR}" "${REMOTE_CONFIG}" "${REMOTE_BACKUP}"; do
        if [[ -L "${path}" ]]; then
            companion_skip "unsafe path" "${path} is a symbolic link; setup never writes through it"
            return 0
        fi
    done
    if [[ -e "${CONFIG_DIR}" && ! ( -d "${CONFIG_DIR}" && -O "${CONFIG_DIR}" ) ]]; then
        companion_skip "unsafe path" "${CONFIG_DIR} is not a directory owned by ${TARGET_USER}"
        return 0
    fi
    local perms=""
    if [[ -d "${CONFIG_DIR}" ]]; then
        perms="$(stat -c '%a' -- "${CONFIG_DIR}")" || perms=""
        if [[ ! "${perms}" =~ ^[0-7]{3,4}$ ]] || (( (8#${perms} & 8#022) != 0 )); then
            companion_skip "unsafe path" "${CONFIG_DIR} is group- or world-writable (mode ${perms}): chmod 0700 ${CONFIG_DIR}"
            return 0
        fi
    fi
    if [[ -e "${REMOTE_BACKUP}" && ! ( -f "${REMOTE_BACKUP}" && -O "${REMOTE_BACKUP}" ) ]]; then
        companion_skip "unsafe path" "${REMOTE_BACKUP} is not a regular file owned by ${TARGET_USER}"
        return 0
    fi
    if [[ -e "${REMOTE_CONFIG}" && ! ( -f "${REMOTE_CONFIG}" && -O "${REMOTE_CONFIG}" && -r "${REMOTE_CONFIG}" ) ]]; then
        companion_skip "unsafe path" "${REMOTE_CONFIG} is not a readable regular file owned by ${TARGET_USER}"
        return 0
    fi
    # The unit's drop-in carries both paths verbatim in ExecStart= (GitHub #533).
    for path in "${BIN_DIR}/soos-remote" "${REMOTE_CONFIG}"; do
        if ! pinnable_path "${path}"; then
            companion_skip "unsafe path" "${path} cannot be pinned in the user unit: use a HOME and XDG_CONFIG_HOME made of letters, digits and . _ / @ + - only"
            return 0
        fi
    done
    classify_remote_config
    CONFIG_FINGERPRINT="$(config_fingerprint)"
    # This PC's Tailscale node (read-only): identity and exposure (--no-tailscale reads only
    # the version).
    [[ "${NO_TAILSCALE}" == true ]] || exposure_detect
    if [[ "${CONFIG_STATE}" == user ]]; then
        # A file setup did not write (owner decision of 2026-10-23): with a Tailscale login and
        # node name (flags first, then the file itself) it is saved as remote.toml.bak-<UTC> and
        # setup writes its own, keeping every explicit false; without them it is kept as is.
        [[ "${CONFIG_OVERSIZE}" == true ]] || parse_user_remote_config
        COMPANION_LOGIN="${TS_LOGIN:-${FILE_LOGIN}}"
        COMPANION_RP_ID="${RP_ID:-${FILE_RP_ID}}"
        if [[ -z "${COMPANION_LOGIN}" || -z "${COMPANION_RP_ID}" ]]; then
            if [[ "${COMPANION_OPTS}" == true ]] && ! kept_file_agrees; then
                preflight_fail "${REMOTE_CONFIG} was not written by setup and names no usable Tailscale login and node name: pass --tailscale-login and --rp-id (setup then saves it as ${REMOTE_BACKUP_PREFIX}<UTC> and writes its own)."
                return 0
            fi
            if ! check_manager_environment; then
                companion_skip_manager
                return 0
            fi
            COMPANION_RUN=true
            CONFIG_ACTION="kept"
            CAMERA_DAEMON="off"
            FILE_BOOL=()
            FILE_CARRIED=()
            CARRY_REFUSED=""
            resolve_features false || true
            return 0
        fi
        if [[ "${CONFIG_OVERSIZE}" == true ]]; then
            preflight_fail "${REMOTE_CONFIG} is larger than ${MAX_REMOTE_CONFIG_BYTES} bytes, so setup cannot save it before writing its own: move it aside (mv ${REMOTE_CONFIG} ${REMOTE_CONFIG}.mine) and re-run setup."
            return 0
        fi
    fi
    COMPANION_LOGIN="${TS_LOGIN:-${FILE_LOGIN}}"
    COMPANION_RP_ID="${RP_ID:-${FILE_RP_ID}}"
    INTERACTIVE=false
    if [[ "${ASSUME_YES}" != true && "${DRY_RUN}" != true && -t 0 && -t 1 ]]; then
        INTERACTIVE=true
    fi
    use_detected_identity
    if [[ "${INTERACTIVE}" == true && -z "${COMPANION_LOGIN}" ]]; then
        read -r -p "Tailscale login for the phone companion (for example you@example.com; empty: skip the companion): " answer || answer=""
        if [[ -n "${answer}" ]]; then
            valid_login "${answer}" || usage_error "Invalid Tailscale login"
            COMPANION_LOGIN="${answer}"
        else
            COMPANION_DECLINED=true
        fi
    fi
    if [[ "${INTERACTIVE}" == true && -n "${COMPANION_LOGIN}" && -z "${COMPANION_RP_ID}" ]]; then
        read -r -p "This PC's Tailscale node name <pc>.<tailnet>.ts.net (empty: skip the companion): " answer || answer=""
        answer="${answer,,}"
        answer="${answer%.}"
        if [[ -n "${answer}" ]]; then
            valid_rp_id "${answer}" || usage_error "Invalid node name: <pc>.<tailnet>.ts.net"
            COMPANION_RP_ID="${answer}"
        else
            COMPANION_DECLINED=true
        fi
    fi
    if [[ -z "${COMPANION_LOGIN}" || -z "${COMPANION_RP_ID}" ]]; then
        # ./setup.sh gives its Funnel answer to the run that installs Tailscale too, and runs setup
        # again once this PC is signed in (GitHub #934): nothing to refuse yet.
        if [[ ${#CARGO_PROGRESS[@]} -gt 0 && "${TSD_STATE}" != Running ]]; then
            COMPANION_OPTS=false
        fi
        companion_skip "needs the Tailscale login and node name" "re-run with --tailscale-login <you@example.com> --rp-id <pc>.<tailnet>.ts.net (Docs/REMOTE_COMPANION.md section 4)"
        return 0
    fi
    if ! check_manager_environment; then
        companion_skip_manager
        return 0
    fi
    local use_file=false
    [[ "${CONFIG_STATE}" == managed || "${CONFIG_STATE}" == user ]] && use_file=true
    if [[ -n "${CARRY_REFUSED}" ]]; then
        local lost="the restriction it sets would be lost"
        [[ "${CARRY_REFUSED}" == credentials_path ]] && lost="the passkeys would move back to the default store"
        preflight_fail "${REMOTE_CONFIG} sets ${CARRY_REFUSED} in a form setup cannot carry it over ($(carry_form "${CARRY_REFUSED}")): fix that line or move the file aside (mv ${REMOTE_CONFIG} ${REMOTE_CONFIG}.mine), then re-run setup. Without it ${lost}."
        return 0
    fi
    [[ "${INTERACTIVE}" == true ]] && ask_features "${use_file}"
    if ! resolve_features "${use_file}"; then
        preflight_fail "${RESOLVE_CONFLICT} (${REMOTE_CONFIG} keeps it off)"
        return 0
    fi
    case "${CONFIG_STATE}" in
        absent) CONFIG_ACTION="create" ;;
        template) CONFIG_ACTION="replace" ;;
        user) CONFIG_ACTION="backup" ;;
        managed)
            if cmp -s -- "${REMOTE_CONFIG}" <(render_remote_config); then
                CONFIG_ACTION="already done"
            else
                CONFIG_ACTION="rewrite"
            fi
            ;;
    esac
    CAMERA_DAEMON="off"
    if [[ "${FEATURE_VALUE[camera_view]}" == true ]]; then
        CAMERA_DAEMON="on"
        DAEMON_PREVIEW_STATE="$(daemon_preview_state)"
    fi
    # A unit the owner disabled later (soos-gui companion switch) stays disabled: setup
    # enables the units only for a configuration it writes for the first time.
    if [[ "${CONFIG_STATE}" == managed ]]; then
        user_unit_query is-enabled soos-remote.service || REMOTE_UNIT_KEPT_OFF=true
    fi
    # The push sender is the system socket soos-push-sender@<uid>.socket (ADR 2026-10-23),
    # enabled by the root half. Kept off only when push was already on in the managed file and
    # neither that socket nor a user unit of an earlier version is enabled (the owner disabled
    # it); switching push on now enables it like a first write, and an enabled user unit is
    # migrated, never "kept off".
    SENDER_SOCKET_UNIT="soos-push-sender@${TARGET_UID}.socket"
    if [[ "${FEATURE_VALUE[push_notifications]}" == true ]]; then
        PUSH_SENDER_PLAN=on
        if [[ "${CONFIG_STATE}" == managed && "${FILE_BOOL[push_notifications]:-}" == true ]] \
                && sender_socket_disabled \
                && ! user_unit_query is-enabled "${LEGACY_SENDER_UNIT}"; then
            SENDER_UNIT_KEPT_OFF=true
            PUSH_SENDER_PLAN=""
        fi
    fi
    if [[ "${CONFIG_ACTION}" == "already done" ]] && companion_units_current; then
        UNITS_CURRENT=true
    fi
    COMPANION_RUN=true
}

print_companion_plan() {
    if [[ "${COMPANION_RUN}" != true ]]; then
        plan companion "skipped (${COMPANION_SKIP_SHORT})" "${COMPANION_SKIP}"
        print_exposure_plan
        return 0
    fi
    plan companion "will run" "scripts/install_remote.sh as ${TARGET_USER} (its own build of soos-remote, a second compile on the first run; binary in ${BIN_DIR}, user unit and its drop-in pinning ${REMOTE_CONFIG}, removal of a retired push sender user unit; unchanged files are reported as already up to date)"
    case "${CONFIG_ACTION}" in
        kept)
            plan "companion config" "kept" "${REMOTE_CONFIG} was not written by setup, which never edits it (the keys setup would write are printed at the end)"
            plan "camera view (daemon)" "skipped" "the configuration is not managed by setup"
            plan "companion units" "left as they are" "configuration not managed by setup (running units are restarted after a binary update)"
            ;;
        *)
            local what="" status="will run" login="login given"
            case "${CONFIG_ACTION}" in
                create) what="create ${REMOTE_CONFIG} (mode 0600)" ;;
                replace) what="replace the untouched install_remote.sh template ${REMOTE_CONFIG} (backup ${REMOTE_BACKUP})" ;;
                rewrite) what="rewrite ${REMOTE_CONFIG} (backup ${REMOTE_BACKUP})" ;;
                backup)
                    status="back up ${REMOTE_CONFIG} to ${REMOTE_BACKUP_PREFIX}<UTC> and write it"
                    what="the file was not written by setup"
                    [[ -z "${TS_LOGIN}" ]] && login="login from your file"
                    ;;
                *) what="${REMOTE_CONFIG}" ;;
            esac
            [[ "${IDENTITY_DETECTED}" == true ]] && login="login from this PC's Tailscale account"
            [[ "${CONFIG_ACTION}" == "already done" ]] && status="already done"
            plan "companion config" "${status}" "${what}; ${login}, node ${COMPANION_RP_ID}: $(features_summary)$(user_config_notes)"
            print_daemon_preview_plan
            if [[ "${REMOTE_UNIT_KEPT_OFF}" == true ]]; then
                plan "companion units" "kept off" "soos-remote.service is not enabled; setup only enables it for a configuration it writes for the first time (systemctl --user enable --now soos-remote.service)"
            elif [[ "${UNITS_CURRENT}" == true ]]; then
                plan "companion units" "already done" "soos-remote.service enabled and running"
            else
                plan "companion units" "will run" "validate the configuration, then enable and start soos-remote.service (systemctl --user)"
            fi
            print_push_sender_plan
            ;;
    esac
    print_exposure_plan
}

# Push sender, system side (ADR 2026-10-23): the root half enables the socket; the companion
# phase disables a user unit of an earlier version.
print_push_sender_plan() {
    if [[ "${SENDER_UNIT_KEPT_OFF}" == true ]]; then
        plan "push sender" "kept off" "${SENDER_SOCKET_UNIT} is not enabled; setup only enables it for a configuration it writes for the first time or when push is switched on (sudo systemctl enable --now ${SENDER_SOCKET_UNIT})"
    elif [[ "${PUSH_SENDER_PLAN}" != on ]]; then
        plan "push sender" "skipped" "push notifications off"
    elif push_sender_current; then
        plan "push sender" "already done" "${SENDER_SOCKET_UNIT} enabled and listening (system service)"
    else
        plan "push sender" "will run" "enable ${SENDER_SOCKET_UNIT} as root (system service, DynamicUser, socket /run/soos-push/${TARGET_UID}/push.sock)$(legacy_sender_present && printf '; then disable the user unit %s of an earlier version' "${LEGACY_SENDER_UNIT}")"
    fi
}

print_daemon_preview_plan() {
    if [[ "${CAMERA_DAEMON}" != on ]]; then
        plan "camera view (daemon)" "skipped" "camera view off"
        return 0
    fi
    case "${DAEMON_PREVIEW_STATE}" in
        absent) plan "camera view (daemon)" "will run" "create ${DAEMON_TOML} ([preview] enabled, allowed_uids = [${TARGET_UID}], remote_view = true) and restart soos-daemon" ;;
        done) plan "camera view (daemon)" "already done" "${DAEMON_TOML} was written by setup" ;;
        allows) plan "camera view (daemon)" "already done" "${DAEMON_TOML} allows the view" ;;
        unreadable) plan "camera view (daemon)" "checked at run time (needs root)" "${DAEMON_TOML} is not readable by ${TARGET_USER}" ;;
        link) plan "camera view (daemon)" "skipped" "${DAEMON_TOML} is a symbolic link; setup never follows it" ;;
        elsewhere) plan "camera view (daemon)" "manual (not applied)" "soos-daemon reads ${DAEMON_READ_CONFIG}, not ${DAEMON_TOML} (--sysconfdir), so setup writes nothing: $(daemon_preview_hint)" ;;
        *) plan "camera view (daemon)" "manual" "${DAEMON_TOML} exists and setup never edits it: $(daemon_preview_hint)" ;;
    esac
}

# --only-phase companion (spec AI/architect_spec_setup_phase_model.md section 3.3): the outputs of
# the earlier phases the companion needs, checked read-only before any change. It never escalates,
# so the root steps of its plan (the push sender socket and the daemon [preview] section) must
# already be done; each refusal names the phase that has not run.
companion_only_preconditions() {
    # Owner decision of 2026-12-12 (#707): the companion retry never escalates; a missing root
    # output sends the user to the whole setup, which does it and then sets up the companion.
    local fix="run the whole setup instead (./scripts/setup.sh without --only-phase), which also sets up the phone companion"
    if [[ "${COMPANION_RUN}" != true ]]; then
        preflight_fail "The phone companion would be skipped (${COMPANION_SKIP:-not set up}): --only-phase companion has nothing to retry."
        return 0
    fi
    if ! user_in_group; then
        preflight_fail "${TARGET_USER} is not in the soos group (the access phase has not run): ${fix}."
    fi
    if ! cargo_path >/dev/null; then
        preflight_fail "No cargo for ${BUILD_USER:-the build user} (the toolchain phase has not run; scripts/install_remote.sh builds soos-remote with it): ${fix}."
    fi
    # Units not installed: push stays unavailable, as in a full run (its root step skips too).
    if [[ "${PUSH_SENDER_PLAN}" == on ]] && ! sender_units_missing "${SENDER_SOCKET_UNIT}" \
            && ! { system_unit_query is-enabled "${SENDER_SOCKET_UNIT}" \
                && system_unit_query is-active "${SENDER_SOCKET_UNIT}"; }; then
        preflight_fail "${SENDER_SOCKET_UNIT} is not enabled and listening (the system phase enables it for push notifications): ${fix}."
    fi
    if [[ "${CAMERA_DAEMON}" == on ]]; then
        case "${DAEMON_PREVIEW_STATE}" in
            absent)
                preflight_fail "The camera view needs the [preview] section of ${DAEMON_TOML}, which only the system phase creates or reads: ${fix}."
                ;;
            unreadable)
                # A full run reads it as root but leaves its mode as it is, so pointing back to
                # --only-phase companion would refuse again: the whole setup is the retry.
                preflight_fail "${DAEMON_TOML} exists but ${TARGET_USER} cannot read it, so --only-phase companion cannot check its [preview] section for the camera view (it never escalates; only root reads the file). Retry the whole setup instead (./scripts/setup.sh without --only-phase): its system phase reads the file as root."
                ;;
        esac
    fi
}

# --only-phase access|presence|lock-widget (spec AI/architect_spec_setup_root_phase_retry.md
# section 3): what an installed and verified system shows before a root flag phase runs alone.
# These are the checks of system_up_to_date that need no build of the same run; the build
# comparison stays the system phase's own same-run rule (the system phase never runs alone).
# Prints the first missing item, nothing when every check passes. Read-only.
root_phase_missing() {
    local bin
    for bin in "${ENROLL_BIN}" "${ADMIN_BIN}" "${DAEMON_BIN}"; do
        if [[ ! -x "${bin}" ]]; then
            printf 'soos is not installed yet (%s not found)' "${bin}"
            return 0
        fi
    done
    if ! run_bounded "${QUERY_TIMEOUT_S}" getent group soos >/dev/null 2>&1; then
        printf 'the soos group does not exist'
        return 0
    fi
    if ! bash "${SCRIPT_DIR}/download_models.sh" --check-only \
            --manifest "${MODELS_DIR}/manifest.toml" --target-dir "${MODELS_DIR}" >/dev/null 2>&1; then
        printf 'the installed models do not verify against %s' "${MODELS_DIR}/manifest.toml"
        return 0
    fi
    if ! unit_query is-enabled; then
        printf '%s is not enabled' "${UNIT}"
    fi
}

# =============================================================================
# State file (bounded, strict grammar, no secret)
# =============================================================================
PREV_GROUP_ADDED=false
PREV_FLAG_CREATED=false
PREV_LW_FLAG_CREATED=false
PREV_PAM_OFF=false
STATE_REFUSE_CODE="${EXIT_USAGE}"

state_invalid() {
    error "Refusing the setup state file ${STATE_FILE}: $*"
    error "Inspect it, or remove it to start over: sudo rm ${STATE_FILE} (it records what setup did, never a secret)."
    exit "${STATE_REFUSE_CODE}"
}

read_state() {
    PREV_GROUP_ADDED=false
    PREV_FLAG_CREATED=false
    PREV_LW_FLAG_CREATED=false
    PREV_PAM_OFF=false
    [[ -L "${STATE_DIR}" ]] && state_invalid "its directory is a symbolic link"
    [[ -L "${STATE_FILE}" ]] && state_invalid "it is a symbolic link"
    [[ -e "${STATE_FILE}" ]] || return 0
    [[ -f "${STATE_FILE}" ]] || state_invalid "it is not a regular file"
    [[ -O "${STATE_FILE}" ]] || state_invalid "it is not owned by the user running setup's root half"
    local size perms
    size="$(head -c $((MAX_STATE_BYTES + 1)) -- "${STATE_FILE}" | wc -c)"
    (( size <= MAX_STATE_BYTES )) || state_invalid "it is larger than ${MAX_STATE_BYTES} bytes"
    perms="$(stat -c '%a' -- "${STATE_FILE}")"
    [[ "${perms}" =~ ^[0-7]{3,4}$ ]] || state_invalid "its mode cannot be read"
    (( (8#${perms} & 8#022) == 0 )) || state_invalid "it is group- or world-writable (mode ${perms})"
    local line key value stored
    while IFS= read -r line || [[ -n "${line}" ]]; do
        [[ "${line}" == "{" || "${line}" == "}" ]] && continue
        if [[ ! "${line}" =~ ^\ \ \"([a-z_]+)\":\ ([^,]+),?$ ]]; then
            state_invalid "unexpected line"
        fi
        key="${BASH_REMATCH[1]}"
        value="${BASH_REMATCH[2]}"
        case "${key}" in
            format) [[ "${value}" == "${SETUP_STATE_FORMAT}" ]] || state_invalid "unsupported format" ;;
            tool) [[ "${value}" == '"soos-setup"' ]] || state_invalid "unexpected tool" ;;
            profile) [[ "${value}" == '"face"' ]] || state_invalid "unexpected profile" ;;
            user)
                [[ "${value}" =~ ^\"([a-z0-9_$-]{1,32})\"$ ]] || state_invalid "invalid user"
                stored="${BASH_REMATCH[1]}"
                valid_user_name "${stored}" || state_invalid "invalid user"
                if [[ "${stored}" != "${TARGET_USER}" ]]; then
                    state_invalid "it records the user ${stored}, not ${TARGET_USER} (format ${SETUP_STATE_FORMAT} holds one user)"
                fi
                ;;
            presence) [[ "${value}" == '"on"' || "${value}" == '"off"' ]] || state_invalid "invalid presence" ;;
            lock_widget) [[ "${value}" == '"off"' ]] || state_invalid "invalid lock_widget" ;;
            lock_widget_flag_created_by_setup)
                [[ "${value}" == true ]] || state_invalid "invalid ${key}"
                PREV_LW_FLAG_CREATED=true
                ;;
            enrolled) [[ "${value}" == true || "${value}" == false ]] || state_invalid "invalid enrolled" ;;
            pam_stack) [[ "${value}" == '"active"' || "${value}" == '"gdm"' ]] || state_invalid "invalid pam_stack" ;;
            pam)
                [[ "${value}" == '"off"' ]] || state_invalid "invalid pam"
                PREV_PAM_OFF=true
                ;;
            group_added_by_setup)
                [[ "${value}" == true || "${value}" == false ]] || state_invalid "invalid ${key}"
                [[ "${value}" == true ]] && PREV_GROUP_ADDED=true
                ;;
            presence_flag_created_by_setup)
                [[ "${value}" == true || "${value}" == false ]] || state_invalid "invalid ${key}"
                [[ "${value}" == true ]] && PREV_FLAG_CREATED=true
                ;;
            *) state_invalid "unknown key" ;;
        esac
    done < <(head -c "${MAX_STATE_BYTES}" -- "${STATE_FILE}")
    return 0
}

# The pam phase opt-in of the root half: --pam when given, else off when the state file records
# an earlier --pam off, else on (the owner default of 2026-12-13).
PAM_MODE="on"
resolve_pam_mode() {
    if [[ -n "${PAM_OPT}" ]]; then
        PAM_MODE="${PAM_OPT}"
    elif [[ "${PREV_PAM_OFF}" == true ]]; then
        PAM_MODE="off"
    else
        PAM_MODE="on"
    fi
}

# Read-only root checks of the system half (symbolic links are never followed).
root_preflight() {
    local path
    read_state
    resolve_pam_mode
    for path in "${SYSCONFDIR}/soos" "${PRESENCE_FLAG}" "${LOCK_WIDGET_FLAG}"; do
        if [[ -L "${path}" ]]; then
            error "${path} is a symbolic link; refusing to follow it"
            exit "${STATE_REFUSE_CODE}"
        fi
    done
}

GROUP_ADDED_NOW=false
FLAG_CREATED_NOW=false
LW_FLAG_CREATED_NOW=false

write_state() {
    local presence="on" enrolled=false group=false flag=false content tmp
    [[ -e "${PRESENCE_FLAG}" || -L "${PRESENCE_FLAG}" ]] && presence="off"
    [[ -n "${TARGET_UID}" && -e "$(template_path)" ]] && enrolled=true
    [[ "${PREV_GROUP_ADDED}" == true || "${GROUP_ADDED_NOW}" == true ]] && group=true
    [[ "${PREV_FLAG_CREATED}" == true || "${FLAG_CREATED_NOW}" == true ]] && flag=true
    # The lock widget keys are written only away from the default (widget on, flag never
    # created by setup), so a default state file keeps its format-1 content exactly.
    local lock_keys=""
    if [[ "${PREV_LW_FLAG_CREATED}" == true || "${LW_FLAG_CREATED_NOW}" == true ]]; then
        lock_keys+=$'  "lock_widget_flag_created_by_setup": true,\n'
    fi
    if [[ -e "${LOCK_WIDGET_FLAG}" || -L "${LOCK_WIDGET_FLAG}" ]]; then
        lock_keys+=$'  "lock_widget": "off",\n'
    fi
    # The pam opt-in is written only when off (GitHub #707), so a default file keeps its
    # format-1 content exactly.
    if [[ "${PAM_MODE}" == off ]]; then
        lock_keys+=$'  "pam": "off",\n'
    fi
    # Written only while the PAM stack calls pam_soos.so (GitHub #623), so a default file keeps
    # its format-1 content exactly.
    if [[ "${PAM_STACK_STATUS}" == "active" ]]; then
        lock_keys+=$'  "pam_stack": "active",\n'
    elif [[ "${PAM_STACK_STATUS}" == "gdm-active" ]]; then
        lock_keys+=$'  "pam_stack": "gdm",\n'
    fi
    content="$(printf '{\n  "format": %s,\n  "tool": "soos-setup",\n  "profile": "face",\n  "user": "%s",\n  "group_added_by_setup": %s,\n  "presence_flag_created_by_setup": %s,\n  "presence": "%s",\n%s  "enrolled": %s\n}' \
        "${SETUP_STATE_FORMAT}" "${TARGET_USER}" "${group}" "${flag}" "${presence}" "${lock_keys}" "${enrolled}")"
    content+=$'\n'
    if [[ -L "${STATE_DIR}" || -L "${STATE_FILE}" ]]; then
        error "The state path is a symbolic link: ${STATE_FILE}"
        return 1
    fi
    if [[ ! -d "${STATE_DIR}" ]]; then
        install -d -m 0700 -- "${STATE_DIR}" || return 1
    fi
    if [[ -f "${STATE_FILE}" ]] && cmp -s -- "${STATE_FILE}" <(printf '%s' "${content}"); then
        printf '[DONE] state: already up to date (%s)\n' "${STATE_FILE}"
        return 0
    fi
    tmp="$(umask 077 && mktemp "${STATE_DIR}/.setup.json.XXXXXX")" || return 1
    if ! { printf '%s' "${content}" > "${tmp}" && chmod 0600 -- "${tmp}" && mv -f -- "${tmp}" "${STATE_FILE}"; }; then
        rm -f -- "${tmp}"
        return 1
    fi
    printf '[DONE] state: %s\n' "${STATE_FILE}"
}

# =============================================================================
# Root half: system, access, presence, verify, enrollment, state
# =============================================================================
JOURNAL=()
ROLLBACK_ARMED=false
DAEMON_STOPPED=false

rollback_journal() {
    set +e
    local i
    for ((i = ${#JOURNAL[@]} - 1; i >= 0; i--)); do
        case "${JOURNAL[i]}" in
            group_added)
                if command -v gpasswd >/dev/null 2>&1; then
                    gpasswd -d "${TARGET_USER}" soos >/dev/null 2>&1
                elif command -v deluser >/dev/null 2>&1; then
                    deluser "${TARGET_USER}" soos >/dev/null 2>&1
                fi
                ;;
            presence_flag_created) rm -f -- "${PRESENCE_FLAG}" ;;
            presence_flag_removed) (set -C; : > "${PRESENCE_FLAG}") 2>/dev/null && chmod 0644 -- "${PRESENCE_FLAG}" ;;
            lock_widget_flag_created) rm -f -- "${LOCK_WIDGET_FLAG}" ;;
            lock_widget_flag_removed) (set -C; : > "${LOCK_WIDGET_FLAG}") 2>/dev/null && chmod 0644 -- "${LOCK_WIDGET_FLAG}" ;;
            soos_conf_dir_created) rmdir -- "${SYSCONFDIR}/soos" 2>/dev/null ;;
            daemon_toml_created)
                rm -f -- "${DAEMON_TOML}"
                run_bounded "${UNIT_START_TIMEOUT_S}" systemctl try-restart "${UNIT}" >/dev/null 2>&1
                ;;
            absence_lock_written)
                absence_lock_restore
                run_bounded "${UNIT_START_TIMEOUT_S}" systemctl try-restart "${UNIT}" >/dev/null 2>&1
                ;;
            sonar_written)
                sonar_restore
                run_bounded "${UNIT_START_TIMEOUT_S}" systemctl try-restart "${UNIT}" >/dev/null 2>&1
                ;;
            eye_model_changed)
                eye_model_restore
                run_bounded "${UNIT_START_TIMEOUT_S}" systemctl try-restart "${UNIT}" >/dev/null 2>&1
                ;;
            key_unlock_written)
                key_unlock_restore
                run_bounded "${UNIT_START_TIMEOUT_S}" systemctl daemon-reload >/dev/null 2>&1
                run_bounded "${UNIT_START_TIMEOUT_S}" systemctl try-restart "${UNIT}" >/dev/null 2>&1
                ;;
            push_sender_enabled:*)
                run_bounded "${SENDER_UNIT_TIMEOUT_S}" systemctl disable --now "${JOURNAL[i]#push_sender_enabled:}" >/dev/null 2>&1
                ;;
            push_sender_started:*)
                run_bounded "${SENDER_UNIT_TIMEOUT_S}" systemctl stop "${JOURNAL[i]#push_sender_started:}" >/dev/null 2>&1
                ;;
        esac
    done
    JOURNAL=()
    set -e
}

fail_and_rollback() {
    local phase="$1"
    trap - HUP INT QUIT TERM
    printf '[FAIL] %s\n' "${phase}"
    rollback_journal
    ROLLBACK_ARMED=false
    error "Setup FAILED in phase ${phase}; setup's own changes of this run were rolled back."
    if [[ -n "${ONLY_PHASE}" ]]; then
        error "Only the ${phase} phase ran (--only-phase ${ONLY_PHASE}): what earlier runs did is kept."
    fi
    error "The soos install itself (scripts/install.sh) is kept; remove it with: sudo ./scripts/uninstall.sh --keep-data"
    exit "${EXIT_FAILURE}"
}

# shellcheck disable=SC2329 # Invoked by the HUP/INT/QUIT/TERM traps.
on_signal() {
    local rc="$1"
    # The PAM helper gets the signal too and restores the stack: its verdict comes first.
    if [[ "${PAM_EDITING}" == true ]]; then
        PAM_SIGNAL="${rc}"
        return 0
    fi
    trap - HUP INT QUIT TERM
    if [[ "${ROLLBACK_ARMED}" == true ]]; then
        rollback_journal
        error "Interrupted; setup's own changes of this run were rolled back."
    fi
    exit "${rc}"
}

# EXIT trap of the root half: the daemon stopped for the enrollment is always started
# again, whatever the exit path.
# shellcheck disable=SC2329 # Invoked by the EXIT trap.
on_exit_system() {
    local rc=$?
    if [[ -n "${ABSENCE_LOCK_BACKUP}" ]]; then
        rm -f -- "${ABSENCE_LOCK_BACKUP}"
    fi
    if [[ -n "${SONAR_BACKUP}" ]]; then
        rm -f -- "${SONAR_BACKUP}"
    fi
    key_unlock_drop_backups
    eye_model_drop_backups
    if [[ "${DAEMON_STOPPED}" == true ]]; then
        DAEMON_STOPPED=false
        if ! run_bounded "${UNIT_START_TIMEOUT_S}" systemctl start "${UNIT}"; then
            error "Could not start ${UNIT} again: sudo systemctl start soos-daemon"
            [[ "${rc}" -eq 0 || "${rc}" -eq "${EXIT_INCOMPLETE}" ]] && rc="${EXIT_NOT_READY}"
        fi
    fi
    exit "${rc}"
}

phase_system() {
    local rc=0
    local -a args=(--start --artifact-dir "${ARTIFACT_DIR}" --prefix "${PREFIX}"
        --sysconfdir "${SYSCONFDIR}" --localstatedir "${LOCALSTATEDIR}" --runstatedir "${RUNSTATEDIR}"
        --pam-dir "${PAM_DIR}" --distro "${FAMILY}")
    if [[ "${REINSTALL}" != true ]] && system_up_to_date "${ARTIFACT_DIR}"; then
        SYSTEM_SKIPPED=true
        printf '[DONE] system: already done (installed files equal the build, models verified, unit enabled and active)\n'
        return 0
    fi
    info "Running scripts/install.sh --start (transactional; rolls back its own changes on failure)"
    bash "${SCRIPT_DIR}/install.sh" "${args[@]}" || rc=$?
    if [[ "${rc}" -eq 0 || "${rc}" -eq "${EXIT_NOT_READY}" ]]; then
        restart_running_senders
    fi
    return "${rc}"
}

# Update path (GitHub #606): install.sh has just replaced the push sender binary and units, but
# a running soos-push-sender@<uid>.service keeps the old binary and its old sandbox until it is
# restarted. Every enabled instance is try-restarted (a stopped one stays stopped: socket
# activation starts the new binary on demand). Only soos-push-sender@<digits> names reach
# systemctl, each call is bounded, and a failure is reported without failing the run (the
# socket keeps listening and starts the new binary on the next connection).
restart_running_senders() {
    local link unit instance
    for link in "${SYSCONFDIR}/systemd/system/sockets.target.wants/soos-push-sender@"*.socket; do
        [[ -e "${link}" || -L "${link}" ]] || continue
        unit="${link##*/}"
        instance="${unit#soos-push-sender@}"
        instance="${instance%.socket}"
        [[ "${instance}" =~ ^[0-9]+$ ]] || continue
        if run_bounded "${SENDER_UNIT_TIMEOUT_S}" systemctl try-restart "soos-push-sender@${instance}.service"; then
            info "Push sender instance ${instance}: restarted if it was running (new binary)."
        else
            warn "Could not restart soos-push-sender@${instance}.service; it keeps the previous binary until: sudo systemctl restart soos-push-sender@${instance}.service"
        fi
    done
    return 0
}

# Push sender, system side (only with --push-sender on from the user half; ADR 2026-10-23):
# enables and starts the socket soos-push-sender@<uid>.socket (idempotent), the socket
# soos-remote reads (/run/soos-push/<uid>/push.sock); a first connection starts the
# DynamicUser service. Reported done only once systemd reports the socket listening.
phase_push_sender() {
    [[ "${PUSH_SENDER_ARG}" == on ]] || return 0
    [[ "${TARGET_UID}" =~ ^[0-9]+$ ]] || return 1
    local unit="soos-push-sender@${TARGET_UID}.socket"
    if sender_units_missing "${unit}"; then
        printf '[SKIP] push sender: not applied, %s is not installed (scripts/install.sh installs the soos-push-sender units when the workspace build has the sender); push notifications stay unavailable\n' "${unit}"
        return 0
    fi
    if ! system_unit_query is-enabled "${unit}"; then
        # Journaled first: a failed enable --now may leave the socket enabled.
        JOURNAL+=("push_sender_enabled:${unit}")
    elif ! system_unit_query is-active "${unit}"; then
        JOURNAL+=("push_sender_started:${unit}")
    fi
    run_bounded "${SENDER_UNIT_TIMEOUT_S}" systemctl enable --now "${unit}" || return 1
    system_unit_query is-active "${unit}" || return 1
    printf '[DONE] push sender: %s enabled and listening (system service, DynamicUser)\n' "${unit}"
}

phase_access() {
    if user_in_group; then
        printf '[DONE] access: already done (%s is in the soos group)\n' "${TARGET_USER}"
        return 0
    fi
    "${ADMIN_BIN}" add-user "${TARGET_USER}" || return 1
    JOURNAL+=(group_added)
    GROUP_ADDED_NOW=true
    printf '[DONE] access: %s added to the soos group\n' "${TARGET_USER}"
}

ensure_soos_conf_dir() {
    local dir="${SYSCONFDIR}/soos"
    if [[ -L "${dir}" ]]; then
        error "${dir} is a symbolic link"
        return 1
    fi
    if [[ -e "${dir}" && ! -d "${dir}" ]]; then
        error "${dir} exists and is not a directory"
        return 1
    fi
    if [[ ! -d "${dir}" ]]; then
        install -d -m 0755 -- "${dir}" || return 1
        JOURNAL+=(soos_conf_dir_created)
    fi
}

# True when the selected profile lists the with-pam-u2f-2fa feature (a security key required at
# the lock screen; security review 2026-11-10, DPRSC-01 / GitHub #518). The selection is read
# from <sysconfdir>/authselect/authselect.conf, the file the tool itself keeps (profile id on
# the first line, one feature per following line): setup never runs the tool (contract SET3),
# an absent or unreadable file is "no", and the warning is advice, never a gate and never a
# name-based scan of the PAM stacks (owner ruling: that heuristic over-refuses hosts that use
# U2F only for sudo).
authselect_has_u2f_2fa() {
    local conf="${SYSCONFDIR}/authselect/authselect.conf"
    [[ -f "${conf}" && ! -L "${conf}" ]] || return 1
    local line count=0
    # Bounded read: at most 64 lines, the real file has a handful.
    while IFS= read -r line || [[ -n "${line}" ]]; do
        count=$((count + 1))
        [[ "${count}" -le 64 ]] || return 1
        [[ "${line//[$' \t\r']/}" == "with-pam-u2f-2fa" ]] && return 0
    done < "${conf}" 2>/dev/null
    return 1
}

# Presence auto-unlock does not run the locker's own auth modules: say so, at the moment the
# user chooses it, when the host requires a security key there.
presence_second_factor_warning() {
    [[ "$(presence_requested)" == on ]] || return 0
    authselect_has_u2f_2fa || return 0
    warn "presence: ${SYSCONFDIR}/authselect/authselect.conf lists with-pam-u2f-2fa, but presence auto-unlock does not run the lock screen's own auth modules, a second factor included: a verified face alone unlocks a locked session for every user who opted in. Leave presence off for accounts that rely on the security key at the lock screen (soos-enroll presence off --username <user>, or ./scripts/setup.sh --presence off)."
}

phase_presence() {
    phase_presence_flag || return $?
    presence_second_factor_warning
}

phase_presence_flag() {
    if [[ -L "${PRESENCE_FLAG}" ]]; then
        error "${PRESENCE_FLAG} is a symbolic link; refusing to follow it"
        return 1
    fi
    # A flag the daemon never reads (non-default --sysconfdir) is still kept as setup's record
    # of the request, but the step is reported "not applied" with the exact command.
    local elsewhere=false
    presence_flag_elsewhere && elsewhere=true
    case "${PRESENCE}" in
        off)
            if [[ -e "${PRESENCE_FLAG}" ]]; then
                if [[ "${elsewhere}" == true ]]; then
                    printf '[SKIP] presence: off in %s, %s\n' "${PRESENCE_FLAG}" "$(presence_not_applied off)"
                else
                    printf '[DONE] presence: already done (auto-unlock off)\n'
                fi
                return 0
            fi
            ensure_soos_conf_dir || return 1
            (set -C; : > "${PRESENCE_FLAG}") || return 1
            JOURNAL+=(presence_flag_created)
            FLAG_CREATED_NOW=true
            chmod 0644 -- "${PRESENCE_FLAG}" || return 1
            if [[ "${elsewhere}" == true ]]; then
                printf '[SKIP] presence: %s created, %s\n' "${PRESENCE_FLAG}" "$(presence_not_applied off)"
            else
                printf '[DONE] presence: auto-unlock turned off (%s)\n' "${PRESENCE_FLAG}"
            fi
            ;;
        on)
            if [[ ! -e "${PRESENCE_FLAG}" ]]; then
                if [[ "${elsewhere}" == true ]]; then
                    printf '[SKIP] presence: on in %s, %s\n' "${PRESENCE_FLAG}" "$(presence_not_applied on)"
                else
                    printf '[DONE] presence: already done (auto-unlock on)\n'
                fi
                return 0
            fi
            rm -f -- "${PRESENCE_FLAG}" || return 1
            JOURNAL+=(presence_flag_removed)
            if [[ "${elsewhere}" == true ]]; then
                printf '[SKIP] presence: %s removed, %s\n' "${PRESENCE_FLAG}" "$(presence_not_applied on)"
            else
                printf '[DONE] presence: auto-unlock turned on (%s removed)\n' "${PRESENCE_FLAG}"
            fi
            ;;
        *)
            if [[ "${elsewhere}" == true ]]; then
                printf '[SKIP] presence: %s\n' "$(presence_report)"
            else
                printf '[DONE] presence: %s\n' "$(presence_report)"
            fi
            ;;
    esac
}

# --lock-widget on|off: the kill switch the GNOME extension reads at every lock.
phase_lock_widget() {
    if [[ -L "${LOCK_WIDGET_FLAG}" ]]; then
        error "${LOCK_WIDGET_FLAG} is a symbolic link; refusing to follow it"
        return 1
    fi
    # A flag the extension never reads (non-default --sysconfdir) is still kept as setup's
    # record of the request, but the step is reported "not applied" with the exact command.
    local elsewhere=false
    lock_widget_flag_elsewhere && elsewhere=true
    case "${LOCK_WIDGET}" in
        off)
            if [[ -e "${LOCK_WIDGET_FLAG}" ]]; then
                if [[ "${elsewhere}" == true ]]; then
                    printf '[SKIP] lock widget: off in %s, %s\n' "${LOCK_WIDGET_FLAG}" "$(lock_widget_not_applied off)"
                else
                    printf '[DONE] lock widget: already done (off)\n'
                fi
                return 0
            fi
            ensure_soos_conf_dir || return 1
            (set -C; : > "${LOCK_WIDGET_FLAG}") || return 1
            JOURNAL+=(lock_widget_flag_created)
            LW_FLAG_CREATED_NOW=true
            chmod 0644 -- "${LOCK_WIDGET_FLAG}" || return 1
            if [[ "${elsewhere}" == true ]]; then
                printf '[SKIP] lock widget: %s created, %s\n' "${LOCK_WIDGET_FLAG}" "$(lock_widget_not_applied off)"
            else
                printf '[DONE] lock widget: turned off (%s)\n' "${LOCK_WIDGET_FLAG}"
            fi
            ;;
        on)
            if [[ ! -e "${LOCK_WIDGET_FLAG}" ]]; then
                if [[ "${elsewhere}" == true ]]; then
                    printf '[SKIP] lock widget: on in %s, %s\n' "${LOCK_WIDGET_FLAG}" "$(lock_widget_not_applied on)"
                else
                    printf '[DONE] lock widget: already done (on)\n'
                fi
                return 0
            fi
            rm -f -- "${LOCK_WIDGET_FLAG}" || return 1
            JOURNAL+=(lock_widget_flag_removed)
            if [[ "${elsewhere}" == true ]]; then
                printf '[SKIP] lock widget: %s removed, %s\n' "${LOCK_WIDGET_FLAG}" "$(lock_widget_not_applied on)"
            else
                printf '[DONE] lock widget: turned on (%s removed)\n' "${LOCK_WIDGET_FLAG}"
            fi
            ;;
        *)
            if [[ "${elsewhere}" == true ]]; then
                printf '[SKIP] lock widget: %s\n' "$(lock_widget_report)"
            else
                printf '[DONE] lock widget: %s\n' "$(lock_widget_report)"
            fi
            ;;
    esac
}

# Camera view, daemon side (only with --camera-view on from the user half): creates
# daemon.toml with the [preview] section when the file is absent; an existing file is
# never edited (the administrator change is printed).
phase_preview() {
    local tmp="" state
    [[ "${CAMERA_DAEMON}" == on ]] || return 0
    state="$(daemon_preview_state)"
    case "${state}" in
        done)
            printf '[DONE] camera view (daemon): already done (%s written by setup)\n' "${DAEMON_TOML}"
            return 0
            ;;
        allows)
            printf '[DONE] camera view (daemon): already done (%s allows the view)\n' "${DAEMON_TOML}"
            return 0
            ;;
        link)
            printf '[SKIP] camera view (daemon): %s is a symbolic link; setup never follows it\n' "${DAEMON_TOML}"
            return 0
            ;;
        elsewhere)
            printf '[SKIP] camera view (daemon): not applied: soos-daemon reads %s, not %s; %s\n' \
                "${DAEMON_READ_CONFIG}" "${DAEMON_TOML}" "$(daemon_preview_hint)"
            return 0
            ;;
        absent) ;;
        *)
            printf '[SKIP] camera view (daemon): %s exists and setup never edits it: %s\n' \
                "${DAEMON_TOML}" "$(daemon_preview_hint)"
            return 0
            ;;
    esac
    ensure_soos_conf_dir || return 1
    tmp="$(mktemp "${SYSCONFDIR}/soos/.daemon.toml.XXXXXX")" || return 1
    # A hard link never replaces an existing file: created only when still absent.
    if ! { render_daemon_preview > "${tmp}" && chmod 0644 -- "${tmp}" && ln -- "${tmp}" "${DAEMON_TOML}"; }; then
        rm -f -- "${tmp}"
        return 1
    fi
    rm -f -- "${tmp}"
    JOURNAL+=(daemon_toml_created)
    # GitHub #441: the installed daemon validates the new file with its own loader before any
    # restart; a refused file is removed again and the daemon keeps running untouched.
    if ! run_bounded "${QUERY_TIMEOUT_S}" "${DAEMON_BIN}" --check-config --config "${DAEMON_TOML}"; then
        printf '[FAIL] camera view (daemon): soos-daemon --check-config refused %s (removed again; %s not restarted)\n' "${DAEMON_TOML}" "${UNIT}"
        rm -f -- "${DAEMON_TOML}"
        unset 'JOURNAL[${#JOURNAL[@]}-1]'
        return 1
    fi
    info "Restarting ${UNIT} to load the [preview] section of ${DAEMON_TOML}"
    if ! run_bounded "${UNIT_START_TIMEOUT_S}" systemctl restart "${UNIT}" || ! daemon_ready; then
        printf '[FAIL] camera view (daemon): %s did not become ready with %s (removed again)\n' "${UNIT}" "${DAEMON_TOML}"
        rm -f -- "${DAEMON_TOML}"
        unset 'JOURNAL[${#JOURNAL[@]}-1]'
        if ! run_bounded "${UNIT_START_TIMEOUT_S}" systemctl restart "${UNIT}" || ! daemon_ready; then
            PREVIEW_DAEMON_DOWN=true
        fi
        return 1
    fi
    printf '[DONE] camera view (daemon): %s created (preview for uid %s, remote view on); %s restarted\n' \
        "${DAEMON_TOML}" "${TARGET_UID}" "${UNIT}"
}

# --- Absence lock (GitHub #811, ADR 2026-12-12 "Presence Absence Lock (Maximum Security Mode)",
# amendment of 2026-12-18) ---
# Only with --absence-lock: soos-admin writes its managed block of daemon.toml (setup never
# writes the keys itself), soos-daemon --check-config checks the result, soos-daemon restarts.
# A backup copy (the file's own mode and owner, in the same directory) restores the file byte
# for byte and atomically on any failure, also from the journal; it is removed when the root half
# exits.
ABSENCE_LOCK_BACKUP=""
ABSENCE_LOCK_EXISTED=false

# The exact administrator command of the requested mode.
absence_lock_hint() {
    local cmd="sudo soos-admin absence-lock ${ABSENCE_LOCK}"
    [[ -n "${ABSENCE_LOCK_DELAY}" ]] && cmd+=" --delay-s ${ABSENCE_LOCK_DELAY}"
    printf '%s --config %s && sudo systemctl restart soos-daemon' "${cmd}" "${DAEMON_READ_CONFIG}"
}

# Puts daemon.toml back as it was before this step (removed when the step created it). The
# restore is atomic and never follows a link: a fresh copy of the backup (mode and owner kept)
# in the same directory is renamed over the file. An unchanged file is left alone.
absence_lock_restore() {
    local tmp
    if [[ "${ABSENCE_LOCK_EXISTED}" == true ]]; then
        [[ -n "${ABSENCE_LOCK_BACKUP}" && -f "${ABSENCE_LOCK_BACKUP}" ]] || return 1
        if [[ ! -L "${DAEMON_TOML}" ]] && cmp -s -- "${ABSENCE_LOCK_BACKUP}" "${DAEMON_TOML}"; then
            return 0
        fi
        tmp="$(mktemp "${SYSCONFDIR}/soos/.daemon.toml.restore.XXXXXX")" || return 1
        if ! { cp -p -- "${ABSENCE_LOCK_BACKUP}" "${tmp}" && mv -f -- "${tmp}" "${DAEMON_TOML}"; }; then
            rm -f -- "${tmp}"
            return 1
        fi
    else
        rm -f -- "${DAEMON_TOML}"
    fi
}

# Undoes the step after a failure. When the restore worked, the journal entry is dropped and
# ABSENCE_LOCK_UNDONE reads "restored"; when it failed, the entry is kept so the rollback of the
# failed phase retries the restore, ABSENCE_LOCK_UNDONE says so, and it returns 1. The backup
# itself is removed by the EXIT trap in both cases (on_exit_system), after any rollback.
ABSENCE_LOCK_UNDONE=""
absence_lock_abort() {
    if absence_lock_restore; then
        unset 'JOURNAL[${#JOURNAL[@]}-1]'
        ABSENCE_LOCK_UNDONE="restored"
        return 0
    fi
    ABSENCE_LOCK_UNDONE="NOT restored: the rollback retries it; check ${DAEMON_TOML}"
    return 1
}

# The account opt-in and the costs of the mode (printed with on).
absence_lock_notes() {
    [[ "${ABSENCE_LOCK}" == on ]] || return 0
    info "Absence lock: it watches only accounts with presence on; for ${TARGET_USER}, if not done yet: sudo ${ENROLL_BIN} presence on --username ${TARGET_USER}"
    info "Absence lock costs: the camera and its LED stay on while the session is unlocked (CPU and battery), and it can lock by mistake in poor light; turn it off with ./scripts/setup.sh --absence-lock off"
}

phase_absence_lock() {
    [[ -n "${ABSENCE_LOCK}" ]] || return 0
    local out="" rc=0
    if [[ "${DAEMON_TOML}" != "${DAEMON_READ_CONFIG}" ]]; then
        printf '[SKIP] absence lock: not applied: soos-daemon reads %s, not %s; as an administrator run: %s\n' \
            "${DAEMON_READ_CONFIG}" "${DAEMON_TOML}" "$(absence_lock_hint)"
        return 0
    fi
    if [[ -L "${DAEMON_TOML}" ]]; then
        printf '[SKIP] absence lock: %s is a symbolic link; setup never follows it: %s\n' \
            "${DAEMON_TOML}" "$(absence_lock_hint)"
        return 0
    fi
    ensure_soos_conf_dir || return 1
    ABSENCE_LOCK_EXISTED=false
    if [[ -e "${DAEMON_TOML}" ]]; then
        ABSENCE_LOCK_EXISTED=true
        ABSENCE_LOCK_BACKUP="$(umask 077 && mktemp "${SYSCONFDIR}/soos/.daemon.toml.absence-lock.XXXXXX")" || return 1
        cp -p -- "${DAEMON_TOML}" "${ABSENCE_LOCK_BACKUP}" || return 1
    fi
    # Journaled before soos-admin runs, so a signal in any later window restores the file (a
    # no-op while it is unchanged).
    JOURNAL+=(absence_lock_written)
    if [[ -n "${ABSENCE_LOCK_DELAY}" ]]; then
        out="$(run_bounded "${QUERY_TIMEOUT_S}" "${ADMIN_BIN}" absence-lock "${ABSENCE_LOCK}" \
            --delay-s "${ABSENCE_LOCK_DELAY}" --config "${DAEMON_TOML}" 2>&1)" || rc=$?
    else
        out="$(run_bounded "${QUERY_TIMEOUT_S}" "${ADMIN_BIN}" absence-lock "${ABSENCE_LOCK}" \
            --config "${DAEMON_TOML}" 2>&1)" || rc=$?
    fi
    if [[ "${rc}" -ne 0 ]]; then
        local undone="nothing changed"
        absence_lock_abort || undone="${ABSENCE_LOCK_UNDONE}"
        printf '[FAIL] absence lock: soos-admin absence-lock refused %s (exit %s; %s): %s\n' \
            "${DAEMON_TOML}" "${rc}" "${undone}" "${out%%$'\n'*}"
        return 1
    fi
    if { [[ "${ABSENCE_LOCK_EXISTED}" == true ]] && cmp -s -- "${ABSENCE_LOCK_BACKUP}" "${DAEMON_TOML}"; } \
            || { [[ "${ABSENCE_LOCK_EXISTED}" != true ]] && [[ ! -e "${DAEMON_TOML}" ]]; }; then
        # Nothing changed: no restore and no daemon restart on a later rollback.
        unset 'JOURNAL[${#JOURNAL[@]}-1]'
        printf '[DONE] absence lock: already done (%s)\n' "${ABSENCE_LOCK}"
        absence_lock_notes
        return 0
    fi
    # The installed daemon validates the file with its own loader before any restart.
    if ! run_bounded "${QUERY_TIMEOUT_S}" "${DAEMON_BIN}" --check-config --config "${DAEMON_TOML}"; then
        absence_lock_abort
        printf '[FAIL] absence lock: soos-daemon --check-config refused %s (%s; %s not restarted)\n' "${DAEMON_TOML}" "${ABSENCE_LOCK_UNDONE}" "${UNIT}"
        return 1
    fi
    info "Restarting ${UNIT} to load the absence lock setting of ${DAEMON_TOML}"
    if ! run_bounded "${UNIT_START_TIMEOUT_S}" systemctl restart "${UNIT}" || ! daemon_ready; then
        absence_lock_abort
        run_bounded "${UNIT_START_TIMEOUT_S}" systemctl restart "${UNIT}" >/dev/null 2>&1 || true
        printf '[FAIL] absence lock: %s did not become ready with %s (%s)\n' "${UNIT}" "${DAEMON_TOML}" "${ABSENCE_LOCK_UNDONE}"
        return 1
    fi
    printf '[DONE] absence lock: %s (%s written by soos-admin absence-lock; %s restarted)\n' \
        "${ABSENCE_LOCK}" "${DAEMON_TOML}" "${UNIT}"
    absence_lock_notes
}

# --- Experimental sonar (GitHub #819 PR 4, ADR 2026-12-19 "Experimental Ultrasonic Sonar
# Presence Sensing", amendment "PR 4") ---
# Only with --sonar (or --absence-lock off while soos-admin turned the sonar on): soos-admin
# writes its managed block of daemon.toml (setup never writes the keys itself), soos-daemon
# --check-config checks the result, soos-daemon restarts; the backup, journal and restore rules
# are those of the absence lock. Off runs before the absence lock step (the sonar needs the
# watch), on after it. Setup never plays a tone and never starts the user helper: the owner
# calibrates it away from the desk and enables its user unit in the session.
SONAR_BACKUP=""
SONAR_EXISTED=false
SONAR_BLOCK_BEGIN="# BEGIN soos-admin presence.sonar"
SONAR_USER_UNIT="soos-sonar-helper.service"

# The requested mode: --sonar, or off when --absence-lock off meets a sonar block of soos-admin.
sonar_request() {
    if [[ -n "${SONAR}" ]]; then
        printf '%s' "${SONAR}"
    elif [[ "${ABSENCE_LOCK}" == off && ! -L "${DAEMON_TOML}" ]] \
            && grep -qsxF -- "${SONAR_BLOCK_BEGIN}" "${DAEMON_TOML}"; then
        printf 'off'
    fi
}

# The exact administrator command of the requested mode.
sonar_hint() {
    printf 'sudo soos-admin sonar %s --config %s && sudo systemctl restart soos-daemon' \
        "$(sonar_request)" "${DAEMON_READ_CONFIG}"
}

# Puts daemon.toml back as it was before this step, atomically, never through a link.
sonar_restore() {
    local tmp
    if [[ "${SONAR_EXISTED}" == true ]]; then
        [[ -n "${SONAR_BACKUP}" && -f "${SONAR_BACKUP}" ]] || return 1
        if [[ ! -L "${DAEMON_TOML}" ]] && cmp -s -- "${SONAR_BACKUP}" "${DAEMON_TOML}"; then
            return 0
        fi
        tmp="$(mktemp "${SYSCONFDIR}/soos/.daemon.toml.restore.XXXXXX")" || return 1
        if ! { cp -p -- "${SONAR_BACKUP}" "${tmp}" && mv -f -- "${tmp}" "${DAEMON_TOML}"; }; then
            rm -f -- "${tmp}"
            return 1
        fi
    else
        rm -f -- "${DAEMON_TOML}"
    fi
}

# Undoes the step after a failure, as absence_lock_abort does.
SONAR_UNDONE=""
sonar_abort() {
    if sonar_restore; then
        unset 'JOURNAL[${#JOURNAL[@]}-1]'
        SONAR_UNDONE="restored"
        return 0
    fi
    SONAR_UNDONE="NOT restored: the rollback retries it; check ${DAEMON_TOML}"
    return 1
}

# The consent warning and the owner's steps (printed with on, never run by setup).
sonar_notes() {
    if [[ "$1" == on ]]; then
        info "Sonar (experimental): the speaker plays near-ultrasonic tones (18-21 kHz) while it runs; some young people and most pets can hear them; it never unlocks or locks, and no audio is stored"
        info "Sonar: as ${TARGET_USER}, in your session (never as root): leave the desk and run soos-sonar-helper --calibrate (about 2 s of tones), then start its user unit:"
        info "  systemctl --user enable --now ${SONAR_USER_UNIT}"
        info "Turn it off with ./scripts/setup.sh --sonar off"
    else
        info "Sonar: as ${TARGET_USER}, stop the user helper too if it runs:"
        info "  systemctl --user disable --now ${SONAR_USER_UNIT}"
    fi
}

# Runs only when the requested mode is "$1": off before the absence lock step, on after it.
phase_sonar() {
    local want out="" rc=0
    want="$(sonar_request)"
    [[ -n "${want}" && "${want}" == "$1" ]] || return 0
    if [[ "${DAEMON_TOML}" != "${DAEMON_READ_CONFIG}" ]]; then
        printf '[SKIP] sonar: not applied: soos-daemon reads %s, not %s; as an administrator run: %s\n' \
            "${DAEMON_READ_CONFIG}" "${DAEMON_TOML}" "$(sonar_hint)"
        return 0
    fi
    if [[ -L "${DAEMON_TOML}" ]]; then
        printf '[SKIP] sonar: %s is a symbolic link; setup never follows it: %s\n' \
            "${DAEMON_TOML}" "$(sonar_hint)"
        return 0
    fi
    ensure_soos_conf_dir || return 1
    SONAR_EXISTED=false
    if [[ -e "${DAEMON_TOML}" ]]; then
        SONAR_EXISTED=true
        SONAR_BACKUP="$(umask 077 && mktemp "${SYSCONFDIR}/soos/.daemon.toml.sonar.XXXXXX")" || return 1
        cp -p -- "${DAEMON_TOML}" "${SONAR_BACKUP}" || return 1
    fi
    # Journaled before soos-admin runs, so a signal in any later window restores the file.
    JOURNAL+=(sonar_written)
    out="$(run_bounded "${QUERY_TIMEOUT_S}" "${ADMIN_BIN}" sonar "${want}" \
        --config "${DAEMON_TOML}" 2>&1)" || rc=$?
    if [[ "${rc}" -ne 0 ]]; then
        local undone="nothing changed"
        sonar_abort || undone="${SONAR_UNDONE}"
        printf '[FAIL] sonar: soos-admin sonar refused %s (exit %s; %s): %s\n' \
            "${DAEMON_TOML}" "${rc}" "${undone}" "${out%%$'\n'*}"
        return 1
    fi
    if { [[ "${SONAR_EXISTED}" == true ]] && cmp -s -- "${SONAR_BACKUP}" "${DAEMON_TOML}"; } \
            || { [[ "${SONAR_EXISTED}" != true ]] && [[ ! -e "${DAEMON_TOML}" ]]; }; then
        unset 'JOURNAL[${#JOURNAL[@]}-1]'
        printf '[DONE] sonar: already done (%s)\n' "${want}"
        sonar_notes "${want}"
        return 0
    fi
    if ! run_bounded "${QUERY_TIMEOUT_S}" "${DAEMON_BIN}" --check-config --config "${DAEMON_TOML}"; then
        sonar_abort
        printf '[FAIL] sonar: soos-daemon --check-config refused %s (%s; %s not restarted)\n' "${DAEMON_TOML}" "${SONAR_UNDONE}" "${UNIT}"
        return 1
    fi
    info "Restarting ${UNIT} to load the sonar setting of ${DAEMON_TOML}"
    if ! run_bounded "${UNIT_START_TIMEOUT_S}" systemctl restart "${UNIT}" || ! daemon_ready; then
        sonar_abort
        run_bounded "${UNIT_START_TIMEOUT_S}" systemctl restart "${UNIT}" >/dev/null 2>&1 || true
        printf '[FAIL] sonar: %s did not become ready with %s (%s)\n' "${UNIT}" "${DAEMON_TOML}" "${SONAR_UNDONE}"
        return 1
    fi
    printf '[DONE] sonar: %s (%s written by soos-admin sonar; %s restarted)\n' \
        "${want}" "${DAEMON_TOML}" "${UNIT}"
    sonar_notes "${want}"
}

# --- Optional eye-state model of the double blink (GitHub #881, ADR 2026-12-19 "Eye-State Model
# for the Double-Blink Intent Signal", amendment "Setup download") ---
# Only with --eye-model (or to keep a model that setup attested before a reinstall replaced the
# deployed manifest). on: scripts/download_models.sh --optional-only fetches the opt-in table of
# models/optional_models.toml (HTTPS from the official MediaPipe prefix only, size-bounded,
# temporary file, pinned SHA-256, root:root 0644), then setup appends that table in a managed
# block to the deployed manifest.toml, atomically and only after download_models.sh --check-only
# verified every attested model against the candidate manifest, and restarts soos-daemon. off:
# the managed block and the file go. Both are journaled and restored on any failure. A table an
# administrator appended by hand (no managed block) is never changed. Setup never edits
# daemon.toml here: [presence] presence_intent = "double_blink" stays the owner's own setting.
readonly EYE_MODEL_ID="mediapipe_face_landmarker_v2"
readonly EYE_MODEL_URL_PREFIX="https://storage.googleapis.com/mediapipe-models/"
readonly EYE_MODEL_BEGIN="# BEGIN soos-setup optional model ${EYE_MODEL_ID} (scripts/setup.sh --eye-model)"
readonly EYE_MODEL_END="# END soos-setup optional model ${EYE_MODEL_ID}"
# Bounds: the download (curl --max-time 900 inside download_models.sh, plus the hash) and the
# manifest read (soos-daemon's MAX_MANIFEST_BYTES) and the opt-in table (lines).
readonly EYE_MODEL_DOWNLOAD_TIMEOUT_S=960
readonly EYE_MODEL_MAX_MANIFEST_BYTES=65536
readonly EYE_MODEL_MAX_TABLE_LINES=128
OPTIONAL_MODELS="${WORKSPACE_ROOT}/models/optional_models.toml"
EYE_MODEL_TABLE=""
EYE_MODEL_FILE=""
EYE_MODEL_SIZE=""
EYE_MODEL_URL=""
EYE_MODEL_WAS_MANAGED=false
EYE_MODEL_MANIFEST_BACKUP=""
EYE_MODEL_FILE_BACKUP=""
EYE_MODEL_FILE_BACKUP_MOVED=false
EYE_MODEL_FILE_ADDED=false

# Reads the opt-in table of the eye-state model from models/optional_models.toml (from its
# header to the next table, at most EYE_MODEL_MAX_TABLE_LINES lines) into EYE_MODEL_TABLE, with
# its file name, size and source; refuses a missing table, a file name that is not a bare name
# and any source outside the official HTTPS prefix.
eye_model_load_table() {
    local line in_table=false count=0 re_str='^([a-z_]+)[[:space:]]*=[[:space:]]*"([^"\\]*)"[[:space:]]*(#.*)?$'
    local -a lines=()
    EYE_MODEL_TABLE="" EYE_MODEL_FILE="" EYE_MODEL_SIZE="" EYE_MODEL_URL=""
    [[ -f "${OPTIONAL_MODELS}" && ! -L "${OPTIONAL_MODELS}" ]] || return 1
    while IFS= read -r line || [[ -n "${line}" ]]; do
        line="${line%$'\r'}"
        if [[ "${in_table}" == false ]]; then
            [[ "${line}" == "[models.${EYE_MODEL_ID}]" ]] && in_table=true || continue
        elif [[ "${line}" == \[* ]]; then
            break
        fi
        count=$((count + 1))
        [[ "${count}" -le "${EYE_MODEL_MAX_TABLE_LINES}" ]] || return 1
        lines+=("${line}")
        if [[ "${line}" =~ ${re_str} ]]; then
            case "${BASH_REMATCH[1]}" in
                filename) EYE_MODEL_FILE="${BASH_REMATCH[2]}" ;;
                source_url) EYE_MODEL_URL="${BASH_REMATCH[2]}" ;;
            esac
        elif [[ "${line}" =~ ^size_bytes[[:space:]]*=[[:space:]]*([0-9]{1,10})[[:space:]]*$ ]]; then
            EYE_MODEL_SIZE="${BASH_REMATCH[1]}"
        fi
    done < "${OPTIONAL_MODELS}"
    [[ "${in_table}" == true ]] || return 1
    # Trailing blank lines are not part of the table.
    while [[ ${#lines[@]} -gt 0 && -z "${lines[-1]//[[:space:]]/}" ]]; do
        unset 'lines[-1]'
    done
    [[ "${EYE_MODEL_FILE}" =~ ^[A-Za-z0-9][A-Za-z0-9._-]*$ ]] || return 1
    [[ "${EYE_MODEL_URL}" == "${EYE_MODEL_URL_PREFIX}"* && "${EYE_MODEL_URL}" != *..* ]] || return 1
    [[ -n "${EYE_MODEL_SIZE}" ]] || return 1
    EYE_MODEL_TABLE="$(printf '%s\n' "${lines[@]}")"
}

# The managed block appended to the deployed manifest.
eye_model_block() {
    printf '%s\n%s\n%s\n' "${EYE_MODEL_BEGIN}" "${EYE_MODEL_TABLE}" "${EYE_MODEL_END}"
}

# The size of the model in megabytes, one decimal (3758596 bytes: 3.8 MB).
eye_model_size_mb() {
    local tenths=$(( (10#${EYE_MODEL_SIZE:-0} + 50000) / 100000 ))
    printf '%d.%d MB' $((tenths / 10)) $((tenths % 10))
}

# "managed" (the block of setup), "foreign" (the table without the block: an administrator's)
# or "absent", for the manifest at "$1".
eye_model_state() {
    local manifest="$1"
    [[ -f "${manifest}" ]] || { printf 'absent'; return 0; }
    if grep -qxF -- "${EYE_MODEL_BEGIN}" "${manifest}"; then
        printf 'managed'
    elif grep -qxF -- "[models.${EYE_MODEL_ID}]" "${manifest}"; then
        printf 'foreign'
    else
        printf 'absent'
    fi
}

# Prints the manifest at "$1" without the managed block (exact marker lines, block included).
# A BEGIN line without its END line is refused (status 1, nothing printed): the rest of the
# file is never dropped with it.
eye_model_strip() {
    local line skip=false kept=""
    while IFS= read -r line || [[ -n "${line}" ]]; do
        if [[ "${skip}" == false && "${line}" == "${EYE_MODEL_BEGIN}" ]]; then
            skip=true
            continue
        fi
        if [[ "${skip}" == true ]]; then
            [[ "${line}" == "${EYE_MODEL_END}" ]] && skip=false
            continue
        fi
        kept+="${line}"$'\n'
    done < "$1"
    [[ "${skip}" == false ]] || return 1
    printf '%s' "${kept}"
}

# Prints the manifest at "$1" with the managed block (any older block replaced); fails, and
# prints nothing, on an unterminated block.
eye_model_with_block() {
    local stripped
    stripped="$(eye_model_strip "$1" && printf x)" || return 1
    printf '%s' "${stripped%x}"
    eye_model_block
}

# True when the deployed manifest at "$2" is the repository manifest at "$1", or that manifest
# followed by the current managed block (the system phase stays "already done" with the model).
eye_model_manifest_current() {
    cmp -s -- "$1" "$2" && return 0
    eye_model_load_table || return 1
    cmp -s -- <(eye_model_with_block "$1") "$2"
}

# True when daemon.toml asks for the double blink: [presence] presence_intent = "double_blink".
eye_model_intent_configured() {
    local line table="" count=0
    local re_header='^[[:space:]]*\[([A-Za-z0-9_.-]+)\][[:space:]]*(#.*)?$'
    # A basic or a literal TOML string, like soos-daemon and the wizard
    # (soos_setup_tui::platform::double_blink_configured).
    local re_intent="^[[:space:]]*presence_intent[[:space:]]*=[[:space:]]*(\"double_blink\"|'double_blink')[[:space:]]*(#.*)?\$"
    [[ -f "${DAEMON_TOML}" && ! -L "${DAEMON_TOML}" ]] || return 1
    while IFS= read -r line || [[ -n "${line}" ]]; do
        count=$((count + 1))
        [[ "${count}" -le 4096 ]] || return 1
        line="${line%$'\r'}"
        if [[ "${line}" =~ ${re_header} ]]; then
            table="${BASH_REMATCH[1]}"
        elif [[ "${table}" == presence && "${line}" =~ ${re_intent} ]]; then
            return 0
        fi
    done < "${DAEMON_TOML}"
    return 1
}

# The requested mode: --eye-model, or "keep" when setup's block was in the deployed manifest
# before this run's system phase replaced it.
eye_model_request() {
    if [[ -n "${EYE_MODEL}" ]]; then
        printf '%s' "${EYE_MODEL}"
    elif [[ "${EYE_MODEL_WAS_MANAGED}" == true ]] \
            && [[ "$(eye_model_state "${MODELS_DIR}/manifest.toml")" == absent ]]; then
        printf 'keep'
    fi
}

# Puts the manifest and the model file back as they were before this step.
eye_model_restore() {
    local manifest="${MODELS_DIR}/manifest.toml" file="" tmp rc=0
    [[ -n "${EYE_MODEL_FILE}" ]] && file="${MODELS_DIR}/${EYE_MODEL_FILE}"
    if [[ -n "${EYE_MODEL_MANIFEST_BACKUP}" && -f "${EYE_MODEL_MANIFEST_BACKUP}" ]]; then
        if [[ -L "${manifest}" ]] || ! cmp -s -- "${EYE_MODEL_MANIFEST_BACKUP}" "${manifest}"; then
            tmp="$(mktemp "${MODELS_DIR}/.manifest.toml.restore.XXXXXX")" || return 1
            if ! { cp -p -- "${EYE_MODEL_MANIFEST_BACKUP}" "${tmp}" && mv -f -- "${tmp}" "${manifest}"; }; then
                rm -f -- "${tmp}"
                rc=1
            fi
        fi
    fi
    if [[ -n "${file}" && "${EYE_MODEL_FILE_ADDED}" == true ]]; then
        rm -f -- "${file}" || rc=1
    fi
    if [[ -n "${file}" && -n "${EYE_MODEL_FILE_BACKUP}" && -f "${EYE_MODEL_FILE_BACKUP}" ]]; then
        if [[ "${EYE_MODEL_FILE_BACKUP_MOVED}" == true && -e "${file}" ]]; then
            # The rename never happened (signal before it): the original is intact and the backup
            # is only the empty mktemp placeholder.
            rm -f -- "${EYE_MODEL_FILE_BACKUP}" || rc=1
        else
            mv -f -- "${EYE_MODEL_FILE_BACKUP}" "${file}" || rc=1
        fi
        EYE_MODEL_FILE_BACKUP=""
        EYE_MODEL_FILE_BACKUP_MOVED=false
    fi
    return "${rc}"
}

EYE_MODEL_UNDONE=""
eye_model_abort() {
    if eye_model_restore; then
        unset 'JOURNAL[${#JOURNAL[@]}-1]'
        EYE_MODEL_UNDONE="restored"
        return 0
    fi
    EYE_MODEL_UNDONE="NOT restored: the rollback retries it; check ${MODELS_DIR}"
    return 1
}

# Removes the backups of this step (EXIT trap and after a success).
eye_model_drop_backups() {
    [[ -n "${EYE_MODEL_MANIFEST_BACKUP}" ]] && rm -f -- "${EYE_MODEL_MANIFEST_BACKUP}"
    [[ -n "${EYE_MODEL_FILE_BACKUP}" ]] && rm -f -- "${EYE_MODEL_FILE_BACKUP}"
    EYE_MODEL_MANIFEST_BACKUP=""
    EYE_MODEL_FILE_BACKUP=""
    EYE_MODEL_FILE_BACKUP_MOVED=false
}

# What the model changes for the double blink, after the step.
eye_model_notes() {
    if [[ "$1" == on ]]; then
        if eye_model_intent_configured; then
            info "Eye model: the double blink of ${DAEMON_TOML} can now unlock; soos-admin status prints Presence Intent"
        else
            info "Eye model: unused until [presence] presence_intent = \"double_blink\" is set in ${DAEMON_TOML} (then restart soos-daemon); see Docs/DAEMON.md section 6.5"
        fi
    elif eye_model_intent_configured; then
        warn "Eye model: ${DAEMON_TOML} asks for the double blink, so presence never unlocks without the model (fail closed); turn it back on with ./scripts/setup.sh --eye-model on, or set presence_intent = \"none\""
    fi
}

# Keeps the model file aside ("cp": a copy, "mv": moved away) so an undo puts its bytes back.
# EYE_MODEL_FILE_BACKUP names the copy only once it is complete: a partial copy is deleted and
# never restored over the intact file. A failure undoes the step and says so.
eye_model_set_aside() {
    local file="${MODELS_DIR}/${EYE_MODEL_FILE}" backup="" ok=false
    if backup="$(umask 077 && mktemp "${MODELS_DIR}/.${EYE_MODEL_FILE}.eye.XXXXXX")"; then
        if [[ "$1" == mv ]]; then
            # Named before the rename, so a signal right after it still restores the file; the
            # restore tells a rename that never happened by the original still being in place.
            EYE_MODEL_FILE_BACKUP="${backup}"
            EYE_MODEL_FILE_BACKUP_MOVED=true
            mv -f -- "${file}" "${backup}" && ok=true
        else
            cp -p -- "${file}" "${backup}" && ok=true
        fi
    fi
    if [[ "${ok}" != true ]]; then
        [[ -n "${backup}" ]] && rm -f -- "${backup}"
        EYE_MODEL_FILE_BACKUP=""
        EYE_MODEL_FILE_BACKUP_MOVED=false
        eye_model_abort || true
        printf '[FAIL] eye model: %s could not be kept aside (%s; the double blink stays refused)\n' "${file}" "${EYE_MODEL_UNDONE}"
        return 1
    fi
    EYE_MODEL_FILE_BACKUP="${backup}"
}

# Runs the step. A failure undoes it (journal entry eye_model_changed) and says the gesture
# stays refused.
phase_eye_model() {
    local want manifest="${MODELS_DIR}/manifest.toml" state tmp rc=0 out=""
    want="$(eye_model_request)"
    [[ -n "${want}" ]] || return 0
    if [[ -L "${MODELS_DIR}" || ! -d "${MODELS_DIR}" || -L "${manifest}" || ! -f "${manifest}" ]]; then
        printf '[FAIL] eye model: %s or its manifest.toml is missing or a symbolic link; nothing changed\n' "${MODELS_DIR}"
        return 1
    fi
    if [[ "$(wc -c < "${manifest}")" -gt "${EYE_MODEL_MAX_MANIFEST_BYTES}" ]]; then
        printf '[FAIL] eye model: %s is larger than %s bytes; nothing changed\n' "${manifest}" "${EYE_MODEL_MAX_MANIFEST_BYTES}"
        return 1
    fi
    if ! eye_model_load_table; then
        printf '[FAIL] eye model: %s has no valid %s table (bare file name, size, HTTPS source under %s); nothing changed, the double blink stays refused\n' \
            "${OPTIONAL_MODELS}" "${EYE_MODEL_ID}" "${EYE_MODEL_URL_PREFIX}"
        return 1
    fi
    state="$(eye_model_state "${manifest}")"
    if [[ "${state}" == managed ]] && ! eye_model_strip "${manifest}" >/dev/null; then
        printf '[FAIL] eye model: %s has "%s" without its END line; setup never guesses where its block ends; nothing changed, the double blink stays refused (fix the file by hand)\n' \
            "${manifest}" "${EYE_MODEL_BEGIN}"
        return 1
    fi
    if [[ "${state}" == foreign ]]; then
        printf '[SKIP] eye model: %s attests %s without the setup block (an administrator appended it); setup never changes it\n' "${manifest}" "${EYE_MODEL_ID}"
        return 0
    fi
    if [[ "${want}" != off ]] \
            && [[ "$(eye_model_with_block "${manifest}" | wc -c)" -gt "${EYE_MODEL_MAX_MANIFEST_BYTES}" ]]; then
        printf '[FAIL] eye model: %s with the opt-in table would be larger than %s bytes (soos-daemon refuses it); nothing changed, the double blink stays refused\n' \
            "${manifest}" "${EYE_MODEL_MAX_MANIFEST_BYTES}"
        return 1
    fi
    if [[ "${want}" == off && "${state}" == absent ]]; then
        printf '[DONE] eye model: already done (off)\n'
        eye_model_notes off
        return 0
    fi
    if [[ "${want}" != off ]] && cmp -s -- <(eye_model_with_block "${manifest}") "${manifest}" \
            && run_bounded "${QUERY_TIMEOUT_S}" bash "${SCRIPT_DIR}/download_models.sh" --check-only \
                --optional-only "${EYE_MODEL_ID}" --optional-manifest "${OPTIONAL_MODELS}" \
                --target-dir "${MODELS_DIR}" >/dev/null 2>&1; then
        printf '[DONE] eye model: already done (on)\n'
        eye_model_notes on
        return 0
    fi
    EYE_MODEL_FILE_ADDED=false
    [[ -e "${MODELS_DIR}/${EYE_MODEL_FILE}" ]] || EYE_MODEL_FILE_ADDED=true
    EYE_MODEL_MANIFEST_BACKUP="$(umask 077 && mktemp "${MODELS_DIR}/.manifest.toml.eye.XXXXXX")" || return 1
    cp -p -- "${manifest}" "${EYE_MODEL_MANIFEST_BACKUP}" || return 1
    # Journaled before any change, so a signal in any later window restores both files.
    JOURNAL+=(eye_model_changed)
    if [[ "${want}" == off ]]; then
        if [[ -e "${MODELS_DIR}/${EYE_MODEL_FILE}" ]]; then
            eye_model_set_aside mv || return 1
        fi
    else
        # on: a file of the same name (another hash, or not attested) is kept aside first, so an
        # undo puts its bytes back, as off does.
        if [[ "${want}" == on && "${EYE_MODEL_FILE_ADDED}" == false ]]; then
            eye_model_set_aside cp || return 1
        fi
        local -a fetch=(--optional-only "${EYE_MODEL_ID}" --optional-manifest "${OPTIONAL_MODELS}"
            --require-url-prefix "${EYE_MODEL_URL_PREFIX}" --target-dir "${MODELS_DIR}")
        # keep: never a download, only the file already there (verified by its pinned hash).
        [[ "${want}" == keep ]] && fetch=(--check-only "${fetch[@]}")
        [[ "${want}" == on ]] && info "Eye model: downloading ${EYE_MODEL_FILE} ($(eye_model_size_mb)) from ${EYE_MODEL_URL} (pinned SHA-256 and size)"
        out="$(run_bounded "${EYE_MODEL_DOWNLOAD_TIMEOUT_S}" bash "${SCRIPT_DIR}/download_models.sh" "${fetch[@]}" 2>&1)" || rc=$?
        if [[ "${rc}" -ne 0 ]]; then
            eye_model_abort || true
            if [[ "${want}" == keep ]]; then
                printf '[SKIP] eye model: not attested again after the reinstall: %s does not verify (exit %s); the double blink stays refused; run ./scripts/setup.sh --eye-model on\n' \
                    "${MODELS_DIR}/${EYE_MODEL_FILE}" "${rc}"
                return 0
            fi
            printf '[FAIL] eye model: download or verification refused (exit %s; %s; nothing attested, the double blink stays refused): %s\n' \
                "${rc}" "${EYE_MODEL_UNDONE}" "$(printf '%s\n' "${out}" | grep -m1 -E 'ERROR|MISMATCH|refused' || printf '%s' "${out%%$'\n'*}")"
            return 1
        fi
    fi
    tmp="$(umask 077 && mktemp "${MODELS_DIR}/.manifest.toml.new.XXXXXX")" || { eye_model_abort; return 1; }
    if [[ "${want}" == off ]]; then
        eye_model_strip "${manifest}" > "${tmp}" || { rm -f -- "${tmp}"; eye_model_abort; return 1; }
    else
        eye_model_with_block "${manifest}" > "${tmp}" || { rm -f -- "${tmp}"; eye_model_abort; return 1; }
    fi
    chmod 0644 -- "${tmp}" || { rm -f -- "${tmp}"; eye_model_abort; return 1; }
    # Attested only after every model named by the candidate manifest verifies.
    if ! run_bounded "${EYE_MODEL_DOWNLOAD_TIMEOUT_S}" bash "${SCRIPT_DIR}/download_models.sh" --check-only \
            --manifest "${tmp}" --target-dir "${MODELS_DIR}" >/dev/null 2>&1; then
        rm -f -- "${tmp}"
        eye_model_abort || true
        printf '[FAIL] eye model: the candidate manifest does not verify (%s; nothing attested, the double blink stays refused)\n' "${EYE_MODEL_UNDONE}"
        return 1
    fi
    mv -f -- "${tmp}" "${manifest}" || { rm -f -- "${tmp}"; eye_model_abort; return 1; }
    [[ "${want}" == keep ]] && want=on
    info "Restarting ${UNIT} to load the models manifest ${manifest}"
    if ! run_bounded "${UNIT_START_TIMEOUT_S}" systemctl restart "${UNIT}" || ! daemon_ready; then
        eye_model_abort || true
        run_bounded "${UNIT_START_TIMEOUT_S}" systemctl restart "${UNIT}" >/dev/null 2>&1 || true
        printf '[FAIL] eye model: %s did not become ready with the new manifest (%s; the double blink stays refused)\n' "${UNIT}" "${EYE_MODEL_UNDONE}"
        return 1
    fi
    if [[ "${want}" == on ]]; then
        printf '[DONE] eye model: on (%s verified by its pinned SHA-256, root-owned 0644 in %s, attested in %s; %s restarted)\n' \
            "${EYE_MODEL_FILE}" "${MODELS_DIR}" "${manifest}" "${UNIT}"
    else
        # The file backup goes with the EXIT trap: a later failure of this run restores it.
        printf '[DONE] eye model: off (%s removed from %s and its file deleted; %s restarted)\n' "${EYE_MODEL_ID}" "${manifest}" "${UNIT}"
    fi
    eye_model_notes "${want}"
}

# --- Security key unlock (GitHub #817 PR 5, ADR 2026-12-18 "Physical Security Key Sandbox
# Drop-ins and Review Follow-ups", amendment of the second part) ---
# Only with --key-unlock: soos-admin writes its managed [hwkey] block of daemon.toml (setup
# never writes the keys itself and never copies the mode list), soos-daemon --check-config
# checks the result, the sandbox drop-ins of packaging/hwkey are installed while their option
# is on and removed while it is off (soos-admin reports which, lock_on_removal included),
# systemd reloads its units, soos-daemon restarts. daemon.toml and both drop-ins are backed up
# and restored byte for byte and atomically on any failure, also from the journal. Setup never
# asks for a PIN and never writes a pad: it prints the enrolment commands to run.
readonly KEY_DROPIN_DIR="${SYSCONFDIR}/systemd/system/${UNIT}.d"
readonly KEY_DROPIN_FIDO2="50-soos-hwkey-fido2.conf"
readonly KEY_DROPIN_STICK="50-soos-hwkey-stick.conf"
# The first line of both packaged drop-ins: a file of that name without it is an administrator's
# own, which setup never overwrites or removes (as scripts/uninstall.sh).
readonly KEY_DROPIN_MARKER="# soos-daemon drop-in: "
readonly KEY_STICK_WARNING="a plain USB stick can always be copied (dd), and a copy is detected only after the genuine stick was used again; it unlocks only together with the face (key_and_face); once plugged it needs no touch and no PIN, so against your own processes (malware running sudo while you face the camera) it is no stronger than the face alone, and on a FAT or exFAT stick those processes can read, and so copy, the pad"
KEY_UNLOCK_BACKUP=""
KEY_UNLOCK_EXISTED=false
# Copies of the drop-ins as they were (a directory under <sysconfdir>/soos), and which existed.
KEY_DROPIN_BACKUP=""
KEY_DROPIN_HAD=()
# Whether this step created the drop-in directory (removed again by a restore when empty).
KEY_DROPIN_DIR_CREATED=false

# The exact administrator commands of the requested settings.
key_unlock_hint() {
    local cmd="sudo soos-admin key-unlock ${KEY_UNLOCK}"
    [[ -n "${KEY_PLAIN_STICK}" ]] && cmd+=" --plain-stick ${KEY_PLAIN_STICK}"
    printf '%s --config %s, then install (option on) or remove (option off) the drop-ins packaging/hwkey/hwkey-fido2.conf and hwkey-stick.conf as %s/%s and %s, sudo systemctl daemon-reload && sudo systemctl restart soos-daemon' \
        "${cmd}" "${DAEMON_READ_CONFIG}" "/etc/systemd/system/${UNIT}.d" "${KEY_DROPIN_FIDO2}" "${KEY_DROPIN_STICK}"
}

# The packaged source of a drop-in name.
key_dropin_source() {
    case "$1" in
        "${KEY_DROPIN_FIDO2}") printf '%s' "${WORKSPACE_ROOT}/packaging/hwkey/hwkey-fido2.conf" ;;
        "${KEY_DROPIN_STICK}") printf '%s' "${WORKSPACE_ROOT}/packaging/hwkey/hwkey-stick.conf" ;;
        *) return 1 ;;
    esac
}

# Puts a file back from its backup copy atomically, never through a link (a fresh copy with
# mode and owner kept, renamed over the file); an unchanged file is left alone.
key_restore_file() {
    local backup="$1" target="$2" tmp
    if [[ ! -L "${target}" ]] && cmp -s -- "${backup}" "${target}"; then
        return 0
    fi
    tmp="$(mktemp "$(dirname -- "${target}")/.soos-restore.XXXXXX")" || return 1
    if ! { cp -p -- "${backup}" "${tmp}" && mv -f -- "${tmp}" "${target}"; }; then
        rm -f -- "${tmp:?}"
        return 1
    fi
}

# Puts daemon.toml and both drop-ins back as they were before this step (removed when the step
# created them). Returns 1 when a file could not be restored.
key_unlock_restore() {
    local rc=0 name
    if [[ "${KEY_UNLOCK_EXISTED}" == true ]]; then
        if [[ -n "${KEY_UNLOCK_BACKUP}" && -f "${KEY_UNLOCK_BACKUP}" ]]; then
            key_restore_file "${KEY_UNLOCK_BACKUP}" "${DAEMON_TOML}" || rc=1
        else
            rc=1
        fi
    else
        rm -f -- "${DAEMON_TOML:?}" || rc=1
    fi
    for name in "${KEY_DROPIN_FIDO2}" "${KEY_DROPIN_STICK}"; do
        if [[ " ${KEY_DROPIN_HAD[*]} " == *" ${name} "* ]]; then
            if [[ -n "${KEY_DROPIN_BACKUP}" && -f "${KEY_DROPIN_BACKUP}/${name}" ]]; then
                key_restore_file "${KEY_DROPIN_BACKUP}/${name}" "${KEY_DROPIN_DIR}/${name}" || rc=1
            else
                rc=1
            fi
        else
            rm -f -- "${KEY_DROPIN_DIR:?}/${name:?}" || rc=1
        fi
    done
    if [[ "${KEY_DROPIN_DIR_CREATED}" == true ]]; then
        rmdir -- "${KEY_DROPIN_DIR}" 2>/dev/null || true
    fi
    return "${rc}"
}

# Removes the backup copies (the end of the step and the EXIT trap).
key_unlock_drop_backups() {
    if [[ -n "${KEY_UNLOCK_BACKUP}" ]]; then
        rm -f -- "${KEY_UNLOCK_BACKUP:?}"
    fi
    if [[ -n "${KEY_DROPIN_BACKUP}" ]]; then
        rm -f -- "${KEY_DROPIN_BACKUP:?}/${KEY_DROPIN_FIDO2:?}" "${KEY_DROPIN_BACKUP:?}/${KEY_DROPIN_STICK:?}"
        rmdir -- "${KEY_DROPIN_BACKUP:?}" 2>/dev/null || true
    fi
    KEY_UNLOCK_BACKUP=""
    KEY_DROPIN_BACKUP=""
    return 0
}

# Whether the drop-in `name` exists without the packaged marker line (an administrator's file,
# or anything that is not a regular file): 0 when it is foreign, 1 when absent or a soos one.
key_dropin_foreign() {
    local target="${KEY_DROPIN_DIR}/$1" first=""
    [[ -e "${target}" || -L "${target}" ]] || return 1
    if [[ -f "${target}" && ! -L "${target}" ]] && IFS= read -r first < "${target}" \
            && [[ "${first}" == "${KEY_DROPIN_MARKER}"* ]]; then
        return 1
    fi
    return 0
}

# Installs the drop-in `name` (state on) or removes it (state off); returns 2 when it is
# already so, 3 when an existing file of that name lacks the packaged marker line (left
# untouched), 1 on a failure. The copy goes through a fresh file of the same directory renamed
# over the target, mode 0644.
key_dropin_apply() {
    local name="$1" state="$2" target source tmp
    target="${KEY_DROPIN_DIR}/${name}"
    source="$(key_dropin_source "${name}")" || return 1
    key_dropin_foreign "${name}" && return 3
    if [[ "${state}" == off ]]; then
        [[ -e "${target}" || -L "${target}" ]] || return 2
        rm -f -- "${target:?}" || return 1
        return 0
    fi
    [[ -f "${source}" && ! -L "${source}" ]] || return 1
    if [[ -f "${target}" && ! -L "${target}" ]] && cmp -s -- "${source}" "${target}"; then
        return 2
    fi
    if [[ ! -d "${KEY_DROPIN_DIR}" ]]; then
        install -d -m 0755 -- "${KEY_DROPIN_DIR}" || return 1
        KEY_DROPIN_DIR_CREATED=true
    fi
    tmp="$(mktemp "${KEY_DROPIN_DIR}/.${name}.XXXXXX")" || return 1
    if ! { cp -- "${source}" "${tmp}" && chmod 0644 -- "${tmp}" && mv -f -- "${tmp}" "${target}"; }; then
        rm -f -- "${tmp:?}"
        return 1
    fi
}

# What to run next: the enrolment commands, which setup never runs (they ask for the key's PIN
# and a touch, or write the stick's pad), the timeouts the touch needs, and the plain-stick
# warning.
key_unlock_notes() {
    local mode="$1" stick="$2"
    if [[ "${mode}" == off ]]; then
        info "Security key unlock: off (the face as before; the password always works)"
        return 0
    fi
    info "Security key unlock: enrol each key yourself (setup never asks for a PIN): sudo soos-admin key enroll --user ${TARGET_USER} --label <name> (enter the key's PIN, then touch it); a second key as a backup is recommended"
    info "Security key unlock: the key search and the touch need [dispatcher] connection_timeout_ms of at least 5000 and the PAM timeout_ms raised to match; soos-admin status flags a short one (key unlocks then fail closed; the password always works)"
    # Every mode but fallback (off returned above) needs the key: the face alone is refused
    # (KeyMissing of soos-hwkey), presence auto-unlock never unlocks (it cannot ask for the
    # key; KeyMode::allows_presence_unlock) and the daemon refuses the companion's remote
    # unlock (KeyMode::allows_remote_unlock, GitHub #817).
    if [[ "${mode}" != fallback ]]; then
        warn "Security key unlock (${mode}): the face alone no longer unlocks and presence auto-unlock is off in this mode (the absence lock still locks); the phone's remote unlock is refused too (remote lock still works); until a key is enrolled for ${TARGET_USER} only the password unlocks; the password keeps working"
    fi
    if [[ "${stick}" == on ]]; then
        info "Plain stick: sudo soos-admin key enroll-stick --user ${TARGET_USER} --label usb --uuid <filesystem UUID from lsblk -o NAME,UUID,MOUNTPOINT> --accept-copy-risk (setup never writes the pad)"
        warn "Plain stick: ${KEY_STICK_WARNING}"
    fi
}

# Undoes the step after a failure. When the restore worked, the journal entry and the backups
# are dropped and KEY_UNLOCK_UNDONE reads "restored"; when it failed, both are kept so the
# rollback of the failed phase retries the restore, KEY_UNLOCK_UNDONE says so, and it returns 1.
KEY_UNLOCK_UNDONE=""
key_unlock_abort() {
    if key_unlock_restore; then
        unset 'JOURNAL[${#JOURNAL[@]}-1]'
        key_unlock_drop_backups
        KEY_UNLOCK_UNDONE="restored"
        return 0
    fi
    KEY_UNLOCK_UNDONE="NOT restored: the rollback retries it; check ${DAEMON_TOML} and ${KEY_DROPIN_DIR}"
    return 1
}

phase_key_unlock() {
    [[ -n "${KEY_UNLOCK}" ]] || return 0
    local out="" rc=0 line="" fido2="" stick="" name state changed=false dropins_changed=false mode="" verb
    if [[ "${DAEMON_TOML}" != "${DAEMON_READ_CONFIG}" ]]; then
        printf '[SKIP] key unlock: not applied: soos-daemon reads %s, not %s; as an administrator run: %s\n' \
            "${DAEMON_READ_CONFIG}" "${DAEMON_TOML}" "$(key_unlock_hint)"
        return 0
    fi
    for name in "${DAEMON_TOML}" "${KEY_DROPIN_DIR}" "${KEY_DROPIN_DIR}/${KEY_DROPIN_FIDO2}" "${KEY_DROPIN_DIR}/${KEY_DROPIN_STICK}"; do
        if [[ -L "${name}" ]]; then
            printf '[SKIP] key unlock: %s is a symbolic link; setup never follows it: %s\n' \
                "${name}" "$(key_unlock_hint)"
            return 0
        fi
    done
    for name in "${KEY_DROPIN_FIDO2}" "${KEY_DROPIN_STICK}"; do
        if key_dropin_foreign "${name}"; then
            printf '[SKIP] key unlock: not applied: %s/%s is not a soos drop-in (no packaged marker line); setup never overwrites or removes it: %s\n' \
                "${KEY_DROPIN_DIR}" "${name}" "$(key_unlock_hint)"
            return 0
        fi
    done
    ensure_soos_conf_dir || return 1
    KEY_UNLOCK_EXISTED=false
    KEY_DROPIN_HAD=()
    KEY_DROPIN_DIR_CREATED=false
    if [[ -e "${DAEMON_TOML}" ]]; then
        KEY_UNLOCK_EXISTED=true
        KEY_UNLOCK_BACKUP="$(umask 077 && mktemp "${SYSCONFDIR}/soos/.daemon.toml.key-unlock.XXXXXX")" || return 1
        cp -p -- "${DAEMON_TOML}" "${KEY_UNLOCK_BACKUP}" || return 1
    fi
    for name in "${KEY_DROPIN_FIDO2}" "${KEY_DROPIN_STICK}"; do
        if [[ -e "${KEY_DROPIN_DIR}/${name}" ]]; then
            if [[ -z "${KEY_DROPIN_BACKUP}" ]]; then
                KEY_DROPIN_BACKUP="$(umask 077 && mktemp -d "${SYSCONFDIR}/soos/.hwkey-dropins.XXXXXX")" || return 1
            fi
            cp -p -- "${KEY_DROPIN_DIR}/${name}" "${KEY_DROPIN_BACKUP}/${name}" || return 1
            KEY_DROPIN_HAD+=("${name}")
        fi
    done
    # Journaled before soos-admin runs, so a signal in any later window restores the files (a
    # no-op while they are unchanged).
    JOURNAL+=(key_unlock_written)
    if [[ -n "${KEY_PLAIN_STICK}" ]]; then
        out="$(run_bounded "${QUERY_TIMEOUT_S}" "${ADMIN_BIN}" key-unlock "${KEY_UNLOCK}" \
            --plain-stick "${KEY_PLAIN_STICK}" --config "${DAEMON_TOML}" 2>&1)" || rc=$?
    else
        out="$(run_bounded "${QUERY_TIMEOUT_S}" "${ADMIN_BIN}" key-unlock "${KEY_UNLOCK}" \
            --config "${DAEMON_TOML}" 2>&1)" || rc=$?
    fi
    if [[ "${rc}" -ne 0 ]]; then
        local undone="nothing changed"
        key_unlock_abort || undone="${KEY_UNLOCK_UNDONE}"
        printf '[FAIL] key unlock: soos-admin key-unlock refused %s (exit %s; %s): %s\n' \
            "${DAEMON_TOML}" "${rc}" "${undone}" "${out%%$'\n'*}"
        return 1
    fi
    while IFS= read -r line; do
        if [[ "${line}" =~ ^drop-ins:\ fido2=(on|off)\ stick=(on|off)$ ]]; then
            fido2="${BASH_REMATCH[1]}"
            stick="${BASH_REMATCH[2]}"
        elif [[ "${line}" =~ ^key\ unlock:\ mode\ ([a-z_]+), ]]; then
            mode="${BASH_REMATCH[1]}"
        fi
    done <<< "${out}"
    if [[ -z "${fido2}" || -z "${mode}" ]]; then
        key_unlock_abort
        printf '[FAIL] key unlock: soos-admin key-unlock reported no drop-in state (%s %s)\n' "${DAEMON_TOML}" "${KEY_UNLOCK_UNDONE}"
        return 1
    fi
    if { [[ "${KEY_UNLOCK_EXISTED}" == true ]] && ! cmp -s -- "${KEY_UNLOCK_BACKUP}" "${DAEMON_TOML}"; } \
            || { [[ "${KEY_UNLOCK_EXISTED}" != true ]] && [[ -e "${DAEMON_TOML}" ]]; }; then
        changed=true
    fi
    # The installed daemon validates the file with its own loader before anything else.
    if [[ "${changed}" == true ]] \
            && ! run_bounded "${QUERY_TIMEOUT_S}" "${DAEMON_BIN}" --check-config --config "${DAEMON_TOML}"; then
        key_unlock_abort
        printf '[FAIL] key unlock: soos-daemon --check-config refused %s (%s; %s not restarted)\n' "${DAEMON_TOML}" "${KEY_UNLOCK_UNDONE}" "${UNIT}"
        return 1
    fi
    for name in "${KEY_DROPIN_FIDO2}" "${KEY_DROPIN_STICK}"; do
        state="${fido2}"
        [[ "${name}" == "${KEY_DROPIN_STICK}" ]] && state="${stick}"
        rc=0
        key_dropin_apply "${name}" "${state}" || rc=$?
        if [[ "${rc}" -eq 0 ]]; then
            dropins_changed=true
        elif [[ "${rc}" -eq 3 ]]; then
            # Appeared since the check above: left untouched, the step undone.
            key_unlock_abort || {
                printf '[FAIL] key unlock: %s/%s is not a soos drop-in (%s; %s not restarted)\n' \
                    "${KEY_DROPIN_DIR}" "${name}" "${KEY_UNLOCK_UNDONE}" "${UNIT}"
                return 1
            }
            printf '[SKIP] key unlock: not applied: %s/%s is not a soos drop-in (no packaged marker line); setup never overwrites or removes it (%s restored): %s\n' \
                "${KEY_DROPIN_DIR}" "${name}" "${DAEMON_TOML}" "$(key_unlock_hint)"
            return 0
        elif [[ "${rc}" -ne 2 ]]; then
            key_unlock_abort
            verb=remove
            [[ "${state}" == on ]] && verb=install
            printf '[FAIL] key unlock: cannot %s %s/%s (%s; %s not restarted)\n' \
                "${verb}" "${KEY_DROPIN_DIR}" "${name}" "${KEY_UNLOCK_UNDONE}" "${UNIT}"
            return 1
        fi
    done
    if [[ "${changed}" != true && "${dropins_changed}" != true ]]; then
        # Nothing changed: no restore and no daemon restart on a later rollback.
        unset 'JOURNAL[${#JOURNAL[@]}-1]'
        key_unlock_drop_backups
        printf '[DONE] key unlock: already done (%s)\n' "${mode}"
        key_unlock_notes "${mode}" "${stick}"
        return 0
    fi
    if [[ "${dropins_changed}" == true ]] \
            && ! run_bounded "${UNIT_START_TIMEOUT_S}" systemctl daemon-reload; then
        key_unlock_abort
        run_bounded "${UNIT_START_TIMEOUT_S}" systemctl daemon-reload >/dev/null 2>&1 || true
        printf '[FAIL] key unlock: systemctl daemon-reload failed (%s; %s not restarted)\n' "${KEY_UNLOCK_UNDONE}" "${UNIT}"
        return 1
    fi
    info "Restarting ${UNIT} to load the security key settings of ${DAEMON_TOML}"
    if ! run_bounded "${UNIT_START_TIMEOUT_S}" systemctl restart "${UNIT}" || ! daemon_ready; then
        key_unlock_abort
        if [[ "${dropins_changed}" == true ]]; then
            run_bounded "${UNIT_START_TIMEOUT_S}" systemctl daemon-reload >/dev/null 2>&1 || true
        fi
        run_bounded "${UNIT_START_TIMEOUT_S}" systemctl restart "${UNIT}" >/dev/null 2>&1 || true
        printf '[FAIL] key unlock: %s did not become ready with %s (%s)\n' "${UNIT}" "${DAEMON_TOML}" "${KEY_UNLOCK_UNDONE}"
        return 1
    fi
    printf '[DONE] key unlock: %s (%s written by soos-admin key-unlock; drop-ins: FIDO2 access %s, plain stick access %s; %s restarted)\n' \
        "${mode}" "${DAEMON_TOML}" "${fido2}" "${stick}" "${UNIT}"
    key_unlock_notes "${mode}" "${stick}"
}

daemon_ready() {
    bash "${SCRIPT_DIR}/wait_daemon_ready.sh" \
        --socket "${RUNSTATEDIR}/soos/daemon.sock" \
        --manifest "${MODELS_DIR}/manifest.toml" \
        --admin "${ADMIN_BIN}" \
        --optional-camera /dev \
        --timeout "${READY_TIMEOUT_S}"
}

CAMERA_OK=false
DAEMON_HEALTHY=false
phase_verify() {
    if ! daemon_ready; then
        printf '[FAIL] verify: the daemon is not ready (journalctl -u soos-daemon.service)\n'
        if [[ "${SYSTEM_SKIPPED}" == true ]]; then
            error "The install looked complete but the daemon is not ready: re-run setup with --reinstall."
        fi
        return 1
    fi
    DAEMON_HEALTHY=true
    info "Camera report (metadata only, no frame captured):"
    if run_bounded "${CAMERA_TIMEOUT_S}" "${ADMIN_BIN}" camera list --config "${SYSCONFDIR}/soos/daemon.toml"; then
        CAMERA_OK=true
        printf '[DONE] verify: daemon healthy, camera selected\n'
    else
        warn "no camera selected: check the camera connection and [pipeline] camera_device in ${SYSCONFDIR}/soos/daemon.toml"
        printf '[DONE] verify: daemon healthy, no camera selected\n'
    fi
}

ENROLL_FAILED=false
phase_enrollment() {
    local reason="" rc=0
    if [[ "${ENROLL}" != true ]]; then
        reason="--no-enroll"
    elif [[ -e "$(template_path)" ]]; then
        printf '[DONE] enrollment: already done (%s has a template)\n' "${TARGET_USER}"
        return 0
    elif enroll_other_user_refused; then
        reason="${TARGET_USER} is not the user of this session (pass --enroll-other-user when ${TARGET_USER} is in front of the camera)"
    elif [[ "${LOCAL_SEAT}" != true ]]; then
        reason="remote session or no local seat"
    elif [[ "${CAMERA_OK}" != true ]]; then
        reason="no camera"
    fi
    if [[ -n "${reason}" ]]; then
        printf '[SKIP] enrollment: %s - run at the PC, in front of the camera: %s\n' "${reason}" "$(enroll_command)"
        if [[ "${reason}" == "remote session or no local seat" && "${SYSTEM_PHASE}" != true ]]; then
            info "Started as root, setup only trusts the session of this shell: at the PC, re-run ./scripts/setup.sh without sudo from the desktop session."
        fi
        return 0
    fi
    # soos-daemon is the exclusive owner of the camera: stop it for the enrollment;
    # the EXIT trap starts it again on every exit path.
    info "Stopping ${UNIT} for the enrollment (it owns the camera); it is started again afterwards."
    DAEMON_STOPPED=true
    run_bounded "${UNIT_START_TIMEOUT_S}" systemctl stop "${UNIT}" || rc=$?
    if [[ "${rc}" -eq 0 ]]; then
        # Without a terminal the run was confirmed with --yes: soos-enroll then saves the
        # new template without its own [y/N] prompt (only reached when none exists).
        local -a confirm=()
        [[ -t 0 ]] || confirm=(--yes)
        if [[ "$(session_user)" == "${TARGET_USER}" ]]; then
            info "Enrolling ${TARGET_USER}: a face is captured now, at this PC; look at the camera."
        else
            info "Enrolling ${TARGET_USER} (--enroll-other-user): ${TARGET_USER} must be in front of the camera now, at this PC."
        fi
        "${ENROLL_BIN}" --biometrics-dir "${BIOMETRICS_DIR}" --key-file "${MASTER_KEY}" \
            --models-dir "${MODELS_DIR}" enroll --username "${TARGET_USER}" "${confirm[@]}" || rc=$?
    fi
    # The stop marker is cleared only once the unit was started again, so a signal
    # before that point still leaves the restart to the EXIT trap.
    if run_bounded "${UNIT_START_TIMEOUT_S}" systemctl start "${UNIT}"; then
        DAEMON_STOPPED=false
        if ! daemon_ready; then
            printf '[FAIL] enrollment: %s did not become ready; see journalctl -u soos-daemon.service\n' "${UNIT}"
            NOT_READY_AFTER_ENROLL=true
        fi
    else
        printf '[FAIL] enrollment: %s did not start again; see journalctl -u soos-daemon.service\n' "${UNIT}"
        NOT_READY_AFTER_ENROLL=true
    fi
    if [[ "${rc}" -eq 0 ]]; then
        printf '[DONE] enrollment: %s enrolled\n' "${TARGET_USER}"
        if [[ "${PAM_STACK_STATUS}" == "active" ]]; then
            warn "PAM is active in ${PAM_STACK_FILE}: the new template of ${TARGET_USER} is accepted now by every service that includes this stack."
        elif [[ "${PAM_STACK_STATUS}" == "gdm-active" ]]; then
            warn "PAM is active for the GDM login in ${PAM_STACK_FILE}: the new template of ${TARGET_USER} is accepted now at the GDM password prompt."
        fi
        # GitHub #516: a new enrollment starts with presence auto-unlock off for that account.
        info "Presence auto-unlock is off for the new enrollment of ${TARGET_USER}; to turn it on: sudo ${ENROLL_BIN} presence on --username ${TARGET_USER} (it does not run the lock screen's own auth modules, a second factor included)."
    else
        ENROLL_FAILED=true
        printf '[FAIL] enrollment: retry at the PC, in front of the camera: %s\n' "$(enroll_command)"
    fi
}

# pam phase (GitHub #707, owner decision of 2026-12-13; ADR 2026-12-18 "Setup Activates the
# Distribution PAM Profile by Default"): activates the family's PAM profile once the daemon is
# healthy and TARGET_USER has a face template. Every unmet condition is a skip with its reason,
# never a failure. scripts/pam_activate.sh does the edit: probe, snapshot (scripts/
# pam_snapshot.sh), the family command, post-check, and the restore on any failure. Returns 1
# only when the helper failed (the stack restored, or the restore incomplete: PAM_RESTORE_OK).
PAM_ACTIVATED_NOW=false
PAM_SKIP_REASON=""
PAM_FAIL_REASON=""
PAM_RESTORE_OK=true
PAM_EDITING=false
PAM_SIGNAL=""
pam_skip() {
    PAM_SKIP_REASON="$1"
    printf '[SKIP] pam: %s\n' "$1"
}
phase_pam() {
    local out="" rc=0 verdict text
    if [[ "${PAM_MODE}" != on ]]; then
        pam_skip "--pam off (the PAM stack is left as it is)"
        return 0
    fi
    probe_pam_stack
    case "${PAM_STACK_STATUS}" in
        active)
            printf '[DONE] pam: already done (pam_soos.so in %s)\n' "${PAM_STACK_FILE}"
            return 0
            ;;
        unreadable)
            pam_skip "cannot read ${PAM_STACK_FILE}"
            return 0
            ;;
        unchecked)
            pam_skip "${PAM_PROBE#"${WORKSPACE_ROOT}"/} did not answer"
            return 0
            ;;
    esac
    if [[ "${DAEMON_HEALTHY}" != true ]]; then
        pam_skip "the daemon is not healthy"
    # ./setup.sh prepares the stack before the soos app adds a face (owner decision of
    # 2026-12-23): without a template soos-daemon refuses at once, with no camera wake.
    elif [[ -z "${TARGET_UID}" || ( ! -e "$(template_path)" && ${#CARGO_PROGRESS[@]} -eq 0 ) ]]; then
        pam_skip "${TARGET_USER} has no face template yet (enroll first: $(enroll_command), then: sudo ./scripts/setup.sh --only-phase pam --user ${TARGET_USER})"
    elif [[ ! -f "${PAM_DIR}/pam_soos.so" ]]; then
        pam_skip "pam_soos.so is not installed in ${PAM_DIR}"
    elif ! pam_template_present; then
        pam_skip "the ${FAMILY} PAM template of soos is not installed"
    elif [[ ! -f "${PAM_HELPER}" ]]; then
        pam_skip "${PAM_HELPER#"${WORKSPACE_ROOT}"/} is missing"
    fi
    [[ -z "${PAM_SKIP_REASON}" ]] || return 0
    info "Activating the ${FAMILY} PAM profile (snapshot first; the stack is restored on any failure; the password prompt stays)"
    PAM_EDITING=true
    # exec: no shell in between that a signal could stop before the helper has answered.
    out="$(exec bash "${PAM_HELPER}" --family "${FAMILY}" --sysconfdir "${SYSCONFDIR}" --localstatedir "${LOCALSTATEDIR}")" || rc=$?
    PAM_EDITING=false
    # A signal that ends the helper with no answer came before its first change. Any other end
    # (4, or a killed helper) proves no restore, and nothing may hide it from now on.
    case "${rc}:${out}" in
        [0-3]:*|129:|130:|131:|143:) [[ -z "${PAM_SIGNAL}" ]] || on_signal "${PAM_SIGNAL}" ;;
        *)
            PAM_RESTORE_OK=false
            trap '' HUP INT QUIT TERM
            ;;
    esac
    out="${out##*$'\n'}"
    verdict="${out%%$'\t'*}"
    text=""
    [[ "${out}" == *$'\t'* ]] && text="${out#*$'\t'}"
    text="${text//[[:cntrl:]]/?}"
    case "${rc}:${verdict}" in
        0:active)
            printf '[DONE] pam: already done (pam_soos.so in %s)\n' "${text}"
            ;;
        0:done)
            PAM_ACTIVATED_NOW=true
            printf '[DONE] pam: %s\n' "${text}"
            ;;
        3:skip)
            pam_skip "${text}"
            ;;
        *)
            PAM_FAIL_REASON="${text:-scripts/pam_activate.sh failed (exit ${rc})}"
            printf '[FAIL] pam: %s\n' "${PAM_FAIL_REASON}"
            probe_pam_stack
            return 1
            ;;
    esac
    probe_pam_stack
    return 0
}

# Ends the root half after a failed pam phase: the state file is written, the fixed error names
# what happened, nothing else is rolled back. Exit 6, except after a failed enrollment of the
# same run, whose exit 3 wins (the retry it prints comes first).
finish_pam_failed() {
    local rc="${EXIT_PAM}"
    [[ "${ENROLL_FAILED}" == true ]] && rc="${EXIT_INCOMPLETE}"
    if [[ "${PAM_RESTORE_OK}" == true ]]; then
        error "PAM activation FAILED; the PAM stack was restored to its content before the step, the password prompt is unchanged. Nothing else was rolled back. Retry later with: sudo ./scripts/setup.sh --only-phase pam --user ${TARGET_USER}, or keep it off with --pam off."
    else
        error "PAM activation FAILED and the PAM stack could NOT be restored automatically: follow the [FAIL] pam line above now, before you log out; to turn face authentication off at once: sudo touch ${KILL_SWITCH_READ_FLAG}"
    fi
    finish_with_state "${rc}"
}

print_summary() {
    echo ""
    info "Summary:"
    if [[ "${GROUP_ADDED_NOW}" == true ]]; then
        info "  ${TARGET_USER} was added to the soos group: log out and back in for it to apply."
    fi
    info "  Presence: $(presence_report)"
    info "  Lock widget: $(lock_widget_report)"
    # Started as root, the user half never runs: the locker lines are printed here.
    if [[ "${SYSTEM_PHASE}" != true && ${#LOCKERS[@]} -gt 0 ]]; then
        print_lockscreen_lines
    fi
    case "${PAM_STACK_STATUS}" in
        active)
            if [[ "${PAM_ACTIVATED_NOW}" == true ]]; then
                info "  PAM: activated by setup in ${PAM_STACK_FILE}: an enrolled face is accepted now by every service that includes this stack; the password prompt stays (rollback: sudo ./scripts/uninstall.sh --keep-data, or Docs/DISTRIBUTION_DEPLOYMENT.md)."
            else
                info "  PAM: active in ${PAM_STACK_FILE}: an enrolled face is accepted now by every service that includes this stack (rollback: Docs/DISTRIBUTION_DEPLOYMENT.md)."
            fi
            ;;
        gdm-active) info "  PAM: active for the GDM login only in ${PAM_STACK_FILE} (set up by soos-admin gdm): an enrolled face is accepted now at the GDM password prompt; the shared ${FAMILY} stack has no pam_soos.so rule (soos-admin gdm disable rolls it back)." ;;
        unreadable) info "  PAM: unknown (setup cannot read ${PAM_STACK_FILE}): if it calls pam_soos.so, an enrolled face is accepted now by every service that includes it." ;;
        unchecked) info "  PAM: not checked (${PAM_PROBE#"${WORKSPACE_ROOT}"/} did not answer): if the stack calls pam_soos.so, an enrolled face is accepted now by every service that includes it." ;;
        *) info "  PAM is not activated: no pam_soos.so rule in the shared ${FAMILY} stack or in the GDM stack (${PAM_FAIL_REASON:-${PAM_SKIP_REASON:-the pam phase did not run}}); see Docs/DISTRIBUTION_DEPLOYMENT.md." ;;
    esac
    if [[ -n "${COMPANION_SKIP}" ]]; then
        info "  Phone companion: skipped (${COMPANION_SKIP})."
    fi
    info "  Use: soos, the desktop app (also in the applications menu); soos-cli, the terminal menu (soos-cli admin ... and soos-cli enroll ... are soos-admin and soos-enroll)."
    info "  Rescue: sudo touch ${KILL_SWITCH_READ_FLAG}   Remove: sudo ./scripts/uninstall.sh --keep-data"
}

finish_with_state() {
    local rc="$1"
    trap - HUP INT QUIT TERM
    ROLLBACK_ARMED=false
    if ! write_state; then
        printf '[FAIL] state\n'
        error "Could not write ${STATE_FILE}; the changes of this run are kept (setup can be re-run)."
        exit "${EXIT_FAILURE}"
    fi
    # The last step of the root half, after the enrollment and the pam phase; it never
    # changes the exit code (the user half judges the outcome from the live state).
    if [[ "${rc}" -eq 0 || "${rc}" -eq "${EXIT_INCOMPLETE}" || "${rc}" -eq "${EXIT_PAM}" ]]; then
        phase_expose || true
    fi
    print_summary
    exit "${rc}"
}

# Root half, last step (spec section 7.3; owner decisions OD-T1 and OD-Q1): install, start and
# sign in to Tailscale, then publish the companion socket of --user, through
# scripts/setup_exposure.sh, which re-checks every input as root.
phase_expose() {
    [[ -n "${TS_SETUP_ARG}${TS_EXPOSE_ARG}" ]] || return 0
    if [[ "${EXPOSURE_HELPER_OK}" != true ]]; then
        printf '[SKIP] tailscale: scripts/setup_exposure.sh is missing\n'
        return 0
    fi
    if [[ -n "${TS_SETUP_ARG}" ]]; then
        local -a prepare=(prepare --action "${TS_SETUP_ARG}" --family "${FAMILY}" --sysconfdir "${SYSCONFDIR}" --sign-in "${TS_SIGN_IN_ARG:-no}")
        [[ -n "${TS_KEY_ARG}" ]] && prepare+=(--key "${TS_KEY_ARG}")
        bash "${EXPOSURE_HELPER}" "${prepare[@]}" || true
    fi
    if [[ -n "${TS_EXPOSE_ARG}" ]]; then
        bash "${EXPOSURE_HELPER}" expose --uid "${TARGET_UID}" --user "${TARGET_USER}" \
            --mode "${TS_EXPOSE_ARG}" --recover "${TS_RECOVER_ARG:-no}" || true
    fi
}

SYSTEM_SKIPPED=false
NOT_READY_AFTER_ENROLL=false
PREVIEW_DAEMON_DOWN=false

# --only-phase enrollment, root half (GitHub #707 third slice): the daemon check and the face
# enrollment of an installed soos, nothing else. No install, access, presence, lock-widget,
# push-sender or camera-view phase runs, so there is nothing to roll back. The state file is
# written as by a full run: sticky keys kept (read by root_preflight), `enrolled` from the
# template, presence, lock widget and PAM stack recomputed from the live system.
run_enrollment_only() {
    if [[ ! -x "${ENROLL_BIN}" ]]; then
        error "soos is not installed yet (${ENROLL_BIN} not found): run setup without --only-phase first; nothing was changed."
        exit "${STATE_REFUSE_CODE}"
    fi
    if ! phase_verify; then
        finish_with_state "${EXIT_NOT_READY}"
    fi
    phase_enrollment
    if [[ "${NOT_READY_AFTER_ENROLL}" == true ]]; then
        finish_with_state "${EXIT_NOT_READY}"
    elif [[ "${ENROLL_FAILED}" == true ]]; then
        finish_with_state "${EXIT_INCOMPLETE}"
    fi
    finish_with_state 0
}

# --only-phase access|presence|lock-widget, root half (GitHub #707.8 second PR, spec
# AI/architect_spec_setup_root_phase_retry.md section 4): one root flag phase of an installed and
# verified soos, with a journal of its own. The journal starts empty, so a failure or a signal
# undoes only what this phase did in this run; what earlier runs did is never journaled here and
# never undone. The state file is written as by a full run (sticky keys kept by root_preflight,
# the rest recomputed from the live system).
run_root_phase_only() {
    local missing
    missing="$(root_phase_missing)"
    if [[ -n "${missing}" ]]; then
        error "${missing} (the system phase has not finished): run setup without --only-phase first; nothing was changed."
        exit "${STATE_REFUSE_CODE}"
    fi
    if [[ "${ONLY_PHASE}" == pam ]]; then
        # The helper restores its own edit; the daemon health is checked first (read-only).
        if daemon_ready; then
            DAEMON_HEALTHY=true
        fi
        phase_pam || finish_pam_failed
        finish_with_state 0
    fi
    JOURNAL=()
    ROLLBACK_ARMED=true
    case "${ONLY_PHASE}" in
        access) phase_access || fail_and_rollback "access" ;;
        presence)
            phase_presence || fail_and_rollback "presence"
            phase_sonar off || fail_and_rollback "sonar"
            phase_absence_lock || fail_and_rollback "absence lock"
            phase_sonar on || fail_and_rollback "sonar"
            phase_key_unlock || fail_and_rollback "key unlock"
            phase_eye_model || fail_and_rollback "eye model"
            ;;
        lock-widget) phase_lock_widget || fail_and_rollback "lock widget" ;;
    esac
    finish_with_state 0
}

run_system_phase() {
    STATE_REFUSE_CODE="${EXIT_REFUSED}"
    [[ "${SYSTEM_PHASE}" != true ]] && STATE_REFUSE_CODE="${EXIT_USAGE}"
    root_preflight
    trap 'on_signal 129' HUP
    trap 'on_signal 130' INT
    trap 'on_signal 131' QUIT
    trap 'on_signal 143' TERM
    trap on_exit_system EXIT

    if [[ "${ONLY_PHASE}" == enrollment ]]; then
        run_enrollment_only
    fi
    if phase_root_flag; then
        run_root_phase_only
    fi
    local rc=0
    # A model setup attested is attested again if the system phase replaces the manifest.
    [[ "$(eye_model_state "${MODELS_DIR}/manifest.toml")" == managed ]] && EYE_MODEL_WAS_MANAGED=true
    phase_system || rc=$?
    if [[ "${rc}" -eq "${EXIT_NOT_READY}" ]]; then
        printf '[FAIL] system: installed, but the daemon is not ready (exit 70; nothing rolled back)\n'
        finish_with_state "${EXIT_NOT_READY}"
    elif [[ "${rc}" -ne 0 ]]; then
        printf '[FAIL] system\n'
        error "scripts/install.sh failed (exit ${rc}): install.sh rolled back its own changes; setup changed nothing else on the system."
        exit "${EXIT_FAILURE}"
    fi

    ROLLBACK_ARMED=true
    phase_access || fail_and_rollback "access"
    phase_presence || fail_and_rollback "presence"
    phase_lock_widget || fail_and_rollback "lock widget"
    phase_push_sender || fail_and_rollback "push sender"
    if ! phase_preview; then
        if [[ "${PREVIEW_DAEMON_DOWN}" == true ]]; then
            printf '[FAIL] camera view (daemon): %s is not ready even without %s (exit 70; nothing else rolled back)\n' "${UNIT}" "${DAEMON_TOML}"
            finish_with_state "${EXIT_NOT_READY}"
        fi
        fail_and_rollback "camera view (daemon)"
    fi
    # After the camera view: a daemon.toml it creates is never taken for an administrator file.
    phase_sonar off || fail_and_rollback "sonar"
    phase_absence_lock || fail_and_rollback "absence lock"
    phase_sonar on || fail_and_rollback "sonar"
    phase_key_unlock || fail_and_rollback "key unlock"
    phase_eye_model || fail_and_rollback "eye model"
    if ! phase_verify; then
        finish_with_state "${EXIT_NOT_READY}"
    fi
    phase_enrollment
    if [[ "${NOT_READY_AFTER_ENROLL}" == true ]]; then
        finish_with_state "${EXIT_NOT_READY}"
    fi
    # The pam phase runs after the enrollment (it needs the template); its helper rolls back
    # its own edit, so the journal of the other phases is no longer armed.
    ROLLBACK_ARMED=false
    phase_pam || finish_pam_failed
    if [[ "${ENROLL_FAILED}" == true ]]; then
        finish_with_state "${EXIT_INCOMPLETE}"
    fi
    finish_with_state 0
}

if [[ "${SYSTEM_PHASE}" == true ]]; then
    detect_family
    [[ -z "${FAMILY}" ]] && usage_error "--system-phase needs a supported distribution (or --distro)"
    resolve_target_user
    if [[ "${PREFLIGHT_ERRORS}" -gt 0 ]]; then
        exit "${EXIT_REFUSED}"
    fi
    resolve_pam_dir
    probe_pam_stack
    ARTIFACT_DIR="${ARTIFACT_DIR_ARG}"
    CAMERA_DAEMON="${FEATURE_FLAG[camera_view]:-off}"
    LOCAL_SEAT=false
    [[ "${LOCAL_SEAT_ARG}" == "yes" ]] && LOCAL_SEAT=true
    run_system_phase
fi

# =============================================================================
# User half: detect, plan, confirm, packages, toolchain, build, escalate
# =============================================================================
detect_family
# Every command of the base scope, and the package manager of the family, is checked before
# anything changes (spec section 5.2; read-only, command -v only).
check_scope_tools base
if [[ -z "${FAMILY}" ]]; then
    preflight_fail "Unsupported distribution '${OS_PRETTY:-unknown}' (ID=${OS_ID:-none}): supported families are debian, fedora and arch; pass --distro <family> to choose one."
else
    set_package_manager
    check_scope_tools "family:${FAMILY}"
fi
INIT="none"
if [[ -d "${RUNSTATEDIR}/systemd/system" ]]; then
    INIT="systemd"
else
    preflight_fail "systemd is required (${RUNSTATEDIR}/systemd/system not found)."
fi
resolve_target_user
resolve_build_user
resolve_pam_dir
if [[ "${IS_ROOT}" == true ]]; then
    detect_local_seat false
else
    detect_local_seat true
fi
CAMERA_NODES="$(camera_node_count)"
DISPLAY_MANAGER="$(display_manager)"
TAILSCALE_VERSION="$(tailscale_version)"
# --only-phase installs no package: no package group is queried. Enrollment and lockscreen build
# nothing: no target directory is resolved (the enrollment root half takes no --artifact-dir);
# the companion resolves it for scripts/install_remote.sh.
TARGET_DIR=""
ARTIFACT_DIR=""
if [[ -n "${FAMILY}" && -z "${ONLY_PHASE}" ]]; then
    detect_packages build models gui
fi
if phase_builds; then
    TARGET_DIR="$(resolve_target_dir)"
    ARTIFACT_DIR="${TARGET_DIR}/release"
fi
check_target_dir_owner
check_cargo_config_ancestors

ESCALATE=()
# The user phases run alone (--only-phase companion or lockscreen) never escalate.
if [[ "${IS_ROOT}" != true ]] && phase_escalates; then
    if command -v sudo >/dev/null 2>&1; then
        ESCALATE=(sudo --)
    elif command -v doas >/dev/null 2>&1; then
        ESCALATE=(doas --)
    elif [[ "${DRY_RUN}" != true ]]; then
        preflight_fail "Root is needed for the system phase, but neither sudo nor doas was found: run this script as root with --user <name>."
    fi
    # The progress bar would hide a password question: fail, and ./setup.sh asks again.
    if [[ ${#CARGO_PROGRESS[@]} -gt 0 ]]; then
        case "${ESCALATE[0]:-}" in
            sudo) ESCALATE=(sudo -n --) ;;
            doas) ESCALATE=(doas -n --) ;;
        esac
    fi
fi
if [[ "${DRY_RUN}" != true && "${ASSUME_YES}" != true && ! ( -t 0 && -t 1 ) ]]; then
    preflight_fail "Not running on a terminal: pass --yes to run non-interactively (or --dry-run to only print the plan)."
fi

detected "distribution: ${OS_PRETTY:-unknown} (family: ${FAMILY:-unsupported})"
detected "package manager: ${PKG_MANAGER:-none}"
detected "init: ${INIT}"
detected "display manager: ${DISPLAY_MANAGER}"
if [[ "${NO_TAILSCALE}" == true ]]; then
    detected "tailscale: ${TAILSCALE_VERSION} (read only; setup never runs serve or funnel)"
else
    detected "tailscale: ${TAILSCALE_VERSION} (serve, funnel, install and sign-in run through scripts/setup_exposure.sh in the system phase)"
fi
if [[ "${LOCAL_SEAT}" == true ]]; then
    detected "session: local seat"
elif [[ -n "${SEAT_NOTE}" ]]; then
    detected "session: remote or no local seat (${SEAT_NOTE})"
else
    detected "session: remote or no local seat"
fi
detected "camera: ${CAMERA_NODES} V4L2 node(s) under /dev"
probe_pam_stack
detected "PAM: $(pam_stack_detected)"
detect_lockers
if [[ ${#LOCKERS[@]} -gt 0 ]]; then
    detected "lock screen: ${LOCKERS[*]}"
else
    detected "lock screen: none of swaylock-plugin, hyprlock, gnome-shell found, nor plasmashell (KDE Plasma)"
fi
detected "user: ${TARGET_USER:-unknown} (build user: ${BUILD_USER:-none})"

# Started as root, the root-only checks run now, before anything changes.
if [[ "${IS_ROOT}" == true && "${PREFLIGHT_ERRORS}" -eq 0 ]]; then
    root_preflight
fi

# --only-phase needs an installed soos; only the companion phase resolves the companion.
if [[ -n "${ONLY_PHASE}" && ! -x "${ENROLL_BIN}" ]]; then
    preflight_fail "soos is not installed yet (${ENROLL_BIN} not found): run setup without --only-phase first."
fi

# Phone companion: decided now (read-only; may ask the login and node name). Its package group
# is queried only when it runs in a full run (--only-phase installs no package).
if [[ "${PREFLIGHT_ERRORS}" -eq 0 && ( -z "${ONLY_PHASE}" || "${ONLY_PHASE}" == companion ) ]]; then
    resolve_companion
    if [[ "${COMPANION_RUN}" == true && -n "${FAMILY}" && -z "${ONLY_PHASE}" ]]; then
        detect_packages companion
    fi
    # The Tailscale exposure of this run (spec section 7.2): decided when the companion runs,
    # or when Tailscale was read for a companion that waits for its identity.
    if [[ "${COMPANION_RUN}" == true || -n "${TSD_STATE}" ]]; then
        decide_exposure
        decide_recovery
    fi
    # A companion that still waits for its Tailscale identity: the next run reads it with jq
    # (GitHub #901).
    if [[ "${COMPANION_RUN}" != true && -n "${FAMILY}" && -z "${ONLY_PHASE}" ]] \
        && [[ -n "${TS_SETUP}" || "${TSD_STATE}" == unavailable ]]; then
        detect_packages companion
    fi
fi
# --only-phase companion: the outputs of the earlier phases it needs (read-only).
if [[ "${PREFLIGHT_ERRORS}" -eq 0 && "${ONLY_PHASE}" == companion ]]; then
    companion_only_preconditions
fi
# --only-phase access|presence|lock-widget: an installed and verified system (read-only; the
# root half checks it again as root).
if [[ "${PREFLIGHT_ERRORS}" -eq 0 ]] && phase_root_flag; then
    ROOT_PHASE_MISSING="$(root_phase_missing)"
    if [[ -n "${ROOT_PHASE_MISSING}" ]]; then
        preflight_fail "${ROOT_PHASE_MISSING} (the system phase has not finished): run setup without --only-phase first."
    fi
fi

if [[ "${PREFLIGHT_ERRORS}" -gt 0 ]]; then
    error "Preflight failed with ${PREFLIGHT_ERRORS} error(s); nothing was changed."
    exit "${EXIT_USAGE}"
fi

plan() { printf '[PLAN] %s: %s - %s\n' "$1" "$2" "$3"; }

# The plan lines of the pam phase (GitHub #707): the full run and --only-phase pam. The root half
# decides at run time; an earlier --pam off recorded in the state file is kept without --pam.
plan_pam() {
    local action note=""
    [[ -z "${PAM_OPT}" ]] && note="; an earlier --pam off recorded by setup is kept"
    case "${FAMILY}" in
        arch) action="scripts/pam_activate.sh: add the two pam_soos.so rules of packaging/pam/arch/system-auth.snippet to the shared system-auth stack (stock pambase stack only; backup system-auth.soos-backup)" ;;
        debian) action="scripts/pam_activate.sh: enable the soos and soos-notify pam-configs profiles" ;;
        *) action="scripts/pam_activate.sh: select the custom/soos profile with the current features (from the local profile only; previous selection recorded)" ;;
    esac
    if [[ "${PAM_STACK_STATUS}" == "active" ]]; then
        plan PAM "already active" "pam_soos.so in ${PAM_STACK_FILE} (setup leaves it as it is)"
        return 0
    fi
    if [[ "${PAM_STACK_STATUS}" == "gdm-active" ]]; then
        plan PAM "active for the GDM login only" "pam_soos.so in ${PAM_STACK_FILE} (set up by soos-admin gdm; setup never edits the GDM stack)"
    fi
    if [[ "${PAM_OPT}" == off ]]; then
        plan pam "skipped (--pam off)" "the PAM stack is left as it is; activate later with --only-phase pam --pam on (Docs/DISTRIBUTION_DEPLOYMENT.md)"
        return 0
    fi
    case "${PAM_STACK_STATUS}" in
        unreadable|unchecked)
            plan pam "skipped (the PAM stack cannot be checked)" "$(pam_stack_detected)"
            return 0
            ;;
    esac
    plan pam "will run" "${action}, after the enrollment, when the daemon is healthy and ${TARGET_USER} has a face template; snapshot of the PAM stack first, checked after, restored on any failure; the password prompt stays${note}"
}

# The plan lines of the root flag phases: printed by the full run and by --only-phase <phase>
# (spec AI/architect_spec_setup_root_phase_retry.md section 5).
plan_access() {
    if user_in_group; then
        plan access "already done" "${TARGET_USER} is in the soos group"
    else
        plan access "will run" "soos-admin add-user ${TARGET_USER}"
    fi
}

# The plan line of the absence lock (GitHub #811): only with --absence-lock.
plan_absence_lock() {
    [[ -n "${ABSENCE_LOCK}" ]] || return 0
    local delay="the daemon default delay"
    [[ -n "${ABSENCE_LOCK_DELAY}" ]] && delay="${ABSENCE_LOCK_DELAY} s (soos-admin checks the range)"
    if [[ "${DAEMON_TOML}" != "${DAEMON_READ_CONFIG}" ]]; then
        plan "absence lock" "manual (not applied)" "soos-daemon reads ${DAEMON_READ_CONFIG}, not ${DAEMON_TOML} (--sysconfdir): $(absence_lock_hint)"
    elif [[ "${ABSENCE_LOCK}" == on ]]; then
        plan "absence lock" "will run" "soos-admin absence-lock on (${delay}) in ${DAEMON_TOML}, soos-daemon --check-config, restart soos-daemon; already done when unchanged; the camera and its LED stay on while the session is unlocked (CPU and battery), false locks are possible in poor light"
    else
        plan "absence lock" "will run" "soos-admin absence-lock off in ${DAEMON_TOML}, soos-daemon --check-config, restart soos-daemon; already done when unchanged"
    fi
}

# The plan line of the experimental sonar (GitHub #819 PR 4): only when a mode is requested.
plan_sonar() {
    local want
    want="$(sonar_request)"
    # soos-admin absence-lock refuses any change (the delay included) while the sonar is on:
    # warn before the run when the sonar is (or will be) on and an absence lock option is given.
    if [[ "${want}" != off && -n "${ABSENCE_LOCK}" ]] \
        && { [[ "${want}" == on ]] || grep -qsxF -- "${SONAR_BLOCK_BEGIN}" "${DAEMON_TOML}"; }; then
        plan "sonar" "warning" "the absence lock and its delay cannot change while the sonar is on: soos-admin absence-lock refuses it; to change them, run setup with --sonar off first, then turn the sonar on again"
    fi
    [[ -n "${want}" ]] || return 0
    if [[ "${DAEMON_TOML}" != "${DAEMON_READ_CONFIG}" ]]; then
        plan "sonar" "manual (not applied)" "soos-daemon reads ${DAEMON_READ_CONFIG}, not ${DAEMON_TOML} (--sysconfdir): $(sonar_hint)"
    elif [[ "${want}" == on ]]; then
        plan "sonar" "will run" "experimental: soos-admin sonar on in ${DAEMON_TOML} (needs the absence lock on), soos-daemon --check-config, restart soos-daemon; already done when unchanged; setup plays no tone: you calibrate and start the user helper in your session (near-ultrasonic tones that some young people and most pets can hear)"
    else
        plan "sonar" "will run" "soos-admin sonar off in ${DAEMON_TOML}, soos-daemon --check-config, restart soos-daemon; already done when unchanged"
    fi
}

# The plan line of the opt-in eye-state model (GitHub #881): only with --eye-model, or when a
# reinstall will replace a manifest that carries setup's block.
plan_eye_model() {
    local manifest="${MODELS_DIR}/manifest.toml" state
    state="$(eye_model_state "${manifest}")"
    if [[ -z "${EYE_MODEL}" ]]; then
        if [[ "${state}" == managed && -z "${ONLY_PHASE}" ]] \
                && { [[ "${REINSTALL}" == true ]] || ! system_up_to_date "${ARTIFACT_DIR}"; }; then
            plan "eye model" "will run" "kept: attested again in ${manifest} after the reinstall, from the verified file already in ${MODELS_DIR} (no download)"
        fi
        return 0
    fi
    if ! eye_model_load_table; then
        plan "eye model" "refused" "${OPTIONAL_MODELS} has no valid ${EYE_MODEL_ID} table (HTTPS source under ${EYE_MODEL_URL_PREFIX}); the run fails at this step"
        return 0
    fi
    if [[ "${state}" == foreign ]]; then
        plan "eye model" "skipped" "${manifest} attests ${EYE_MODEL_ID} without the setup block (an administrator appended it); setup never changes it"
    elif [[ "${EYE_MODEL}" == on ]]; then
        plan "eye model" "will run" "download ${EYE_MODEL_FILE} ($(eye_model_size_mb), Google MediaPipe Face Landmarker v2, Apache-2.0) from ${EYE_MODEL_URL} with scripts/download_models.sh --optional-only ${EYE_MODEL_ID} (HTTPS only, size-bounded, pinned SHA-256 of models/optional_models.toml, any other file refused), install it root-owned 0644 in ${MODELS_DIR}, attest it in a managed block of ${manifest} after every model verifies, restart soos-daemon; already done when attested; on any failure nothing is attested and the double blink stays refused"
        if ! eye_model_intent_configured; then
            plan "eye model" "note" "unused until [presence] presence_intent = \"double_blink\" is set in ${DAEMON_TOML}"
        fi
    else
        plan "eye model" "will run" "remove the managed ${EYE_MODEL_ID} block from ${manifest} and delete ${MODELS_DIR}/${EYE_MODEL_FILE}, restart soos-daemon; already done when absent; with presence_intent = \"double_blink\" presence then never unlocks (fail closed)"
    fi
}

# The plan line of the security key unlock (GitHub #817 PR 5): only with --key-unlock.
plan_key_unlock() {
    [[ -n "${KEY_UNLOCK}" ]] || return 0
    local stick="the plain stick kept as it is"
    [[ -n "${KEY_PLAIN_STICK}" ]] && stick="plain stick ${KEY_PLAIN_STICK}"
    if [[ "${DAEMON_TOML}" != "${DAEMON_READ_CONFIG}" ]]; then
        plan "key unlock" "manual (not applied)" "soos-daemon reads ${DAEMON_READ_CONFIG}, not ${DAEMON_TOML} (--sysconfdir): $(key_unlock_hint)"
        return 0
    fi
    plan "key unlock" "will run" "soos-admin key-unlock ${KEY_UNLOCK} (${stick}; soos-admin checks the mode against soos-daemon's list) in ${DAEMON_TOML}, soos-daemon --check-config, the sandbox drop-ins ${KEY_DROPIN_DIR}/${KEY_DROPIN_FIDO2} and ${KEY_DROPIN_STICK} installed only while their option is on and removed otherwise, systemctl daemon-reload, restart soos-daemon; already done when unchanged; setup never asks for a PIN or writes a pad: it prints the soos-admin key enroll commands to run"
    if [[ "${KEY_PLAIN_STICK}" == on ]]; then
        plan "key unlock" "warning" "${KEY_STICK_WARNING}"
    fi
}

plan_presence() {
    # With a non-default --sysconfdir every presence plan line also says "not applied".
    PRESENCE_PLAN_NOTE=""
    presence_flag_elsewhere && PRESENCE_PLAN_NOTE=", $(presence_not_applied "$(presence_requested)")"
    case "${PRESENCE}" in
        off)
            if [[ -e "${PRESENCE_FLAG}" ]] && presence_flag_elsewhere; then
                plan presence "already done" "off recorded in ${PRESENCE_FLAG}${PRESENCE_PLAN_NOTE}"
            elif [[ -e "${PRESENCE_FLAG}" ]]; then
                plan presence "already done" "auto-unlock off"
            else
                plan presence "will run" "create ${PRESENCE_FLAG}${PRESENCE_PLAN_NOTE}"
            fi
            ;;
        on)
            if [[ -e "${PRESENCE_FLAG}" ]]; then
                plan presence "will run" "remove ${PRESENCE_FLAG}${PRESENCE_PLAN_NOTE}"
            elif presence_flag_elsewhere; then
                plan presence "already done" "on recorded (no ${PRESENCE_FLAG})${PRESENCE_PLAN_NOTE}"
            else
                plan presence "already done" "auto-unlock on"
            fi
            ;;
        *)
            plan presence "already done" "$(presence_report)"
            ;;
    esac
}

plan_lock_widget() {
    # With a non-default --sysconfdir every lock-widget plan line also says "not applied".
    LW_PLAN_NOTE=""
    lock_widget_flag_elsewhere && LW_PLAN_NOTE=", $(lock_widget_not_applied "$(lock_widget_requested)")"
    case "${LOCK_WIDGET}" in
        off)
            if [[ -e "${LOCK_WIDGET_FLAG}" ]]; then
                plan "lock widget" "already done" "off${LW_PLAN_NOTE}"
            else
                plan "lock widget" "will run" "create ${LOCK_WIDGET_FLAG}${LW_PLAN_NOTE}"
            fi
            ;;
        on)
            if [[ -e "${LOCK_WIDGET_FLAG}" ]]; then
                plan "lock widget" "will run" "remove ${LOCK_WIDGET_FLAG}${LW_PLAN_NOTE}"
            else
                plan "lock widget" "already done" "on${LW_PLAN_NOTE}"
            fi
            ;;
        *)
            plan "lock widget" "already done" "$(lock_widget_report)"
            ;;
    esac
}

if [[ -n "${ONLY_PHASE}" ]]; then
    case "${ONLY_PHASE}" in
        enrollment) plan "other phases" "not run (--only-phase ${ONLY_PHASE})" "packages, toolchain, build, system install, access, presence, lock widget, lock screen and companion stay as they are" ;;
        companion) plan "other phases" "not run (--only-phase ${ONLY_PHASE})" "packages, toolchain, build, system install, access, presence, lock widget, push sender, camera view (daemon), verify, enrollment and lock screen stay as they are; no escalation" ;;
        access|presence|lock-widget) plan "other phases" "not run (--only-phase ${ONLY_PHASE})" "packages, toolchain, build, system install, the other root steps, push sender, camera view (daemon), verify, enrollment, lock screen and companion stay as they are; one escalation; a failure rolls back this phase only" ;;
        pam) plan "other phases" "not run (--only-phase ${ONLY_PHASE})" "packages, toolchain, build, system install, access, presence, lock widget, push sender, camera view (daemon), enrollment, lock screen and companion stay as they are; one escalation; a failure restores the PAM stack only" ;;
        *) plan "other phases" "not run (--only-phase ${ONLY_PHASE})" "packages, toolchain, build, system install, access, presence, lock widget, verify, enrollment and companion stay as they are; no escalation" ;;
    esac
else
    PKG_COMMAND="${PKG_INSTALL_CMD[*]} ${MISSING_PACKAGES[*]}"
    if [[ "${IS_ROOT}" != true ]]; then
        PKG_COMMAND="${ESCALATE[0]:-sudo} ${PKG_COMMAND}"
    fi
    GROUPS_TEXT="$(printf '%s, ' "${REQUESTED_GROUPS[@]}")"
    GROUPS_TEXT="${GROUPS_TEXT%, }"
    if [[ ${#MISSING_PACKAGES[@]} -eq 0 ]]; then
        plan packages "already done" "every package of check_build_deps.sh (${GROUPS_TEXT}) is installed"
    elif [[ "${SKIP_PACKAGES}" == true ]]; then
        plan packages "skipped (--skip-packages)" "missing: ${MISSING_PACKAGES[*]}; install them with: ${PKG_COMMAND}"
    else
        plan packages "will run" "${PKG_COMMAND} (package groups: ${GROUPS_TEXT})"
    fi
    CARGO_FOUND="$(cargo_path)" || CARGO_FOUND=""
    if [[ -n "${CARGO_FOUND}" ]]; then
        plan toolchain "already done" "cargo found: ${CARGO_FOUND}"
        if [[ ! -x "${BUILD_HOME}/.cargo/bin/rustup" ]] && ! command -v rustup >/dev/null 2>&1; then
            warn "cargo without rustup ignores the toolchain pinned by rust-toolchain.toml; scripts/install_rustup.sh is recommended."
        fi
    else
        plan toolchain "will run" "scripts/install_rustup.sh as ${BUILD_USER} (verified rustup-init, pinned toolchain)"
    fi
    plan build "will run" "cargo build --release --locked --workspace as ${BUILD_USER} (incremental)"
    if [[ "${REINSTALL}" == true ]]; then
        plan system "will run" "scripts/install.sh --start (--reinstall)"
    elif system_up_to_date "${ARTIFACT_DIR}"; then
        plan system "already done" "installed files equal the current build, models verified, unit enabled and active (checked again after the build)"
    else
        plan system "will run" "scripts/install.sh --start"
    fi
    plan_access
    plan_presence
    plan_absence_lock
    plan_sonar
    plan_key_unlock
    plan_eye_model
    plan_lock_widget
fi
# The user phases run alone print their own plan only (spec AI/architect_spec_setup_phase_model.md).
if [[ "${ONLY_PHASE}" == companion ]]; then
    print_companion_plan
elif [[ "${ONLY_PHASE}" == lockscreen ]]; then
    print_lockscreen_plan
elif phase_root_flag; then
    case "${ONLY_PHASE}" in
        access) plan_access ;;
        presence)
            plan_presence
            plan_absence_lock
            plan_sonar
            plan_key_unlock
            plan_eye_model
            ;;
        lock-widget) plan_lock_widget ;;
        pam) plan_pam ;;
    esac
    plan state "will run" "${STATE_FILE} (opt-ins and results only, never a secret)"
else
    plan verify "will run" "daemon health (wait_daemon_ready.sh) and camera report"
    # With pam_soos.so already in the stack, a new template is a credential at once (GitHub #623).
    PAM_EFFECT_NOTE=""
    if [[ "${PAM_STACK_STATUS}" == "active" ]]; then
        PAM_EFFECT_NOTE="; PAM is active in ${PAM_STACK_FILE}: the template takes effect immediately for every service that includes this stack"
    elif [[ "${PAM_STACK_STATUS}" == "gdm-active" ]]; then
        PAM_EFFECT_NOTE="; PAM is active for the GDM login in ${PAM_STACK_FILE}: the template takes effect immediately at the GDM password prompt"
    fi
    if [[ "${ENROLL}" != true ]]; then
        plan enrollment "skipped (--no-enroll)" "$(enroll_command)"
    elif [[ -n "${TARGET_UID}" && -e "$(template_path)" ]]; then
        plan enrollment "already done" "${TARGET_USER} has a template"
    elif enroll_other_user_refused; then
        plan enrollment "skipped (${TARGET_USER} is not the user of this session; pass --enroll-other-user)" "run at the PC with ${TARGET_USER} in front of the camera: $(enroll_command)"
    elif [[ "${LOCAL_SEAT}" != true ]]; then
        plan enrollment "skipped (remote session or no local seat)" "run at the PC: $(enroll_command)"
    elif [[ -d "${BIOMETRICS_DIR}" && ! ( -r "${BIOMETRICS_DIR}" && -x "${BIOMETRICS_DIR}" ) ]]; then
        plan enrollment "checked at run time (needs root)" "soos-enroll enroll --username ${TARGET_USER}, daemon stopped meanwhile${PAM_EFFECT_NOTE}"
    else
        plan enrollment "will run" "soos-enroll enroll --username ${TARGET_USER}, daemon stopped meanwhile (needs a camera)${PAM_EFFECT_NOTE}"
    fi
    plan state "will run" "${STATE_FILE} (opt-ins and results only, never a secret)"
    if [[ -z "${ONLY_PHASE}" ]]; then
        print_companion_plan
        print_lockscreen_plan
    fi
    plan_pam
fi

if [[ "${DRY_RUN}" == true ]]; then
    success "Dry run complete: nothing was changed."
    exit 0
fi

if [[ "${ASSUME_YES}" != true ]]; then
    answer=""
    read -r -p "Proceed with this plan? [y/N] " answer || answer=""
    case "${answer}" in
        y|Y|yes|YES) ;;
        *)
            info "Aborted by the user; nothing was changed."
            exit "${EXIT_FAILURE}"
            ;;
    esac
    ask_exposure_questions
fi

# Runs a command as root: directly, or through the escalation helper.
as_root() {
    if [[ "${IS_ROOT}" == true ]]; then
        "$@"
    else
        "${ESCALATE[@]}" "$@"
    fi
}

# Runs a command as the build user (never root): directly, or through runuser with
# a cleared environment and an explicit allow-list, so that root's CARGO_HOME,
# RUSTUP_HOME, RUSTFLAGS or any other variable never reaches the user build. Started
# as the user, every inherited CARGO_* and RUST* variable (RUSTFLAGS, CARGO_BUILD_TARGET,
# CARGO_HOME, RUSTUP_TOOLCHAIN, RUSTC_WRAPPER ...) is removed as well (GitHub #621). Both
# flows set RUSTC_WRAPPER and RUSTC_WORKSPACE_WRAPPER empty: an empty value overrides any
# build.rustc-wrapper of a cargo configuration file. Callers pass CARGO_TARGET_DIR
# explicitly.
as_build_user() {
    if [[ "${IS_ROOT}" == true ]]; then
        local -a keep=(HOME="${BUILD_HOME}" USER="${BUILD_USER}" LOGNAME="${BUILD_USER}"
            PATH="${BUILD_HOME}/.cargo/bin:${PATH}")
        local name
        for name in LANG LC_ALL TERM http_proxy https_proxy no_proxy HTTP_PROXY HTTPS_PROXY NO_PROXY; do
            if [[ -n "${!name:-}" ]]; then
                keep+=("${name}=${!name}")
            fi
        done
        runuser -u "${BUILD_USER}" -- env -i "${keep[@]}" RUSTC_WRAPPER= RUSTC_WORKSPACE_WRAPPER= "$@"
    else
        (
            local name
            while IFS= read -r name; do
                case "${name}" in
                    CARGO_*|RUST*) unset "${name}" ;;
                esac
            done < <(compgen -e)
            env PATH="${BUILD_HOME}/.cargo/bin:${PATH}" RUSTC_WRAPPER= RUSTC_WORKSPACE_WRAPPER= "$@"
        )
    fi
}

# =============================================================================
# User phase: the phone companion, as the session owner (never root)
# =============================================================================
COMPANION_JOURNAL=()
COMPANION_ARMED=false
COMPANION_INSTALLED_NOW=false
CONFIG_CHANGED=false

rollback_companion() {
    set +e
    local i entry restored=false tmp
    local -a restart_units=()
    for ((i = ${#COMPANION_JOURNAL[@]} - 1; i >= 0; i--)); do
        entry="${COMPANION_JOURNAL[i]}"
        case "${entry}" in
            unit_enabled:*)
                run_bounded "${QUERY_TIMEOUT_S}" systemctl --user disable --now "${entry#unit_enabled:}" >/dev/null 2>&1
                ;;
            unit_started:*)
                run_bounded "${QUERY_TIMEOUT_S}" systemctl --user stop "${entry#unit_started:}" >/dev/null 2>&1
                ;;
            unit_restarted:*)
                restart_units+=("${entry#unit_restarted:}")
                ;;
            user_unit_disabled:*)
                run_bounded "${QUERY_TIMEOUT_S}" systemctl --user enable --now "${entry#user_unit_disabled:}" >/dev/null 2>&1
                ;;
            config_dir_created)
                rmdir -- "${CONFIG_DIR}" 2>/dev/null
                ;;
            config_created)
                rm -f -- "${REMOTE_CONFIG}"
                restored=true
                ;;
            config_replaced)
                tmp="$(umask 077 && mktemp "${CONFIG_DIR}/.remote.toml.XXXXXX")"
                if [[ -n "${tmp}" ]] && cat -- "${REMOTE_BACKUP}" > "${tmp}" && chmod 0600 -- "${tmp}"; then
                    mv -f -- "${tmp}" "${REMOTE_CONFIG}"
                else
                    rm -f -- "${tmp}"
                    error "Could not restore ${REMOTE_CONFIG}; the previous version is ${REMOTE_BACKUP}"
                fi
                restored=true
                ;;
            config_user_replaced)
                # The user's own file comes back from its timestamped backup, which is kept.
                tmp="$(umask 077 && mktemp "${CONFIG_DIR}/.remote.toml.XXXXXX")"
                if [[ -n "${tmp}" && -f "${USER_BACKUP}" && ! -L "${USER_BACKUP}" ]] \
                        && cat -- "${USER_BACKUP}" > "${tmp}" && chmod 0600 -- "${tmp}"; then
                    mv -f -- "${tmp}" "${REMOTE_CONFIG}"
                else
                    rm -f -- "${tmp}"
                    error "Could not restore ${REMOTE_CONFIG}; your previous file is ${USER_BACKUP}"
                fi
                restored=true
                ;;
        esac
    done
    # Units that ran before this run run again, on the restored configuration.
    for entry in "${restart_units[@]}"; do
        run_bounded "${QUERY_TIMEOUT_S}" systemctl --user restart "${entry}" >/dev/null 2>&1
    done
    if [[ "${restored}" == true && ${#restart_units[@]} -eq 0 ]]; then
        run_bounded "${QUERY_TIMEOUT_S}" systemctl --user try-restart soos-remote.service >/dev/null 2>&1
    fi
    COMPANION_JOURNAL=()
    set -e
}

# shellcheck disable=SC2329 # Invoked by the HUP/INT/QUIT/TERM traps of the user phase.
on_companion_signal() {
    local rc="$1"
    trap - HUP INT QUIT TERM
    if [[ "${COMPANION_ARMED}" == true ]]; then
        rollback_companion
        error "Interrupted; the phone companion changes of this run were rolled back."
    fi
    exit "${rc}"
}

# Saves a remote.toml that setup did not write as <config dir>/remote.toml.bak-<UTC> (owner
# decision of 2026-10-23, spec section 6.1): bounded read, created exclusively (noclobber is
# O_EXCL) under umask 077 and never through a link (a name that exists or is a link, dangling
# included, is taken: suffixes -1..-MAX_BACKUP_SUFFIX), mode 0600, compared byte for byte with
# the original before anything replaces it. Setup never removes it. Sets USER_BACKUP.
backup_user_config() {
    local stamp candidate size n=0
    USER_BACKUP=""
    if [[ -L "${CONFIG_DIR}" || -L "${REMOTE_CONFIG}" || ! -f "${REMOTE_CONFIG}" ]]; then
        error "${REMOTE_CONFIG} is no longer a regular file; refusing to save it through a link"
        return 1
    fi
    size="$(head -c $((MAX_REMOTE_CONFIG_BYTES + 1)) -- "${REMOTE_CONFIG}" | wc -c)" || return 1
    (( size <= MAX_REMOTE_CONFIG_BYTES )) || return 1
    stamp="$(date -u +%Y%m%dT%H%M%SZ)" || return 1
    [[ "${stamp}" =~ ^[0-9]{8}T[0-9]{6}Z$ ]] || return 1
    candidate="${CONFIG_DIR}/${REMOTE_BACKUP_PREFIX}${stamp}"
    while [[ -e "${candidate}" || -L "${candidate}" ]]; do
        n=$((n + 1))
        if (( n > MAX_BACKUP_SUFFIX )); then
            error "Every name ${REMOTE_BACKUP_PREFIX}${stamp} and -1 to -${MAX_BACKUP_SUFFIX} is taken in ${CONFIG_DIR}; nothing was replaced"
            return 1
        fi
        candidate="${CONFIG_DIR}/${REMOTE_BACKUP_PREFIX}${stamp}-${n}"
    done
    if ! (umask 077 && set -C && head -c "${MAX_REMOTE_CONFIG_BYTES}" -- "${REMOTE_CONFIG}" > "${candidate}"); then
        error "Could not create ${candidate}; nothing was replaced"
        return 1
    fi
    if [[ -L "${candidate}" ]] || ! chmod 0600 -- "${candidate}" \
            || ! cmp -s -- "${REMOTE_CONFIG}" "${candidate}"; then
        error "${candidate} does not equal ${REMOTE_CONFIG}; nothing was replaced (the copy is kept)"
        return 1
    fi
    USER_BACKUP="${candidate}"
}

# Writes the managed remote.toml: 0600 in a 0700 directory, temporary file and rename,
# the previous file kept as a 0600 backup.
write_remote_config() {
    local tmp
    if [[ ! -d "${CONFIG_DIR}" ]]; then
        (umask 077 && mkdir -p -- "${CONFIG_DIR}") || return 1
        COMPANION_JOURNAL+=(config_dir_created)
    fi
    if [[ -L "${CONFIG_DIR}" || -L "${REMOTE_CONFIG}" || -L "${REMOTE_BACKUP}" ]]; then
        error "A symbolic link appeared under ${CONFIG_DIR}; refusing to write through it"
        return 1
    fi
    if [[ "${CONFIG_ACTION}" == backup ]]; then
        # The user's file was saved by backup_user_config: a rollback restores it from there.
        COMPANION_JOURNAL+=(config_user_replaced)
    elif [[ -e "${REMOTE_CONFIG}" ]]; then
        tmp="$(umask 077 && mktemp "${CONFIG_DIR}/.remote.toml.bak.XXXXXX")" || return 1
        if ! { cat -- "${REMOTE_CONFIG}" > "${tmp}" && chmod 0600 -- "${tmp}" && mv -f -- "${tmp}" "${REMOTE_BACKUP}"; }; then
            rm -f -- "${tmp}"
            return 1
        fi
        COMPANION_JOURNAL+=(config_replaced)
    else
        COMPANION_JOURNAL+=(config_created)
    fi
    tmp="$(umask 077 && mktemp "${CONFIG_DIR}/.remote.toml.XXXXXX")" || return 1
    if ! { render_remote_config > "${tmp}" && chmod 0600 -- "${tmp}" && mv -f -- "${tmp}" "${REMOTE_CONFIG}"; }; then
        rm -f -- "${tmp}"
        return 1
    fi
    CONFIG_CHANGED=true
}

# Enables and starts a user unit, or starts / restarts it when needed.
UNITS_STARTED_NOW=false
companion_unit() {
    local unit="$1" restart="$2"
    if ! user_unit_query is-enabled "${unit}"; then
        # Journaled first: a failed enable --now may leave the unit enabled.
        COMPANION_JOURNAL+=("unit_enabled:${unit}")
        UNITS_STARTED_NOW=true
        run_bounded "${QUERY_TIMEOUT_S}" systemctl --user enable --now "${unit}" || return 1
    elif ! user_unit_query is-active "${unit}"; then
        # Inactive before this run: a rollback stops it again.
        COMPANION_JOURNAL+=("unit_started:${unit}")
        UNITS_STARTED_NOW=true
        run_bounded "${QUERY_TIMEOUT_S}" systemctl --user start "${unit}" || return 1
    elif [[ "${restart}" == true ]]; then
        # Active before this run: a rollback restarts it on the restored configuration.
        COMPANION_JOURNAL+=("unit_restarted:${unit}")
        UNITS_STARTED_NOW=true
        run_bounded "${QUERY_TIMEOUT_S}" systemctl --user restart "${unit}" || return 1
    fi
}

# Checksums of the three files install_remote.sh installs ("absent" when missing): the binary,
# the unit and its configuration drop-in (GitHub #533). The legacy
# push sender user unit and binary are retired (GitHub #752): install_remote.sh removes them.
installed_fingerprint() {
    local file
    for file in "${BIN_DIR}/soos-remote" "${USER_UNIT_DIR}/soos-remote.service" "${REMOTE_DROPIN}"; do
        if [[ -f "${file}" ]]; then
            cksum < "${file}"
        else
            printf 'absent\n'
        fi
    done
}

companion_failed() {
    local step="$1"
    printf '[FAIL] companion: %s\n' "${step}"
    rollback_companion
    COMPANION_ARMED=false
    trap - HUP INT QUIT TERM
    error "The phone companion setup FAILED (${step}); its changes of this run were rolled back. The face install is kept."
    if [[ "${COMPANION_INSTALLED_NOW}" == true ]]; then
        error "The companion binaries and units installed by scripts/install_remote.sh are kept; remove them with: scripts/install_remote.sh --uninstall"
    fi
    if [[ "${CAMERA_DAEMON}" == on && "${DAEMON_PREVIEW_STATE}" == absent ]]; then
        error "The [preview] section the root half created in ${DAEMON_TOML} is kept (an administrator file; remove it by hand if unwanted)."
    fi
    if [[ "${PUSH_SENDER_PLAN}" == on ]]; then
        error "The push sender socket ${SENDER_SOCKET_UNIT} enabled by the system phase is kept (idle: the sender only starts when soos-remote connects); disable it with: sudo systemctl disable --now ${SENDER_SOCKET_UNIT}"
    fi
    return "${EXIT_COMPANION}"
}

run_companion_phase() {
    local push="${FEATURE_VALUE[push_notifications]:-false}"
    COMPANION_JOURNAL=()
    COMPANION_ARMED=true
    trap 'on_companion_signal 129' HUP
    trap 'on_companion_signal 130' INT
    trap 'on_companion_signal 131' QUIT
    trap 'on_companion_signal 143' TERM

    if [[ "$(config_fingerprint)" != "${CONFIG_FINGERPRINT}" ]]; then
        companion_failed "${REMOTE_CONFIG} changed during setup; re-run setup"
        return
    fi
    case "${CONFIG_ACTION}" in
        create|replace|rewrite)
            write_remote_config || { companion_failed "writing ${REMOTE_CONFIG}"; return; }
            printf '[DONE] companion config: %s written (mode 0600)\n' "${REMOTE_CONFIG}"
            ;;
        backup)
            backup_user_config || { companion_failed "saving ${REMOTE_CONFIG} before writing it"; return; }
            write_remote_config || { companion_failed "writing ${REMOTE_CONFIG}"; return; }
            printf '[DONE] companion config: your previous remote.toml was saved as %s; setup now manages remote.toml%s\n' \
                "${USER_BACKUP}" "$(user_config_notes)"
            ;;
        "already done") printf '[DONE] companion config: already done (%s)\n' "${REMOTE_CONFIG}" ;;
        kept) printf '[DONE] companion config: kept (%s was not written by setup)\n' "${REMOTE_CONFIG}" ;;
    esac
    # install_remote.sh builds its own soos-remote (its feature set differs from the
    # workspace build), so the decision is taken on the installed files, before and after.
    local before after
    before="$(installed_fingerprint)"
    info "Running scripts/install_remote.sh (as ${TARGET_USER}; incremental build; it never enables a unit)"
    if ! (cd "${WORKSPACE_ROOT}" && as_build_user CARGO_TARGET_DIR="${TARGET_DIR}" \
            bash "${SCRIPT_DIR}/install_remote.sh" >/dev/null); then
        companion_failed "scripts/install_remote.sh failed (run it directly to see its output)"
        return
    fi
    after="$(installed_fingerprint)"
    if [[ "${before}" != "${after}" ]]; then
        COMPANION_INSTALLED_NOW=true
        printf '[DONE] companion: installed in %s\n' "${BIN_DIR}"
    else
        printf '[DONE] companion: already up to date (installed files unchanged)\n'
    fi
    # The unit must run the file setup validates (GitHub #533): never start or restart it with a
    # drop-in that pins another configuration, or with none.
    if [[ -L "${REMOTE_DROPIN}" || ! -f "${REMOTE_DROPIN}" ]] \
            || ! cmp -s -- "${REMOTE_DROPIN}" <(render_remote_dropin); then
        companion_failed "${REMOTE_DROPIN} does not pin ${REMOTE_CONFIG} (re-run scripts/install_remote.sh)"
        return
    fi
    if [[ "${CONFIG_ACTION}" == kept ]]; then
        if [[ "${COMPANION_INSTALLED_NOW}" == true ]]; then
            run_bounded "${QUERY_TIMEOUT_S}" systemctl --user try-restart soos-remote.service \
                || { companion_failed "systemctl --user try-restart"; return; }
        fi
        COMPANION_ARMED=false
        trap - HUP INT QUIT TERM
        printf '[DONE] companion units: left as they are (configuration not managed by setup)\n'
        return 0
    fi
    # soos-remote validates the whole configuration (exit 78 on any refusal) without
    # starting the service; its output (no login) is discarded.
    local vrc=0
    run_bounded "${QUERY_TIMEOUT_S}" "${BIN_DIR}/soos-remote" --config "${REMOTE_CONFIG}" passkeys list >/dev/null || vrc=$?
    if [[ "${vrc}" -eq 78 ]]; then
        companion_failed "soos-remote refused the configuration ${REMOTE_CONFIG} (exit 78)"
        return
    elif [[ "${vrc}" -ne 0 ]]; then
        companion_failed "soos-remote could not check its passkey store next to ${REMOTE_CONFIG} (exit ${vrc}; soos-remote passkeys list shows the reason)"
        return
    fi
    local -a running=()
    # Push sender (ADR 2026-10-23): the system socket the root half enabled replaces the user
    # unit of earlier versions, which is disabled and stopped (re-enabled by a rollback).
    local sender_state=""
    if [[ "${PUSH_SENDER_PLAN}" == on ]]; then
        sender_state="$(sender_socket_state)"
        case "${sender_state}" in
            missing)
                printf '[SKIP] push sender: %s is not installed, so push notifications stay unavailable (scripts/install.sh installs it)\n' "${SENDER_SOCKET_UNIT}"
                ;;
            unknown)
                printf '[SKIP] push sender: the state of %s could not be read as %s (check: systemctl status %s)\n' "${SENDER_SOCKET_UNIT}" "${TARGET_USER}" "${SENDER_SOCKET_UNIT}"
                ;;
            stopped)
                companion_failed "${SENDER_SOCKET_UNIT} is not listening (journalctl -u ${SENDER_SOCKET_UNIT})"
                return
                ;;
        esac
    fi
    if [[ "${sender_state}" == listening ]] && legacy_sender_present; then
        COMPANION_JOURNAL+=("user_unit_disabled:${LEGACY_SENDER_UNIT}")
        run_bounded "${QUERY_TIMEOUT_S}" systemctl --user disable --now "${LEGACY_SENDER_UNIT}" \
            || { companion_failed "disabling the user unit ${LEGACY_SENDER_UNIT} of an earlier version"; return; }
        printf '[DONE] push sender: the user unit %s disabled (replaced by the system service %s)\n' "${LEGACY_SENDER_UNIT}" "${SENDER_SOCKET_UNIT}"
    fi
    if [[ "${REMOTE_UNIT_KEPT_OFF}" == true ]]; then
        printf '[SKIP] companion units: soos-remote.service is not enabled; setup only enables it for a configuration it writes for the first time: systemctl --user enable --now soos-remote.service\n'
    else
        companion_unit soos-remote.service "$([[ "${CONFIG_CHANGED}" == true || "${COMPANION_INSTALLED_NOW}" == true ]] && printf true || printf false)" \
            || { companion_failed "starting soos-remote.service"; return; }
        running+=(soos-remote.service)
    fi
    if [[ "${push}" == true && "${SENDER_UNIT_KEPT_OFF}" == true ]]; then
        printf '[SKIP] push sender: %s is not enabled; setup only enables it for a configuration it writes for the first time or when push is switched on: sudo systemctl enable --now %s\n' "${SENDER_SOCKET_UNIT}" "${SENDER_SOCKET_UNIT}"
    fi
    # Type=exec: a configuration refusal (exit 78) shows only after the start returned.
    if [[ "${UNITS_STARTED_NOW}" == true ]]; then
        sleep "${COMPANION_SETTLE_S}"
    fi
    local unit
    for unit in "${running[@]}"; do
        if ! user_unit_query is-active "${unit}"; then
            companion_failed "${unit} is not running (journalctl --user -u ${unit%.service})"
            return
        fi
    done
    COMPANION_ARMED=false
    trap - HUP INT QUIT TERM
    if [[ ${#running[@]} -gt 0 ]]; then
        printf '[DONE] companion: %s running\n' "${running[*]}"
    fi
}


# Guided steps: printed for the owner, never run by setup.
print_companion_guide() {
    echo ""
    info "Phone companion:"
    if [[ "${CONFIG_ACTION}" == kept ]]; then
        info "  ${REMOTE_CONFIG} is yours: setup did not edit it. The owner defaults it would write are:"
        info "  allowed_logins, rp_id, allow_funnel = true, allow_unlock = false (asked), password_alerts = true,"
        info "  push_notifications = true, offline_alerts = true, camera_view = true, camera_view_funnel = false (asked), ring = true"
        info "  (Docs/REMOTE_COMPANION.md section 5), then: systemctl --user enable --now soos-remote"
        return 0
    fi
    if [[ "${FEATURE_VALUE[ring]}" == true ]]; then
        info "  ${RING_ON_TEXT}"
        if [[ "${FEATURE_NOTE[ring]:-}" == new ]]; then
            info "  ring: new in this version, on after this run (--ring off to disable, or ring = false)"
        fi
    else
        info "  ring: off (the phone cannot start an alarm on this PC; --ring on turns it on)"
    fi
    if [[ "${EXPOSE}" == funnel || "${EXPOSE}" == serve ]]; then
        local reach_now="sign in, see the lock state and lock it"
        [[ "${FEATURE_VALUE[allow_unlock]}" == true ]] && reach_now+=", unlock this PC"
        [[ "${FEATURE_VALUE[camera_view_funnel]}" == true ]] && reach_now+=", open the live camera of this PC"
        info "  Published by setup (see the tailscale, funnel and companion lines above, and Docs/REMOTE_COMPANION.md section 2q)."
        info "     Dedicate this Tailscale node name to the companion: do not publish anything else on it (Docs/REMOTE_COMPANION.md section 8)."
        if [[ "${EXPOSE}" == funnel ]]; then
            warn "     From the Internet, whoever holds a passkey of this PC (for example a stolen phone that passes its screen lock) can ${reach_now}. If the address does not answer from the phone, see Docs/REMOTE_COMPANION.md section 2q."
        fi
        info "  Next steps:"
        info "  2. On the phone open https://${COMPANION_RP_ID} and add it to the home screen."
        info "  3. Register the phone's passkey over the tailnet: at this PC run soos-remote phone and scan its QR code with the phone camera, or run soos-remote enroll-code and type the code on the phone (both are shown only on this PC)."
        print_companion_guide_tail
        return 0
    fi
    if [[ "${EXPOSE}" == printed && -n "${EXPOSE_REASON}" && "${EXPOSE_REASON}" != "--no-tailscale" ]]; then
        info "  Setup did not publish the companion (${EXPOSE_REASON}):"
        case "${TSD_STATE}" in
            absent) bash "${EXPOSURE_HELPER}" hint missing || true ;;
            NeedsLogin|NoState|Stopped) bash "${EXPOSURE_HELPER}" hint logged_out || true ;;
        esac
    fi
    info "  Next steps (setup never runs them):"
    if [[ "${TAILSCALE_VERSION}" == "not installed" ]]; then
        warn "  Tailscale is not installed: install it from the official instructions (https://tailscale.com/download/linux) and log in to your tailnet."
    elif ! tailscale_recent_enough "${TAILSCALE_VERSION}"; then
        warn "  Tailscale ${TAILSCALE_VERSION} is older than ${MIN_TAILSCALE_VERSION} (or unknown): upgrade it first; older releases were not verified to strip forged identity headers."
    fi
    if [[ "${FEATURE_VALUE[allow_funnel]}" == true ]]; then
        local reach="sign in, see the lock state and lock it"
        [[ "${FEATURE_VALUE[allow_unlock]}" == true ]] && reach+=", unlock this PC"
        [[ "${FEATURE_VALUE[camera_view_funnel]}" == true ]] && reach+=", open the live camera of this PC"
        info "  1. Publish the companion on the internet (no VPN on the phone). First check what this node already serves:"
        info "       tailscale serve status"
        info "     Funnel publishes every handler on port 443 of this node, not only the companion, and replaces the one at /: move any other port-443 handler to another port (or stop) before you run:"
        info "       tailscale funnel --bg unix:${REMOTE_SOCKET}"
        info "     Dedicate this Tailscale node name to the companion: any other web content served on the same name (another path or port) shares its origin and cookies, so do not publish anything else on it (Docs/REMOTE_COMPANION.md section 8)."
        info "     Then check it (read-only; warns about any other path or port on this name): soos-admin remote serve-check"
        info "     Funnel must be allowed for this node by the funnel attribute of your tailnet policy (Tailscale admin console)."
        warn "     From the Internet, whoever holds a passkey of this PC (for example a stolen phone that passes its screen lock) can then ${reach}. Removing the public listener later is a Tailscale command (Docs/REMOTE_COMPANION.md section 2b; the soos desktop app shows it under Internet access)."
    else
        info "  1. Publish the companion on your tailnet:"
        info "       tailscale serve --bg unix:${REMOTE_SOCKET}"
        info "     Dedicate this Tailscale node name to the companion: any other web content served on the same name (another path or port) shares its origin and cookies, so do not publish anything else on it (Docs/REMOTE_COMPANION.md section 8)."
        info "     Then check it (read-only; warns about any other path or port on this name): soos-admin remote serve-check"
    fi
    info "  2. On the phone open https://${COMPANION_RP_ID} and add it to the home screen."
    info "  3. Register the phone's passkey over the tailnet: at this PC run soos-remote phone and scan its QR code with the phone camera, or run soos-remote enroll-code and type the code on the phone (both are shown only on this PC)."
    print_companion_guide_tail
}

# The guide steps after the publication and the passkey (push, alerts, camera view, linger).
print_companion_guide_tail() {
    local groups="" group journal_group="" target=""
    if [[ "${FEATURE_VALUE[push_notifications]}" != true ]] && system_unit_query is-enabled "soos-push-sender@${TARGET_UID}.socket"; then
        info "  Push is off: soos-push-sender@${TARGET_UID}.socket stays enabled but idle (the sender only starts on a connection); stop it with: sudo systemctl disable --now soos-push-sender@${TARGET_UID}.socket"
    fi
    if [[ "${FEATURE_VALUE[push_notifications]}" == true ]]; then
        info "  4. Push: in the web app tap Enable notifications."
        # The system unit binds the two systemd-resolved files read-only; any other target
        # under /run stays hidden from the sender.
        target="$(readlink -f /etc/resolv.conf 2>/dev/null)" || target=""
        if [[ "${target}" == /run/* && "${target}" != /run/systemd/resolve/stub-resolv.conf \
                && "${target}" != /run/systemd/resolve/resolv.conf ]]; then
            warn "  /etc/resolv.conf resolves to ${target}, which the soos-push-sender sandbox hides: push notifications are NOT delivered until you add the resolver drop-in of Docs/REMOTE_COMPANION.md section 2d (setup never adds it)."
        fi
    fi
    if [[ "${FEATURE_VALUE[password_alerts]}" == true ]]; then
        groups="$(id -nG -- "${TARGET_USER}" 2>/dev/null)" || groups=""
        for group in wheel adm systemd-journal; do
            if [[ " ${groups} " == *" ${group} "* ]]; then
                journal_group="${group}"
                break
            fi
        done
        if [[ -n "${journal_group}" ]]; then
            info "  Password alerts: ${TARGET_USER} can read the system journal (group ${journal_group})."
        else
            warn "  Password alerts need read access to the system journal: as an administrator run 'sudo usermod -aG systemd-journal ${TARGET_USER}', then log out and back in (setup never changes groups)."
        fi
    fi
    if [[ "${CAMERA_DAEMON}" == on && ( "${DAEMON_PREVIEW_STATE}" == manual || "${DAEMON_PREVIEW_STATE}" == link || "${DAEMON_PREVIEW_STATE}" == elsewhere ) ]]; then
        warn "  Camera view: $(daemon_preview_hint)"
    fi
    info "  Optional: 'loginctl enable-linger ${TARGET_USER}' keeps the companion answering while you are logged out (setup never enables it; it also keeps the companion exposed while you are away); without it nothing is monitored or pushed while you are logged out (greeter after a reboot included): such failed passwords appear in the page history at your next login."
    info "  Funnel, remote unlock, the failed-password alerts, push, offline alerts, the camera view and the ring can be turned off later in the soos desktop app (Settings), or by running setup again (for example with --password-alerts off). Remove the companion with scripts/install_remote.sh --uninstall."
    if [[ "${FEATURE_VALUE[allow_funnel]}" == true ]]; then
        info "  Turning Funnel off in the soos desktop app makes Funnel requests answer 403 but keeps the public listener published: remove it with the Tailscale command of Docs/REMOTE_COMPANION.md section 2b (the soos desktop app shows it), then restore the tailnet handler with tailscale serve --bg unix:${REMOTE_SOCKET} if tailscale serve status no longer lists it."
    fi
}

# --- --only-phase companion | lockscreen (GitHub #707.8) ---
# The user phases alone: as the session owner, no escalation, no package, toolchain, build or
# root step; the same functions as the full run below, then setup ends with their exit code.
if [[ "${ONLY_PHASE}" == lockscreen ]]; then
    run_lockscreen_step
    exit 0
fi
if [[ "${ONLY_PHASE}" == companion ]]; then
    crc=0
    run_companion_phase || crc=$?
    if [[ "${crc}" -eq 0 ]]; then
        print_companion_guide
    fi
    exit "${crc}"
fi

# --- --only-phase enrollment (GitHub #707 third slice) | access | presence | lock-widget ---
# No package, toolchain, build, lock-screen or companion step: one escalation runs the daemon
# check and the enrollment of the installed soos (run_enrollment_only), or one root flag phase
# with its own journal (run_root_phase_only, GitHub #707.8), then setup ends with its exit code.
# The internal arguments are those of the full run below, without --artifact-dir (nothing is
# built or installed) and without any option of another phase (push sender, camera view,
# reinstall); --presence, --absence-lock, --key-unlock and --lock-widget reach only their own
# phase (refused otherwise).
if phase_root_only; then
    if [[ "${IS_ROOT}" == true ]]; then
        run_system_phase
    fi
    SEAT_ARG="no"
    [[ "${LOCAL_SEAT}" == true ]] && SEAT_ARG="yes"
    SYSTEM_ARGS=(--system-phase --yes --only-phase "${ONLY_PHASE}" --user "${TARGET_USER}"
        --local-seat "${SEAT_ARG}" --distro "${FAMILY}" --pam-dir "${PAM_DIR}"
        --prefix "${PREFIX}" --sysconfdir "${SYSCONFDIR}" --localstatedir "${LOCALSTATEDIR}"
        --runstatedir "${RUNSTATEDIR}")
    [[ ${#CARGO_PROGRESS[@]} -gt 0 ]] && SYSTEM_ARGS+=(--progress)
    [[ "${ENROLL_OTHER_USER}" == true ]] && SYSTEM_ARGS+=(--enroll-other-user)
    [[ -n "${PRESENCE}" ]] && SYSTEM_ARGS+=(--presence "${PRESENCE}")
    [[ -n "${ABSENCE_LOCK}" ]] && SYSTEM_ARGS+=(--absence-lock "${ABSENCE_LOCK}")
    [[ -n "${ABSENCE_LOCK_DELAY}" ]] && SYSTEM_ARGS+=(--absence-lock-delay "${ABSENCE_LOCK_DELAY}")
    [[ -n "${SONAR}" ]] && SYSTEM_ARGS+=(--sonar "${SONAR}")
    [[ -n "${EYE_MODEL}" ]] && SYSTEM_ARGS+=(--eye-model "${EYE_MODEL}")
    [[ -n "${KEY_UNLOCK}" ]] && SYSTEM_ARGS+=(--key-unlock "${KEY_UNLOCK}")
    [[ -n "${KEY_PLAIN_STICK}" ]] && SYSTEM_ARGS+=(--key-plain-stick "${KEY_PLAIN_STICK}")
    [[ -n "${LOCK_WIDGET}" ]] && SYSTEM_ARGS+=(--lock-widget "${LOCK_WIDGET}")
    [[ -n "${PAM_OPT}" ]] && SYSTEM_ARGS+=(--pam "${PAM_OPT}")
    if [[ "${ONLY_PHASE}" == enrollment ]]; then
        info "Escalating once for the enrollment: ${ESCALATE[0]} bash scripts/setup.sh --system-phase --only-phase ${ONLY_PHASE} ..."
    else
        info "Escalating once for the ${ONLY_PHASE} phase: ${ESCALATE[0]} bash scripts/setup.sh --system-phase --only-phase ${ONLY_PHASE} ..."
    fi
    rc=0
    as_root bash "${SCRIPT_PATH}" "${SYSTEM_ARGS[@]}" || rc=$?
    exit "${rc}"
fi

# --- packages (root; never removed by a rollback) ---
if [[ ${#MISSING_PACKAGES[@]} -gt 0 && "${SKIP_PACKAGES}" != true ]]; then
    info "Installing missing packages: ${PKG_COMMAND}"
    # A package manager stopped by Ctrl-C can exit like a failed one: never try again then.
    trap 'exit 130' INT
    installed=true
    as_root "${PKG_INSTALL_CMD[@]}" "${MISSING_PACKAGES[@]}" || installed=false
    # A stale index is refreshed once (GitHub #901); never on Arch, where a refresh without a
    # full upgrade is not supported.
    if [[ "${installed}" != true && ${#PKG_REFRESH_CMD[@]} -gt 0 ]]; then
        info "Refreshing the package index, then trying again"
        if as_root "${PKG_REFRESH_CMD[@]}" && as_root "${PKG_INSTALL_CMD[@]}" "${MISSING_PACKAGES[@]}"; then
            installed=true
        fi
    fi
    if [[ "${installed}" != true ]]; then
        printf '[FAIL] packages\n'
        error "The package install failed; nothing else was changed. If the package index is stale, refresh it first (${PKG_REFRESH_HINT}) and re-run setup."
        exit "${EXIT_FAILURE}"
    fi
    trap - INT
    printf '[DONE] packages: installed %s (kept on any later failure)\n' "${MISSING_PACKAGES[*]}"
fi
# Every tool of the requested package groups resolves now, or the run stops before the build
# (spec section 5.2: nothing is discovered missing in the middle of the run).
if ! check_group_tools; then
    error "A required tool is still missing after the package step; nothing was built or installed (the packages of this run are kept)."
    exit "${EXIT_FAILURE}"
fi

# --- toolchain (build user; never removed by a rollback) ---
if [[ -z "${CARGO_FOUND}" ]]; then
    info "Installing the pinned Rust toolchain with scripts/install_rustup.sh (verified rustup-init)"
    if ! as_build_user bash "${SCRIPT_DIR}/install_rustup.sh"; then
        printf '[FAIL] toolchain\n'
        exit "${EXIT_FAILURE}"
    fi
    if ! cargo_path >/dev/null; then
        printf '[FAIL] preflight: cargo (toolchain) not found after scripts/install_rustup.sh\n'
        error "The toolchain step finished without a cargo for ${BUILD_USER}; nothing was built or installed."
        exit "${EXIT_FAILURE}"
    fi
    printf '[DONE] toolchain\n'
fi

# --- build (build user, never root; explicit PATH, no login shell) ---
info "Building: cargo build --release --locked --workspace (as ${BUILD_USER})"
if ! (cd "${WORKSPACE_ROOT}" && as_build_user CARGO_TARGET_DIR="${TARGET_DIR}" SOOS_BINDIR="${PREFIX}/bin" "${CARGO_PROGRESS[@]}" \
        cargo build --release --locked --workspace); then
    printf '[FAIL] build\n'
    error "The release build failed; nothing was installed."
    exit "${EXIT_BUILD}"
fi
# The root half refuses a `..` component in --artifact-dir as in every path option (GitHub
# #455), but CARGO_TARGET_DIR may hold one (a relative value such as ../shared-target is
# resolved against the checkout). The directory exists now, so a target directory with a `..`
# component is resolved here as the kernel resolved it for cargo (cd -P, pwd -P: links
# followed, `..` taken physically) before anything uses it again. This is not a read-path
# comparison. A target directory without `..` is kept exactly as it is.
if [[ "/${TARGET_DIR}/" == */../* ]]; then
    resolved_target="$(cd -P -- "${TARGET_DIR}" && pwd -P && printf 'x')" || resolved_target=""
    resolved_target="${resolved_target%x}"
    resolved_target="${resolved_target%$'\n'}"
    if [[ "${resolved_target}" != /* || "${resolved_target}" == *$'\n'* \
            || "/${resolved_target}/" == */../* || ! -d "${resolved_target}/release" ]]; then
        printf '[FAIL] build\n'
        error "The cargo target directory $(printf '%q' "${TARGET_DIR}") could not be resolved to a path without '..'; nothing was installed. Set CARGO_TARGET_DIR to a path without '..'."
        exit "${EXIT_BUILD}"
    fi
    TARGET_DIR="${resolved_target}"
    ARTIFACT_DIR="${TARGET_DIR}/release"
fi
printf '[DONE] build: %s\n' "${ARTIFACT_DIR}"

# --- Tailscale repository key (as this user, before the escalation; no curl as root) ---
fetch_tailscale_key

# --- root half ---
if [[ "${IS_ROOT}" == true ]]; then
    run_system_phase
fi
SEAT_ARG="no"
[[ "${LOCAL_SEAT}" == true ]] && SEAT_ARG="yes"
SYSTEM_ARGS=(--system-phase --yes --user "${TARGET_USER}" --artifact-dir "${ARTIFACT_DIR}"
    --local-seat "${SEAT_ARG}" --distro "${FAMILY}" --pam-dir "${PAM_DIR}"
    --prefix "${PREFIX}" --sysconfdir "${SYSCONFDIR}" --localstatedir "${LOCALSTATEDIR}"
    --runstatedir "${RUNSTATEDIR}")
[[ ${#CARGO_PROGRESS[@]} -gt 0 ]] && SYSTEM_ARGS+=(--progress)
[[ -n "${PRESENCE}" ]] && SYSTEM_ARGS+=(--presence "${PRESENCE}")
[[ -n "${ABSENCE_LOCK}" ]] && SYSTEM_ARGS+=(--absence-lock "${ABSENCE_LOCK}")
[[ -n "${ABSENCE_LOCK_DELAY}" ]] && SYSTEM_ARGS+=(--absence-lock-delay "${ABSENCE_LOCK_DELAY}")
[[ -n "${SONAR}" ]] && SYSTEM_ARGS+=(--sonar "${SONAR}")
[[ -n "${EYE_MODEL}" ]] && SYSTEM_ARGS+=(--eye-model "${EYE_MODEL}")
[[ -n "${KEY_UNLOCK}" ]] && SYSTEM_ARGS+=(--key-unlock "${KEY_UNLOCK}")
[[ -n "${KEY_PLAIN_STICK}" ]] && SYSTEM_ARGS+=(--key-plain-stick "${KEY_PLAIN_STICK}")
[[ -n "${LOCK_WIDGET}" ]] && SYSTEM_ARGS+=(--lock-widget "${LOCK_WIDGET}")
[[ -n "${PAM_OPT}" ]] && SYSTEM_ARGS+=(--pam "${PAM_OPT}")
[[ "${ENROLL}" != true ]] && SYSTEM_ARGS+=(--no-enroll)
[[ "${ENROLL_OTHER_USER}" == true ]] && SYSTEM_ARGS+=(--enroll-other-user)
[[ "${REINSTALL}" == true ]] && SYSTEM_ARGS+=(--reinstall)
# The push sender socket of the session owner (decided by the companion plan above).
if [[ "${COMPANION_RUN}" == true && "${PUSH_SENDER_PLAN}" == on ]]; then
    SYSTEM_ARGS+=(--push-sender on)
fi
# The root half resolves the uid of the [preview] section itself; only the decision is passed.
if [[ "${CAMERA_DAEMON}" == on && "${DAEMON_PREVIEW_STATE}" != elsewhere ]]; then
    SYSTEM_ARGS+=(--camera-view on)
fi
# The Tailscale decisions (install, sign-in, exposure, reconnection consent): never the login
# or the node name; the root half re-checks everything itself.
exposure_system_args
info "Escalating once for the system phase: ${ESCALATE[0]} bash scripts/setup.sh --system-phase ..."
rc=0
as_root bash "${SCRIPT_PATH}" "${SYSTEM_ARGS[@]}" || rc=$?
if [[ -n "${TS_KEY_DIR}" ]]; then
    rm -rf -- "${TS_KEY_DIR}"
fi

# --- user phase: the lock screen (as this user, never root; never changes the exit code) ---
if [[ "${rc}" -eq 0 || "${rc}" -eq "${EXIT_INCOMPLETE}" || "${rc}" -eq "${EXIT_PAM}" ]]; then
    run_lockscreen_step
fi

# --- user phase: the phone companion (as this user, never root) ---
# Runs after a complete root half (0), a failed enrollment (3) or a failed PAM activation (6,
# the stack restored); 3 and 6 stay the exit code; any other exit of the root half skips it.
if [[ "${COMPANION_RUN}" != true ]]; then
    # The root half's summary cannot know it: the reason is repeated after the long run.
    info "Phone companion: skipped (${COMPANION_SKIP})."
    exit "${rc}"
fi
if [[ "${rc}" -ne 0 && "${rc}" -ne "${EXIT_INCOMPLETE}" && "${rc}" -ne "${EXIT_PAM}" ]]; then
    printf '[SKIP] companion: the system phase did not complete (exit %s); re-run setup once it is fixed\n' "${rc}"
    exit "${rc}"
fi
crc=0
COMPANION_OK=false
run_companion_phase || crc=$?
if [[ "${crc}" -eq 0 ]]; then
    COMPANION_OK=true
    # The exposure outcome from the live state, as this user (spec section 7.7).
    exposure_outcome
    print_companion_guide
    show_phone_pairing
elif [[ "${EXPOSE}" == funnel && "${EXPOSURE_HELPER_OK}" == true ]]; then
    # The Funnel stays published but reaches only the companion socket (S-4).
    bash "${EXPOSURE_HELPER}" hint funnel_off || true
fi
exit "$(final_exit_code "${rc}" "${crc}")"

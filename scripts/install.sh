#!/usr/bin/env bash
# =============================================================================
# scripts/install.sh — System Provisioning and Installation for soos
# =============================================================================
# Provisions system groups, directory hierarchies with strict permissions,
# installs release binaries and the PAM shared library, installs the systemd
# unit, generates the master encryption key on a live install if absent, and
# verifies neural models.
#
# Fail-closed and transactional (GitHub #164 / ONB-06):
#   - A read-only preflight runs BEFORE any change: root check for a live
#     install, every artifact present in the artifact directory (release
#     profile only, never target/debug implicitly), model manifest and tools.
#   - Every file, directory and backup written is journaled; if any later step
#     fails, the journal is replayed backwards (created files and directories
#     removed, overwritten files restored) and the script exits non-zero.
#   - Models are deployed and verified BEFORE the systemd unit is enabled.
#
# Staging mode (--destdir): the tree is package content, so NO key material is
# ever generated inside it (GitHub #144). The key is produced on the target host
# at first install by /usr/libexec/soos/provision-master-key (called from the
# package post-install scriptlets), which this script ships in libexec.
#
# Supported Options:
#   -d, --destdir <DIR>      Target staging root directory (default: /)
#   --prefix <DIR>           Installation prefix (default: /usr)
#   --sysconfdir <DIR>       Configuration directory (default: /etc)
#   --localstatedir <DIR>    State directory (default: /var)
#   --runstatedir <DIR>      Runtime directory (default: /run; created on a live
#                            install only, never staged under --destdir)
#   --unitdir <DIR>          systemd unit directory (default: SYSCONFDIR/systemd/system;
#                            packages pass /usr/lib/systemd/system, GitHub #316)
#   --pam-dir <DIR>          Explicit PAM module directory (overrides auto-detection;
#                            under --destdir only the stage is probed, then
#                            /usr/lib/security is used with a warning)
#   --artifact-dir <DIR>     Directory holding the built artifacts
#                            (default: <target>/release, where <target> is
#                            $CARGO_TARGET_DIR (a relative value is resolved against
#                            the checkout) or <checkout>/target)
#   --build                  Run the dependency preflight and
#                            'cargo build --release --locked --workspace' first
#                            (as root: as the invoking sudo/doas/pkexec user; refused
#                            when no invoking user is known and the checkout is not
#                            owned by root, GitHub #308)
#   --allow-missing          Install a partial artifact set (developer use only)
#   --allow-debug-artifacts  Accept artifacts from a cargo 'debug' profile directory
#   --manifest <PATH>        Model manifest (default: models/manifest.toml)
#   --skip-models            Skip machine learning model downloading/verification
#   --skip-systemd           Skip systemctl reload/enable operations
#   --distro <FAMILY>        PAM template family: auto (default), debian, fedora,
#                            arch or none. auto reads ID / ID_LIKE from the
#                            target's os-release (under --destdir only the stage
#                            is read; nothing is guessed from the build host)
#   --start                  Live install: start the unit after enabling it and
#                            wait for readiness (scripts/wait_daemon_ready.sh).
#                            A unit that was already active is restarted on the
#                            new binaries and awaited even without --start (GitHub #327)
#   --dry-run                Run the read-only preflight and print the plan
#   -h, --help               Display this help message
#
# Security Invariants:
#   - /var/lib/soos/{biometrics,evidence} created mode 0700 (root:root)
#   - /var/lib/soos/master.key created mode 0600 (root:root, 32 bytes) on the
#     target host only (never under --destdir)
#   - /run/soos created mode 0750 (root:soos) on a live install (a staging tree
#     never contains /run: it is a tmpfs the package scriptlets recreate)
#   - Binaries installed mode 0755
#   - PAM module installed mode 0644
#   - Lock-screen adapters (GitHub #432, PR 6 of #352): soos-lockstatus and
#     soos-lock-widget 0755 in <prefix>/bin when built (optional artifacts), the
#     GNOME Shell system extension soos-lockscreen@soos (0755 directory, 0644 files)
#     and the hyprlock snippet (0644); journaled and rolled back like every file
#   - KDE Plasma lock screen wallpaper org.soos.lockscreen (GitHub #352 item 5): exactly its
#     five files 0644 in 0755 directories under <prefix>/share/plasma/wallpapers; journaled,
#     never selected by any script (the user picks it in System Settings)
#   - Terminal entry point (GitHub #832 PR 2): soos-cli 0755 in <prefix>/bin when built
#     (optional artifact), journaled; never setuid, no polkit action of its own
#   - Intruder alarm lights (GitHub #743 part 3): soos-lights 0755 in <prefix>/bin and its
#     user unit 0644 in <prefix>/lib/systemd/user when built, ExecStart= rewritten to the
#     installed binary; installed disabled, never turned on by any script (QL2)
#   - Experimental ultrasonic sonar helper (GitHub #819 PR 2): soos-sonar-helper 0755 in
#     <prefix>/bin and its user unit 0644 in <prefix>/lib/systemd/user when built, the
#     ExecStart= program rewritten to the installed binary; installed disabled, off by default,
#     never turned on by any script (the owner opts in)
#   - soos-gui desktop entry, AppStream metainfo and scalable icon (GitHub #361) 0644
#     under <prefix>/share/{applications,metainfo,icons/hicolor/scalable/apps}; journaled
#   - Pre-existing system directories (bin, PAM module dir, ...) are never re-moded
# =============================================================================

set -euo pipefail
umask 022

# Terminal Colors
if [[ -t 1 ]]; then
    readonly GREEN='\033[0;32m'
    readonly RED='\033[0;31m'
    readonly YELLOW='\033[1;33m'
    readonly BLUE='\033[0;34m'
    readonly BOLD='\033[1m'
    readonly NC='\033[0m'
else
    readonly GREEN=''
    readonly RED=''
    readonly YELLOW=''
    readonly BLUE=''
    readonly BOLD=''
    readonly NC=''
fi

info()    { echo -e "${BLUE}[INFO]${NC}  $*"; }
success() { echo -e "${GREEN}[OK]${NC}    $*"; }
warn()    { echo -e "${YELLOW}[WARN]${NC}  $*"; }
error()   { echo -e "${RED}[ERROR]${NC} $*" >&2; }

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WORKSPACE_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

DESTDIR=""
PREFIX="/usr"
SYSCONFDIR="/etc"
LOCALSTATEDIR="/var"
RUNSTATEDIR="/run"
UNIT_DIR=""
PAM_DIR=""
ARTIFACT_DIR=""
MANIFEST_PATH="${WORKSPACE_ROOT}/models/manifest.toml"
DO_BUILD=false
ALLOW_MISSING=false
ALLOW_DEBUG=false
SKIP_MODELS=false
SKIP_SYSTEMD=false
DRY_RUN=false
DISTRO="auto"
START_UNIT=false

# Artifacts produced by 'cargo build --release --workspace'.
# The desktop app is the binary `soos` (package soos-gui); `soos-gui` is installed as a
# deprecated alias, a symbolic link to it (ADR 2026-12-18 "Two User-Facing Entry Points").
REQUIRED_ARTIFACTS=(soos-daemon soos-admin soos-enroll soos libpam_soos.so)
# Lock-screen adapters (GitHub #432, PR 6 of #352; Docs/LOCKSCREEN_WIDGET.md): built by the
# same workspace build, installed when present and skipped with a notice otherwise, so an
# artifact set built before the adapters existed still installs.
OPTIONAL_ARTIFACTS=(soos-lockstatus soos-lock-widget)
# Push sender system service (ADR 2026-10-23 "Push Sender as a Sandboxed System Service"):
# built by the same workspace build, installed to <prefix>/libexec/soos with its two template
# units when present, skipped with a notice otherwise. Nothing is enabled here: one instance
# per desktop user is enabled by scripts/setup.sh or the administrator.
PUSH_SENDER_ARTIFACT="soos-push-sender"
PUSH_SENDER_UNITS=(soos-push-sender@.socket soos-push-sender@.service)
# The units name /usr/libexec/soos/soos-push-sender; with another --prefix a drop-in resets
# ExecStart= to <prefix>/libexec/soos/soos-push-sender (lead decision of 2026-10-23).
PUSH_SENDER_DROP_IN_NAME="soos-push-sender@.service.d"
readonly PUSH_SENDER_PREFIX_RE='^(/[A-Za-z0-9._+-]+)+$'

# A prefix the drop-in can name: absolute and normalised (no empty, `.` or `..` component, no
# trailing slash), only characters that need no quoting in a unit file, and outside the paths
# the sender's sandbox hides.
push_sender_prefix_ok() {
    local prefix="$1" component
    local -a parts=()
    [[ "${prefix}" =~ ${PUSH_SENDER_PREFIX_RE} ]] || return 1
    IFS=/ read -r -a parts <<< "${prefix#/}"
    for component in "${parts[@]}"; do
        [[ "${component}" == "." || "${component}" == ".." ]] && return 1
    done
    case "${prefix}/" in
        /home/*|/root/*|/run/*|/tmp/*|/var/tmp/*|/var/log/*|/var/lib/systemd/coredump/*|/proc/*|/sys/*|/dev/*)
            return 1 ;;
    esac
    return 0
}

# Intruder alarm lights (GitHub #743 part 3, Docs/LIGHTS_CRATE.md): the user helper
# soos-lights and its user unit. The unit is installed disabled (owner decision QL2): the user
# opts in with `systemctl --user` or the NixOS option; no script turns it on. Its ExecStart= is
# rewritten to <prefix>/bin/soos-lights, so the prefix must be printable in a unit file.
LIGHTS_ARTIFACT="soos-lights"
# soos-cli, the terminal entry point (GitHub #832 PR 2, ADR 2026-12-18 "Two User-Facing Entry
# Points: `soos` and `soos-cli`"): 0755 in <prefix>/bin next to soos-admin and soos-enroll, the
# programs it forwards to. Optional like the adapters: an artifact set built before it existed
# still installs; every workspace build produces it.
CLI_ARTIFACT="soos-cli"
LIGHTS_UNIT="soos-lights.service"
# Experimental ultrasonic sonar helper (GitHub #819 PR 2, Docs/SONAR_HELPER_CRATE.md): a user
# helper and its user unit, installed disabled and off by default like the lights (ADR
# 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing", item (3)): no script turns it on.
# Its ExecStart= program is rewritten to <prefix>/bin/soos-sonar-helper (the lights prefix rule).
SONAR_ARTIFACT="soos-sonar-helper"
SONAR_UNIT="soos-sonar-helper.service"
lights_prefix_ok() {
    local prefix="$1" component
    local -a parts=()
    [[ "${prefix}" =~ ${PUSH_SENDER_PREFIX_RE} ]] || return 1
    IFS=/ read -r -a parts <<< "${prefix#/}"
    for component in "${parts[@]}"; do
        [[ "${component}" == "." || "${component}" == ".." ]] && return 1
    done
    return 0
}

# Bound, in seconds, of each `systemctl try-restart` of a push sender instance (step 8b).
SENDER_RESTART_TIMEOUT_S=30

# Step 8b (GitHub #606, owner decision of 2026-12-10 amending contract PSS11): a running
# soos-push-sender@<uid>.service never exits on its own, so it would keep the replaced binary
# and its old sandbox until a reboot. Every enabled soos-push-sender@<digits> instance is
# try-restarted: a stopped instance stays stopped (socket activation starts the new binary on
# demand), nothing is enabled or started. Only all-digit instance names reach systemctl; each
# call is bounded; a failure is reported with the manual command and is not fatal.
restart_running_senders() {
    local link unit instance
    for link in "${SYSCONFDIR}/systemd/system/sockets.target.wants/soos-push-sender@"*.socket; do
        [[ -e "${link}" || -L "${link}" ]] || continue
        unit="${link##*/}"
        instance="${unit#soos-push-sender@}"
        instance="${instance%.socket}"
        [[ "${instance}" =~ ^[0-9]+$ ]] || continue
        if timeout --kill-after=5 "${SENDER_RESTART_TIMEOUT_S}" systemctl try-restart "soos-push-sender@${instance}.service"; then
            info "Push sender instance ${instance}: restarted if it was running (new binary)."
        else
            warn "Could not restart soos-push-sender@${instance}.service; it keeps the previous binary until: sudo systemctl restart soos-push-sender@${instance}.service"
        fi
    done
    return 0
}
GNOME_EXTENSION_UUID="soos-lockscreen@soos"
GNOME_EXTENSION_FILES=(metadata.json extension.js stylesheet.css)
# KDE Plasma 6 lock screen wallpaper (GitHub #352 item 5; Docs/LOCKSCREEN_WIDGET.md section 15).
KDE_WALLPAPER_ID="org.soos.lockscreen"
KDE_WALLPAPER_FILES=(metadata.json contents/ui/main.qml contents/ui/SoosCard.qml contents/ui/SoosFeed.qml contents/ui/once.js)

usage() {
    cat <<EOF
Usage: $(basename "$0") [OPTIONS]

Installs and provisions soos Local Facial Biometric PAM module and daemon.
Fails closed: every artifact must exist, and any failure rolls back all changes.

Options:
  -d, --destdir <DIR>      Staging destination directory (default: /)
  --prefix <DIR>           Installation prefix (default: /usr)
  --sysconfdir <DIR>       Configuration directory (default: /etc)
  --localstatedir <DIR>    State directory (default: /var)
  --runstatedir <DIR>      Runtime directory (default: /run; live install only)
  --unitdir <DIR>          systemd unit directory (default: <sysconfdir>/systemd/system;
                           packages use /usr/lib/systemd/system)
  --pam-dir <DIR>          Explicit PAM module directory (auto-detected if omitted;
                           with --destdir only the stage is probed, then
                           /usr/lib/security is used with a warning)
  --artifact-dir <DIR>     Built artifacts directory (default: <target>/release, where
                           <target> is \$CARGO_TARGET_DIR (a relative value is
                           resolved against the checkout) or <checkout>/target)
  --build                  Check build dependencies, then run
                           'cargo build --release --locked --workspace'
                           (as root: built as the sudo/doas/pkexec invoking user)
  --allow-missing          Install a partial artifact set (developer use only)
  --allow-debug-artifacts  Accept artifacts from a cargo 'debug' profile directory
  --manifest <PATH>        Model manifest (default: models/manifest.toml)
  --skip-models            Skip model download and verification
  --skip-systemd           Skip systemctl reload and enable invocations
  --distro <FAMILY>        PAM template to install: auto (default), debian,
                           fedora, arch or none (auto reads the target os-release)
  --start                  Start the unit after enabling it and wait until the
                           daemon answers (live install only); an already active
                           unit is restarted on the new binaries even without it
  --dry-run                Run the read-only preflight and print the plan
  -h, --help               Display this help message and exit

A live install (no --destdir) must run as root.
EOF
}

require_value() {
    if [[ $# -lt 2 || -z "$2" ]]; then
        error "Option $1 requires a value"
        usage >&2
        exit 1
    fi
}

# Parse command line options
while [[ $# -gt 0 ]]; do
    case "$1" in
        -d|--destdir)
            require_value "$@"
            DESTDIR="$2"
            shift 2
            ;;
        --prefix)
            require_value "$@"
            PREFIX="$2"
            shift 2
            ;;
        --sysconfdir)
            require_value "$@"
            SYSCONFDIR="$2"
            shift 2
            ;;
        --localstatedir)
            require_value "$@"
            LOCALSTATEDIR="$2"
            shift 2
            ;;
        --runstatedir)
            require_value "$@"
            RUNSTATEDIR="$2"
            shift 2
            ;;
        --unitdir)
            require_value "$@"
            UNIT_DIR="$2"
            shift 2
            ;;
        --pam-dir)
            require_value "$@"
            PAM_DIR="$2"
            shift 2
            ;;
        --artifact-dir)
            require_value "$@"
            ARTIFACT_DIR="$2"
            shift 2
            ;;
        --manifest)
            require_value "$@"
            MANIFEST_PATH="$2"
            shift 2
            ;;
        --build)
            DO_BUILD=true
            shift
            ;;
        --allow-missing)
            ALLOW_MISSING=true
            shift
            ;;
        --allow-debug-artifacts)
            ALLOW_DEBUG=true
            shift
            ;;
        --skip-models)
            SKIP_MODELS=true
            shift
            ;;
        --skip-systemd)
            SKIP_SYSTEMD=true
            shift
            ;;
        --dry-run)
            DRY_RUN=true
            shift
            ;;
        --distro)
            require_value "$@"
            DISTRO="$2"
            shift 2
            ;;
        --start)
            START_UNIT=true
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            error "Unknown option: $1"
            usage >&2
            exit 1
            ;;
    esac
done

# Clean DESTDIR trailing slash
DESTDIR="${DESTDIR%/}"

# The cargo target directory as cargo sees it from the checkout (GitHub #331, P-1):
# resolved once, lexically (no canonicalization), and passed explicitly to the build.
resolve_cargo_target_dir() {
    local dir="${CARGO_TARGET_DIR:-}"
    if [[ -z "${dir}" ]]; then
        printf '%s' "${WORKSPACE_ROOT}/target"
    elif [[ "${dir}" == /* ]]; then
        printf '%s' "${dir}"
    else
        printf '%s' "${WORKSPACE_ROOT}/${dir}"
    fi
}
BUILD_TARGET_DIR="$(resolve_cargo_target_dir)"
DEFAULT_ARTIFACT_DIR="${BUILD_TARGET_DIR}/release"
if [[ "${DO_BUILD}" = true && -n "${ARTIFACT_DIR}" ]]; then
    error "--build always produces ${DEFAULT_ARTIFACT_DIR}; do not combine it with --artifact-dir"
    exit 1
fi
ARTIFACT_DIR="${ARTIFACT_DIR:-${DEFAULT_ARTIFACT_DIR}}"

# Auto-detect PAM security directory if not specified. Under --destdir only the
# stage is probed; with no match the deterministic STAGING_DEFAULT_PAM_DIR is used.
STAGING_DEFAULT_PAM_DIR="/usr/lib/security"
if [[ -z "${PAM_DIR}" ]]; then
    for candidate in \
        "/lib/x86_64-linux-gnu/security" \
        "/lib/aarch64-linux-gnu/security" \
        "/usr/lib64/security" \
        "/lib64/security" \
        "/usr/lib/security" \
        "/lib/security"; do
        if [[ -d "${DESTDIR}${candidate}" || ( -z "${DESTDIR}" && -d "${candidate}" ) ]]; then
            PAM_DIR="${candidate}"
            break
        fi
    done
    if [[ -z "${PAM_DIR}" && -n "${DESTDIR}" ]]; then
        # Staging: never derive the directory from the BUILD host (its /usr/lib64
        # says nothing about the target distribution). Deterministic default.
        PAM_DIR="${STAGING_DEFAULT_PAM_DIR}"
        warn "No PAM module directory found inside ${DESTDIR}: staging pam_soos.so in ${PAM_DIR}."
        warn "Pass --pam-dir <DIR> with the target distribution's PAM directory (e.g. /usr/lib/x86_64-linux-gnu/security on Debian/Ubuntu, /usr/lib64/security on Fedora)."
    elif [[ -z "${PAM_DIR}" ]]; then
        # Live install: the host IS the target.
        if [[ -d "/usr/lib64" ]]; then
            PAM_DIR="/usr/lib64/security"
        else
            PAM_DIR="/lib/security"
        fi
    fi
fi

TARGET_BIN_DIR="${DESTDIR}${PREFIX}/bin"
TARGET_LIBEXEC_DIR="${DESTDIR}${PREFIX}/libexec/soos"
TARGET_PAM_DIR="${DESTDIR}${PAM_DIR}"
TARGET_SYSTEMD_DIR="${DESTDIR}${UNIT_DIR:-${SYSCONFDIR}/systemd/system}"
TARGET_STATE_DIR="${DESTDIR}${LOCALSTATEDIR}/lib/soos"
TARGET_RUN_DIR="${DESTDIR}${RUNSTATEDIR}/soos"
TARGET_GNOME_EXT_DIR="${DESTDIR}${PREFIX}/share/gnome-shell/extensions/${GNOME_EXTENSION_UUID}"
TARGET_LOCKSCREEN_SHARE_DIR="${DESTDIR}${PREFIX}/share/soos/lockscreen"
TARGET_KDE_WALLPAPER_DIR="${DESTDIR}${PREFIX}/share/plasma/wallpapers/${KDE_WALLPAPER_ID}"
KDE_WALLPAPER_SRC="${WORKSPACE_ROOT}/packaging/kde/${KDE_WALLPAPER_ID}"
GNOME_EXTENSION_SRC="${WORKSPACE_ROOT}/packaging/gnome-shell/${GNOME_EXTENSION_UUID}"
HYPRLOCK_SNIPPET_SRC="${WORKSPACE_ROOT}/packaging/lockscreen/hyprlock-soos.conf"
HYPRLOCK_BANNER_SRC="${WORKSPACE_ROOT}/packaging/lockscreen/soos-banner.png"
# The opt-in lock-screen eyes QML module of quickshell (GitHub #840, Docs/LOCKSCREEN_WIDGET.md
# section 14): loaded by the locker through Loaders with constant file: URLs.
TARGET_LOCK_EYES_DIR="${DESTDIR}${PREFIX}/share/soos/quickshell/SoosLockEyes"
LOCK_EYES_SRC="${WORKSPACE_ROOT}/packaging/quickshell/SoosLockEyes"
# The three lock-screen designs (GitHub #1008, Docs/LOCKSCREEN_WIDGET.md section 17), shared by
# the KDE Plasma wallpaper and quickshell; its eyes import the core of the module above.
TARGET_LOCK_DESIGNS_DIR="${DESTDIR}${PREFIX}/share/soos/quickshell/SoosLockDesigns"
LOCK_DESIGNS_SRC="${WORKSPACE_ROOT}/packaging/quickshell/SoosLockDesigns"
readonly LOCK_DESIGNS_FILES=(SoosDesigns.qml Curtain.qml Banner.qml Eyes.qml DesignsFeed.qml designs.js)
# Dedicated polkit actions (GitHub #758): polkit reads only /usr/share/polkit-1/actions, and
# the exec.path annotations name /usr/bin/soos-admin and /usr/bin/soos-enroll, so the file is
# installed only with the /usr prefix.
TARGET_POLKIT_ACTIONS_DIR="${DESTDIR}/usr/share/polkit-1/actions"
POLKIT_POLICY_SRC="${WORKSPACE_ROOT}/packaging/polkit/org.soos.policy"
# Desktop entry, AppStream metainfo and icon of soos-gui (GitHub #361): named after the app id
# (crates/gui/src/brand.rs APP_ID), installed under <prefix>/share like every XDG data file.
# Each entry is "<file name>:<directory under <prefix>/share>".
DESKTOP_METADATA_SRC_DIR="${WORKSPACE_ROOT}/packaging/desktop"
TARGET_SHARE_DIR="${DESTDIR}${PREFIX}/share"
# User units of the per-user manager (<prefix>/lib/systemd/user; searched for /usr and
# /usr/local).
TARGET_USER_UNIT_DIR="${DESTDIR}${PREFIX}/lib/systemd/user"
DESKTOP_METADATA=(
    "io.github.soos_security.soos.desktop:applications"
    "io.github.soos_security.soos.metainfo.xml:metainfo"
    "io.github.soos_security.soos.svg:icons/hicolor/scalable/apps"
)

LIVE_INSTALL=false
[[ -z "${DESTDIR}" ]] && LIVE_INSTALL=true

# PAM template family (GitHub #209): exactly one distribution's template is
# installed. os-release is parsed, never sourced. Under --destdir only the stage
# is read: the build host says nothing about the target distribution.
detect_pam_family() {
    local file="$1" line id="" id_like="" token
    while IFS= read -r line || [[ -n "${line}" ]]; do
        case "${line}" in
            ID=*) id="${line#ID=}" ;;
            ID_LIKE=*) id_like="${line#ID_LIKE=}" ;;
        esac
    done < "${file}"
    id=${id//[\"\']/}
    id_like=${id_like//[\"\']/}
    local -a tokens=()
    read -r -a tokens <<< "${id} ${id_like}"
    for token in "${tokens[@]}"; do
        case "${token}" in
            debian|ubuntu) echo debian; return 0 ;;
            fedora|rhel|centos) echo fedora; return 0 ;;
            arch) echo arch; return 0 ;;
        esac
    done
    echo none
}

PAM_FAMILY=""
PAM_FAMILY_NOTE=""
case "${DISTRO}" in
    debian|fedora|arch|none)
        PAM_FAMILY="${DISTRO}"
        ;;
    auto)
        OS_RELEASE_FILE=""
        for candidate in "${DESTDIR}/etc/os-release" "${DESTDIR}/usr/lib/os-release"; do
            if [[ -f "${candidate}" ]]; then
                OS_RELEASE_FILE="${candidate}"
                break
            fi
        done
        if [[ -n "${OS_RELEASE_FILE}" ]]; then
            PAM_FAMILY="$(detect_pam_family "${OS_RELEASE_FILE}")"
            if [[ "${PAM_FAMILY}" == "none" ]]; then
                PAM_FAMILY_NOTE="Unsupported distribution in ${OS_RELEASE_FILE}: no PAM template is installed (pass --distro debian|fedora|arch to choose one)."
            fi
        else
            PAM_FAMILY="none"
            PAM_FAMILY_NOTE="No os-release found under ${DESTDIR:-/}: no PAM template is installed (pass --distro debian|fedora|arch to choose one)."
        fi
        ;;
esac

info "=== soos Installation Plan ==="
info "Destination root:   ${DESTDIR:-/}"
info "Artifacts:          ${ARTIFACT_DIR}"
info "Binaries:           ${TARGET_BIN_DIR}"
info "Daemon libexec:     ${TARGET_LIBEXEC_DIR}"
info "PAM Module:         ${TARGET_PAM_DIR}/pam_soos.so"
info "Systemd Unit:       ${TARGET_SYSTEMD_DIR}/soos-daemon.service"
info "Lights user unit:   ${TARGET_USER_UNIT_DIR}/soos-lights.service (when built; installed disabled)"
info "Sonar user unit:    ${TARGET_USER_UNIT_DIR}/soos-sonar-helper.service (when built; experimental, installed disabled)"
info "State Directory:    ${TARGET_STATE_DIR}"
if [[ "${LIVE_INSTALL}" = true ]]; then
    info "Runtime Directory:  ${TARGET_RUN_DIR}"
else
    info "Runtime Directory:  ${RUNSTATEDIR}/soos (not staged: created by the package scriptlets)"
fi
info "PAM Templates:      ${PAM_FAMILY:-invalid} (--distro ${DISTRO})"
info "Lock screen:        ${TARGET_BIN_DIR}/soos-lockstatus, ${TARGET_BIN_DIR}/soos-lock-widget (when built),"
info "                    ${TARGET_GNOME_EXT_DIR}, ${TARGET_LOCKSCREEN_SHARE_DIR}/hyprlock-soos.conf,"
info "                    ${TARGET_KDE_WALLPAPER_DIR}/ (KDE Plasma lock screen wallpaper),"
info "                    ${TARGET_LOCK_DESIGNS_DIR}/ (lock-screen designs of KDE Plasma and quickshell),"
info "                    ${TARGET_LOCK_EYES_DIR}/ (quickshell eyes, opt-in)"
if [[ "${PREFIX}" == "/usr" ]]; then
    info "Polkit actions:     ${TARGET_POLKIT_ACTIONS_DIR}/org.soos.policy"
else
    info "Polkit actions:     not installed (prefix ${PREFIX} is not /usr)"
fi
info "Desktop metadata:   ${TARGET_SHARE_DIR}/{applications,metainfo,icons/hicolor/scalable/apps}"
info "==============================="

# =============================================================================
# Phase A — Read-only preflight (no filesystem mutation before it passes)
# =============================================================================
PREFLIGHT_ERRORS=0
preflight_fail() {
    error "$*"
    PREFLIGHT_ERRORS=$((PREFLIGHT_ERRORS + 1))
}

# A.1 Root is required for a live install.
if [[ "${LIVE_INSTALL}" = true && "${DRY_RUN}" = false && "$(id -u)" -ne 0 ]]; then
    preflight_fail "A live installation (no --destdir) must run as root: re-run with sudo, or stage with --destdir <DIR>."
fi

# A.1b PAM template family (GitHub #209).
if [[ -z "${PAM_FAMILY}" ]]; then
    preflight_fail "Unknown --distro value '${DISTRO}': expected auto, debian, fedora, arch or none."
elif [[ -n "${PAM_FAMILY_NOTE}" ]]; then
    warn "${PAM_FAMILY_NOTE}"
fi

# A.1c The unit runs with Group=soos (GitHub #211): a live install must be able
# to create the group, otherwise the daemon could never start.
if [[ "${LIVE_INSTALL}" = true ]] && ! getent group soos >/dev/null 2>&1 \
        && ! command -v groupadd >/dev/null 2>&1 && ! command -v addgroup >/dev/null 2>&1; then
    preflight_fail "Cannot create the 'soos' system group: neither groupadd nor addgroup is available (soos-daemon.service runs with Group=soos)."
fi

# A.1d --start is a live-install operation that needs systemd.
if [[ "${START_UNIT}" = true && ( "${LIVE_INSTALL}" = false || "${SKIP_SYSTEMD}" = true ) ]]; then
    preflight_fail "--start requires a live install (no --destdir) without --skip-systemd."
fi

# A.2 Required tools ('find' only for the --build target directory check).
REQUIRED_TOOLS=(install mv cp rm rmdir mkdir chmod stat)
if [[ "${DO_BUILD}" = true ]]; then
    REQUIRED_TOOLS+=(find)
fi
for tool in "${REQUIRED_TOOLS[@]}"; do
    command -v "${tool}" >/dev/null 2>&1 || preflight_fail "Required tool not found: ${tool}"
done

# A.3 Optional release build (explicit, locked, never a debug build).
BUILD_CMD=(cargo build --release --locked --workspace)
# soos-gui runs soos-enroll by absolute path through pkexec: the build bakes in
# the bin directory of this install (crates/gui-onboarding/build.rs validates it; GitHub #318).
SOOS_BUILD_BINDIR="${PREFIX}/bin"

# The user who invoked a root shell through sudo, doas or pkexec (GitHub #308), or
# nothing. A plain 'su' leaves no trace: the caller then decides from the checkout owner.
invoking_user() {
    local name=""
    if [[ -n "${SUDO_USER:-}" ]]; then
        name="${SUDO_USER}"
    elif [[ -n "${DOAS_USER:-}" ]]; then
        name="${DOAS_USER}"
    elif [[ -n "${PKEXEC_UID:-}" && "${PKEXEC_UID}" =~ ^[0-9]+$ ]]; then
        name="$(getent passwd "${PKEXEC_UID}" | cut -d: -f1)"
    fi
    [[ "${name}" == "root" ]] && name=""
    printf '%s' "${name}"
}

run_release_build() {
    info "Checking build dependencies (scripts/check_build_deps.sh)..."
    info "Building release artifacts: cargo build --release --locked --workspace"
    local build_user=""
    if [[ "$(id -u)" -eq 0 ]]; then
        build_user="$(invoking_user)"
        if [[ -z "${build_user}" ]]; then
            local owner_uid
            owner_uid="$(stat -c '%u' "${WORKSPACE_ROOT}")"
            if [[ "${owner_uid}" != "0" ]]; then
                # A root build would leave root-owned files in target/ and break later
                # user builds; the installer could then deploy stale root-built artifacts.
                error "Refusing to build as root in a checkout owned by uid ${owner_uid} (${WORKSPACE_ROOT})."
                error "No invoking user is known (SUDO_USER, DOAS_USER and PKEXEC_UID are unset)."
                error "Build as the checkout owner first: cargo build --release --locked --workspace,"
                error "then re-run this installer without --build (or run it through sudo, doas or pkexec)."
                return 1
            fi
        fi
    fi
    if [[ -n "${build_user}" ]]; then
        # Never compile as root inside a user's checkout: build as the invoking user.
        info "Building as the invoking user '${build_user}' (never as root)."
        # The target directory reaches the inner shell only through the environment
        # (runuser -u keeps it; the script re-asserts it after the login profile), never
        # interpolated into the -c string (GitHub #331).
        # shellcheck disable=SC2016 # "$1" is expanded by the inner login shell.
        SOOS_CARGO_TARGET_DIR="${BUILD_TARGET_DIR}" runuser -u "${build_user}" -- bash -lc \
            'cd "$1" && ./scripts/check_build_deps.sh && CARGO_TARGET_DIR="${SOOS_CARGO_TARGET_DIR}" SOOS_BINDIR="$2" cargo build --release --locked --workspace' \
            _ "${WORKSPACE_ROOT}" "${SOOS_BUILD_BINDIR}"
    else
        (cd "${WORKSPACE_ROOT}" && ./scripts/check_build_deps.sh && CARGO_TARGET_DIR="${BUILD_TARGET_DIR}" SOOS_BINDIR="${PREFIX}/bin" "${BUILD_CMD[@]}")
    fi
}

# The account cargo will run as: the invoking user of a root shell (empty when
# unknown: run_release_build then decides from the checkout owner), otherwise
# the current user.
resolve_build_user() {
    if [[ "$(id -u)" -eq 0 ]]; then
        invoking_user
    else
        id -un 2>/dev/null || true
    fi
}

# Counts one preflight error printed verbatim: unlike error() (echo -e), escape
# sequences are never interpreted, so printf %q-quoted, user-controlled paths
# stay inert on the terminal.
preflight_fail_verbatim() {
    local line
    for line in "$@"; do
        printf '%b[ERROR]%b %s\n' "${RED}" "${NC}" "${line}" >&2
    done
    PREFLIGHT_ERRORS=$((PREFLIGHT_ERRORS + 1))
}

# Read-only check (GitHub #329, #331): the build user must own, read and write
# every entry of the cargo target directory (BUILD_TARGET_DIR, resolved once
# above), otherwise cargo fails late with 'Permission denied' (typically on files
# left by an earlier root build). It never changes anything: the chown/chmod
# lines are advice only. The first hit in priority order (owner, read, write)
# produces exactly one failure; each find runs on its own.
check_build_target_dir() {
    local user="$1"
    local target="${BUILD_TARGET_DIR}"
    local uid="" hit="" rc=0 q_target q_user q_hit
    # Never let find parse the path as an option or a predicate.
    if [[ "${target}" != /* ]]; then
        target="./${target}"
    fi
    q_target="$(printf '%q' "${target}")"
    if [[ ! -e "${target}" && ! -L "${target}" ]]; then
        return 0 # cargo creates it as the build user
    fi
    if [[ ! -d "${target}" ]]; then
        preflight_fail_verbatim "The cargo target directory ${q_target} is not a directory."
        return 0
    fi
    # Root build in a root-owned checkout, or a user that does not resolve
    # (runuser then fails closed): nothing to check.
    [[ -n "${user}" ]] || return 0
    uid="$(id -u -- "${user}" 2>/dev/null)" || return 0
    [[ "${uid}" =~ ^[0-9]+$ ]] || return 0
    [[ "${uid}" != "0" ]] || return 0
    q_user="$(printf '%q' "${user}")"

    hit="$(find -H "${target}" ! -uid "${uid}" -print -quit 2>/dev/null)" || rc=$?
    if [[ -n "${hit}" ]]; then
        q_hit="$(printf '%q' "${hit}")"
        preflight_fail_verbatim \
            "The cargo target directory ${q_target} holds files not owned by the build user '${q_user}' (first: ${q_hit}), e.g. left by an earlier root build; cargo would fail with 'Permission denied'." \
            "Fix it with: sudo chown -R ${q_user}: ${q_target}"
        return 0
    fi
    # The alternation is grouped before the actions, so -print -quit applies to both.
    hit="$(find -H "${target}" \( \( -type d ! -perm -u+rx \) -o \( ! -type d ! -type l ! -perm -u+r \) \) -print -quit 2>/dev/null)" || rc=$?
    if [[ -n "${hit}" ]]; then
        q_hit="$(printf '%q' "${hit}")"
        preflight_fail_verbatim \
            "The cargo target directory ${q_target} holds an entry the build user '${q_user}' cannot read (first: ${q_hit})." \
            "Fix it with: chmod -R u+rwX ${q_target}"
        return 0
    fi
    hit="$(find -H "${target}" ! -type l ! -perm -u+w -print -quit 2>/dev/null)" || rc=$?
    if [[ -n "${hit}" ]]; then
        q_hit="$(printf '%q' "${hit}")"
        local kind="file"
        [[ -d "${hit}" ]] && kind="directory"
        preflight_fail_verbatim \
            "The cargo target directory ${q_target} holds a ${kind} the build user '${q_user}' cannot write (first: ${q_hit})." \
            "Fix it with: chmod -R u+w ${q_target}"
        return 0
    fi
    if (( rc != 0 )); then
        # Filesystem loop or another find failure without a hit: fail closed.
        preflight_fail_verbatim \
            "The cargo target directory ${q_target} cannot be fully inspected for the build user '${q_user}' (find failed)." \
            "Fix it with: sudo chown -R ${q_user}: ${q_target} && chmod -R u+rwX ${q_target}"
    fi
    return 0
}

if [[ "${DO_BUILD}" = true ]]; then
    check_build_target_dir "$(resolve_build_user)"
fi

if [[ "${DO_BUILD}" = true ]]; then
    if [[ "${DRY_RUN}" = true ]]; then
        info "[DRY-RUN] Would run: SOOS_BINDIR=${SOOS_BUILD_BINDIR} ${BUILD_CMD[*]} (after scripts/check_build_deps.sh)"
        "${WORKSPACE_ROOT}/scripts/check_build_deps.sh" || preflight_fail "Build dependencies are missing (see above)."
    elif [[ "${PREFLIGHT_ERRORS}" -eq 0 ]]; then
        if ! run_release_build; then
            error "Release build failed; nothing was installed."
            exit 40
        fi
    fi
fi

# Prebuilt artifacts under another prefix: soos-gui was compiled with the
# soos-enroll path of its own build (default /usr/bin/soos-enroll), and its
# privileged actions fail closed when that program is missing (GitHub #318).
SOOS_GUI_ENROLL_DEFAULT="/usr/bin/soos-enroll"
if [[ "${DO_BUILD}" = false && "${SOOS_BUILD_BINDIR}" != "/usr/bin" ]]; then
    warn "--prefix ${PREFIX}: soos-gui runs ${SOOS_GUI_ENROLL_DEFAULT} unless it was built with"
    warn "SOOS_BINDIR=${SOOS_BUILD_BINDIR}; use --build (which sets it) or rebuild the artifacts with it."
fi

# A.4 Artifacts: release profile only, every artifact present unless --allow-missing.
declare -A ARTIFACT_PATHS=()
MISSING_ARTIFACTS=()
if [[ "${DO_BUILD}" = true && "${DRY_RUN}" = true ]]; then
    info "[DRY-RUN] Artifacts will be produced by the build; artifact check skipped."
elif [[ ! -d "${ARTIFACT_DIR}" ]]; then
    MISSING_ARTIFACTS=("${REQUIRED_ARTIFACTS[@]}")
    preflight_fail "Artifact directory not found: ${ARTIFACT_DIR} (build with 'cargo build --release --locked --workspace' or pass --build)"
else
    RESOLVED_ARTIFACT_DIR="$(cd "${ARTIFACT_DIR}" && pwd -P)"
    if [[ "$(basename "${RESOLVED_ARTIFACT_DIR}")" == "debug" && "${ALLOW_DEBUG}" = false ]]; then
        preflight_fail "Refusing artifacts from a cargo debug profile directory (${RESOLVED_ARTIFACT_DIR}): install release builds, or pass --allow-debug-artifacts explicitly."
    fi
    for name in "${REQUIRED_ARTIFACTS[@]}"; do
        candidate="${RESOLVED_ARTIFACT_DIR}/${name}"
        if [[ -f "${candidate}" && -s "${candidate}" ]]; then
            ARTIFACT_PATHS[${name}]="${candidate}"
        else
            MISSING_ARTIFACTS+=("${name}")
        fi
    done
fi
# A.4b Optional lock-screen adapters: never a preflight failure.
SKIPPED_ADAPTERS=()
if [[ -n "${RESOLVED_ARTIFACT_DIR:-}" ]]; then
    for name in "${OPTIONAL_ARTIFACTS[@]}"; do
        candidate="${RESOLVED_ARTIFACT_DIR}/${name}"
        if [[ -f "${candidate}" && -s "${candidate}" ]]; then
            ARTIFACT_PATHS[${name}]="${candidate}"
        else
            SKIPPED_ADAPTERS+=("${name}")
        fi
    done
    if [[ ${#SKIPPED_ADAPTERS[@]} -gt 0 ]]; then
        info "Optional lock-screen adapters not built, skipped: ${SKIPPED_ADAPTERS[*]} (cargo build --release --locked --workspace builds them)"
    fi
    candidate="${RESOLVED_ARTIFACT_DIR}/${PUSH_SENDER_ARTIFACT}"
    if [[ -f "${candidate}" && -s "${candidate}" ]]; then
        ARTIFACT_PATHS[${PUSH_SENDER_ARTIFACT}]="${candidate}"
        for unit in "${PUSH_SENDER_UNITS[@]}"; do
            [[ -f "${WORKSPACE_ROOT}/packaging/${unit}" ]] \
                || preflight_fail "Push sender unit missing from the checkout: packaging/${unit}"
        done
        if [[ "${PREFIX}" != "/usr" ]] && ! push_sender_prefix_ok "${PREFIX}"; then
            preflight_fail "--prefix ${PREFIX}: the push sender unit cannot run a binary there (a drop-in needs an absolute, normalised path of letters, digits and . _ + - outside /home, /root, /run, /tmp, /var/tmp, /var/log and the kernel file systems, which its sandbox hides)."
        fi
    else
        info "Optional push sender not built, skipped: ${PUSH_SENDER_ARTIFACT} (cargo build --release --locked --workspace builds it)"
    fi
    candidate="${RESOLVED_ARTIFACT_DIR}/${LIGHTS_ARTIFACT}"
    if [[ -f "${candidate}" && -s "${candidate}" ]]; then
        ARTIFACT_PATHS[${LIGHTS_ARTIFACT}]="${candidate}"
        [[ -f "${WORKSPACE_ROOT}/packaging/${LIGHTS_UNIT}" ]] \
            || preflight_fail "Lights unit missing from the checkout: packaging/${LIGHTS_UNIT}"
        lights_prefix_ok "${PREFIX}" \
            || preflight_fail "--prefix ${PREFIX}: the lights user unit needs an absolute, normalised prefix of letters, digits and . _ + - for its ExecStart= line."
    else
        info "Optional intruder alarm lights not built, skipped: ${LIGHTS_ARTIFACT} (cargo build --release --locked --workspace builds it)"
    fi
    candidate="${RESOLVED_ARTIFACT_DIR}/${SONAR_ARTIFACT}"
    if [[ -f "${candidate}" && -s "${candidate}" ]]; then
        ARTIFACT_PATHS[${SONAR_ARTIFACT}]="${candidate}"
        [[ -f "${WORKSPACE_ROOT}/packaging/${SONAR_UNIT}" ]] \
            || preflight_fail "Sonar unit missing from the checkout: packaging/${SONAR_UNIT}"
        lights_prefix_ok "${PREFIX}" \
            || preflight_fail "--prefix ${PREFIX}: the sonar user unit needs an absolute, normalised prefix of letters, digits and . _ + - for its ExecStart= line."
    else
        info "Optional sonar helper not built, skipped: ${SONAR_ARTIFACT} (cargo build --release --locked --workspace builds it)"
    fi
    candidate="${RESOLVED_ARTIFACT_DIR}/${CLI_ARTIFACT}"
    if [[ -f "${candidate}" && -s "${candidate}" ]]; then
        ARTIFACT_PATHS[${CLI_ARTIFACT}]="${candidate}"
    else
        info "Optional terminal entry point not built, skipped: ${CLI_ARTIFACT} (cargo build --release --locked --workspace builds it)"
    fi
fi
if [[ "${PREFIX}" != "/usr" && "${PREFIX}" != "/usr/local" ]]; then
    warn "--prefix ${PREFIX}: the GNOME lock-screen extension only runs soos-lockstatus from /usr/bin or"
    warn "/usr/local/bin, and GNOME Shell only finds system extensions under /usr/share or /usr/local/share."
    warn "The KDE Plasma lock screen wallpaper runs /usr/local/bin/soos-lockstatus when installed under"
    warn "/usr/local/share, otherwise /usr/bin/soos-lockstatus; Plasma finds it only on XDG_DATA_DIRS."
fi

if [[ ${#MISSING_ARTIFACTS[@]} -gt 0 ]]; then
    if [[ "${ALLOW_MISSING}" = true ]]; then
        warn "--allow-missing: the following artifacts will NOT be installed: ${MISSING_ARTIFACTS[*]}"
    else
        preflight_fail "Missing build artifacts in ${ARTIFACT_DIR}: ${MISSING_ARTIFACTS[*]}"
    fi
fi

# A.5 Model manifest and model tools (validated read-only by download_models.sh).
if [[ "${SKIP_MODELS}" = false ]]; then
    if ! bash "${WORKSPACE_ROOT}/scripts/download_models.sh" --preflight \
            --manifest "${MANIFEST_PATH}" --target-dir "${TARGET_STATE_DIR}/models"; then
        preflight_fail "Model preflight failed (manifest or required tools); fix it or pass --skip-models."
    fi
fi

if [[ "${PREFLIGHT_ERRORS}" -gt 0 ]]; then
    error "Preflight failed with ${PREFLIGHT_ERRORS} error(s); nothing was modified."
    exit 2
fi
success "Preflight passed."

if [[ "${DRY_RUN}" = true ]]; then
    success "Dry run complete. No modifications made to system."
    exit 0
fi

# =============================================================================
# Phase B — Transaction journal and rollback
# =============================================================================
JOURNAL_FILES=()          # files created by this run (removed on rollback)
JOURNAL_DIRS=()           # directories created by this run (rmdir on rollback)
JOURNAL_MODE_DIRS=()      # existing directories whose mode this run changed ...
JOURNAL_MODES=()          # ... and their previous mode
JOURNAL_BACKUP_ORIG=()    # files overwritten by this run ...
JOURNAL_BACKUP_COPY=()    # ... and their saved previous version
GROUP_CREATED=false
UNIT_INSTALLED=false
UNIT_ENABLED=false
# Unit state before this run (GitHub #327): a re-run over an existing install restarts an
# active daemon on the new binaries and never disables, on rollback, a unit enabled before.
UNIT_WAS_ENABLED=false
UNIT_WAS_ACTIVE=false
PAM_SNAPSHOT_CREATED=false
COMMITTED=false
KEEP_BACKUP=false
BACKUP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/soos-install-backup.XXXXXX")"

rollback() {
    set +e
    local i
    warn "Rolling back all changes made by this installation run..."
    if [[ "${UNIT_ENABLED}" = true && "${UNIT_WAS_ENABLED}" != true ]]; then
        systemctl disable soos-daemon.service >/dev/null 2>&1
    fi
    for ((i = ${#JOURNAL_BACKUP_ORIG[@]} - 1; i >= 0; i--)); do
        if ! { cp -a -- "${JOURNAL_BACKUP_COPY[i]}" "${JOURNAL_BACKUP_ORIG[i]}.soos-restore.$$" \
                && mv -f -- "${JOURNAL_BACKUP_ORIG[i]}.soos-restore.$$" "${JOURNAL_BACKUP_ORIG[i]}"; }; then
            error "Could not restore ${JOURNAL_BACKUP_ORIG[i]} (saved copy kept in ${BACKUP_DIR})"
            KEEP_BACKUP=true
        fi
    done
    for ((i = ${#JOURNAL_FILES[@]} - 1; i >= 0; i--)); do
        rm -f -- "${JOURNAL_FILES[i]}"
    done
    # A PAM snapshot recorded by this run describes a state that is being restored anyway;
    # remove it (and its state directory if now empty) before the journaled directories.
    if [[ "${PAM_SNAPSHOT_CREATED}" = true ]]; then
        bash "${WORKSPACE_ROOT}/scripts/pam_snapshot.sh" discard \
            --sysconfdir "${SYSCONFDIR}" --localstatedir "${LOCALSTATEDIR}" >/dev/null 2>&1
        rmdir -- "${LOCALSTATEDIR}/lib/soos/state" 2>/dev/null
    fi
    for ((i = ${#JOURNAL_DIRS[@]} - 1; i >= 0; i--)); do
        rmdir -- "${JOURNAL_DIRS[i]}" 2>/dev/null
    done
    # Last: a previous mode without the write bit would block the removals above.
    for ((i = ${#JOURNAL_MODE_DIRS[@]} - 1; i >= 0; i--)); do
        # Nothing to do when the change itself had been refused.
        [[ "$(stat -L -c '%a' -- "${JOURNAL_MODE_DIRS[i]}")" == "${JOURNAL_MODES[i]}" ]] && continue
        if ! chmod "${JOURNAL_MODES[i]}" "${JOURNAL_MODE_DIRS[i]}"; then
            error "Could not restore mode ${JOURNAL_MODES[i]} of ${JOURNAL_MODE_DIRS[i]}"
            KEEP_BACKUP=true
        fi
    done
    if [[ "${UNIT_INSTALLED}" = true && "${LIVE_INSTALL}" = true && -d /run/systemd/system ]] \
            && command -v systemctl >/dev/null 2>&1; then
        systemctl daemon-reload >/dev/null 2>&1
    fi
    if [[ "${GROUP_CREATED}" = true ]] && command -v groupdel >/dev/null 2>&1; then
        groupdel soos >/dev/null 2>&1
    fi
}

on_exit() {
    local rc=$?
    trap - EXIT
    if [[ "${COMMITTED}" != true ]]; then
        [[ "${rc}" -eq 0 ]] && rc=1
        rollback
        # Keep the saved copies if a restore failed, otherwise discard them.
        if [[ "${KEEP_BACKUP}" = true ]]; then
            error "Installation FAILED (exit ${rc}); rollback was incomplete, see the errors above."
        else
            error "Installation FAILED (exit ${rc}); all changes were rolled back."
            rm -rf -- "${BACKUP_DIR}"
        fi
    else
        rm -rf -- "${BACKUP_DIR}"
    fi
    exit "${rc}"
}
trap on_exit EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# Creates a directory (and any missing parent), journaling every created level.
# MODE is applied to the leaf when it is created, or always when ENFORCE=owned
# (soos-owned directories; a previous mode is journaled for rollback). Pre-existing system
# directories are never re-moded.
ensure_dir() {
    local dir="$1" mode="$2" enforce="${3:-system}"
    local missing=() probe="${dir}" i created_leaf=false previous
    while [[ -n "${probe}" && "${probe}" != "/" && ! -e "${probe}" ]]; do
        missing=("${probe}" "${missing[@]}")
        probe="$(dirname "${probe}")"
    done
    for ((i = 0; i < ${#missing[@]}; i++)); do
        mkdir -- "${missing[i]}"
        JOURNAL_DIRS+=("${missing[i]}")
        created_leaf=true
    done
    if [[ ! -d "${dir}" ]]; then
        error "Not a directory: ${dir}"
        return 1
    fi
    if [[ "${created_leaf}" = true || "${enforce}" == "owned" ]]; then
        if [[ "${created_leaf}" = false ]]; then
            # -L: chmod follows a symbolic link too.
            previous="$(stat -L -c '%a' -- "${dir}")"
            # Mode first: an interruption in between never leaves a directory without one.
            JOURNAL_MODES+=("${previous}")
            JOURNAL_MODE_DIRS+=("${dir}")
        fi
        chmod "${mode}" "${dir}"
    fi
}

# Installs SRC to DST with MODE atomically (temp file + rename in the same
# directory), saving any previous DST so that rollback can restore it.
tracked_install() {
    local mode="$1" src="$2" dst="$3" tmp backup
    if [[ -d "${dst}" && ! -L "${dst}" ]]; then
        error "Refusing to replace directory ${dst} with a file"
        return 1
    fi
    if [[ -e "${dst}" || -L "${dst}" ]]; then
        backup="${BACKUP_DIR}/${#JOURNAL_BACKUP_ORIG[@]}"
        cp -a -- "${dst}" "${backup}"
        JOURNAL_BACKUP_ORIG+=("${dst}")
        JOURNAL_BACKUP_COPY+=("${backup}")
    else
        JOURNAL_FILES+=("${dst}")
    fi
    tmp="$(dirname "${dst}")/.soos-install.$$.$(basename "${dst}")"
    if ! install -m "${mode}" -- "${src}" "${tmp}"; then
        rm -f -- "${tmp}"
        return 1
    fi
    mv -f -- "${tmp}" "${dst}"
}

# Removes the file or link DST, saving it first so that rollback can restore it.
tracked_remove() {
    local dst="$1" backup
    if [[ -d "${dst}" && ! -L "${dst}" ]] || [[ ! -e "${dst}" && ! -L "${dst}" ]]; then
        return 0
    fi
    backup="${BACKUP_DIR}/${#JOURNAL_BACKUP_ORIG[@]}"
    cp -a -- "${dst}" "${backup}"
    JOURNAL_BACKUP_ORIG+=("${dst}")
    JOURNAL_BACKUP_COPY+=("${backup}")
    rm -f -- "${dst}"
}

# Points the symbolic link DST at TARGET atomically (temp link + rename in the same
# directory), saving any previous DST (file or link) so that rollback can restore it.
tracked_symlink() {
    local target="$1" dst="$2" tmp backup
    if [[ -d "${dst}" && ! -L "${dst}" ]]; then
        error "Refusing to replace directory ${dst} with a symbolic link"
        return 1
    fi
    if [[ -e "${dst}" || -L "${dst}" ]]; then
        backup="${BACKUP_DIR}/${#JOURNAL_BACKUP_ORIG[@]}"
        cp -a -- "${dst}" "${backup}"
        JOURNAL_BACKUP_ORIG+=("${dst}")
        JOURNAL_BACKUP_COPY+=("${backup}")
    else
        JOURNAL_FILES+=("${dst}")
    fi
    tmp="$(dirname "${dst}")/.soos-install.$$.$(basename "${dst}")"
    rm -f -- "${tmp}"
    if ! ln -s -- "${target}" "${tmp}"; then
        rm -f -- "${tmp}"
        return 1
    fi
    mv -fT -- "${tmp}" "${dst}"
}

# Records the files a sub-process added to DIR (compared to a previous listing).
journal_new_files() {
    local dir="$1" before="$2" entry
    [[ -d "${dir}" ]] || return 0
    while IFS= read -r entry; do
        [[ -z "${entry}" ]] && continue
        if ! grep -Fxq -- "${entry}" <<< "${before}"; then
            JOURNAL_FILES+=("${entry}")
        fi
    done < <(find "${dir}" -mindepth 1 -maxdepth 1 -type f)
}

# =============================================================================
# Phase C — Installation steps (journaled)
# =============================================================================

# 1. Create System Group 'soos'
if [[ "${LIVE_INSTALL}" = true ]]; then
    if getent group soos >/dev/null 2>&1; then
        info "System group 'soos' already exists."
    else
        info "Creating system group 'soos'..."
        if command -v groupadd >/dev/null 2>&1; then
            groupadd -r soos
            GROUP_CREATED=true
            success "Created system group 'soos'."
        elif command -v addgroup >/dev/null 2>&1; then
            addgroup --system soos
            GROUP_CREATED=true
            success "Created system group 'soos'."
        else
            error "Cannot create the 'soos' system group: neither groupadd nor addgroup is available."
            exit 1
        fi
    fi
fi

# 2. Provision Directory Hierarchy with Invariant Permissions
info "Provisioning directories..."
ensure_dir "${TARGET_STATE_DIR}" 0755 owned
ensure_dir "${TARGET_STATE_DIR}/biometrics" 0700 owned
ensure_dir "${TARGET_STATE_DIR}/evidence" 0700 owned
ensure_dir "${TARGET_STATE_DIR}/models" 0755 owned
# /run is a tmpfs: only a live install creates the runtime directory; a staging
# tree never ships it (the package scriptlets and the unit's RuntimeDirectory do).
if [[ "${LIVE_INSTALL}" = true ]]; then
    ensure_dir "${TARGET_RUN_DIR}" 0750 owned
fi
ensure_dir "${TARGET_LIBEXEC_DIR}" 0755 owned
ensure_dir "${TARGET_BIN_DIR}" 0755
ensure_dir "${TARGET_PAM_DIR}" 0755
ensure_dir "${TARGET_SYSTEMD_DIR}" 0755

if [[ "$(id -u)" -eq 0 && "${LIVE_INSTALL}" = true ]]; then
    chown root:root "${TARGET_STATE_DIR}"
    chown root:root "${TARGET_STATE_DIR}/biometrics"
    chown root:root "${TARGET_STATE_DIR}/evidence"
    chown root:root "${TARGET_STATE_DIR}/models"
    chown root:soos "${TARGET_RUN_DIR}" || chown root:root "${TARGET_RUN_DIR}"
fi
success "Directories provisioned with verified permissions."

# 3. Provision Master Key (live install only — never inside a staging tree)
KEY_HELPER_SRC="${SCRIPT_DIR}/provision_master_key.sh"
if [[ "${LIVE_INSTALL}" = true ]]; then
    info "Provisioning cryptographic master key if absent..."
    # The helper alone decides whether a key is needed (GitHub #933).
    KEY_REPORT="$(sh "${KEY_HELPER_SRC}" --state-dir "${TARGET_STATE_DIR}")"
    # A key created by a failed run protects nothing yet: rollback removes it, and only it.
    if [[ "${KEY_REPORT}" == *"master key generated at "* ]]; then
        JOURNAL_FILES+=("${TARGET_STATE_DIR}/master.key")
    fi
    [[ -z "${KEY_REPORT}" ]] || info "${KEY_REPORT}"
    if [[ -f "${TARGET_STATE_DIR}/master.key" ]]; then
        success "Master key provisioned at ${TARGET_STATE_DIR}/master.key (mode 0600)."
    fi
else
    info "Staging mode (--destdir): master key is NOT generated; it will be created on the target host at first install."
fi

# 4. Install Binaries and Shared Library
info "Installing executable binaries..."
# Key provisioning helper (shared by install.sh and all package scriptlets)
tracked_install 0755 "${KEY_HELPER_SRC}" "${TARGET_LIBEXEC_DIR}/provision-master-key"
success "Installed ${TARGET_LIBEXEC_DIR}/provision-master-key"

# Prints how to activate the custom/soos authselect profile for the recorded profile
# "$1" (`authselect current --raw`: id followed by its features). custom/soos is derived
# from the authselect "local" profile and serves local accounts only: activating it on an
# sssd, winbind or nis host removes the directory identity source and its features
# (security review 2026-11-10, PSTK-02, GitHub #575). The command is printed only for the
# local and minimal profiles, with the recorded features carried over and without --force.
authselect_activation_hint() {
    local current="$1"
    local id="${current%% *}"
    local features="" feature
    local -a words=()
    if [[ "${current}" == *" "* ]]; then
        read -r -a words <<< "${current#* }"
    fi
    for feature in "${words[@]}"; do
        [[ "${feature}" == "with-faillock" ]] && continue
        features+=" ${feature}"
    done
    case "${id}" in
        "")
            warn "No authselect profile is selected on this host. custom/soos serves local accounts only: only on a host with local accounts only, activate it with: authselect select custom/soos with-faillock --force && authselect check"
            ;;
        local|minimal)
            info "Activate with: authselect select custom/soos with-faillock${features} && authselect check (carries over the other features of 'authselect current --raw'; a feature left out is turned off)"
            ;;
        custom/soos*)
            info "The custom/soos authselect profile is already selected."
            ;;
        *)
            warn "The current authselect profile is '${id}'. custom/soos serves local accounts only (it is derived from the 'local' profile): activating it would remove the directory identity source (sssd, winbind, nis) and the features of '${id}', locking out every directory account. It is not activated; see Docs/DISTRIBUTION_DEPLOYMENT.md section 4.3."
            ;;
    esac
}

install_artifact() {
    local name="$1" mode="$2" dst="$3"
    if [[ -n "${ARTIFACT_PATHS[${name}]:-}" ]]; then
        tracked_install "${mode}" "${ARTIFACT_PATHS[${name}]}" "${dst}"
        success "Installed ${dst}"
    else
        warn "${name} not installed (--allow-missing)."
    fi
}
install_artifact soos-daemon 0755 "${TARGET_LIBEXEC_DIR}/soos-daemon"
install_artifact soos-admin 0755 "${TARGET_BIN_DIR}/soos-admin"
install_artifact soos-enroll 0755 "${TARGET_BIN_DIR}/soos-enroll"
install_artifact soos 0755 "${TARGET_BIN_DIR}/soos"
# Deprecated alias of the app (ADR 2026-12-18 "Two User-Facing Entry Points: `soos` and
# `soos-cli`"): soos-gui is a relative symbolic link to soos, replacing the soos-gui program of
# an older install. Only made next to an installed soos, so it never dangles.
if [[ -n "${ARTIFACT_PATHS[soos]:-}" ]]; then
    tracked_symlink soos "${TARGET_BIN_DIR}/soos-gui"
    success "Installed ${TARGET_BIN_DIR}/soos-gui -> soos (deprecated alias)"
fi
# The terminal entry point (GitHub #832 PR 2): forwards `soos-cli admin|enroll` to the sibling
# soos-admin and soos-enroll of this directory; never setuid.
if [[ -n "${ARTIFACT_PATHS[${CLI_ARTIFACT}]:-}" ]]; then
    tracked_install 0755 "${ARTIFACT_PATHS[${CLI_ARTIFACT}]}" "${TARGET_BIN_DIR}/${CLI_ARTIFACT}"
    success "Installed ${TARGET_BIN_DIR}/${CLI_ARTIFACT}"
fi
install_artifact libpam_soos.so 0644 "${TARGET_PAM_DIR}/pam_soos.so"

# 4b. Lock-screen adapters (GitHub #432, PR 6 of #352; Docs/LOCKSCREEN_WIDGET.md). Nothing
#     is enabled here: scripts/setup.sh opts the user in (GNOME) or prints the locker line.
for name in "${OPTIONAL_ARTIFACTS[@]}"; do
    if [[ -n "${ARTIFACT_PATHS[${name}]:-}" ]]; then
        tracked_install 0755 "${ARTIFACT_PATHS[${name}]}" "${TARGET_BIN_DIR}/${name}"
        success "Installed ${TARGET_BIN_DIR}/${name}"
    fi
done
# GNOME Shell system extension: copied verbatim, exactly its three files.
GNOME_EXTENSION_COMPLETE=true
for ext_file in "${GNOME_EXTENSION_FILES[@]}"; do
    [[ -f "${GNOME_EXTENSION_SRC}/${ext_file}" ]] || GNOME_EXTENSION_COMPLETE=false
done
if [[ "${GNOME_EXTENSION_COMPLETE}" = true ]]; then
    if [[ -L "${TARGET_GNOME_EXT_DIR}" ]]; then
        error "Refusing to install through the symbolic link ${TARGET_GNOME_EXT_DIR}"
        exit 1
    fi
    ensure_dir "$(dirname "${TARGET_GNOME_EXT_DIR}")" 0755
    ensure_dir "${TARGET_GNOME_EXT_DIR}" 0755 owned
    for ext_file in "${GNOME_EXTENSION_FILES[@]}"; do
        tracked_install 0644 "${GNOME_EXTENSION_SRC}/${ext_file}" "${TARGET_GNOME_EXT_DIR}/${ext_file}"
    done
    success "Installed the GNOME Shell lock-screen extension ${TARGET_GNOME_EXT_DIR}"
else
    info "GNOME Shell lock-screen extension not found in this checkout (${GNOME_EXTENSION_SRC}); skipped."
fi
# KDE Plasma 6 lock screen wallpaper (GitHub #352 item 5): copied verbatim, exactly its five
# files. Inert until the user picks "soos lock screen" as the lock screen wallpaper.
KDE_WALLPAPER_COMPLETE=true
for kde_file in "${KDE_WALLPAPER_FILES[@]}"; do
    [[ -f "${KDE_WALLPAPER_SRC}/${kde_file}" ]] || KDE_WALLPAPER_COMPLETE=false
done
if [[ "${KDE_WALLPAPER_COMPLETE}" = true ]]; then
    for kde_dir in "$(dirname "$(dirname "${TARGET_KDE_WALLPAPER_DIR}")")" "$(dirname "${TARGET_KDE_WALLPAPER_DIR}")" \
            "${TARGET_KDE_WALLPAPER_DIR}" "${TARGET_KDE_WALLPAPER_DIR}/contents" "${TARGET_KDE_WALLPAPER_DIR}/contents/ui"; do
        if [[ -L "${kde_dir}" ]]; then
            error "Refusing to install through the symbolic link ${kde_dir}"
            exit 1
        fi
    done
    ensure_dir "$(dirname "${TARGET_KDE_WALLPAPER_DIR}")" 0755
    ensure_dir "${TARGET_KDE_WALLPAPER_DIR}" 0755 owned
    ensure_dir "${TARGET_KDE_WALLPAPER_DIR}/contents" 0755 owned
    ensure_dir "${TARGET_KDE_WALLPAPER_DIR}/contents/ui" 0755 owned
    for kde_file in "${KDE_WALLPAPER_FILES[@]}"; do
        tracked_install 0644 "${KDE_WALLPAPER_SRC}/${kde_file}" "${TARGET_KDE_WALLPAPER_DIR}/${kde_file}"
    done
    success "Installed the KDE Plasma lock screen wallpaper ${TARGET_KDE_WALLPAPER_DIR}"
else
    info "KDE Plasma lock screen wallpaper not found in this checkout (${KDE_WALLPAPER_SRC}); skipped."
fi
# hyprlock snippet and its picture: reference material, appended by the user to hyprlock.conf.
if [[ -f "${HYPRLOCK_SNIPPET_SRC}" ]]; then
    if [[ -L "${TARGET_LOCKSCREEN_SHARE_DIR}" ]]; then
        error "Refusing to install through the symbolic link ${TARGET_LOCKSCREEN_SHARE_DIR}"
        exit 1
    fi
    ensure_dir "${TARGET_LOCKSCREEN_SHARE_DIR}" 0755
    tracked_install 0644 "${HYPRLOCK_SNIPPET_SRC}" "${TARGET_LOCKSCREEN_SHARE_DIR}/hyprlock-soos.conf"
    tracked_install 0644 "${HYPRLOCK_BANNER_SRC}" "${TARGET_LOCKSCREEN_SHARE_DIR}/soos-banner.png"
    success "Installed the hyprlock snippet ${TARGET_LOCKSCREEN_SHARE_DIR}/hyprlock-soos.conf"
fi
# quickshell lock-screen eyes (GitHub #840): LockEyesFeed.qml, LockEyesEyes.qml and core/*.mjs,
# 0644 files in 0755 directories. Off until the user writes lock-eyes.toml (the GUI switch).
if [[ -d "${LOCK_EYES_SRC}" ]]; then
    for lock_eyes_dir in "$(dirname "${TARGET_LOCK_EYES_DIR}")" "${TARGET_LOCK_EYES_DIR}" "${TARGET_LOCK_EYES_DIR}/core"; do
        if [[ -L "${lock_eyes_dir}" ]]; then
            error "Refusing to install through the symbolic link ${lock_eyes_dir}"
            exit 1
        fi
    done
    ensure_dir "${TARGET_LOCK_EYES_DIR}" 0755 owned
    ensure_dir "${TARGET_LOCK_EYES_DIR}/core" 0755 owned
    for lock_eyes_qml in LockEyesFeed.qml LockEyesEyes.qml; do
        tracked_install 0644 "${LOCK_EYES_SRC}/${lock_eyes_qml}" "${TARGET_LOCK_EYES_DIR}/${lock_eyes_qml}"
    done
    for lock_eyes_core in "${LOCK_EYES_SRC}"/core/*.mjs; do
        tracked_install 0644 "${lock_eyes_core}" "${TARGET_LOCK_EYES_DIR}/core/$(basename "${lock_eyes_core}")"
    done
    # Core files of versions before GitHub #1045; the same list as scripts/uninstall.sh.
    LOCK_EYES_RETIRED_FILES=(brain.mjs gesture.mjs giant.mjs mascot.mjs mascot_canvas.mjs mascot_eyes.mjs mascot_fast.mjs mascot_plan.mjs mascot_texture.mjs mascot_walker.mjs padlock.mjs pointer.mjs shape.mjs stage.mjs stagepaint.mjs swipe.mjs walker.mjs wall.mjs)
    for lock_eyes_core in "${LOCK_EYES_RETIRED_FILES[@]}"; do
        tracked_remove "${TARGET_LOCK_EYES_DIR}/core/${lock_eyes_core}"
    done
    success "Installed the quickshell lock-screen eyes ${TARGET_LOCK_EYES_DIR}"
fi
# The lock-screen designs (GitHub #1008): six 0644 files in one 0755 directory. The user's setting
# in ~/.config/soos/lock-screen.toml picks one of them.
if [[ -d "${LOCK_DESIGNS_SRC}" ]]; then
    for lock_designs_dir in "$(dirname "${TARGET_LOCK_DESIGNS_DIR}")" "${TARGET_LOCK_DESIGNS_DIR}"; do
        if [[ -L "${lock_designs_dir}" ]]; then
            error "Refusing to install through the symbolic link ${lock_designs_dir}"
            exit 1
        fi
    done
    ensure_dir "${TARGET_LOCK_DESIGNS_DIR}" 0755 owned
    for lock_designs_file in "${LOCK_DESIGNS_FILES[@]}"; do
        tracked_install 0644 "${LOCK_DESIGNS_SRC}/${lock_designs_file}" "${TARGET_LOCK_DESIGNS_DIR}/${lock_designs_file}"
    done
    success "Installed the lock-screen designs ${TARGET_LOCK_DESIGNS_DIR}"
fi

# 4c. Dedicated polkit actions org.soos.admin and org.soos.enroll (GitHub #758): the dialogs of
#     `pkexec soos-admin` / `pkexec soos-enroll` name soos instead of the generic
#     org.freedesktop.policykit.exec action. Only with the /usr prefix (see above).
if [[ "${PREFIX}" == "/usr" ]]; then
    if [[ ! -f "${POLKIT_POLICY_SRC}" ]]; then
        error "Missing ${POLKIT_POLICY_SRC}"
        exit 1
    fi
    for polkit_dir in "${DESTDIR}/usr/share/polkit-1" "${TARGET_POLKIT_ACTIONS_DIR}"; do
        if [[ -L "${polkit_dir}" ]]; then
            error "Refusing to install through the symbolic link ${polkit_dir}"
            exit 1
        fi
    done
    ensure_dir "${TARGET_POLKIT_ACTIONS_DIR}" 0755
    tracked_install 0644 "${POLKIT_POLICY_SRC}" "${TARGET_POLKIT_ACTIONS_DIR}/org.soos.policy"
    success "Installed the polkit actions ${TARGET_POLKIT_ACTIONS_DIR}/org.soos.policy"
else
    info "org.soos.policy not installed: the prefix ${PREFIX} is not /usr, so soos-gui keeps the generic pkexec dialog."
fi

# 4d. Desktop entry, AppStream metainfo and icon of soos-gui (GitHub #361): app launchers and
#     software centres list soos-gui from them. Never written through a symbolic link.
for desktop_item in "${DESKTOP_METADATA[@]}"; do
    desktop_name="${desktop_item%%:*}"
    desktop_src="${DESKTOP_METADATA_SRC_DIR}/${desktop_name}"
    if [[ ! -f "${desktop_src}" ]]; then
        error "Missing ${desktop_src}"
        exit 1
    fi
    desktop_dir="${TARGET_SHARE_DIR}"
    IFS=/ read -r -a desktop_parts <<< "${desktop_item#*:}"
    for desktop_part in "${desktop_parts[@]}"; do
        desktop_dir="${desktop_dir}/${desktop_part}"
        if [[ -L "${desktop_dir}" ]]; then
            error "Refusing to install through the symbolic link ${desktop_dir}"
            exit 1
        fi
    done
    ensure_dir "${desktop_dir}" 0755
    tracked_install 0644 "${desktop_src}" "${desktop_dir}/${desktop_name}"
done
success "Installed the soos-gui desktop entry, AppStream metainfo and icon under ${TARGET_SHARE_DIR}"

# 5. Install Systemd Service Unit (enabled only at the very end, step 8)
SERVICE_SRC="${WORKSPACE_ROOT}/packaging/soos-daemon.service"
if [[ -f "${SERVICE_SRC}" ]]; then
    tracked_install 0644 "${SERVICE_SRC}" "${TARGET_SYSTEMD_DIR}/soos-daemon.service"
    UNIT_INSTALLED=true
    success "Installed ${TARGET_SYSTEMD_DIR}/soos-daemon.service"
fi

# 5b. Push sender system service (ADR 2026-10-23): the binary and its two template units,
#     never enabled here (setup.sh or the administrator enables soos-push-sender@<uid>.socket).
if [[ -n "${ARTIFACT_PATHS[${PUSH_SENDER_ARTIFACT}]:-}" ]]; then
    tracked_install 0755 "${ARTIFACT_PATHS[${PUSH_SENDER_ARTIFACT}]}" "${TARGET_LIBEXEC_DIR}/soos-push-sender"
    success "Installed ${TARGET_LIBEXEC_DIR}/soos-push-sender"
    for unit in "${PUSH_SENDER_UNITS[@]}"; do
        tracked_install 0644 "${WORKSPACE_ROOT}/packaging/${unit}" "${TARGET_SYSTEMD_DIR}/${unit}"
        success "Installed ${TARGET_SYSTEMD_DIR}/${unit}"
    done
    PUSH_SENDER_DROP_IN_DIR="${TARGET_SYSTEMD_DIR}/${PUSH_SENDER_DROP_IN_NAME}"
    if [[ -L "${PUSH_SENDER_DROP_IN_DIR}" || -L "${PUSH_SENDER_DROP_IN_DIR}/prefix.conf" ]]; then
        error "Refusing to write the push sender drop-in through the symbolic link ${PUSH_SENDER_DROP_IN_DIR}"
        exit 1
    fi
    # First line of an existing drop-in (install.sh's marker check). Step 5b runs at the top
    # level of the script, not in a function, so the variable is initialised, not `local`.
    drop_in_first=""
    if [[ "${PREFIX}" != "/usr" ]]; then
        ensure_dir "${PUSH_SENDER_DROP_IN_DIR}" 0755
        PUSH_SENDER_DROP_IN_SRC="${BACKUP_DIR}/push-sender-prefix.conf"
        printf '%s\n' \
            "# Written by scripts/install.sh for --prefix ${PREFIX} (ADR 2026-10-23 \"Push Sender as a Sandboxed System Service\")." \
            "# The shipped unit runs /usr/libexec/soos/soos-push-sender; this install put it under ${PREFIX}." \
            "# Removed by scripts/uninstall.sh and by a package removal." \
            "[Service]" \
            "ExecStart=" \
            "ExecStart=${PREFIX}/libexec/soos/soos-push-sender --system-instance %i" \
            > "${PUSH_SENDER_DROP_IN_SRC}"
        tracked_install 0644 "${PUSH_SENDER_DROP_IN_SRC}" "${PUSH_SENDER_DROP_IN_DIR}/prefix.conf"
        success "Installed ${PUSH_SENDER_DROP_IN_DIR}/prefix.conf (ExecStart=${PREFIX}/libexec/soos/soos-push-sender)"
    elif [[ -f "${PUSH_SENDER_DROP_IN_DIR}/prefix.conf" && ! -L "${PUSH_SENDER_DROP_IN_DIR}/prefix.conf" ]] \
            && IFS= read -r drop_in_first < "${PUSH_SENDER_DROP_IN_DIR}/prefix.conf" \
            && [[ "${drop_in_first}" == "# Written by scripts/install.sh for --prefix "* ]]; then
        # A stale drop-in of an earlier --prefix install, recognised by the marker on its first
        # line (like setup.sh; the package hooks): journaled removal (restored on rollback).
        PUSH_SENDER_DROP_IN_BACKUP="${BACKUP_DIR}/${#JOURNAL_BACKUP_ORIG[@]}"
        cp -a -- "${PUSH_SENDER_DROP_IN_DIR}/prefix.conf" "${PUSH_SENDER_DROP_IN_BACKUP}"
        JOURNAL_BACKUP_ORIG+=("${PUSH_SENDER_DROP_IN_DIR}/prefix.conf")
        JOURNAL_BACKUP_COPY+=("${PUSH_SENDER_DROP_IN_BACKUP}")
        rm -f -- "${PUSH_SENDER_DROP_IN_DIR}/prefix.conf"
        success "Removed the stale push sender drop-in ${PUSH_SENDER_DROP_IN_DIR}/prefix.conf"
    elif [[ -e "${PUSH_SENDER_DROP_IN_DIR}/prefix.conf" ]]; then
        # Without install.sh's marker on its first line, the file is the administrator's own.
        warn "Keeping ${PUSH_SENDER_DROP_IN_DIR}/prefix.conf: it was not written by scripts/install.sh"
    fi
fi

# 5c. Intruder alarm lights (GitHub #743 part 3): the binary and the user unit, installed
#     disabled (QL2). ExecStart= names the installed binary.
if [[ -n "${ARTIFACT_PATHS[${LIGHTS_ARTIFACT}]:-}" ]]; then
    tracked_install 0755 "${ARTIFACT_PATHS[${LIGHTS_ARTIFACT}]}" "${TARGET_BIN_DIR}/${LIGHTS_ARTIFACT}"
    success "Installed ${TARGET_BIN_DIR}/${LIGHTS_ARTIFACT}"
    if [[ -L "${TARGET_USER_UNIT_DIR}" || -L "${TARGET_USER_UNIT_DIR}/${LIGHTS_UNIT}" ]]; then
        error "Refusing to install the lights unit through the symbolic link ${TARGET_USER_UNIT_DIR}"
        exit 1
    fi
    ensure_dir "${TARGET_USER_UNIT_DIR}" 0755
    LIGHTS_UNIT_SRC="${BACKUP_DIR}/${LIGHTS_UNIT}"
    sed -e "s|^ExecStart=.*\$|ExecStart=${PREFIX}/bin/${LIGHTS_ARTIFACT}|" \
        "${WORKSPACE_ROOT}/packaging/${LIGHTS_UNIT}" > "${LIGHTS_UNIT_SRC}"
    tracked_install 0644 "${LIGHTS_UNIT_SRC}" "${TARGET_USER_UNIT_DIR}/${LIGHTS_UNIT}"
    success "Installed ${TARGET_USER_UNIT_DIR}/${LIGHTS_UNIT} (disabled; opt in with systemctl --user)"
    if [[ "${PREFIX}" != "/usr" && "${PREFIX}" != "/usr/local" ]]; then
        warn "--prefix ${PREFIX}: the user manager does not search ${PREFIX}/lib/systemd/user; link the lights unit into ~/.config/systemd/user to use it."
    fi
fi

# 5d. Experimental ultrasonic sonar helper (GitHub #819 PR 2): the binary and the user unit,
#     installed disabled and off by default; no script turns it on. ExecStart= names the
#     installed binary and keeps its arguments.
if [[ -n "${ARTIFACT_PATHS[${SONAR_ARTIFACT}]:-}" ]]; then
    tracked_install 0755 "${ARTIFACT_PATHS[${SONAR_ARTIFACT}]}" "${TARGET_BIN_DIR}/${SONAR_ARTIFACT}"
    success "Installed ${TARGET_BIN_DIR}/${SONAR_ARTIFACT}"
    if [[ -L "${TARGET_USER_UNIT_DIR}" || -L "${TARGET_USER_UNIT_DIR}/${SONAR_UNIT}" ]]; then
        error "Refusing to install the sonar unit through the symbolic link ${TARGET_USER_UNIT_DIR}"
        exit 1
    fi
    ensure_dir "${TARGET_USER_UNIT_DIR}" 0755
    SONAR_UNIT_SRC="${BACKUP_DIR}/${SONAR_UNIT}"
    sed -e "s|^ExecStart=/usr/bin/${SONAR_ARTIFACT} |ExecStart=${PREFIX}/bin/${SONAR_ARTIFACT} |" \
        "${WORKSPACE_ROOT}/packaging/${SONAR_UNIT}" > "${SONAR_UNIT_SRC}"
    tracked_install 0644 "${SONAR_UNIT_SRC}" "${TARGET_USER_UNIT_DIR}/${SONAR_UNIT}"
    success "Installed ${TARGET_USER_UNIT_DIR}/${SONAR_UNIT} (experimental, disabled; opt in with systemctl --user)"
    if [[ "${PREFIX}" != "/usr" && "${PREFIX}" != "/usr/local" ]]; then
        warn "--prefix ${PREFIX}: the user manager does not search ${PREFIX}/lib/systemd/user; link the sonar unit into ~/.config/systemd/user to use it."
    fi
fi

# 6a. Record the pre-install PAM state (GitHub #166): scripts/uninstall.sh
#     verifies its rollback against this snapshot. Live installs only; an
#     existing snapshot is never overwritten (it holds the pristine state).
if [[ -z "${DESTDIR}" && -f "${WORKSPACE_ROOT}/scripts/pam_snapshot.sh" ]]; then
    # Journal the snapshot BEFORE invoking the helper when none pre-existed, so that
    # a helper failing part-way is discarded by the rollback too (a pre-existing
    # snapshot is never journaled, hence never discarded).
    if [[ ! -f "${LOCALSTATEDIR}/lib/soos/state/pam-backup/SHA256SUMS" ]]; then
        PAM_SNAPSHOT_CREATED=true
    fi
    bash "${WORKSPACE_ROOT}/scripts/pam_snapshot.sh" snapshot \
        --sysconfdir "${SYSCONFDIR}" --localstatedir "${LOCALSTATEDIR}"
fi

# 6. Install the PAM Config Template of the selected distribution only
#    (GitHub #209): a Debian package never ships the authselect profile, and no
#    file is ever placed in /etc/pam.d (every file there is a PAM service).
info "Installing distribution PAM configuration templates (selected family: ${PAM_FAMILY})..."
PAM_PKG_DIR="${WORKSPACE_ROOT}/packaging/pam"

# Debian pam-auth-update profiles
if [[ "${PAM_FAMILY}" == "debian" && -f "${PAM_PKG_DIR}/debian/soos" ]]; then
    DEBIAN_PAM_DIR="${DESTDIR}/usr/share/pam-configs"
    ensure_dir "${DEBIAN_PAM_DIR}" 0755
    tracked_install 0644 "${PAM_PKG_DIR}/debian/soos" "${DEBIAN_PAM_DIR}/soos"
    tracked_install 0644 "${PAM_PKG_DIR}/debian/soos-notify" "${DEBIAN_PAM_DIR}/soos-notify"
    success "Installed Debian pam-auth-update profiles."
fi

# Fedora authselect profile
if [[ "${PAM_FAMILY}" == "fedora" && -d "${PAM_PKG_DIR}/fedora/soos" ]]; then
    FEDORA_AUTH_DIR="${DESTDIR}${SYSCONFDIR}/authselect/custom/soos"
    ensure_dir "${FEDORA_AUTH_DIR}" 0755
    for profile_file in "${PAM_PKG_DIR}/fedora/soos/"*; do
        [[ -f "${profile_file}" ]] || continue
        tracked_install 0644 "${profile_file}" "${FEDORA_AUTH_DIR}/$(basename "${profile_file}")"
    done
    success "Installed Fedora custom authselect profile template."

    # Record the currently selected authselect profile (id + features) so that
    # scripts/uninstall.sh can restore it once custom/soos has been activated.
    # The profile is never activated automatically (GitHub #145).
    if [[ "${LIVE_INSTALL}" = true ]] && command -v authselect >/dev/null 2>&1; then
        AUTHSELECT_CURRENT="$(authselect current --raw 2>/dev/null || true)"
        AUTHSELECT_PREVIOUS_FILE="${SYSCONFDIR}/soos/authselect.previous"
        if [[ -n "${AUTHSELECT_CURRENT}" && "${AUTHSELECT_CURRENT}" != custom/soos* ]]; then
            ensure_dir "${SYSCONFDIR}/soos" 0755
            AUTHSELECT_RECORD="${BACKUP_DIR}/authselect.previous.new"
            printf '%s\n' "${AUTHSELECT_CURRENT}" > "${AUTHSELECT_RECORD}"
            tracked_install 0644 "${AUTHSELECT_RECORD}" "${AUTHSELECT_PREVIOUS_FILE}"
            success "Recorded current authselect profile for rollback: ${AUTHSELECT_CURRENT}"
        fi
        authselect_activation_hint "${AUTHSELECT_CURRENT}"
    fi
fi

# Arch snippet: reference material under /usr/share/soos/pam, integrated by
# hand into /etc/pam.d/system-auth (never a file of its own in /etc/pam.d).
if [[ "${PAM_FAMILY}" == "arch" && -f "${PAM_PKG_DIR}/arch/system-auth.snippet" ]]; then
    ARCH_SNIPPET_DIR="${DESTDIR}${PREFIX}/share/soos/pam"
    ensure_dir "${ARCH_SNIPPET_DIR}" 0755
    tracked_install 0644 "${PAM_PKG_DIR}/arch/system-auth.snippet" "${ARCH_SNIPPET_DIR}/system-auth.snippet"
    success "Installed Arch Linux PAM snippet: ${PREFIX}/share/soos/pam/system-auth.snippet"
fi

# 7. Download and Verify Neural Models (BEFORE the unit is enabled)
if [[ "${SKIP_MODELS}" = false ]]; then
    info "Deploying and verifying machine learning models..."
    MODELS_DIR="${TARGET_STATE_DIR}/models"
    MODELS_BEFORE="$(find "${MODELS_DIR}" -mindepth 1 -maxdepth 1 -type f 2>/dev/null || true)"
    MODELS_RC=0
    bash "${WORKSPACE_ROOT}/scripts/download_models.sh" \
        --target-dir "${MODELS_DIR}" \
        --manifest "${MANIFEST_PATH}" || MODELS_RC=$?
    journal_new_files "${MODELS_DIR}" "${MODELS_BEFORE}"
    if [[ "${MODELS_RC}" -ne 0 ]]; then
        error "Model deployment or SHA-256 verification failed (exit ${MODELS_RC}); the unit is NOT enabled."
        exit 60
    fi
fi

# 8. Enable the Systemd Unit (live install only, last mutating step)
if [[ "${UNIT_INSTALLED}" = true && "${SKIP_SYSTEMD}" = false && "${LIVE_INSTALL}" = true && -d "/run/systemd/system" ]] \
        && command -v systemctl >/dev/null 2>&1; then
    # Upgrade over an existing install (GitHub #327): record the unit state first.
    if systemctl is-enabled --quiet soos-daemon.service 2>/dev/null; then
        UNIT_WAS_ENABLED=true
    fi
    if systemctl is-active --quiet soos-daemon.service 2>/dev/null; then
        UNIT_WAS_ACTIVE=true
    fi
    info "Reloading systemd manager configuration..."
    systemctl daemon-reload
    UNIT_ENABLED=true
    systemctl enable soos-daemon.service
    success "Enabled soos-daemon.service in systemd."
fi

COMMITTED=true

# 8b. Restart the running push sender instances on the new binary and units (GitHub #606),
#     on every live install like soos-daemon (step 9). Runs after the daemon-reload of step 8
#     (UNIT_ENABLED) so the new unit sandbox applies, and before the readiness wait of step 9,
#     which may exit 70.
if [[ -n "${ARTIFACT_PATHS[${PUSH_SENDER_ARTIFACT}]:-}" && "${LIVE_INSTALL}" = true && "${SKIP_SYSTEMD}" = false \
        && "${UNIT_ENABLED}" = true && -d "/run/systemd/system" ]] && command -v systemctl >/dev/null 2>&1; then
    restart_running_senders
fi

# 9. Optional start and bounded readiness wait (GitHub #211). The install itself
#    is committed: a daemon that does not become ready is reported, not rolled back.
#    A daemon that was already running is restarted on the new binaries, with or
#    without --start (GitHub #327): `systemctl start` is a no-op on an active unit,
#    which would leave the replaced binary running.
if [[ "${START_UNIT}" = true || ( "${UNIT_WAS_ACTIVE}" = true && "${UNIT_ENABLED}" = true ) ]]; then
    if [[ "${UNIT_ENABLED}" != true ]]; then
        error "--start: the unit was not enabled (systemd not running?); start it manually."
        exit 70
    fi
    if [[ "${UNIT_WAS_ACTIVE}" = true ]]; then
        info "Restarting the running soos-daemon.service on the new binaries..."
        if ! systemctl restart soos-daemon.service; then
            error "systemctl restart soos-daemon.service failed; see: journalctl -u soos-daemon.service"
            exit 70
        fi
    else
        info "Starting soos-daemon.service..."
        if ! systemctl start soos-daemon.service; then
            error "systemctl start soos-daemon.service failed; see: journalctl -u soos-daemon.service"
            exit 70
        fi
    fi
    if ! bash "${WORKSPACE_ROOT}/scripts/wait_daemon_ready.sh" \
            --socket "${RUNSTATEDIR}/soos/daemon.sock" \
            --manifest "${LOCALSTATEDIR}/lib/soos/models/manifest.toml" \
            --admin "${PREFIX}/bin/soos-admin" --optional-camera /dev; then
        error "soos was installed, but the daemon is not ready (see above)."
        exit 70
    fi
    success "soos-daemon is running and answering on ${RUNSTATEDIR}/soos/daemon.sock."
fi

# 10. Informational camera report (GitHub #287): which V4L2 node soos-daemon would
#     open with the installed daemon.toml, and why. Metadata only, live installs
#     only, bounded, and never fatal: the install is already committed.
if [[ "${LIVE_INSTALL}" = true && -x "${TARGET_BIN_DIR}/soos-admin" ]]; then
    info "Camera selection (informational, metadata only):"
    bash "${WORKSPACE_ROOT}/scripts/camera_report.sh" \
        --admin "${TARGET_BIN_DIR}/soos-admin" \
        --config "${SYSCONFDIR}/soos/daemon.toml" \
        || warn "Camera report unavailable; run: sudo soos-admin camera list"
fi

echo ""
if [[ ${#MISSING_ARTIFACTS[@]} -gt 0 ]]; then
    warn "==================================================================="
    warn "  soos installation INCOMPLETE (--allow-missing): not installed:"
    warn "    ${MISSING_ARTIFACTS[*]}"
    warn "==================================================================="
    exit 0
fi
success "==================================================================="
success "  soos installation and provisioning completed successfully!      "
success "==================================================================="
info "Next steps:"
info "  1. Add authorized users:  sudo soos-admin add-user <username>"
info "  2. Enroll a face:         sudo soos-enroll enroll --username <username>"
info "  3. Start the daemon:      sudo systemctl start soos-daemon"
info "     then wait for it:      sudo scripts/wait_daemon_ready.sh"
info "  4. Check the daemon:      soos-admin status && soos-admin test-pam"
info "  5. Activate PAM (explicit, per distribution): see Docs/DISTRIBUTION_DEPLOYMENT.md"
info "  6. Lock screen (optional): scripts/setup.sh opts you in, or see Docs/LOCKSCREEN_WIDGET.md"
info "  7. Open the app:          soos (listed as soos in the applications menu)"
info "  8. In a terminal:         soos-cli (a menu; soos-cli admin|enroll ... = soos-admin|soos-enroll ...)"
exit 0

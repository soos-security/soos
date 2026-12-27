#!/usr/bin/env bash
# =============================================================================
# scripts/install_remote.sh — per-user installation of the soos remote companion
# =============================================================================
# Installs `soos-remote` (GitHub #339) for the current user only: the binary under
# ~/.local/bin, the user unit under the systemd user directory and a configuration
# template (only when absent) that refuses to start until the owner fills in the
# Tailscale login. Never runs as root, never escalates privileges, never enables the
# unit and never touches the Tailscale configuration: those steps are printed for the
# owner to run.
#
# The Web Push sender runs only as the system service soos-push-sender@<uid>.socket installed by
# scripts/install.sh and enabled by scripts/setup.sh (ADR 2026-10-23 "Push Sender as a Sandboxed
# System Service"). The legacy user unit soos-push-sender.service is retired (GitHub #752, ADR
# 2026-12-11 "Retirement of the Legacy Push Sender User Unit"): a user manager cannot apply its
# egress IP filter, and it exits 226/NAMESPACE on Ubuntu 23.10 and later. An install or update
# disables, stops and removes an earlier install of it (unit, enablement link, binary).
#
#   scripts/install_remote.sh              install or update (running units are restarted)
#   scripts/install_remote.sh --uninstall  stop the unit, remove binary and unit (and any legacy
#                                          push sender leftover), keep config
#   scripts/install_remote.sh --uninstall --purge
#                                          the same, then delete the companion stores in
#                                          ~/.config/soos (remote.toml and its backups, the
#                                          passkey, push and history stores; GitHub #557)
#
# An update restarts soos-remote.service when it is running (`try-restart`, a no-op for a stopped
# unit, never an enable) so a fix reaches the Internet-facing process (GitHub #599). The
# Tailscale Serve/Funnel teardown after --uninstall is printed for the owner, never run.
#
# The unit runs the binary and the configuration this script resolved, not the ones the user
# manager's own XDG_CONFIG_HOME/HOME would name (GitHub #533, ADR 2026-12-11 "Remote Companion
# Configuration Path Pinned in the User Unit"): an install writes the drop-in
# soos-remote.service.d/soos-config-path.conf next to the unit, which resets ExecStart and runs
# <binary> --config <remote.toml> with absolute paths; the packaged unit stays intact. A path
# with a character systemd would interpret in ExecStart= is refused before anything is built.
# =============================================================================

set -euo pipefail

if [[ "${EUID}" -eq 0 ]]; then
    echo "install_remote.sh: refusing to run as root; run it as the session owner" >&2
    exit 1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
BIN_DIR="${HOME}/.local/bin"
BIN_PATH="${BIN_DIR}/soos-remote"
UNIT_SRC="${REPO_ROOT}/packaging/soos-remote.service"
UNIT_PATH="${CONFIG_HOME}/systemd/user/soos-remote.service"
DROPIN_DIR="${UNIT_PATH}.d"
DROPIN_PATH="${DROPIN_DIR}/soos-config-path.conf"
# Leftovers of the retired legacy push sender user unit (GitHub #752): removed, never installed.
LEGACY_SENDER_BIN_PATH="${BIN_DIR}/soos-push-sender"
LEGACY_SENDER_UNIT_PATH="${CONFIG_HOME}/systemd/user/soos-push-sender.service"
LEGACY_SENDER_LINK_PATH="${CONFIG_HOME}/systemd/user/default.target.wants/soos-push-sender.service"
CONFIG_DIR="${CONFIG_HOME}/soos"
CONFIG_PATH="${CONFIG_HOME}/soos/remote.toml"
RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
SOCKET_PATH="${RUNTIME_DIR}/soos-remote/remote.sock"
# The cargo target directory cargo really builds into: CARGO_TARGET_DIR when set (a
# relative value is relative to the checkout, where cargo runs), else <checkout>/target.
TARGET_DIR="${CARGO_TARGET_DIR:-${REPO_ROOT}/target}"
[[ "${TARGET_DIR}" == /* ]] || TARGET_DIR="${REPO_ROOT}/${TARGET_DIR}"

usage() {
    echo "usage: scripts/install_remote.sh [--uninstall [--purge]]"
}

# True when $1 is an absolute path systemd reads verbatim in ExecStart=: letters, digits and
# . _ / @ + - only (no space, quote, backslash, % specifier or $ variable).
pinnable_path() {
    [[ "$1" =~ ^/[A-Za-z0-9._/@+-]+$ ]]
}

# The drop-in that pins the binary and the configuration (GitHub #533). scripts/setup.sh
# renders the same bytes and refuses to start the unit when the installed drop-in differs.
render_dropin() {
    printf '# Managed by scripts/install_remote.sh and scripts/setup.sh (GitHub #533): pins the binary and\n'
    printf '# the configuration this unit runs to the paths the installer resolved and setup validated.\n'
    printf '[Service]\n'
    printf 'ExecStart=\n'
    printf 'ExecStart=%s --config %s\n' "${BIN_PATH}" "${CONFIG_PATH}"
}

# Writes the drop-in (mode 0644) through a temporary file and a rename, never through a link.
install_dropin() {
    if [[ -L "${DROPIN_DIR}" || -L "${DROPIN_PATH}" ]]; then
        echo "install_remote.sh: ${DROPIN_PATH} or its directory is a symbolic link; refusing to write through it" >&2
        exit 1
    fi
    mkdir -p "${DROPIN_DIR}"
    local tmp="${DROPIN_PATH}.tmp.$$"
    rm -f "${tmp}"
    render_dropin > "${tmp}"
    chmod 0644 "${tmp}"
    mv -f "${tmp}" "${DROPIN_PATH}"
}

# Deletes the companion stores in ${CONFIG_DIR} (GitHub #557): remote.toml, its remote.toml.bak-*
# backups and every remote-*.json* store (passkeys, push keys with the VAPID private key,
# alert and network histories, temporary files). Only regular files and symbolic links
# directly in that directory are removed; a link is removed itself, its target never followed.
# A store moved elsewhere by credentials_path (or another path setting) is not removed.
purge_stores() {
    if [[ -L "${CONFIG_DIR}" ]]; then
        echo "install_remote.sh: ${CONFIG_DIR} is a symbolic link; refusing to purge through it" >&2
        exit 1
    fi
    if [[ ! -d "${CONFIG_DIR}" ]]; then
        echo "No companion store to purge in ${CONFIG_DIR}."
        return 0
    fi
    find "${CONFIG_DIR}" -mindepth 1 -maxdepth 1 \( -type f -o -type l \) \
        \( -name 'remote.toml' -o -name 'remote.toml.bak-*' -o -name 'remote-*.json*' \) \
        -print -delete
    echo "Purged the companion stores in ${CONFIG_DIR}: every registered passkey is revoked."
    echo "A store moved elsewhere with credentials_path (or another path setting) was not removed."
}

# Retires an earlier install of the legacy push sender user unit (GitHub #752): disables and
# stops it, then removes the unit, its enablement link (left behind when the user manager
# could not be reached) and the binary. A no-op, without any systemctl call, when none of
# them exists. Best effort: a systemctl failure never fails the caller.
retire_legacy_sender() {
    if [[ ! -e "${LEGACY_SENDER_UNIT_PATH}" && ! -L "${LEGACY_SENDER_UNIT_PATH}" \
            && ! -e "${LEGACY_SENDER_LINK_PATH}" && ! -L "${LEGACY_SENDER_LINK_PATH}" \
            && ! -e "${LEGACY_SENDER_BIN_PATH}" && ! -L "${LEGACY_SENDER_BIN_PATH}" ]]; then
        return 0
    fi
    systemctl --user disable --now soos-push-sender.service 2>/dev/null || true
    rm -f "${LEGACY_SENDER_UNIT_PATH}" "${LEGACY_SENDER_LINK_PATH}" "${LEGACY_SENDER_BIN_PATH}"
    echo "Retired the legacy push sender user unit soos-push-sender.service (GitHub #752): removed"
    echo "  ${LEGACY_SENDER_UNIT_PATH} and ${LEGACY_SENDER_BIN_PATH}. Push notifications use the"
    echo "  system service soos-push-sender@$(id -u).socket (Docs/REMOTE_COMPANION.md section 2d)."
}

uninstall() {
    echo "Stopping and disabling the user unit (if present)..."
    systemctl --user stop soos-remote.service 2>/dev/null || true
    systemctl --user disable soos-remote.service 2>/dev/null || true
    rm -f "${UNIT_PATH}" "${BIN_PATH}" "${DROPIN_PATH}"
    rmdir "${DROPIN_DIR}" 2>/dev/null || true
    # A disable that could not reach the user manager leaves the enablement link behind.
    rm -f "${CONFIG_HOME}/systemd/user/default.target.wants/soos-remote.service"
    retire_legacy_sender
    systemctl --user daemon-reload 2>/dev/null || true
    echo "Removed ${BIN_PATH}, ${UNIT_PATH} and its drop-in ${DROPIN_PATH}."
    if [[ "${1:-}" = purge ]]; then
        purge_stores
    else
        echo "The configuration ${CONFIG_PATH} and the stores next to it were kept:"
        echo "  remote.toml (and remote.toml.bak-*), remote-passkeys.json, remote-push.json and the alert"
        echo "  and network histories in ${CONFIG_DIR}. Delete them (or run --uninstall --purge) to"
        echo "  revoke every registered passkey; a store moved with credentials_path is elsewhere."
    fi
    echo
    echo "Tailscale still publishes the socket path until you stop it (run it yourself):"
    echo "  tailscale serve reset            (removes every Serve/Funnel handler of this node)"
    echo "  tailscale funnel --https=443 off (or only the Internet exposure on port 443)"
}

install_companion() {
    local path
    for path in "${BIN_PATH}" "${CONFIG_PATH}"; do
        if ! pinnable_path "${path}"; then
            echo "install_remote.sh: ${path} cannot be pinned in the user unit: use a HOME and XDG_CONFIG_HOME made of letters, digits and . _ / @ + - only (GitHub #533)" >&2
            exit 1
        fi
    done

    echo "Building soos-remote (release, locked)..."
    (cd "${REPO_ROOT}" && cargo build --release --locked -p soos-remote)

    echo "Installing the binary to ${BIN_DIR}..."
    install -Dm755 "${TARGET_DIR}/release/soos-remote" "${BIN_PATH}"

    echo "Installing the user unit to ${CONFIG_HOME}/systemd/user/..."
    install -Dm644 "${UNIT_SRC}" "${UNIT_PATH}"
    echo "Pinning the unit to ${CONFIG_PATH} (${DROPIN_PATH})..."
    install_dropin
    retire_legacy_sender

    if [[ -L "${CONFIG_PATH}" ]]; then
        echo "install_remote.sh: ${CONFIG_PATH} is a symbolic link; refusing to write through it" >&2
        exit 1
    elif [[ ! -e "${CONFIG_PATH}" ]]; then
        echo "Writing the configuration template to ${CONFIG_PATH} (mode 0600)..."
        umask 077
        mkdir -p "${CONFIG_DIR}"
        (set -C; cat > "${CONFIG_PATH}") <<'TEMPLATE'
# soos-remote configuration (GitHub #339). English only.
#
# Tailscale logins allowed to use the page (1..=8). The value is the Tailscale-User-Login
# header set by the Tailscale Serve proxy, usually the account e-mail. The service refuses to
# start while this list is empty.
allowed_logins = []

# Optional: DNS names accepted in the Host header (0..=4). When absent, only rp_id is
# accepted once rp_id is set, else any syntactically valid *.ts.net name; an explicit empty
# list accepts any *.ts.net name.
# allowed_hosts = ["mypc.tail1234.ts.net"]

# Optional: logind polling interval while a stream is open, in ms (250..=10000).
# poll_interval_ms = 1000

# Optional: Unix socket path (default: $XDG_RUNTIME_DIR/soos-remote/remote.sock).
# socket_path = "/run/user/1000/soos-remote/remote.sock"

# Passkeys (Face ID, fingerprint or screen lock) and internet access through Tailscale Funnel
# (Docs/REMOTE_COMPANION.md section 2b). rp_id is the full node name; without it every
# remote unlock is refused.
# rp_id = "mypc.tail1234.ts.net"
# Accept requests from tailscale funnel (port 443 only; requires rp_id).
# allow_funnel = false
# Passkey store (default: remote-passkeys.json next to this file).
# credentials_path = "/srv/soos/remote-passkeys.json"

# Optional: remote unlock, always with a fresh passkey assertion (section 2a).
# allow_unlock = false

# Optional: failed-password alerts from the system journal (section 2c). Counts and classes
# only, never the typed password.
# password_alerts = false

# Optional: Web Push notifications of those alerts to the phone web app (section 2d; Android: section 2h).
# Requires password_alerts = true and rp_id, and the soos-push-sender system service.
# push_notifications = false
# Contact of the VAPID key (default: https://<rp_id>); a mailto: address also works.
# vapid_subject = "mailto:you@example.com"
# What the phone lock screen shows: "detailed" (source, account, count) or "generic".
# push_previews = "detailed"

# Optional: live camera view on the phone (section 2f). Needs rp_id, a fresh passkey check per view,
# and, on the PC, the [preview] section of the daemon configuration must allow your uid and
# the remote view (an administrator change, printed by the installer). No recording.
# camera_view = false
# Also over Tailscale Funnel (requires camera_view and allow_funnel).
# camera_view_funnel = false
# Longest view in seconds (10..=300).
# camera_max_view_s = 120
# Frames per second (1..=10).
# camera_fps = 5
# Output width: 640 (source size) or 320 (half).
# camera_width = 640
# JPEG quality (50..=85).
# camera_quality = 70
# Battery level of the PC on the page (section 2g): level, charge state and mains only.
# battery_status = true

# Optional: offline history and a back-online notification on the phone after the PC was
# offline (section 2j). Reason and times only, never a network name or address.
# Requires push_notifications = true (the service refuses to start otherwise).
# offline_alerts = false

# Optional: when the PC was locked and unlocked, and how, for a signed-in phone (section 2s). Kept in
# memory only, 24 hours at most. Needs rp_id. Remove the line before going back to an older version.
# unlock_history = false

# Optional: ring the PC from the phone at the chosen volume (section 2m). Needs rp_id and a fresh passkey check per ring.
# ring = false

# Optional: the intruder alarm (section 2n). Once armed from soos-gui, the PC rings at full volume
# after intruder_alarm_threshold (1 to 10, default 3) wrong passwords on the lock screen.
# Requires password_alerts = true and ring = true (the service refuses to start otherwise).
# intruder_alarm = false
# intruder_alarm_threshold = 3
TEMPLATE
        chmod 0600 "${CONFIG_PATH}"
    else
        echo "Keeping the existing configuration ${CONFIG_PATH}."
    fi

    echo "Reloading the user manager..."
    systemctl --user daemon-reload
    # An update must reach the running processes (GitHub #599): try-restart is a no-op for a
    # stopped unit and never enables one.
    echo "Restarting soos-remote.service if it is running (a stopped unit stays stopped)..."
    if ! systemctl --user try-restart soos-remote.service; then
        echo "WARNING: could not restart the running unit; run: systemctl --user restart soos-remote" >&2
    fi

    echo
    echo "Next steps (run them yourself, no root needed):"
    echo "  1. Put your Tailscale login in ${CONFIG_PATH}: allowed_logins = [\"you@example.com\"]"
    echo "  2. Start the service: systemctl --user enable --now soos-remote"
    echo "  3. Publish the socket on your tailnet."
    echo "     Requires Tailscale 1.102.4 or later on this PC (check the Daemon line of: tailscale version --daemon);"
    echo "     older releases were not verified to strip forged identity headers."
    echo "     tailscale serve --bg unix:${SOCKET_PATH}"
    echo "  4. Open https://<this-pc>.<tailnet>.ts.net on the phone and add it to the home screen."
    echo "  5. Optional passkeys and internet access (Docs/REMOTE_COMPANION.md section 2b):"
    echo "     set rp_id = \"<this-pc>.<tailnet>.ts.net\" in ${CONFIG_PATH}, restart the service,"
    echo "     run soos-remote enroll-code and register the phone's passkey over the tailnet,"
    echo "     then optionally set allow_funnel = true, restart, check what this node already serves"
    echo "     with: tailscale serve status"
    echo "     (Funnel publishes every handler on port 443 of this node, not only the companion, and"
    echo "     replaces the one at /: move any other port-443 handler to another port first),"
    echo "     and publish on port 443 with:"
    echo "     tailscale funnel --bg unix:${SOCKET_PATH}"
    echo "  6. Optional push notifications on the phone (Docs/REMOTE_COMPANION.md section 2d):"
    echo "     set password_alerts = true and push_notifications = true; an administrator enables the"
    echo "     system service installed by scripts/install.sh (scripts/setup.sh does it):"
    echo "       systemctl enable --now soos-push-sender@$(id -u).socket   (as root)"
    echo "     Then restart soos-remote, open the web app on the phone (the home-screen app on iPhone)"
    echo "     and tap Enable notifications."
    echo "  7. Optional live camera view (Docs/REMOTE_COMPANION.md section 2f): set camera_view = true"
    echo "     in ${CONFIG_PATH} and restart soos-remote; an administrator must also add to"
    echo "     /etc/soos/daemon.toml and restart soos-daemon (this script never does it):"
    echo "       [preview]"
    echo "       enabled = true"
    echo "       allowed_uids = [$(id -u)]"
    echo "       remote_view = true"
    echo "Never use tailscale serve --http, nor tailscale funnel without rp_id and allow_funnel (see Docs/REMOTE_COMPANION.md)."
    warn_resolver_stub
}

# The push sender's sandbox hides /run (TemporaryFileSystem=/run:ro), so a resolv.conf that
# points into /run/systemd/resolve/ leaves it without DNS: every push would fail. Read-only
# check, prints a warning only; the system configuration is never changed.
warn_resolver_stub() {
    local target
    target="$(readlink -f /etc/resolv.conf 2>/dev/null || true)"
    if [[ "${target}" == /run/* ]]; then
        echo
        echo "WARNING: /etc/resolv.conf resolves to ${target}, which the soos-push-sender"
        echo "sandbox hides (/run is not visible to it). Push notifications would fail to resolve"
        echo "the push service. See Docs/REMOTE_COMPANION.md section 2d (Limits) before enabling"
        echo "push_notifications."
    fi
}

case "${1:-}" in
    "")
        install_companion
        ;;
    --uninstall)
        case "${2:-}" in
            "") [[ $# -eq 1 ]] || { usage >&2; exit 2; }; uninstall ;;
            --purge) [[ $# -eq 2 ]] || { usage >&2; exit 2; }; uninstall purge ;;
            *) usage >&2; exit 2 ;;
        esac
        ;;
    -h|--help)
        usage
        ;;
    *)
        usage >&2
        exit 2
        ;;
esac

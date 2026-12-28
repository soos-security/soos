#!/usr/bin/env bash
# Runs the GNOME lock-screen extension in a real, isolated GNOME Shell (GitHub #924, row LKD11).
#
# A headless gnome-shell starts inside bubblewrap: no network, an empty /run (so no system bus, no
# login manager, no camera, no daemon), an empty home, its own buses, software or GPU rendering. A
# driver extension builds the shell's own lock screen there, plays every state in the four designs
# through a stand-in of soos-lockstatus, unlocks, and checks what is left on the stage. The
# session of the person who runs this is never locked and never seen.
#
# Usage: scripts/gnome_lockscreen_check.sh [output directory for the pictures and the log]
# Without gnome-shell, bwrap or dbus it prints a warning and exits 0 (CI has none of them).
set -euo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
readonly ROOT
readonly UUID="soos-lockscreen@soos"

for tool in gnome-shell bwrap dbus-daemon dbus-run-session; do
    if ! command -v "${tool}" >/dev/null 2>&1; then
        echo "warning: ${tool} is not installed; skipping the GNOME lock-screen check." >&2
        exit 0
    fi
done

WORK="$(mktemp -d)"
readonly WORK
trap 'rm -rf -- "${WORK:?}"' EXIT
OUT="${1:-${WORK}/out}"
mkdir -p "${OUT}"
OUT="$(cd -- "${OUT}" && pwd)"
readonly OUT

ext="${WORK}/home/.local/share/gnome-shell/extensions"
mkdir -p "${ext}/driver@soos" "${WORK}/home/.config/glib-2.0/settings" "${WORK}/home/.config/soos"
cp -r "${ROOT}/packaging/gnome-shell/${UUID}" "${ext}/${UUID}"
chmod -R u=rwX,go=rX "${ext}/${UUID}"
cp "${ROOT}/scripts/gnome_lockscreen_check.js" "${ext}/driver@soos/extension.js"
printf '%s' '{"uuid":"driver@soos","name":"driver","description":"check","session-modes":["user","unlock-dialog"],"shell-version":["45","46","47","48","49","50","51"]}' \
    >"${ext}/driver@soos/metadata.json"
# Extensions that are not for the lock screen, before ours: at the first lock the shell turns each of
# them off, and turns ours off and on again every time.
for other in one two three; do
    mkdir -p "${ext}/${other}@check"
    printf '{"uuid":"%s@check","name":"%s","description":"check","shell-version":["45","46","47","48","49","50","51"]}' \
        "${other}" "${other}" >"${ext}/${other}@check/metadata.json"
    printf 'export default class { enable() {} disable() {} }\n' >"${ext}/${other}@check/extension.js"
done
# One of them is slow to start, as the dock and the desktop icons are: the shell turns it on at the
# unlock and draws nothing meanwhile.
printf 'export default class { enable() { const end = Date.now() + 1000; while (Date.now() < end); } disable() {} }\n' \
    >"${ext}/one@check/extension.js"
printf '%s\n' "[org/gnome/shell]" "enabled-extensions=['one@check', 'two@check', 'three@check', '${UUID}', 'driver@soos']" \
    "welcome-dialog-last-shown-version='99'" "disable-user-extensions=false" \
    >"${WORK}/home/.config/glib-2.0/settings/keyfile"

# The stand-in prints the line that the driver wrote last. Inside the sandbox the user is uid 0, so
# the ownership checks of the extension see its files as they see the installed ones.
cat >"${WORK}/soos-lockstatus" <<'STUB'
#!/usr/bin/bash
last=
while sleep 0.05; do
    line="$(cat "${HOME}/state" 2>/dev/null)" || line=
    if [[ -n "${line}" && "${line}" != "${last}" ]]; then
        printf '%s\n' "${line}"
        last="${line}"
    fi
done
STUB
chmod 0755 "${WORK}/soos-lockstatus"
cp -r "${ROOT}/packaging/quickshell/SoosLockEyes/core" "${WORK}/core"
chmod -R u=rwX,go=rX "${WORK}/core"

# The system, read-only. /usr/share and /usr/bin are rebuilt from links into /host, so that the two
# soos paths can be added to them; everything else of the host stays out.
system=(--ro-bind /usr /host/usr --ro-bind /etc /etc --ro-bind-try /sys /sys --ro-bind-try /var/lib /var/lib)
for entry in /usr/*; do
    case "${entry}" in
        /usr/share | /usr/bin)
            system+=(--dir "${entry}")
            for inner in "${entry}"/*; do
                [[ "${inner}" == /usr/share/soos || "${inner}" == /usr/bin/soos-lockstatus ]] && continue
                system+=(--symlink "/host${inner}" "${inner}")
            done
            ;;
        *) system+=(--ro-bind "${entry}" "${entry}") ;;
    esac
done
for entry in /bin /lib /lib64 /sbin; do
    [[ -L "${entry}" ]] && system+=(--symlink "$(readlink "${entry}")" "${entry}")
    [[ -d "${entry}" && ! -L "${entry}" ]] && system+=(--ro-bind "${entry}" "${entry}")
done

status=0
bwrap --die-with-parent --unshare-user --uid 0 --gid 0 --unshare-net --unshare-pid --unshare-ipc \
    "${system[@]}" \
    --dir /usr/share/soos/quickshell/SoosLockEyes \
    --bind "${WORK}/core" /usr/share/soos/quickshell/SoosLockEyes/core \
    --ro-bind "${WORK}/soos-lockstatus" /usr/bin/soos-lockstatus \
    --dev /dev --dev-bind-try /dev/dri /dev/dri --proc /proc --tmpfs /run --tmpfs /tmp \
    --bind "${WORK}/home" /tmp/home --bind "${OUT}" /tmp/out --dir /run/user/0 --chmod 0700 /run/user/0 \
    --clearenv --setenv HOME /tmp/home --setenv XDG_RUNTIME_DIR /run/user/0 \
    --setenv PATH /usr/bin:/bin --setenv LANG C.UTF-8 --setenv SHELL /bin/bash \
    --setenv GSETTINGS_BACKEND keyfile --setenv XDG_DATA_DIRS /usr/share \
    --setenv MONITORS "${MONITORS:-1}" \
    /usr/bin/bash -c '
        dbus-daemon --session --address=unix:path=/run/user/0/system --fork --nopidfile
        export DBUS_SYSTEM_BUS_ADDRESS=unix:path=/run/user/0/system
        monitors=(--virtual-monitor 2560x1600@60)
        [[ "${MONITORS}" == 2 ]] && monitors+=(--virtual-monitor 1920x1080@60)
        exec timeout 300 dbus-run-session -- gnome-shell --headless --wayland --no-x11 \
            --force-animations "${monitors[@]}"' >"${OUT}/shell.log" 2>&1 || status=$?

if [[ ! -f "${OUT}/result.txt" ]]; then
    echo "error: the GNOME lock-screen check did not finish (gnome-shell exit ${status}):" >&2
    tail -n 20 "${OUT}/shell.log" >&2
    exit 1
fi
cat "${OUT}/result.txt"
# "the design failed" and "the exit failed" are the answers to the three faults that the driver injects,
# the three others to the broken updates that it installs (one that does not load, four that do not
# start, two styles).
if [[ "$(grep -cF "soos-lockscreen: the design failed" "${OUT}/shell.log")" != 2 ]] ||
    [[ "$(grep -cF "soos-lockscreen: the exit failed" "${OUT}/shell.log")" != 1 ]] ||
    [[ "$(grep -cF "soos-lockscreen: loading the new version failed" "${OUT}/shell.log")" != 1 ]] ||
    [[ "$(grep -cF "soos-lockscreen: starting the new version failed" "${OUT}/shell.log")" != 4 ]] ||
    [[ "$(grep -cF "soos-lockscreen: loading the new style failed" "${OUT}/shell.log")" != 2 ]] ||
    grep -E -A4 "soos-lockscreen: |JS ERROR" "${OUT}/shell.log" |
    grep -vE "the design failed|soos-lockscreen: the exit failed|(loading|starting|stopping) the new (version|style) failed|enable failed" | grep -E "soos-lockscreen: |JS ERROR"; then
    echo "error: the extension complained (above)." >&2
    exit 1
fi
grep -Fxq "RESULT ok" "${OUT}/result.txt"

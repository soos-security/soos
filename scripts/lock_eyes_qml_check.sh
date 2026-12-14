#!/usr/bin/env bash
# Offscreen load probe of the lock-screen eyes QML module (GitHub #840, spec
# AI/architect_spec_lock_eyes.md section 9.4, host check E-LEY0).
#
# Writes a probe shell.qml into a temporary directory that loads LockEyesEyes.qml of this
# checkout through a Loader with a fake feed object (no helper process, no session lock, no
# sound), runs quickshell offscreen for at most 10 s and passes only when the probe prints the
# fixed ready line: the Loader reached Ready and one Core.paintBand call returned.
#
# It never touches the live session: the offscreen platform, the display variables removed,
# and private XDG runtime, config, cache and state directories inside the temporary directory.
# Without quickshell on PATH it prints a warning and exits 0 (CI has no quickshell).

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MODULE="$ROOT/packaging/quickshell/SoosLockEyes/LockEyesEyes.qml"
READY="soos-lock-eyes-probe: ready"

if ! command -v quickshell >/dev/null 2>&1; then
  echo "warning: quickshell is not installed; skipping the lock-screen eyes QML probe (host check E-LEY0)." >&2
  exit 0
fi
if [[ ! -f "$MODULE" ]]; then
  echo "error: $MODULE is missing." >&2
  exit 1
fi

TMP="$(mktemp -d)"
trap 'rm -rf -- "$TMP"' EXIT
mkdir -p "$TMP/runtime" "$TMP/config" "$TMP/cache" "$TMP/state" "$TMP/probe"
chmod 0700 "$TMP/runtime"

cat >"$TMP/probe/shell.qml" <<QML
import QtQuick
import Quickshell

FloatingWindow {
    id: win
    implicitWidth: 1280
    implicitHeight: 720
    color: "black"

    QtObject {
        id: fakeFeed
        property string state: "scanning"
        property bool remoteView: false
        property bool alarm: false
        property int eyes: 124
    }

    Loader {
        id: probe
        anchors.fill: parent
        source: "file://$MODULE"
    }

    Binding {
        target: probe.item
        property: "feed"
        value: fakeFeed
        when: probe.item !== null
    }

    Timer {
        interval: 50
        repeat: true
        running: true
        onTriggered: {
            if (probe.status === Loader.Error) {
                console.log("soos-lock-eyes-probe: loader error");
                Qt.quit();
            } else if (probe.status === Loader.Ready && probe.item && probe.item.paints > 0 && !probe.item.faulted) {
                console.log("$READY");
                Qt.quit();
            }
        }
    }
}
QML

set +e
OUTPUT="$(cd "$TMP" && env -u WAYLAND_DISPLAY -u DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u SWAYSOCK \
  QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
  XDG_RUNTIME_DIR="$TMP/runtime" XDG_CONFIG_HOME="$TMP/config" \
  XDG_CACHE_HOME="$TMP/cache" XDG_STATE_HOME="$TMP/state" \
  timeout 10 quickshell -p "$TMP/probe/shell.qml" 2>&1)"
set -e

if grep -qF "$READY" <<<"$OUTPUT"; then
  echo "lock-screen eyes QML probe: ready (offscreen)"
  exit 0
fi
echo "error: the lock-screen eyes QML probe did not reach the ready line; quickshell output:" >&2
printf '%s\n' "$OUTPUT" | tail -n 40 >&2
exit 1

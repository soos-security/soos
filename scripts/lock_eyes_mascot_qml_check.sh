#!/usr/bin/env bash
# Offscreen probe of the lock-screen mascot stage (GitHub #840, spec
# AI/architect_spec_lock_eyes_mascot.md section 11.3, auditor constraint 36, host check E-LEY0
# of PR B1a).
#
# Writes a probe shell.qml into a temporary directory that loads LockEyesEyes.qml of this
# checkout through a Loader with a fake feed object (no helper program, no session lock, no
# sound) and sets the probe-only property `probe: true` with a Binding. Once the band has
# painted, it first calls `debugGiant()` (with `lockerHooks: true`), which only enqueues a
# synthesized pull of the notch, waits for the giant wall's dots, and checks that one
# `keystroke()` shrinks it back to the notch within 500 ms (PR C). Then it calls `debugFall()`, which only enqueues five synthesized taps on the notch through
# the pointer queue. It passes only on the fixed ready line: the companion is out ("companion"),
# its GPU dot renderer applied frames (`stagePaints > 0`) with dots shown, the band's Canvas is
# hidden, the walker stands on the floor, and nothing faulted, within 10 s.
#
# It never touches the live session: the offscreen platform, the display variables removed,
# and a private HOME and XDG runtime, config, data, cache and state directories inside the
# temporary directory, removed on exit. Without quickshell on PATH it prints a warning and
# exits 0 (CI has no quickshell).

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MODULE="$ROOT/packaging/quickshell/SoosLockEyes/LockEyesEyes.qml"
READY="soos-lock-eyes-mascot-probe: ready"

if ! command -v quickshell >/dev/null 2>&1; then
  echo "warning: quickshell is not installed; skipping the lock-screen mascot QML probe (host check E-LEY0)." >&2
  exit 0
fi
if [[ ! -f "$MODULE" ]]; then
  echo "error: $MODULE is missing." >&2
  exit 1
fi

TMP="$(mktemp -d)"
trap 'rm -rf -- "$TMP"' EXIT
mkdir -p "$TMP/home" "$TMP/runtime" "$TMP/config" "$TMP/data" "$TMP/cache" "$TMP/state" "$TMP/probe"
chmod 0700 "$TMP/runtime"

cat >"$TMP/probe/shell.qml" <<QML
import QtQuick
import Quickshell

FloatingWindow {
    id: win
    implicitWidth: 1280
    implicitHeight: 720
    color: "black"

    property bool fell: false
    property int giantStep: 0
    property real keyAt: 0

    QtObject {
        id: fakeFeed
        property string state: "idle"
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

    Binding {
        target: probe.item
        property: "probe"
        value: true
        when: probe.item !== null
    }

    Binding {
        target: probe.item
        property: "lockerHooks"
        value: true
        when: probe.item !== null
    }

    Timer {
        interval: 50
        repeat: true
        running: true
        onTriggered: {
            if (probe.status === Loader.Error) {
                console.log("soos-lock-eyes-mascot-probe: loader error");
                Qt.quit();
                return;
            }
            const it = probe.item;
            if (probe.status !== Loader.Ready || !it)
                return;
            if (it.faulted) {
                console.log("soos-lock-eyes-mascot-probe: faulted");
                Qt.quit();
                return;
            }
            // PR C: the giant wall, pulled through the queue, then one key shrinks it.
            if (win.giantStep === 0 && it.paints > 0) {
                win.giantStep = 1;
                it.debugGiant();
                return;
            }
            if (win.giantStep === 1) {
                let wallDots = 0;
                for (const items of it.wallItems)
                    for (const d of items)
                        if (d.visible)
                            wallDots++;
                if (it.stageMode === "giant" && it.wallOn && wallDots > 500) {
                    console.log("soos-lock-eyes-mascot-probe: giant wall dots " + wallDots);
                    win.giantStep = 2;
                    win.keyAt = Date.now();
                    it.keystroke();
                }
                return;
            }
            if (win.giantStep === 2) {
                if (it.stageMode === "notch" && !it.wallOn) {
                    console.log("soos-lock-eyes-mascot-probe: giant shrank in " + (Date.now() - win.keyAt) + " ms");
                    win.giantStep = Date.now() - win.keyAt <= 500 ? 3 : 9;
                } else if (Date.now() - win.keyAt > 500) {
                    win.giantStep = 9;
                }
                if (win.giantStep === 9) {
                    console.log("soos-lock-eyes-mascot-probe: the giant did not shrink within 500 ms");
                    Qt.quit();
                }
                return;
            }
            if (win.giantStep === 3 && !win.fell && Date.now() - win.keyAt > 1200) {
                win.fell = true;
                it.debugFall();
                return;
            }
            const w = it.mascot !== null && it.mascot.sim ? it.mascot.sim.walker : null;
            let shown = 0;
            for (const items of it.poolItems)
                for (const d of items)
                    if (d.visible)
                        shown++;
            if (win.fell && win.giantStep === 3 && it.stageMode === "companion" && it.portOut && it.stagePaints > 0
                    && shown > 100 && w !== null && w.state === "ground") {
                console.log("soos-lock-eyes-mascot-probe: dots shown " + shown);
                console.log("soos-lock-eyes-mascot-probe: stage paints " + it.stagePaints);
                console.log("$READY");
                Qt.quit();
            }
        }
    }
}
QML

set +e
OUTPUT="$(cd "$TMP" && env -u WAYLAND_DISPLAY -u DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u SWAYSOCK \
  HOME="$TMP/home" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
  XDG_RUNTIME_DIR="$TMP/runtime" XDG_CONFIG_HOME="$TMP/config" XDG_DATA_HOME="$TMP/data" \
  XDG_CACHE_HOME="$TMP/cache" XDG_STATE_HOME="$TMP/state" \
  timeout 10 quickshell -p "$TMP/probe/shell.qml" 2>&1)"
set -e

if grep -qF "$READY" <<<"$OUTPUT"; then
  echo "lock-screen mascot QML probe: ready (offscreen; $(grep -o 'stage paints [0-9]*' <<<"$OUTPUT" | head -n 1))"
  exit 0
fi
echo "error: the lock-screen mascot QML probe did not reach the ready line; quickshell output:" >&2
printf '%s\n' "$OUTPUT" | tail -n 40 >&2
exit 1

#!/usr/bin/env bash
# QML checks of the lock-screen designs shared by KDE Plasma and quickshell,
# packaging/quickshell/SoosLockDesigns (GitHub #1008, Docs/LOCKSCREEN_WIDGET.md section 17, matrix
# LDE4 to LDE8).
#
# Loads the module offscreen with the Qt 6 qml runtime, with stand-ins for the two Quickshell
# modules whose Process prints fixed soos-lockstatus lines, and checks: the feed gives state,
# notice and design; a scan has at most four beats, none with reduced motion; the notice shows
# with every design; a design that does not load is replaced by the banner, and a broken banner
# leaves the notice; Banner and Eyes make room for the eyes companion; leave() gives its duration.
#
# With --pictures DIR it also saves one picture per design and state.
# It never touches the live session. Without a Qt 6 qml runtime it warns and skips (exit 0).

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PICTURES=""
if [[ "${1:-}" == "--pictures" ]]; then
  PICTURES="$(cd "${2:?a directory}" && pwd)"
fi

QML=""
for candidate in /usr/lib/qt6/bin/qml /usr/lib64/qt6/bin/qml "$(command -v qml6 || true)" "$(command -v qml || true)"; do
  if [[ -n "$candidate" && -x "$candidate" ]] && "$candidate" --version 2>/dev/null | grep -Eq ' 6\.[0-9]+'; then
    QML="$candidate"
    break
  fi
done
if [[ -z "$QML" ]]; then
  echo "warning: no Qt 6 qml runtime found; skipping the lock-screen designs probe (matrix LDE12)." >&2
  exit 0
fi

TMP="$(mktemp -d)"
trap 'rm -rf -- "$TMP"' EXIT
mkdir -p "$TMP"/{runtime,config,cache,state,modules,broken,imports/Quickshell/Io}
chmod 0700 "$TMP/runtime"
cp -R "$ROOT/packaging/quickshell/SoosLockDesigns" "$ROOT/packaging/quickshell/SoosLockEyes" "$TMP/modules/"
cp -R "$TMP/modules/SoosLockDesigns" "$TMP/broken/"
rm "$TMP/broken/SoosLockDesigns/Curtain.qml"
echo "import QtQuick; Item { nothing: 1 }" >"$TMP/broken/SoosLockDesigns/Banner.qml"

Q="$TMP/imports/Quickshell"
printf 'module Quickshell\nsingleton Quickshell 1.0 Quickshell.qml\nScope 1.0 Scope.qml\n' >"$Q/qmldir"
printf 'pragma Singleton\nimport QtQuick\nQtObject { function env(name) { return null; } }\n' >"$Q/Quickshell.qml"
printf 'import QtQuick\nQtObject { default property list<QtObject> parts }\n' >"$Q/Scope.qml"
printf 'module Quickshell.Io\nProcess 1.0 Process.qml\nSplitParser 1.0 SplitParser.qml\nStdioCollector 1.0 StdioCollector.qml\n' >"$Q/Io/qmldir"
printf 'import QtQuick\nQtObject { signal read(string data) }\n' >"$Q/Io/SplitParser.qml"
printf 'import QtQuick\nQtObject { property string text; signal streamFinished() }\n' >"$Q/Io/StdioCollector.qml"
cat >"$Q/Io/Process.qml" <<'QMLEND'
import QtQuick
QtObject {
    id: process
    property bool running
    property var command
    property QtObject stdout
    signal exited(int code, int status)
    property Timer answer: Timer {
        interval: 50
        running: process.running
        onTriggered: {
            console.log("soos-designs-probe: run " + process.command.join(" "));
            if (process.command.indexOf("--design") >= 0) {
                process.stdout.text = "curtain";
                process.stdout.streamFinished();
                process.exited(0, 0);
                return;
            }
            process.stdout.read('{"state":"idle","available":true,"sequence":1}');
            process.stdout.read('{"state":"not_recognized","available":true,"sequence":1,"remote_view":true,"alarm":false}');
            process.stdout.read('{"state":"scanning","available":true,"sequence":2,"remote_view":true}');
        }
    }
}
QMLEND

cat >"$TMP/probe.qml" <<QMLEND
import QtQuick
import QtQuick.Window

Window {
    id: win
    width: 1280
    height: 800
    visible: true
    color: "#446688"

    readonly property string pictures: "$PICTURES"
    property int step: 0
    property var shots: []

    Loader { id: feed; source: "file://$TMP/modules/SoosLockDesigns/DesignsFeed.qml" }
    Loader {
        id: good
        anchors.fill: parent
        source: "file://$TMP/modules/SoosLockDesigns/SoosDesigns.qml"
        onLoaded: {
            item.design = Qt.binding(() => feed.item ? feed.item.design : "");
            item.shown = Qt.binding(() => feed.item ? feed.item.shown : "idle");
            item.remoteView = Qt.binding(() => feed.item ? feed.item.remoteView : false);
        }
    }
    Loader { id: broken; anchors.fill: parent; visible: false; source: "file://$TMP/broken/SoosLockDesigns/SoosDesigns.qml" }

    function need(ok, what) {
        if (ok)
            return;
        console.log("soos-designs-probe: FAILED " + what);
        Qt.exit(1);
    }

    /* The words on the screen, with every visible Text of a tree. */
    function words(item) {
        if (!item || !item.visible || item.opacity === 0)
            return [];
        let found = item.text ? [item.text] : [];
        for (let i = 0; i < item.children.length; i++)
            found = found.concat(words(item.children[i]));
        return found;
    }

    function has(host, text) {
        return words(host).indexOf(text) >= 0;
    }

    /* The red of the curtain that shows, in pixels, over every band. */
    function red(item) {
        let found = item.share !== undefined && item.visible ? item.parent.height - item.y : 0;
        for (let i = 0; i < item.children.length; i++)
            found += red(item.children[i]);
        return found;
    }

    /* The level of the outer band of the curtain. */
    function light(item) {
        if (item.level !== undefined)
            return item.level;
        for (let i = 0; i < item.children.length; i++) {
            const found = light(item.children[i]);
            if (found >= 0)
                return found;
        }
        return -1;
    }

    /* The island and the logo are the only Canvas items of the banner. */
    function paintings(item) {
        if (!item || !item.visible || item.opacity < 1)
            return 0;
        let found = item.getContext ? 1 : 0;
        for (let i = 0; i < item.children.length; i++)
            found += paintings(item.children[i]);
        return found;
    }

    readonly property var steps: [
        [700, () => {
            const host = good.item;
            need(host.design === "curtain" && host.shown === "scanning" && host.remoteView, "feed");
            need(has(host, "Scanning") && has(host, "Remote camera view"), "curtain words");
            host.remoteView = false;
            broken.item.design = "curtain";
            broken.item.remoteView = true;
        }],
        [6000, () => {
            need(good.item.beats === 4, "beats of one scan: " + good.item.beats);
            need(broken.item.designBroken && broken.item.bannerBroken, "a broken curtain and a broken banner");
            need(broken.item.beats === 0, "no beat without a scan");
            broken.visible = true;
            need(has(broken.item, "Remote camera view"), "notice without a design");
            broken.visible = false;
            good.item.reduced = true;
            good.item.shown = "idle";
            good.item.shown = "awaiting_intent";
            good.item.design = "banner";
        }],
        [300, () => {
            need(good.item.beats === 0, "no beat with reduced motion");
            need(has(good.item, "Blink twice to unlock"), "banner word");
            need(good.item.leave() === 0, "no exit with reduced motion");
            good.item.shown = "idle";
            good.item.remoteView = true;
        }],
        [300, () => {
            need(words(good.item).join() === "Remote camera view", "the banner says the notice itself");
            good.item.topTaken = true;
        }],
        [300, () => {
            need(words(good.item).join() === "Remote camera view", "notice while the top is taken");
            good.item.topTaken = false;
            good.item.reduced = false;
            good.item.design = "eyes";
        }],
        [900, () => {
            need(!good.item.designBroken && !good.item.bannerBroken, "the designs run");
            need(good.item.leave() === 260, "exit of the eyes");
            good.item.design = "off";
        }],
        [300, () => {
            need(words(good.item).join() === "Remote camera view", "notice with off");
            need(good.item.leave() === 0, "off has no exit");
            good.item.remoteView = false;
            good.item.design = "banner";
        }],
        /* Two changes within one fade: the last one wins. */
        [600, () => good.item.shown = "scanning"],
        [100, () => good.item.shown = "idle"],
        [900, () => {
            need(words(good.item).length === 0 && paintings(good.item) === 2, "the logo is back");
            good.item.shown = "scanning";
        }],
        [900, () => good.item.shown = "idle"],
        [100, () => good.item.shown = "scanning"],
        [900, () => {
            need(words(good.item).join() === "Scanning" && paintings(good.item) === 1, "the word is back");
            good.item.shown = "not_recognized";
            good.item.design = "curtain";
        }],
        /* The light starts every change from where it is. */
        [600, () => {
            need(Math.abs(light(good.item) - 0.05) < 0.001, "the light is out: " + light(good.item));
            need(red(good.item) > 0, "a refusal is red");
            good.item.shown = "scanning";
            need(light(good.item) < 0.06, "the light jumps to its rest");
        }],
        [100, () => {
            need(light(good.item) < 0.2, "the wave starts from the light on the screen");
            good.item.shown = "idle";
        }],
        [600, () => {
            need(Math.abs(light(good.item) - 0.34) < 0.001, "the light is at rest: " + light(good.item));
            good.item.shown = "awaiting_intent";
            need(light(good.item) < 0.35, "the light jumps to the prompt");
            good.item.shown = "idle";
        }],
        /* Another size of the output is no refusal. */
        [600, () => win.height = 1000],
        [100, () => {
            need(good.item.height === 1000 && red(good.item) === 0, "red without a refusal: " + red(good.item));
            win.height = 800;
        }],
        [300, () => {
            need(good.item.leave() === 900, "exit of the curtain");
            if (pictures === "") {
                console.log("soos-designs-probe: ready");
                Qt.exit(0);
                return;
            }
            good.item.ground = true;
            for (const design of ["curtain", "banner", "eyes", "off"])
                for (const shown of ["idle", "scanning", "awaiting_intent", "not_recognized", "remote"])
                    shots.push([design, shown]);
            shoot();
        }]
    ]

    function shoot() {
        if (shots.length === 0) {
            console.log("soos-designs-probe: ready");
            Qt.exit(0);
            return;
        }
        const [design, shown] = shots[0];
        good.item.design = "";
        good.item.shown = "idle";
        good.item.design = design;
        good.item.remoteView = shown === "remote";
        if (shown !== "remote")
            good.item.shown = shown;
        shot.restart();
    }

    Timer {
        id: shot
        interval: 900
        onTriggered: good.grabToImage(result => {
            result.saveToFile(win.pictures + "/" + win.shots.shift().join("-") + ".png");
            win.shoot();
        })
    }

    Timer {
        running: win.step < win.steps.length
        interval: win.step < win.steps.length ? win.steps[win.step][0] : 0
        repeat: true
        onTriggered: {
            const run = win.steps[win.step][1];
            win.step = win.step + 1;
            run();
        }
    }
}
QMLEND

set +e
OUTPUT="$(cd "$TMP" && env -u WAYLAND_DISPLAY -u DISPLAY \
  QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QT_FORCE_STDERR_LOGGING=1 \
  XDG_RUNTIME_DIR="$TMP/runtime" XDG_CONFIG_HOME="$TMP/config" \
  XDG_CACHE_HOME="$TMP/cache" XDG_STATE_HOME="$TMP/state" \
  timeout 60 "$QML" -I "$TMP/imports" "$TMP/probe.qml" 2>&1)"
set -e

# The broken copy is expected to complain; nothing else is.
errors="$(grep -E "Error|is not defined|Unable to assign|binding loop|Cannot " <<<"$OUTPUT" | grep -v "$TMP/broken/" || true)"
if ! grep -qF "soos-designs-probe: ready" <<<"$OUTPUT" || [[ -n "$errors" ]]; then
  echo "error: the lock-screen designs probe failed; qml output:" >&2
  printf '%s\n' "$OUTPUT" | tail -n 40 >&2
  exit 1
fi
runs="$(grep -F "soos-designs-probe: run " <<<"$OUTPUT" | sed 's/.*probe: run //' | sort)"
[[ "$runs" == "soos-lockstatus --design
soos-lockstatus --watch --remote-view" ]] || {
  echo "error: unexpected runs: $runs" >&2
  exit 1
}
echo "lock-screen designs QML probe: ready (offscreen)"

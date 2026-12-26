#!/usr/bin/env bash
# QML checks of the KDE Plasma lock screen wallpaper packaging/kde/org.soos.lockscreen
# (GitHub #352 item 5, Docs/LOCKSCREEN_WIDGET.md section 15, matrix LKK8).
#
# 1. Syntax: Qt 6 qmllint on main.qml, SoosFeed.qml, SoosCard.qml and once.js with only the
#    syntax pass (the Plasma modules are not installed in CI, so import warnings are off).
# 2. Offscreen load probe: copies the package into a temporary directory, points its kill
#    switch folder at a temporary directory, puts the shared module SoosLockDesigns at its
#    installed place next to it, provides stub modules for org.kde.plasma.plasmoid
#    (WallpaperItem), org.kde.kirigami (Units) and org.kde.plasma.plasma5support (a DataSource
#    whose "executable" runs print a fixed bridge output), loads main.qml with the Qt 6 qml
#    runtime and passes only when each design shows "Scanning" and the "Remote camera view" line
#    for the output "Scanning  Remote camera view" ("off": the line alone), when exactly the two
#    fixed commands ran and the setting was read once, when the line still shows without the
#    module, and when nothing shows and nothing runs while the kill switch file exists.
#
# It never touches the live session: the offscreen platform, the display variables removed,
# and private XDG directories inside the temporary directory. Without a Qt 6 qmllint or qml
# runtime it prints a warning and skips that part (exit 0).

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PKG="$ROOT/packaging/kde/org.soos.lockscreen"
UI="$PKG/contents/ui"
FILES=(main.qml SoosFeed.qml SoosCard.qml once.js)
READY="soos-kde-probe: ready"

for f in "${FILES[@]}"; do
  if [[ ! -f "$UI/$f" ]]; then
    echo "error: $UI/$f is missing." >&2
    exit 1
  fi
done

# A Qt 6 tool: the qt6 directory first, then a name that reports a 6.x version.
find_qt6_tool() {
  local name="$1" candidate
  for candidate in "/usr/lib/qt6/bin/$name" "/usr/lib64/qt6/bin/$name" "$(command -v "${name}6" 2>/dev/null || true)" "$(command -v "$name" 2>/dev/null || true)"; do
    [[ -n "$candidate" && -x "$candidate" ]] || continue
    if "$candidate" --version 2>/dev/null | grep -Eq ' 6\.[0-9]+'; then
      printf '%s' "$candidate"
      return 0
    fi
  done
  return 1
}

if QMLLINT="$(find_qt6_tool qmllint)"; then
  (cd "$UI" && "$QMLLINT" --only-explicit-categories "${FILES[@]}")
  echo "KDE lock screen QML syntax: ok ($QMLLINT)"
else
  echo "warning: no Qt 6 qmllint found; skipping the KDE lock screen QML syntax check (matrix LKK8)." >&2
fi

if ! QML="$(find_qt6_tool qml)"; then
  echo "warning: no Qt 6 qml runtime found; skipping the KDE lock screen load probe (matrix LKK8)." >&2
  exit 0
fi

TMP="$(mktemp -d)"
trap 'rm -rf -- "$TMP"' EXIT
mkdir -p "$TMP/runtime" "$TMP/config" "$TMP/cache" "$TMP/state" "$TMP/etcsoos" \
  "$TMP/imports/org/kde/plasma/plasmoid" "$TMP/imports/org/kde/kirigami" \
  "$TMP/imports/org/kde/plasma/plasma5support"
chmod 0700 "$TMP/runtime"
INSTALLED="$TMP/share/plasma/wallpapers/org.soos.lockscreen"
MODULES="$TMP/share/soos/quickshell"
mkdir -p "$(dirname "$INSTALLED")" "$MODULES"
cp -R "$PKG" "$INSTALLED"
cp -R "$ROOT/packaging/quickshell/SoosLockDesigns" "$ROOT/packaging/quickshell/SoosLockEyes" "$MODULES/"
sed -i "s|\"file:///etc/soos\"|\"file://$TMP/etcsoos\"|" "$INSTALLED/contents/ui/SoosFeed.qml"
grep -qF "file://$TMP/etcsoos" "$INSTALLED/contents/ui/SoosFeed.qml" || {
  echo "error: the kill switch folder of SoosFeed.qml is not file:///etc/soos." >&2
  exit 1
}

cat >"$TMP/imports/org/kde/plasma/plasmoid/qmldir" <<'EOF'
module org.kde.plasma.plasmoid
WallpaperItem 1.0 WallpaperItem.qml
EOF
printf 'import QtQuick\nItem {}\n' >"$TMP/imports/org/kde/plasma/plasmoid/WallpaperItem.qml"
cat >"$TMP/imports/org/kde/kirigami/qmldir" <<'EOF'
module org.kde.kirigami
singleton Units 1.0 Units.qml
EOF
printf 'pragma Singleton\nimport QtQuick\nQtObject { property int longDuration: 200 }\n' >"$TMP/imports/org/kde/kirigami/Units.qml"
cat >"$TMP/imports/org/kde/plasma/plasma5support/qmldir" <<'EOF'
module org.kde.plasma.plasma5support
DataSource 1.0 DataSource.qml
EOF
# $1: what `soos-lockstatus --design` prints.
write_bridge() {
  sed "s/@DESIGN@/$1/" >"$TMP/imports/org/kde/plasma/plasma5support/DataSource.qml" <<'EOF'
import QtQuick
QtObject {
    id: source
    property string engine
    property var connectedSources: []
    signal newData(string sourceName, var data)
    function connectSource(name) {
        console.log("soos-kde-probe: run " + source.engine + " " + name);
        connectedSources = connectedSources.concat([name]);
        Qt.callLater(function () {
            source.newData(name, {"exit code": 0, "exit status": 0, "stdout": name.endsWith("--design") ? "@DESIGN@" : "Scanning  Remote camera view", "stderr": "ignored"});
        });
    }
    function disconnectSource(name) {
        connectedSources = connectedSources.filter(function (n) { return n !== name; });
    }
}
EOF
}

# $1: "on", "line" (only the remote view line) or "off" (kill switch file present).
write_probe() {
  local mode="$1"
  cat >"$TMP/probe.qml" <<QML
import QtQuick
import QtQuick.Window

Window {
    width: 1280
    height: 720
    visible: true
    color: "black"

    Loader {
        id: wallpaper
        anchors.fill: parent
        source: "file://$INSTALLED/contents/ui/main.qml"
    }

    function shownText(item, words) {
        if (!item || !item.visible)
            return false;
        if (item.text === words)
            return true;
        for (let i = 0; i < item.children.length; i++) {
            if (shownText(item.children[i], words))
                return true;
        }
        return false;
    }

    property int ticks: 0
    Timer {
        interval: 100
        repeat: true
        running: true
        onTriggered: {
            ticks = ticks + 1;
            if (wallpaper.status === Loader.Error) {
                console.log("soos-kde-probe: loader error");
                Qt.quit();
                return;
            }
            const scanning = shownText(wallpaper.item, "Scanning");
            const remote = shownText(wallpaper.item, "Remote camera view");
            if (("$mode" === "on" && scanning && remote) || ("$mode" === "line" && remote && !scanning && ticks >= 20)) {
                console.log("$READY");
                Qt.quit();
            } else if ("$mode" === "off" && ticks >= 20) {
                if (!scanning && !remote && wallpaper.status === Loader.Ready)
                    console.log("$READY");
                Qt.quit();
            } else if (ticks >= 50) {
                console.log("soos-kde-probe: timeout");
                Qt.quit();
            }
        }
    }
}
QML
}

run_probe() {
  set +e
  OUTPUT="$(cd "$TMP" && env -u WAYLAND_DISPLAY -u DISPLAY \
    QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QT_FORCE_STDERR_LOGGING=1 \
    XDG_RUNTIME_DIR="$TMP/runtime" XDG_CONFIG_HOME="$TMP/config" \
    XDG_CACHE_HOME="$TMP/cache" XDG_STATE_HOME="$TMP/state" \
    timeout 15 "$QML" -I "$TMP/imports" "$TMP/probe.qml" 2>&1)"
  set -e
}

fail() {
  echo "error: $1; qml output:" >&2
  printf '%s\n' "$OUTPUT" | tail -n 40 >&2
  exit 1
}

for design in curtain banner eyes off nonsense; do
  write_bridge "$design"
  if [[ "$design" == "off" ]]; then write_probe line; else write_probe on; fi
  run_probe
  grep -qF "$READY" <<<"$OUTPUT" || fail "the KDE lock screen probe did not show the state and the remote view line ($design)"
  if grep -qE "Error|is not defined|Unable to assign" <<<"$OUTPUT"; then fail "QML errors ($design)"; fi
  runs="$(grep -F "soos-kde-probe: run " <<<"$OUTPUT" | sed 's/.*soos-kde-probe: run //')"
  [[ "$(sort -u <<<"$runs")" == "executable /usr/bin/soos-lockstatus --design
executable /usr/bin/soos-lockstatus --once --format text" ]] || fail "unexpected runs: $runs"
  [[ "$(grep -c -- "--design" <<<"$runs")" == 1 ]] || fail "the setting was read more than once"
done

mv "$MODULES/SoosLockDesigns" "$TMP/away"
write_probe line
run_probe
grep -qF "$READY" <<<"$OUTPUT" || fail "without the module, the remote view line did not show"
mv "$TMP/away" "$MODULES/SoosLockDesigns"

touch "$TMP/etcsoos/lockwidget.disable"
write_probe off
run_probe
grep -qF "$READY" <<<"$OUTPUT" || fail "the KDE lock screen probe showed a state with the kill switch present"
if grep -qF "soos-kde-probe: run " <<<"$OUTPUT"; then
  fail "the KDE lock screen probe ran the bridge with the kill switch present"
fi

echo "KDE lock screen QML probe: ready (offscreen), every design, module missing and kill switch honoured"

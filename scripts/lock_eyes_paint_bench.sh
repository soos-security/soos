#!/usr/bin/env bash
# Offscreen paint-cost bench of the lock-screen mascot (GitHub #840, spec
# AI/architect_spec_lock_eyes_mascot.md revision 4 section 9.5, auditor constraint 32): the
# measurement spike that fills the cost model `k_arc`, `k_stamp`, `k_px` and `k_up` before any
# stage painter lands.
#
# Each scenario runs in its own quickshell process (a probe shell.qml in a temporary directory,
# one Canvas, a 30 fps Timer that requests paints) at device scale 2 on a 1280 x 800 logical
# window (2560 x 1600 device pixels). The script samples the process CPU time (utime + stime
# of /proc/<pid>/stat) over a fixed window after a warm-up and prints it as a percentage of
# one core, next to the main-thread paint time the probe measures itself.
#
# Scenarios: idle (no paint), arcs (1,000 arcs per paint on a 400 x 400 canvas), stamps
# (1,000 drawImage blits of a CanvasImageData dot per paint), sprite (one 200 x 200 blit under
# rotation per paint), px (clearRect of a 200 x 200 box per paint), upload-full (one 1 x 1
# fillRect per paint on the whole 2560 x 1600 canvas) and upload-2mp (the same on a 2.1 MP
# canvas) and upload-half (the whole-surface Canvas with a canvasSize of half its logical size,
# the mitigation auditor constraint 32 allows).
#
# Isolation as the offscreen probe of PR A (auditor constraint 36): the offscreen platform,
# every display variable removed, HOME and every XDG directory inside a `mktemp -d` removed by
# a trap, at most 10 s per scenario. Never the live session, never a sound. Without quickshell
# on PATH it prints a warning and exits 0.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WARM_S="${SOOS_BENCH_WARM_S:-1.5}"
MEASURE_S="${SOOS_BENCH_MEASURE_S:-4}"
SCENARIOS=(idle arcs stamps sprite px upload-full upload-2mp upload-half)

if ! command -v quickshell >/dev/null 2>&1; then
  echo "warning: quickshell is not installed; skipping the lock-screen mascot paint bench." >&2
  exit 0
fi

TMP="$(mktemp -d)"
trap 'rm -rf -- "$TMP"' EXIT
mkdir -p "$TMP/home" "$TMP/runtime" "$TMP/config" "$TMP/cache" "$TMP/state" "$TMP/data"
chmod 0700 "$TMP/runtime"
cd "$ROOT"

clk="$(getconf CLK_TCK)"

cpu_ticks() {
  # Fields 14 and 15 (utime, stime) of /proc/<pid>/stat, after the command name.
  local stat
  stat="$(cat "/proc/$1/stat" 2>/dev/null)" || return 1
  stat="${stat##*) }"
  # shellcheck disable=SC2086
  set -- $stat
  echo $((${12} + ${13}))
}

for scenario in "${SCENARIOS[@]}"; do
  dir="$TMP/probe-$scenario"
  mkdir -p "$dir"
  case "$scenario" in
    upload-full) cw=1280; ch=800 ;;
    upload-2mp) cw=917; ch=572 ;;
    upload-half) cw=1280; ch=800 ;;
    *) cw=400; ch=400 ;;
  esac
  cat >"$dir/shell.qml" <<QML
import QtQuick
import Quickshell

FloatingWindow {
    id: win
    implicitWidth: 1280
    implicitHeight: 800
    color: "black"

    property string scenario: "$scenario"
    property int paints: 0
    property real paintMs: 0
    property var stamp: null
    property var sprite: null

    Canvas {
        id: canvas
        width: $cw
        height: $ch
        renderStrategy: Canvas.Cooperative
        renderTarget: Canvas.Image
        canvasSize: win.scenario === "upload-half" ? Qt.size(640, 400) : Qt.size(canvas.width, canvas.height)
        onPaint: {
            const ctx = canvas.getContext("2d");
            const start = Date.now();
            if (win.stamp === null) {
                ctx.clearRect(0, 0, 40, 40);
                ctx.fillStyle = "rgba(255,255,255,0.16)";
                ctx.beginPath();
                ctx.arc(10, 10, 6, 0, Math.PI * 2);
                ctx.fill();
                ctx.fillStyle = "#ffffff";
                ctx.beginPath();
                ctx.arc(10, 10, 3, 0, Math.PI * 2);
                ctx.fill();
                win.stamp = ctx.getImageData(0, 0, 20, 20);
                ctx.fillStyle = "#111113";
                ctx.fillRect(0, 0, 200, 200);
                win.sprite = ctx.getImageData(0, 0, 200, 200);
                console.log("bench-image " + win.stamp.width + "x" + win.stamp.height + " for 20x20, sprite " + win.sprite.width + "x" + win.sprite.height);
                ctx.clearRect(0, 0, canvas.width, canvas.height);
                return;
            }
            if (win.scenario === "arcs") {
                ctx.clearRect(0, 0, 400, 400);
                ctx.fillStyle = "#ffffff";
                ctx.beginPath();
                for (let i = 0; i < 1000; i++) {
                    const x = 10 + (i % 38) * 10;
                    const y = 10 + Math.floor(i / 38) * 10;
                    ctx.moveTo(x + 3, y);
                    ctx.arc(x, y, 3, 0, Math.PI * 2);
                }
                ctx.fill();
            } else if (win.scenario === "stamps") {
                for (let i = 0; i < 1000; i++)
                    ctx.drawImage(win.stamp, (i % 38) * 10, Math.floor(i / 38) * 10, 20, 20);
            } else if (win.scenario === "sprite") {
                const a = win.paints * 0.05;
                ctx.clearRect(0, 0, 400, 400);
                ctx.setTransform(Math.cos(a), Math.sin(a), -Math.sin(a), Math.cos(a), 200, 200);
                ctx.drawImage(win.sprite, -100, -100, 200, 200);
                ctx.setTransform(1, 0, 0, 1, 0, 0);
            } else if (win.scenario === "px") {
                ctx.clearRect(100, 100, 200, 200);
            } else if (win.scenario.indexOf("upload") === 0) {
                ctx.fillStyle = (win.paints % 2) ? "#111113" : "#222224";
                ctx.fillRect(0, 0, 1, 1);
            }
            win.paintMs += Date.now() - start;
            win.paints += 1;
            if (win.paints % 15 === 0)
                console.log("bench-paint " + win.scenario + " " + win.paints + " paints, canvas " + canvas.canvasSize.width + "x" + canvas.canvasSize.height);
        }
    }

    Timer {
        interval: 33
        repeat: true
        running: true
        onTriggered: {
            if (win.stamp === null || win.scenario !== "idle")
                canvas.requestPaint();
        }
    }
}
QML
  log="$dir/out.log"
  env -u WAYLAND_DISPLAY -u DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u SWAYSOCK \
    HOME="$TMP/home" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QT_SCALE_FACTOR=2 \
    XDG_RUNTIME_DIR="$TMP/runtime" XDG_CONFIG_HOME="$TMP/config" XDG_DATA_HOME="$TMP/data" \
    XDG_CACHE_HOME="$TMP/cache" XDG_STATE_HOME="$TMP/state" \
    timeout 10 quickshell -p "$dir/shell.qml" >"$log" 2>&1 &
  pid=$!
  sleep "$WARM_S"
  # `timeout` runs quickshell as its child.
  qs="$(pgrep -P "$pid" | head -n 1 || true)"
  [[ -n "$qs" ]] || qs="$pid"
  a="$(cpu_ticks "$qs" || echo 0)"
  sleep "$MEASURE_S"
  b="$(cpu_ticks "$qs" || echo 0)"
  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  pct="$(awk -v a="$a" -v b="$b" -v c="$clk" -v s="$MEASURE_S" 'BEGIN { printf "%.1f", (b - a) * 100 / c / s }')"
  paint="$(grep -o 'bench-paint .*' "$log" | tail -n 1 || true)"
  image="$(grep -o 'bench-image .*' "$log" | head -n 1 || true)"
  printf '%-12s cpu %6s %% of one core over %ss after %ss | %s | %s\n' "$scenario" "$pct" "$MEASURE_S" "$WARM_S" "${paint:-no paint line}" "${image:-}"
done

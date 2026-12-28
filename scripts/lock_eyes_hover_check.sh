#!/usr/bin/env bash
# Offscreen hover pass-through check of the lock-screen eyes module (owner report of
# 2026-12-16, Docs/LOCKSCREEN_WIDGET.md section 14.10): runs
# tests/lock-eyes/qml/tst_lock_eyes_hover.qml with qmltestrunner on the offscreen platform.
# The test loads LockEyesEyes.qml above a hover-enabled MouseArea that stands for the locker's
# Face and asserts that hover moves everywhere and presses outside
# the bar still reach that underlay while the module senses the pointer, and that no number of
# clicks and no drag moves the bar (GitHub #1045).
#
# qmltestrunner has no Quickshell runtime, so the module is copied into a temporary directory
# with its `import Quickshell` line removed and `Quickshell.env("SOOS_REDUCE_MOTION")` read as
# unset; nothing else changes. It never opens a window on the session: the offscreen platform,
# the display variables removed, and a private HOME and XDG runtime directory inside the
# temporary directory, removed on exit.
#
# qmltestrunner is taken from $QMLTESTRUNNER or PATH; its QML import path is derived from its
# location (../lib/qt-6/qml) and extended with $QML_IMPORT_PATH. On NixOS also export a
# QT_PLUGIN_PATH that holds the qtbase platform plugins (offscreen). Without qmltestrunner it
# prints a warning and exits 0 (CI has no Qt).

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MODULE_DIR="$ROOT/packaging/quickshell/SoosLockEyes"
TEST="$ROOT/tests/lock-eyes/qml/tst_lock_eyes_hover.qml"

RUNNER="${QMLTESTRUNNER:-}"
if [[ -z "$RUNNER" ]]; then
  RUNNER="$(command -v qmltestrunner || true)"
fi
if [[ -z "$RUNNER" || ! -x "$RUNNER" ]]; then
  echo "warning: qmltestrunner is not installed; skipping the lock-screen eyes hover check." >&2
  exit 0
fi
for f in "$MODULE_DIR/LockEyesEyes.qml" "$TEST"; do
  if [[ ! -f "$f" ]]; then
    echo "error: $f is missing." >&2
    exit 1
  fi
done

TMP="$(mktemp -d)"
trap 'rm -rf -- "$TMP"' EXIT
mkdir -p "$TMP/home" "$TMP/runtime"
chmod 0700 "$TMP/runtime"
cp -r -- "$MODULE_DIR" "$TMP/mod"
cp -- "$TEST" "$TMP/tst_lock_eyes_hover.qml"

EYES="$TMP/mod/LockEyesEyes.qml"
if ! grep -qx 'import Quickshell' "$EYES" || ! grep -qF 'Quickshell.env("SOOS_REDUCE_MOTION") === "1"' "$EYES"; then
  echo "error: LockEyesEyes.qml no longer has the Quickshell lines this check stubs out." >&2
  exit 1
fi
sed -i -e '/^import Quickshell$/d' -e 's/Quickshell\.env("SOOS_REDUCE_MOTION") === "1"/false/' "$EYES"
if grep -q 'Quickshell' <(grep -v '^ *//' "$EYES"); then
  echo "error: LockEyesEyes.qml uses Quickshell beyond the stubbed lines." >&2
  exit 1
fi

IMPORTS=(-import "$(cd "$(dirname "$(readlink -f "$RUNNER")")/.." && pwd)/lib/qt-6/qml")
if [[ -n "${QML_IMPORT_PATH:-}" ]]; then
  IFS=':' read -r -a extra <<<"$QML_IMPORT_PATH"
  for p in "${extra[@]}"; do
    [[ -n "$p" ]] && IMPORTS+=(-import "$p")
  done
fi

set +e
OUTPUT="$(cd "$TMP" && env -u WAYLAND_DISPLAY -u DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u SWAYSOCK \
  HOME="$TMP/home" XDG_RUNTIME_DIR="$TMP/runtime" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
  timeout 60 "$RUNNER" "${IMPORTS[@]}" -input "$TMP/tst_lock_eyes_hover.qml" 2>&1)"
STATUS=$?
set -e

if [[ $STATUS -eq 0 ]] && grep -q '^Totals: [0-9]* passed, 0 failed' <<<"$OUTPUT"; then
  echo "lock-screen eyes hover check: $(grep '^Totals:' <<<"$OUTPUT")"
  exit 0
fi
echo "error: the lock-screen eyes hover check failed; qmltestrunner output:" >&2
printf '%s\n' "$OUTPUT" | tail -n 40 >&2
exit 1

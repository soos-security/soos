// Offscreen hover pass-through check of the lock-screen eyes module (owner report of
// 2026-12-16, Docs/LOCKSCREEN_WIDGET.md section 14). Run by scripts/lock_eyes_hover_check.sh,
// which copies the module next to this file as mod/LockEyesEyes.qml with the Quickshell import
// stubbed out (qmltestrunner has no Quickshell runtime).
//
// The underlay stands for the locker's Face: a full-surface MouseArea with hoverEnabled, whose
// hover position drives the locker's dot field. The module is loaded above it, last, like the
// locker's Loader. In every stage mode (band, companion out, giant wall) hover moves and
// presses outside the module's accepted shapes must reach the underlay, while the module still
// senses the pointer.

import QtQuick
import QtTest

Item {
    id: top
    width: 1280
    height: 720

    property int moves: 0
    property real lastX: -1
    property real lastY: -1

    MouseArea {
        id: under
        anchors.fill: parent
        hoverEnabled: true
        onPositionChanged: mouse => {
            top.moves++;
            top.lastX = mouse.x;
            top.lastY = mouse.y;
        }
    }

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
        source: "mod/LockEyesEyes.qml"
        onLoaded: {
            item.feed = fakeFeed;
            item.probe = true;
            item.lockerHooks = true;
        }
    }

    TestCase {
        name: "LockEyesHover"
        when: windowShown

        function init() {
            failOnWarning(/.*/);
        }

        // Every point gets a hover move without a button; the underlay must see each one.
        function sweep(tag, points) {
            for (const p of points) {
                const before = top.moves;
                mouseMove(top, p[0], p[1]);
                wait(16);
                verify(top.moves > before, tag + ": the underlay sees the hover move to " + p);
                compare(top.lastX, p[0], tag + ": underlay x at " + p);
                compare(top.lastY, p[1], tag + ": underlay y at " + p);
                verify(under.containsMouse, tag + ": the underlay contains the mouse at " + p);
                verify(probe.item.pointerInside, tag + ": the module senses the pointer at " + p);
                verify(probe.item.pointer !== null && Math.abs(probe.item.pointer.x - p[0]) < 0.5 && Math.abs(probe.item.pointer.y - p[1]) < 0.5, tag + ": the module pointer follows " + p);
            }
        }

        function hitCentre() {
            const it = probe.item;
            return [Math.round(it.hitX + it.hitW / 2), Math.round(it.hitY + it.hitH / 2)];
        }

        function common() {
            return [[100, 600], [640, 40], [640, 400], [1200, 700], [300, 300], [900, 100]];
        }

        function test_1_band() {
            tryVerify(() => probe.item !== null && probe.item.paints > 0, 5000, "the band painted");
            sweep("band", common().concat([hitCentre()]));
        }

        function test_2_giant() {
            probe.item.debugGiant();
            tryVerify(() => probe.item.stageMode === "giant" && probe.item.wallOn, 5000, "the giant wall is up");
            sweep("giant", common());
            probe.item.keystroke();
            tryVerify(() => probe.item.stageMode === "notch" && !probe.item.wallOn, 2000, "the wall shrank");
        }

        function test_3_companion() {
            wait(1300);
            probe.item.debugFall();
            tryVerify(() => probe.item.stageMode === "companion" && probe.item.portOut, 8000, "the companion is out");
            wait(500);
            sweep("companion", common().concat([hitCentre()]));
        }

        function test_4_press_outside_then_drag() {
            mousePress(top, 100, 600);
            verify(under.pressed, "a press outside the companion reaches the underlay");
            const before = top.moves;
            for (let i = 1; i <= 5; i++)
                mouseMove(top, 100 + i * 20, 600, -1, Qt.LeftButton);
            verify(top.moves >= before + 5, "the drag moves reach the underlay");
            compare(top.lastX, 200);
            mouseRelease(top, 200, 600);
            verify(!under.pressed);
        }

        function test_5_unload_leaves_nothing_behind() {
            probe.source = "";
            tryVerify(() => probe.item === null, 1000);
            const before = top.moves;
            mouseMove(top, 500, 500);
            mouseMove(top, 520, 510);
            wait(16);
            verify(top.moves >= before + 2, "hover still reaches the underlay once the module is gone");
        }
    }
}

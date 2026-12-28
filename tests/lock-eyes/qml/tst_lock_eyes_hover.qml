// Offscreen hover pass-through check of the lock-screen eyes module (owner report of
// 2026-12-16, Docs/LOCKSCREEN_WIDGET.md section 14). Run by scripts/lock_eyes_hover_check.sh,
// which copies the module next to this file as mod/LockEyesEyes.qml with the Quickshell import
// stubbed out (qmltestrunner has no Quickshell runtime).
//
// The underlay stands for the locker's Face: a full-surface MouseArea with hoverEnabled, whose
// hover position drives the locker's dot field. The module is loaded above it, last, like the
// locker's Loader. Hover moves everywhere and presses outside the bar must reach the underlay,
// while the module still senses the pointer. A click on the bar pokes the eyes and moves nothing.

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

        // GitHub #1045: far more clicks than the five that once knocked the bar off, then a drag.
        function test_2_the_bar_never_moves() {
            const it = probe.item;
            const rect = () => [it.hitX, it.hitY, it.hitW, it.hitH].join(" ");
            const before = rect();
            const at = hitCentre();
            for (let i = 0; i < 12; i++) {
                const seen = it.paints;
                mouseClick(top, at[0], at[1]);
                verify(!under.pressed, "a click on the bar is the bar's");
                tryVerify(() => it.paints > seen, 2000, "click " + i + " moves the eyes");
            }
            mousePress(top, at[0], at[1]);
            for (let i = 1; i <= 10; i++)
                mouseMove(top, at[0], at[1] + i * 40, -1, Qt.LeftButton);
            mouseRelease(top, at[0], at[1] + 400);
            wait(300);
            compare(rect(), before, "the bar did not move");
            verify(!it.faulted);
        }

        // The corner of the rectangle is outside the slanted outline: the locker's press.
        function test_3_the_corner_is_the_lockers() {
            mousePress(top, Math.ceil(probe.item.hitX) + 2, Math.floor(probe.item.hitH) - 2);
            verify(under.pressed);
            mouseRelease(top, Math.ceil(probe.item.hitX) + 2, Math.floor(probe.item.hitH) - 2);
        }

        function test_4_press_outside_then_drag() {
            mousePress(top, 100, 600);
            verify(under.pressed, "a press outside the bar reaches the underlay");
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

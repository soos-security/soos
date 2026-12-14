// The lock-screen eyes band (GitHub #840, Docs/LOCKSCREEN_WIDGET.md section 14): the controller
// and the band of PR A. The locker loads this file through its own constant file: URL, gated on
// SOOS_LOCK_EYES and on the eyes setting, on the main monitor only, and sets `feed` with a
// Binding. Everything else runs in the shared core (core/*.mjs).
//
// Safety (spec sections 5.7, 5.10, 8): no item takes the keyboard; the only input items are a
// passive HoverHandler and one left-button MouseArea over the module; no network, sound, file
// write or process; the band repaints only from the frame timer; any exception in the core or
// the painter hides the band and stops both timers for the rest of this lock.

import QtQuick
import Quickshell
import "core/index.mjs" as Core

Item {
    id: root

    // The feed object (state, remoteView, alarm, eyes), set by the locker's Binding.
    property var feed: null

    readonly property bool reduced: Quickshell.env("SOOS_REDUCE_MOTION") === "1"
    readonly property int density: root.feed ? root.feed.eyes : 0
    readonly property string feedKey: root.feed ? (root.feed.state + "|" + root.feed.remoteView + "|" + root.feed.alarm + "|" + root.feed.eyes) : ""
    property bool faulted: false
    readonly property bool active: root.density > 0 && !root.faulted && root.visible

    readonly property real bandW: Math.max(280, Math.min(960, root.width * 0.44))
    readonly property real bandH: root.bandW / 7.6

    property var ctrl: null
    property var shape: null
    property var lastFrame: null
    // What the next paint draws (Core.planPaint): null when nothing visible changed.
    property var plan: null
    // One device pixel in band units: partial repaints put their edges on this grid.
    readonly property real pixel: 1 / Math.max(1, band.Screen.devicePixelRatio || 1)
    property real elapsedMs: 0
    property int frameMs: 0
    property bool clockOn: false
    property real stepCost: 0
    property int paints: 0

    property var wall: null
    property var pointer: null
    property int pendingPokes: 0
    property int pendingStrokes: 0
    property int pendingRejected: 0
    property bool pendingUnlock: false

    // Locker hooks: no argument, no content, never awaited.
    function passwordRejected() {
        root.pendingRejected = Math.min(root.pendingRejected + 1, 3);
        root.nudge();
    }
    function unlocking() {
        root.pendingUnlock = true;
        root.nudge();
    }
    function keystroke() {
        root.pendingStrokes = Math.min(root.pendingStrokes + 1, 7);
        root.nudge();
    }

    function repaintAll() {
        if (!root.ctrl || root.faulted)
            return;
        try {
            Core.invalidatePaint(root.ctrl);
        } catch (e) {
            root.fault();
            return;
        }
        root.step(0);
    }

    function fault() {
        root.faulted = true;
        root.ctrl = null;
        root.lastFrame = null;
    }

    function readWall() {
        const d = new Date();
        root.wall = { month: d.getMonth() + 1, day: d.getDate(), hour: d.getHours(), minute: d.getMinutes() };
    }

    function rebuild() {
        root.ctrl = null;
        root.lastFrame = null;
        root.frameMs = 0;
        root.clockOn = false;
        if (!root.active || root.width <= 0 || root.height <= 0)
            return;
        try {
            root.shape = Core.moduleShape(root.bandW, root.bandH);
            root.ctrl = Core.createController({
                seed: Date.now(),
                reduced: root.reduced,
                density: root.density,
                W: root.bandW,
                H: root.bandH,
                surfaceW: root.width,
                surfaceH: root.height
            });
            root.elapsedMs = 0;
            root.readWall();
        } catch (e) {
            root.fault();
            return;
        }
        root.step(0);
    }

    function input() {
        const f = root.feed;
        const out = {
            feed: f ? { state: f.state, remoteView: f.remoteView, alarm: f.alarm, eyes: f.eyes } : null,
            wall: root.wall,
            pointer: root.pointer,
            pokes: root.pendingPokes,
            keystrokes: root.pendingStrokes,
            passwordRejected: root.pendingRejected,
            unlocking: root.pendingUnlock
        };
        root.pendingPokes = 0;
        root.pendingStrokes = 0;
        root.pendingRejected = 0;
        root.pendingUnlock = false;
        return out;
    }

    // One simulation step of `advanceMs` and a repaint request.
    function step(advanceMs) {
        if (!root.ctrl || root.faulted)
            return;
        const start = Date.now();
        try {
            root.elapsedMs += advanceMs;
            Core.tick(root.ctrl, root.elapsedMs, root.input());
            // The core's watchdog may have faulted it: remove the band, no further frame.
            if (Core.faulted(root.ctrl)) {
                root.fault();
                return;
            }
            root.lastFrame = Core.frame(root.ctrl, root.elapsedMs);
            root.plan = Core.planPaint(root.ctrl, root.lastFrame, root.elapsedMs, root.pixel);
            root.frameMs = Core.frameInterval(root.ctrl, root.elapsedMs);
            root.clockOn = Core.clockTimerActive(root.ctrl, root.elapsedMs);
        } catch (e) {
            root.fault();
            return;
        }
        root.stepCost = Date.now() - start;
        // Only a visible change repaints (and so makes the locker's window draw a frame).
        if (root.plan !== null)
            band.requestPaint();
    }

    // An input while the frame timer is stopped (deep sleep) runs one step at once.
    function nudge() {
        if (root.ctrl && !root.faulted && root.frameMs === 0)
            root.step(0);
    }

    onActiveChanged: root.rebuild()
    onDensityChanged: root.rebuild()
    onWidthChanged: root.rebuild()
    onHeightChanged: root.rebuild()
    onFeedKeyChanged: root.nudge()
    Component.onCompleted: root.rebuild()

    Timer {
        id: frameTimer
        interval: Math.max(33, root.frameMs)
        repeat: true
        running: root.ctrl !== null && !root.faulted && root.frameMs > 0
        onTriggered: root.step(frameTimer.interval)
    }

    Timer {
        id: clockTimer
        interval: 1000
        repeat: true
        running: root.ctrl !== null && !root.faulted && root.clockOn
        onTriggered: root.readWall()
    }

    HoverHandler {
        id: hover
        acceptedButtons: Qt.NoButton
        onPointChanged: {
            if (!hover.hovered)
                return;
            const p = hover.point.position;
            if (isFinite(p.x) && isFinite(p.y)) {
                root.pointer = { x: p.x, y: p.y };
                root.nudge();
            }
        }
    }

    Canvas {
        id: band
        x: Math.round((root.width - root.bandW) / 2)
        y: 0
        z: 1
        width: root.bandW
        height: root.bandH
        visible: root.ctrl !== null && !root.faulted
        renderStrategy: Canvas.Cooperative
        renderTarget: Canvas.Image
        // A canvas that lost or resized its image is painted whole again.
        onCanvasSizeChanged: root.repaintAll()
        onAvailableChanged: root.repaintAll()
        onVisibleChanged: root.repaintAll()
        onPaint: {
            if (!root.ctrl || !root.lastFrame || !root.plan || root.faulted)
                return;
            const start = Date.now();
            try {
                const ctx = band.getContext("2d");
                if (root.plan.full)
                    Core.paintBand(ctx, root.lastFrame);
                else
                    Core.paintPartial(ctx, root.lastFrame, root.plan);
                Core.paintedFrame(root.ctrl, root.lastFrame, root.elapsedMs);
                root.plan = null;
                Core.reportFrameCost(root.ctrl, root.stepCost + (Date.now() - start));
                // Five slow frames at 10 fps after the first five: the band goes for this lock.
                if (Core.faulted(root.ctrl)) {
                    root.fault();
                    return;
                }
                root.paints = Math.min(root.paints + 1, 1000000);
            } catch (e) {
                root.fault();
            }
        }
    }

    MouseArea {
        x: band.x
        y: band.y
        z: 2
        width: band.width
        height: band.height
        enabled: band.visible
        acceptedButtons: Qt.LeftButton
        preventStealing: false
        hoverEnabled: false
        onClicked: mouse => {
            if (root.shape && Core.insideModule(mouse.x, mouse.y, root.shape)) {
                root.pendingPokes = Math.min(root.pendingPokes + 1, 5);
                root.nudge();
            }
        }
    }
}

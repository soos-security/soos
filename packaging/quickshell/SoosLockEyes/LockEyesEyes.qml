// The lock-screen eyes band and its padlock companion (GitHub #840, Docs/LOCKSCREEN_WIDGET.md
// section 14): the band controller of PR A and the stage of the mascot (PR B1a). The locker
// loads this file through its own constant file: URL, gated on SOOS_LOCK_EYES and on the eyes
// setting, on the main monitor only, and sets `feed` (and optionally `keepOut`) with a Binding.
// Everything else runs in the shared core (core/*.mjs).
//
// Safety (spec AI/architect_spec_lock_eyes_mascot.md sections 3, 9; auditor constraints of PR A
// and B1a): no item takes the keyboard; the only input items are a passive HoverHandler and one
// left-button MouseArea whose rectangle follows the stage, which refuses every press outside
// the mascot (it reaches the locker unchanged); no network, sound, file write or child program;
// the canvas repaints only from a step; any exception in the core or the painter hides the
// canvas and stops every timer for the rest of this lock.

import QtQuick
import Quickshell
import "core/index.mjs" as Core

Item {
    id: root

    // The feed object (state, remoteView, alarm, eyes), set by the locker's Binding.
    property var feed: null
    // Optional: at most 4 rectangles {x, y, w, h, kind} (surface coordinates) the companion
    // keeps clear, set by the locker's Binding; the central 50 % x 50 % when none is valid.
    property var keepOut: []
    // Set by the locker's author when it calls the three hooks below (giant mode, PR C).
    property bool lockerHooks: false
    // Only the offscreen probe sets this (scripts/lock_eyes_mascot_qml_check.sh); lockers never do.
    property bool probe: false

    readonly property bool reduced: Quickshell.env("SOOS_REDUCE_MOTION") === "1"
    readonly property int density: root.feed ? root.feed.eyes : 0
    readonly property string feedKey: root.feed ? (root.feed.state + "|" + root.feed.remoteView + "|" + root.feed.alarm + "|" + root.feed.eyes) : ""
    property bool faulted: false
    readonly property bool active: root.density > 0 && !root.faulted && root.visible

    readonly property real bandW: Math.max(280, Math.min(960, root.width * 0.44))
    readonly property real bandH: root.bandW / 7.6

    property var ctrl: null
    property var stage: null
    property var lastFrame: null
    property var lastStageFrame: null
    // What the next paint draws (Core.planPaint / Core.planStage): null when nothing visible changed.
    property var plan: null
    property var stagePlan: null
    // One device pixel in surface units: partial repaints put their edges on this grid.
    readonly property real pixel: 1 / Math.max(1, band.Screen.devicePixelRatio || 1)
    property real elapsedMs: 0
    property int frameMs: 0
    property int stageMs: 0
    // The frame timer runs at the smaller non-zero interval of the band and the stage.
    readonly property int tickMs: (root.frameMs > 0 && root.stageMs > 0) ? Math.min(root.frameMs, root.stageMs) : Math.max(root.frameMs, root.stageMs)
    property bool clockOn: false
    property real stepCost: 0
    property real bandCost: 0
    property real stageCost: 0
    property int paints: 0
    property int stagePaints: 0
    property string stageMode: "notch"
    property bool stepping: false
    property bool stepAgain: false

    // The Canvas and MouseArea rectangles, applied from step() only (Core.stageCanvasRect and
    // Core.stageHitRect): the band in "notch" mode, squares around the walker in "companion".
    property real canvasX: 0
    property real canvasY: 0
    // Where the Canvas item is shown: the origin of the last paint, applied once Qt has shown it.
    // With Canvas.Cooperative a new position is applied at once but the new image a frame later,
    // so a Canvas moved with its paint showed a clipped, offset companion while it flew. The size
    // cannot wait (the image must be resized before it is painted): on a resize (a mode switch,
    // a morph) the resized Canvas shows at its old place for one frame, accepted.
    property real shownX: 0
    property real shownY: 0
    property real paintX: 0
    property real paintY: 0
    property real canvasW: 0
    property real canvasH: 0
    property real hitX: 0
    property real hitY: 0
    property real hitW: 0
    property real hitH: 0

    property var wall: null
    property var pointer: null
    property var queue: Core.createPointerQueue()
    property real lastPressX: 0
    property real lastPressY: 0
    property int pendingStrokes: 0
    property int pendingRejected: 0
    property bool pendingUnlock: false

    // Locker hooks: no argument, no content, never awaited; each body is one try block.
    function passwordRejected() {
        try {
            root.pendingRejected = Math.min(root.pendingRejected + 1, 3);
            root.nudge();
        } catch (e) {}
    }
    function unlocking() {
        try {
            root.pendingUnlock = true;
            root.nudge();
        } catch (e) {}
    }
    function keystroke() {
        try {
            root.pendingStrokes = Math.min(root.pendingStrokes + 1, 7);
            keyBackstop.restart();
            if (root.stage !== null && Core.stageMode(root.stage) !== "notch")
                root.step(0);
            else
                root.nudge();
        } catch (e) {}
    }

    // Probe only: five synthesized taps on the notch through the pointer queue.
    function debugFall() {
        if (root.probe !== true)
            return;
        try {
            const x = root.width / 2;
            const y = root.bandH * 0.35;
            const t = Date.now();
            for (let i = 0; i < 5; i++) {
                Core.pushPointerEvent(root.queue, { type: "press", x: x, y: y, t: t + i * 2 });
                Core.pushPointerEvent(root.queue, { type: "release", x: x, y: y, t: t + i * 2 + 1 });
            }
            root.step(0);
        } catch (e) {
            root.fault();
        }
    }

    function repaintAll() {
        if (!root.ctrl || root.faulted)
            return;
        try {
            Core.invalidatePaint(root.ctrl);
            if (root.stage !== null)
                Core.invalidateStagePaint(root.stage);
        } catch (e) {
            root.fault();
            return;
        }
        root.step(0);
    }

    function fault() {
        root.faulted = true;
        root.ctrl = null;
        root.stage = null;
        root.lastFrame = null;
        root.lastStageFrame = null;
        root.plan = null;
        root.stagePlan = null;
        keyBackstop.stop();
    }

    function readWall() {
        const d = new Date();
        root.wall = { month: d.getMonth() + 1, day: d.getDate(), hour: d.getHours(), minute: d.getMinutes() };
    }

    function rebuild() {
        root.ctrl = null;
        root.stage = null;
        root.lastFrame = null;
        root.lastStageFrame = null;
        root.plan = null;
        root.stagePlan = null;
        root.frameMs = 0;
        root.stageMs = 0;
        root.clockOn = false;
        root.stageMode = "notch";
        if (!root.active || root.width <= 0 || root.height <= 0)
            return;
        try {
            const seed = Date.now();
            root.ctrl = Core.createController({
                seed: seed,
                reduced: root.reduced,
                density: root.density,
                W: root.bandW,
                H: root.bandH,
                surfaceW: root.width,
                surfaceH: root.height
            });
            root.stage = Core.createStage({
                seed: seed,
                reduced: root.reduced,
                density: root.density,
                bandW: root.bandW,
                bandH: root.bandH,
                surfaceW: root.width,
                surfaceH: root.height
            });
            root.queue = Core.createPointerQueue();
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
            pointerInside: hover.hovered,
            events: Core.takePointerEvents(root.queue),
            keepOut: root.keepOut,
            lockerHooks: root.lockerHooks,
            keystrokes: root.pendingStrokes,
            passwordRejected: root.pendingRejected,
            unlocking: root.pendingUnlock
        };
        root.pendingStrokes = 0;
        root.pendingRejected = 0;
        root.pendingUnlock = false;
        return out;
    }

    // One simulation step of `advanceMs` and a repaint request. Not re-entrant: a nested call
    // (a geometry change inside a step, a hook) asks for one more step at the end, never more.
    function step(advanceMs) {
        if (!root.ctrl || root.faulted)
            return;
        if (root.stepping) {
            root.stepAgain = true;
            return;
        }
        root.stepping = true;
        let advance = advanceMs;
        for (let pass = 0; pass < 2; pass++) {
            // bound: the step and at most one step again
            root.stepAgain = false;
            const start = Date.now();
            try {
                root.elapsedMs += advance;
                // The stage takes the pointer queue and the fall request, then the band ticks.
                const bandInput = Core.stageTick(root.stage, root.ctrl, root.elapsedMs, root.input());
                const mid = Date.now();
                Core.tick(root.ctrl, root.elapsedMs, bandInput);
                // The core's watchdog may have faulted it: remove the canvas, no further frame.
                if (Core.faulted(root.ctrl)) {
                    root.fault();
                    break;
                }
                const mode = Core.stageMode(root.stage);
                // The band's frame is built and planned only while the band is shown.
                if (mode === "notch") {
                    root.lastFrame = Core.frame(root.ctrl, root.elapsedMs);
                    root.plan = Core.planPaint(root.ctrl, root.lastFrame, root.elapsedMs, root.pixel);
                } else {
                    root.lastFrame = null;
                    root.plan = null;
                }
                root.frameMs = Core.frameInterval(root.ctrl, root.elapsedMs);
                root.clockOn = Core.clockTimerActive(root.ctrl, root.elapsedMs);
                root.bandCost = Date.now() - mid;
                const r = Core.stageCanvasRect(root.stage);
                const h = Core.stageHitRect(root.stage);
                root.stageMode = mode;
                root.canvasX = r.x;
                root.canvasY = r.y;
                root.canvasW = r.w;
                root.canvasH = r.h;
                root.hitX = h.x;
                root.hitY = h.y;
                root.hitW = h.w;
                root.hitH = h.h;
                if (mode !== "notch") {
                    root.lastStageFrame = Core.stageFrame(root.stage, root.elapsedMs);
                    root.stagePlan = Core.planStage(root.stage, root.lastStageFrame, root.elapsedMs, root.pixel);
                } else {
                    root.lastStageFrame = null;
                    root.stagePlan = null;
                }
                root.stageMs = Core.stageInterval(root.stage, root.elapsedMs);
                root.stageCost = Math.max(0, Date.now() - start - root.bandCost);
            } catch (e) {
                root.fault();
                break;
            }
            root.stepCost = Date.now() - start;
            // Only a visible change repaints (and so makes the locker's window draw a frame).
            if (root.stageMode === "notch") {
                if (root.plan !== null)
                    band.requestPaint();
            } else if (root.stagePlan !== null) {
                band.requestPaint();
            }
            if (!root.stepAgain)
                break;
            advance = 0;
        }
        root.stepping = false;
    }

    // An input while the frame timer is stopped (deep sleep) runs one step at once.
    function nudge() {
        if (root.ctrl && !root.faulted && root.tickMs === 0)
            root.step(0);
    }

    // Surface coordinates of a MouseArea point; null when not finite.
    function surfacePoint(mx, my) {
        const p = area.mapToItem(root, mx, my);
        return isFinite(p.x) && isFinite(p.y) ? p : null;
    }

    onActiveChanged: root.rebuild()
    onDensityChanged: root.rebuild()
    onWidthChanged: root.rebuild()
    onHeightChanged: root.rebuild()
    onFeedKeyChanged: root.nudge()
    Component.onCompleted: root.rebuild()

    Timer {
        id: frameTimer
        interval: Math.max(33, root.tickMs)
        repeat: true
        running: root.ctrl !== null && !root.faulted && root.tickMs > 0
        onTriggered: root.step(frameTimer.interval)
    }

    Timer {
        id: clockTimer
        interval: 1000
        repeat: true
        running: root.ctrl !== null && !root.faulted && root.clockOn
        onTriggered: root.readWall()
    }

    // Backstop of the giant wall (PR C): still giant 1 s after a keystroke removes the canvas.
    Timer {
        id: keyBackstop
        interval: 1000
        repeat: false
        onTriggered: {
            try {
                if (root.stage !== null && Core.stageMode(root.stage) === "giant")
                    root.fault();
            } catch (e) {
                root.fault();
            }
        }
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
        // The band rectangle in "notch" mode; in "companion" mode a square around the walker
        // that follows it (the stage painters take its origin).
        x: root.shownX
        y: root.shownY
        z: 1
        width: root.canvasW
        height: root.canvasH
        visible: root.ctrl !== null && !root.faulted
        renderStrategy: Canvas.Cooperative
        renderTarget: Canvas.Image
        // A canvas that lost or resized its image is painted whole again.
        onCanvasSizeChanged: root.repaintAll()
        onAvailableChanged: root.repaintAll()
        onVisibleChanged: root.repaintAll()
        onPainted: {
            root.shownX = root.paintX;
            root.shownY = root.paintY;
        }
        onPaint: {
            if (!root.ctrl || root.faulted)
                return;
            root.paintX = root.canvasX;
            root.paintY = root.canvasY;
            const start = Date.now();
            try {
                const ctx = band.getContext("2d");
                if (root.stageMode === "notch") {
                    if (!root.lastFrame || !root.plan)
                        return;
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
                    return;
                }
                if (!root.stage || !root.lastStageFrame || !root.stagePlan)
                    return;
                const before = Core.stageMode(root.stage);
                // The painters draw in surface coordinates; the Canvas sits at (canvasX, canvasY).
                if (root.stagePlan.full)
                    Core.paintStage(ctx, root.lastStageFrame, root.canvasX, root.canvasY);
                else
                    Core.paintStagePartial(ctx, root.lastStageFrame, root.stagePlan, root.canvasX, root.canvasY);
                Core.stageDone(root.stage, root.lastStageFrame, root.elapsedMs);
                root.stagePlan = null;
                const paintMs = Date.now() - start;
                // The band's own cost only (hidden: no band paint), so PR A's watchdog never fires
                // on the walker; then the stage cost feeds the stage watchdog.
                Core.reportFrameCost(root.ctrl, root.bandCost);
                if (Core.faulted(root.ctrl)) {
                    root.fault();
                    return;
                }
                Core.reportStageCost(root.stage, root.stageCost + paintMs);
                root.stagePaints = Math.min(root.stagePaints + 1, 1000000);
                // The stage watchdog sent the walker home inside this paint: resize outside it.
                if (Core.stageMode(root.stage) !== before)
                    Qt.callLater(root.step, 0);
            } catch (e) {
                root.fault();
            }
        }
    }

    MouseArea {
        id: area
        x: root.hitX
        y: root.hitY
        z: 2
        width: root.hitW
        height: root.hitH
        enabled: !root.faulted && root.stage !== null && band.visible
        acceptedButtons: Qt.LeftButton
        preventStealing: false
        hoverEnabled: false
        onPressed: mouse => {
            mouse.accepted = false;
            try {
                const p = root.surfacePoint(mouse.x, mouse.y);
                if (p === null || root.stage === null)
                    return;
                mouse.accepted = Core.stageAccepts(root.stage, p.x, p.y) === true;
                if (!mouse.accepted)
                    return;
                root.lastPressX = p.x;
                root.lastPressY = p.y;
                if (Core.pushPointerEvent(root.queue, { type: "press", x: p.x, y: p.y, t: Date.now() }))
                    root.step(0);
            } catch (e) {
                mouse.accepted = false;
                root.fault();
            }
        }
        onPositionChanged: mouse => {
            try {
                const p = root.surfacePoint(mouse.x, mouse.y);
                if (p === null)
                    return;
                root.lastPressX = p.x;
                root.lastPressY = p.y;
                if (Core.pushPointerEvent(root.queue, { type: "move", x: p.x, y: p.y, t: Date.now() }))
                    root.step(0);
            } catch (e) {
                root.fault();
            }
        }
        onReleased: mouse => {
            try {
                const p = root.surfacePoint(mouse.x, mouse.y);
                const x = p === null ? root.lastPressX : p.x;
                const y = p === null ? root.lastPressY : p.y;
                if (Core.pushPointerEvent(root.queue, { type: "release", x: x, y: y, t: Date.now() }))
                    root.step(0);
            } catch (e) {
                root.fault();
            }
        }
        onCanceled: {
            try {
                if (Core.pushPointerEvent(root.queue, { type: "cancel", x: root.lastPressX, y: root.lastPressY, t: Date.now() }))
                    root.step(0);
            } catch (e) {
                root.fault();
            }
        }
    }
}

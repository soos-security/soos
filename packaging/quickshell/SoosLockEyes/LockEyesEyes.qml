// The lock-screen eyes (GitHub #840 and #1045, Docs/LOCKSCREEN_WIDGET.md section 14): a fixed bar
// of LED dots at the top edge, with two eyes. It never moves. The locker loads this file through
// its own constant file: URL, gated on SOOS_LOCK_EYES and on the eyes setting, on the main monitor
// only, and sets `feed` with a Binding. Everything else runs in the shared core (core/*.mjs).
//
// Safety: no item takes the keyboard; the only input items are a passive, non-blocking
// HoverHandler on the window's content item (it never hides hover from the locker) and one
// left-button MouseArea over the bar, which refuses every press outside the bar's outline (it
// reaches the locker unchanged); no network, sound, file write or child program; the canvas
// repaints only from a step; any exception in the core or the painter hides the canvas and stops
// every timer for the rest of this lock.

import QtQuick
import Quickshell
import "core/index.mjs" as Core

Item {
    id: root

    // The feed object (state, remoteView, alarm, eyes), set by the locker's Binding.
    property var feed: null
    // The colours of the bar: the soos design, or the desktop's own (Qt palette) when true.
    property bool systemColours: false
    // Accepted for the lockers written before GitHub #1045 and without effect: they served the
    // companion and the giant wall, which are gone.
    property var keepOut: []
    property bool lockerHooks: false

    readonly property bool reduced: Quickshell.env("SOOS_REDUCE_MOTION") === "1"
    readonly property int density: root.feed ? root.feed.eyes : 0
    readonly property string feedKey: root.feed ? (root.feed.state + "|" + root.feed.remoteView + "|" + root.feed.alarm + "|" + root.feed.eyes + "|" + root.feed.face) : ""
    property bool faulted: false
    readonly property bool active: root.density > 0 && !root.faulted && root.visible

    readonly property real bandW: Math.max(280, Math.min(960, root.width * 0.44))
    readonly property real bandH: root.bandW / 7.6
    readonly property real bandX: (root.width - root.bandW) / 2

    // The rectangle of the MouseArea (surface units).
    readonly property alias hitX: area.x
    readonly property alias hitY: area.y
    readonly property alias hitW: area.width
    readonly property alias hitH: area.height

    // One text per set of desktop colours, so that a theme change repaints once.
    readonly property string osColours: root.systemColours ? (os.window + "|" + os.windowText + "|" + (os.accent !== undefined ? os.accent : os.highlight)) : ""

    property var ctrl: null
    property var lastFrame: null
    // What the next paint draws (Core.planPaint): null when nothing visible changed.
    property var plan: null
    // One device pixel in surface units: partial repaints put their edges on this grid.
    readonly property real pixel: 1 / Math.max(1, band.Screen.devicePixelRatio || 1)
    property real elapsedMs: 0
    // The interval of the frame timer; 0 in deep sleep.
    property int frameMs: 0
    property bool clockOn: false
    property real stepCost: 0
    property int paints: 0
    property bool stepping: false
    property bool stepAgain: false

    property var wall: null
    property var pointer: null
    property var tap: Core.createTap()
    property int pendingPokes: 0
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
            root.nudge();
        } catch (e) {}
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
        root.plan = null;
    }

    function readWall() {
        const d = new Date();
        root.wall = { month: d.getMonth() + 1, day: d.getDate(), hour: d.getHours(), minute: d.getMinutes() };
    }

    function paletteNow() {
        if (root.osColours === "")
            return Core.BRAND;
        const c = root.osColours.split("|");
        return Core.systemPalette({ surface: c[0], text: c[1], accent: c[2] });
    }

    function rebuild() {
        root.ctrl = null;
        root.lastFrame = null;
        root.plan = null;
        root.frameMs = 0;
        root.clockOn = false;
        if (!root.active || root.width <= 0 || root.height <= 0)
            return;
        try {
            root.ctrl = Core.createController({
                seed: Date.now(),
                reduced: root.reduced,
                density: root.density,
                W: root.bandW,
                H: root.bandH,
                surfaceW: root.width,
                surfaceH: root.height,
                palette: root.paletteNow()
            });
            root.tap = Core.createTap();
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
            feed: f ? { state: f.state, remoteView: f.remoteView, alarm: f.alarm, eyes: f.eyes, face: f.face } : null,
            wall: root.wall,
            pointer: root.pointer,
            pointerInside: root.pointerInside,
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
                Core.tick(root.ctrl, root.elapsedMs, root.input());
                // The core's watchdog may have faulted it: remove the canvas, no further frame.
                if (Core.faulted(root.ctrl)) {
                    root.fault();
                    break;
                }
                root.lastFrame = Core.frame(root.ctrl, root.elapsedMs);
                root.plan = Core.planPaint(root.ctrl, root.lastFrame, root.elapsedMs, root.pixel);
                root.frameMs = Core.frameInterval(root.ctrl, root.elapsedMs);
                root.clockOn = Core.clockTimerActive(root.ctrl, root.elapsedMs);
                root.stepCost = Date.now() - start;
            } catch (e) {
                root.fault();
                break;
            }
            // Only a visible change repaints (and so makes the locker's window draw a frame).
            if (root.plan !== null)
                band.requestPaint();
            if (!root.stepAgain)
                break;
            advance = 0;
        }
        root.stepping = false;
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
    onOsColoursChanged: {
        if (!root.ctrl || root.faulted)
            return;
        try {
            Core.setPalette(root.ctrl, root.paletteNow());
        } catch (e) {
            root.fault();
            return;
        }
        root.repaintAll();
    }
    Component.onCompleted: root.rebuild()

    SystemPalette {
        id: os
        colorGroup: SystemPalette.Active
    }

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

    // Passive pointer sense that never blocks the locker's own hover (owner report of
    // 2026-12-16): Qt Quick delivers hover along one parent chain only, so a HoverHandler on this
    // item, blocking or not, hid every hover and move from the locker items under the module
    // (its dot field that follows the pointer). Parented to the window's content item, the
    // common ancestor of the module and the locker, it is hovered together with whatever the
    // locker hovers. Its position is mapped back to this item; it goes back under this item when
    // the module is destroyed (the locker's Loader may unload it), so nothing outlives it.
    HoverHandler {
        id: hover
        parent: root.Window.contentItem !== null ? root.Window.contentItem : root
        acceptedButtons: Qt.NoButton
        blocking: false
        enabled: !root.faulted
        onPointChanged: {
            if (!root.pointerInside)
                return;
            try {
                const q = hover.point.position;
                const p = hover.parent === root ? q : root.mapFromItem(hover.parent, q.x, q.y);
                if (isFinite(p.x) && isFinite(p.y)) {
                    root.pointer = { x: p.x, y: p.y };
                    root.nudge();
                }
            } catch (e) {
                root.fault();
            }
        }
    }

    // Whether the pointer hovers this item (the handler sits on the window's content item).
    readonly property bool pointerInside: {
        if (!hover.hovered)
            return false;
        const q = hover.point.position;
        const p = hover.parent === root ? q : root.mapFromItem(hover.parent, q.x, q.y);
        return isFinite(p.x) && isFinite(p.y) && p.x >= 0 && p.y >= 0 && p.x < root.width && p.y < root.height;
    }

    Component.onDestruction: hover.parent = root

    Canvas {
        id: band
        x: root.bandX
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
            if (!root.ctrl || root.faulted || !root.lastFrame || !root.plan)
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
                // Five slow frames at 10 fps after the first five: the bar goes for this lock.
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

    // Clicks on the bar, in its own coordinates (the area and the canvas are the same rectangle).
    MouseArea {
        id: area
        x: band.x
        y: band.y
        z: 2
        width: band.width
        height: band.height
        enabled: !root.faulted && root.ctrl !== null
        acceptedButtons: Qt.LeftButton
        preventStealing: false
        hoverEnabled: false
        onPressed: mouse => {
            mouse.accepted = false;
            try {
                mouse.accepted = Core.tapAccepts(mouse.x, mouse.y, area.width, area.height) === true;
                if (mouse.accepted)
                    Core.tapPress(root.tap, mouse.x, mouse.y);
            } catch (e) {
                mouse.accepted = false;
                root.fault();
            }
        }
        onPositionChanged: mouse => {
            try {
                Core.tapMove(root.tap, mouse.x, mouse.y);
            } catch (e) {
                root.fault();
            }
        }
        onReleased: mouse => {
            try {
                if (Core.tapRelease(root.tap, mouse.x, mouse.y)) {
                    root.pendingPokes = Math.min(root.pendingPokes + 1, 5);
                    root.step(0);
                }
            } catch (e) {
                root.fault();
            }
        }
        onCanceled: {
            try {
                Core.tapCancel(root.tap);
            } catch (e) {
                root.fault();
            }
        }
    }
}

// The lock-screen eyes band and its padlock companion (GitHub #840, Docs/LOCKSCREEN_WIDGET.md
// section 14): the band controller of PR A and the stage of the mascot (PR B1a). The locker
// loads this file through its own constant file: URL, gated on SOOS_LOCK_EYES and on the eyes
// setting, on the main monitor only, and sets `feed` (and optionally `keepOut`) with a Binding.
// Everything else runs in the shared core (core/*.mjs).
//
// Safety (spec AI/architect_spec_lock_eyes_mascot.md sections 3, 9; auditor constraints of PR A
// and B1a): no item takes the keyboard; the only input items are a passive, non-blocking
// HoverHandler on the window's content item (it never hides hover from the locker) and one
// left-button MouseArea whose rectangle follows the stage, which refuses every press outside
// the mascot (it reaches the locker unchanged); no network, sound, file write or child program;
// the canvas repaints only from a step; any exception in the core or the painter hides the
// canvas and stops every timer for the rest of this lock.
//
// Once the band falls off, the padlock companion is the reference mockup's own code (core
// mascot*.mjs) drawn by a GPU dot renderer: one pooled Image per dot sharing a disc texture,
// the body plate a Shape, the sleepy "z" a Text, all moved by property changes from step()
// (Docs/LOCKSCREEN_WIDGET.md section 14.7). The stage keeps the notch and its pokes.
//
// Giant mode (PR C, section 14.9): pulled down out of the notch like a blind, the eyes fill a
// pinned LED wall over the whole screen (the field included, owner ruling M10). Its dots are the
// same pooled Images in a lattice item that moves and scales with the wall (core/wall.mjs), so a
// pinned wall changes only the dots that change. Only for a locker that declares `lockerHooks`;
// the first key, a wrong password, unlocking or a new feed state shrink or remove it, and the
// module still never sees a key: the locker calls keystroke().

import QtQuick
import QtQuick.Shapes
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
    // Whether the companion's drawing is cut on the keep-out rectangles. Off on the lock screen
    // (owner ruling of 2026-12-16): the companion is always drawn whole, over everything; its
    // walks still keep clear of the rectangles (Docs/LOCKSCREEN_WIDGET.md section 14.7).
    property bool clipKeepOut: false
    // Only the offscreen probe sets this (scripts/lock_eyes_mascot_qml_check.sh); lockers never do.
    property bool probe: false

    readonly property bool reduced: Quickshell.env("SOOS_REDUCE_MOTION") === "1"
    readonly property int density: root.feed ? root.feed.eyes : 0
    readonly property string feedKey: root.feed ? (root.feed.state + "|" + root.feed.remoteView + "|" + root.feed.alarm + "|" + root.feed.eyes + "|" + root.feed.face) : ""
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
    // While the companion is out it sets the pace alone (the band is hidden and only keeps its
    // moods); otherwise the smaller non-zero interval of the band and the stage.
    readonly property int tickMs: {
        if (root.portOut)
            return root.mascotMs;
        // The giant wall paces itself (the hidden band only keeps its moods).
        if (root.stageMode === "giant")
            return root.stageMs;
        let v = 0;
        for (const ms of [root.frameMs, root.stageMs]) {
            if (ms > 0 && (v === 0 || ms < v))
                v = ms;
        }
        return v;
    }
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

    // The padlock companion (Core.createMascot) and its GPU dot renderer.
    property var mascot: null
    property bool portOut: false
    property int mascotMs: 0
    // True while the companion moves (walking, flying, held, an active behaviour): it is then
    // stepped on every display frame by `motion` with the real frame time, not by the timer.
    property bool mascotSmooth: false
    readonly property var dotTex: Core.dotTextures()
    readonly property string fogTex: Core.fogTexture()
    // Giant mode, the pull and the paw (Core.stageWall): shown flags and the pools of core/wall.mjs.
    property bool wallOn: false
    property bool pawOn: false
    property var wallHolders: []
    property var wallItems: []
    property var wallPaths: []
    property int wallVersion: -1
    property real wallCost: 0
    // The wall animates (Core.wallSmooth): stepped on every display frame, as the companion.
    property bool wallSmooth: false
    // Per pool (Core.POOLS order): its container item and its Image items by slot.
    property var poolHolders: []
    property var poolItems: []
    property var textItems: []
    property var platePaths: []
    property var strokePaths: []
    property color plateFill: "#111113"
    property color plateStroke: "transparent"
    property real plateStrokeW: 1
    property int plateVersion: -1
    // The companion's own cost of the last step: the core (simulation, recording, plan) and the
    // item updates (ms; the bench reads them).
    property real mascotCost: 0
    property real applyCost: 0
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
            // Like keystroke(): the giant wall goes in this step, not at the next tick.
            if (root.stage !== null && Core.stageMode(root.stage) !== "notch")
                root.step(0);
            else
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

    // Probe only: a pull of the notch 40 % down the screen through the pointer queue.
    function debugGiant() {
        if (root.probe !== true)
            return;
        try {
            const x = root.width / 2;
            const y = root.bandH * 0.35;
            const t = Date.now();
            Core.pushPointerEvent(root.queue, { type: "press", x: x, y: y, t: t });
            Core.pushPointerEvent(root.queue, { type: "move", x: x, y: y + root.height * 0.2, t: t + 100 });
            root.step(0);
            Core.pushPointerEvent(root.queue, { type: "move", x: x, y: y + root.height * 0.4, t: t + 200 });
            Core.pushPointerEvent(root.queue, { type: "release", x: x, y: y + root.height * 0.4, t: t + 300 });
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
        root.mascot = null;
        root.portOut = false;
        root.mascotMs = 0;
        root.mascotSmooth = false;
        root.wallOn = false;
        root.pawOn = false;
        root.wallSmooth = false;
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
        root.mascot = null;
        root.portOut = false;
        root.mascotMs = 0;
        root.mascotSmooth = false;
        root.hidePools();
        root.hideWall();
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
            root.mascot = Core.createMascot({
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
        const events = Core.takePointerEvents(root.queue);
        // While the companion is out its pointer events are its own; the stage sees none.
        const out = {
            feed: f ? { state: f.state, remoteView: f.remoteView, alarm: f.alarm, eyes: f.eyes, face: f.face } : null,
            wall: root.wall,
            pointer: root.pointer,
            pointerInside: root.pointerInside,
            events: root.portOut ? [] : events,
            mascotEvents: root.portOut ? events : [],
            keepOut: root.keepOut,
            lockerHooks: root.lockerHooks,
            companion: root.portOut,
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
                // The band's fall request (its fifth poke, from the last step) peels the
                // companion off before the stage could take it: the stage stays on the notch.
                if (!root.portOut && Core.takeFallRequest(root.ctrl) && Core.mascotStart(root.mascot, root.ctrl, root.elapsedMs))
                    root.portOut = true;
                const inp = root.input();
                // The stage takes the pointer queue, then the band ticks.
                const bandInput = Core.stageTick(root.stage, root.ctrl, root.elapsedMs, inp);
                // An exception of the giant faulted the stage: the wall goes with the module.
                if (Core.stageFaulted(root.stage)) {
                    root.fault();
                    break;
                }
                const w0 = Date.now();
                root.applyWall(Core.stageWall(root.stage));
                root.wallCost = Date.now() - w0;
                const mid = Date.now();
                Core.tick(root.ctrl, root.elapsedMs, bandInput);
                // The core's watchdog may have faulted it: remove the canvas, no further frame.
                if (Core.faulted(root.ctrl)) {
                    root.fault();
                    break;
                }
                if (root.portOut) {
                    const m0 = Date.now();
                    const r = Core.mascotTick(root.mascot, root.elapsedMs, {
                        events: inp.mascotEvents,
                        pointer: inp.pointer,
                        pointerInside: inp.pointerInside,
                        keepOut: root.keepOut,
                        clipKeepOut: root.clipKeepOut,
                        wall: root.wall,
                        band: Core.bandState(root.ctrl)
                    });
                    if (Core.mascotFaulted(root.mascot)) {
                        root.fault();
                        break;
                    }
                    const m1 = Date.now();
                    root.mascotCost = m1 - m0;
                    if (r === "frame") {
                        root.applyMascot();
                        root.applyCost = Date.now() - m1;
                        root.stagePaints = Math.min(root.stagePaints + 1, 1000000);
                    } else if (r === "home" || !Core.mascotActive(root.mascot)) {
                        root.portOut = false;
                        root.hidePools();
                    }
                }
                root.mascotMs = Core.mascotInterval(root.mascot);
                root.mascotSmooth = root.portOut && Core.mascotSmooth(root.mascot);
                root.wallSmooth = !root.portOut && Core.wallSmooth(root.stage);
                const mode = root.portOut ? "companion" : Core.stageMode(root.stage);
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
                const h = root.portOut ? Core.mascotHitRect(root.mascot) : Core.stageHitRect(root.stage);
                root.stageMode = mode;
                root.canvasX = r.x;
                root.canvasY = r.y;
                root.canvasW = r.w;
                root.canvasH = r.h;
                root.hitX = h.x;
                root.hitY = h.y;
                root.hitW = h.w;
                root.hitH = h.h;
                if (mode === "companion" && !root.portOut) {
                    root.lastStageFrame = Core.stageFrame(root.stage, root.elapsedMs);
                    root.stagePlan = Core.planStage(root.stage, root.lastStageFrame, root.elapsedMs, root.pixel);
                } else {
                    root.lastStageFrame = null;
                    root.stagePlan = null;
                }
                root.stageMs = Core.stageInterval(root.stage, root.elapsedMs);
                root.stageCost = Math.max(0, Date.now() - start - root.bandCost);
                root.stepCost = Date.now() - start;
                if (root.portOut)
                    Core.reportMascotCost(root.mascot, root.stepCost);
                // The giant's watchdog (pitch, 15 fps, then the wall goes at once). Inside the
                // try: a throw here faults the module instead of leaving `stepping` stuck.
                if (root.stageMode === "giant") {
                    Core.reportStageCost(root.stage, root.stepCost);
                    if (Core.stageMode(root.stage) !== "giant") {
                        root.wallOn = Core.wallShown(root.stage);
                        root.applyWall(Core.stageWall(root.stage));
                        root.stageMode = Core.stageMode(root.stage);
                    }
                }
            } catch (e) {
                root.fault();
                break;
            }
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

    // Hides every pooled item of the companion (back home, a rebuild); the plan starts over.
    function hidePools() {
        for (let p = 0; p < root.poolItems.length; p++) {
            const items = root.poolItems[p];
            for (let i = 0; i < items.length; i++)
                items[i].visible = false;
            if (root.poolHolders[p])
                root.poolHolders[p].visible = false;
        }
        for (let i = 0; i < root.textItems.length; i++)
            root.textItems[i].visible = false;
        root.platePaths = [];
        root.strokePaths = [];
        root.plateVersion = -1;
    }

    // The Image of slot `s` of pool `p`, created on first use (at most the pool's cap).
    function poolItem(p, s) {
        const items = root.poolItems[p];
        const holder = root.poolHolders[p];
        if (!holder || s >= Core.POOLS[p].cap)
            return null;
        while (items.length <= s) {
            // bound: the pool's cap
            const it = dotComponent.createObject(holder, { visible: false });
            if (it === null)
                return null;
            items.push(it);
        }
        return items[s];
    }

    // Applies the companion's planned frame: three frame items, then only the changed dots,
    // the plate when it changed, and the "z" texts.
    function applyMascot() {
        const P = Core.mascotFrame(root.mascot);
        if (P === null)
            return;
        backFrame.x = P.back.x;
        backFrame.y = P.back.y;
        frontFrame.x = P.back.x;
        frontFrame.y = P.back.y;
        // The body (its plate and its offscreen picture of dots) on the device pixel grid.
        const px = root.pixel;
        bodyFrame.x = Math.round(P.body.x / px) * px;
        bodyFrame.y = Math.round(P.body.y / px) * px;
        bodyFrame.rotation = P.body.rot;
        const L = P.bodyLayer;
        bodyLayer.visible = L.show;
        bodyLayer.x = Math.round(L.x / px) * px;
        bodyLayer.y = Math.round(L.y / px) * px;
        bodyLayer.width = L.w;
        bodyLayer.height = L.h;
        for (let p = 0; p < P.pools.length && p < root.poolHolders.length; p++) {
            // bound: the fixed pools
            const pool = P.pools[p];
            const holder = root.poolHolders[p];
            // Body pools sit in the body's picture, at their place relative to it.
            const bx = pool.def.frame === "body" ? L.x : 0;
            const by = pool.def.frame === "body" ? L.y : 0;
            if (pool.def.layer) {
                holder.x = pool.ox + pool.rx - bx;
                holder.y = pool.oy + pool.ry - by;
                holder.width = pool.rw;
                holder.height = pool.rh;
                holder.opacity = pool.opacity;
                holder.tint = pool.tint;
            } else {
                holder.x = pool.ox - bx;
                holder.y = pool.oy - by;
            }
            holder.visible = pool.count > 0;
            const c = pool.changes;
            const n = pool.nChanges;
            for (let k = 0; k < n; k++) {
                // bound: the pool's cap, twice
                const o = k * Core.REC;
                const mask = c[o + 5];
                const it = root.poolItem(p, c[o]);
                if (it === null)
                    continue;
                if (mask & Core.M_HIDE) {
                    it.visible = false;
                    continue;
                }
                if (mask & Core.M_X)
                    it.x = c[o + 1];
                if (mask & Core.M_Y)
                    it.y = c[o + 2];
                if (mask & Core.M_SIZE) {
                    it.width = c[o + 3];
                    it.height = c[o + 3];
                }
                if (mask & Core.M_OPACITY)
                    it.opacity = c[o + 4];
                if (mask & Core.M_SHOW)
                    it.visible = true;
            }
        }
        const pl = P.plate;
        if (!pl.show) {
            if (root.plateVersion !== -1) {
                root.platePaths = [];
                root.strokePaths = [];
                root.plateVersion = -1;
            }
        } else if (pl.version !== root.plateVersion) {
            const paths = [];
            for (const piece of pl.pieces) {
                // bound: 16 pieces
                const pts = [];
                for (let i = 0; i + 1 < piece.length; i += 2)
                    pts.push(Qt.point(piece[i], piece[i + 1]));
                if (pts.length > 0)
                    pts.push(pts[0]);
                paths.push(pts);
            }
            root.plateFill = Qt.rgba(pl.fill[0] / 255, pl.fill[1] / 255, pl.fill[2] / 255, pl.fillAlpha);
            root.plateStroke = pl.stroke ? Qt.rgba(pl.strokeRgb[0] / 255, pl.strokeRgb[1] / 255, pl.strokeRgb[2] / 255, pl.strokeAlpha) : "transparent";
            root.plateStrokeW = pl.strokeWidth;
            root.platePaths = paths;
            root.strokePaths = pl.stroke ? paths : [];
            root.plateVersion = pl.version;
        }
        for (let i = 0; i < root.textItems.length; i++) {
            // bound: 8 texts
            const t = root.textItems[i];
            const d = i < P.texts.length ? P.texts[i] : null;
            if (d === null) {
                t.visible = false;
                continue;
            }
            t.text = d.text;
            t.font.pixelSize = Math.max(1, d.size);
            t.x = d.x;
            t.y = d.y - t.baselineOffset;
            t.opacity = d.opacity;
            t.visible = true;
        }
    }

    // Hides every item of the wall and the paw (a rebuild).
    function hideWall() {
        for (let p = 0; p < root.wallItems.length; p++) {
            const items = root.wallItems[p];
            for (let i = 0; i < items.length; i++)
                items[i].visible = false;
        }
        root.wallPaths = [];
        root.wallVersion = -1;
        root.wallOn = false;
        root.pawOn = false;
        root.wallSmooth = false;
    }

    // The Image of slot `s` of wall pool `p`, created on first use (at most the pool's cap).
    function wallItem(p, s) {
        const items = root.wallItems[p];
        const holder = root.wallHolders[p];
        if (!holder || s >= Core.WALL_POOLS[p].cap)
            return null;
        while (items.length <= s) {
            // bound: the pool's cap
            const it = dotComponent.createObject(holder.inner, { visible: false });
            if (it === null)
                return null;
            items.push(it);
        }
        return items[s];
    }

    // Applies the wall's planned changes (core/wall.mjs): the lattice item, the dim, the plate,
    // the fist and its fog, then only the changed dots of each pool.
    function applyWall(W) {
        if (W === null) {
            root.wallOn = false;
            root.pawOn = false;
            return;
        }
        root.wallOn = Core.wallShown(root.stage);
        root.pawOn = Core.pawShown(root.stage);
        wallDim.opacity = W.dimRect;
        wallLattice.x = W.lattice.x;
        wallLattice.y = W.lattice.y;
        wallLattice.scale = W.lattice.scale;
        wallHand.x = W.hand.x;
        wallHand.y = W.hand.y;
        wallHand.visible = W.hand.show;
        wallFog.visible = W.fog.show;
        wallFog.x = W.fog.x;
        wallFog.y = W.fog.y;
        wallFog.width = W.fog.size;
        wallFog.height = W.fog.size;
        if (!W.plate.show) {
            if (root.wallVersion !== -1) {
                root.wallPaths = [];
                root.wallVersion = -1;
            }
        } else if (W.plate.version !== root.wallVersion) {
            const paths = [];
            for (const piece of W.plate.pieces) {
                // bound: one outline
                const pts = [];
                for (let i = 0; i + 1 < piece.length; i += 2)
                    pts.push(Qt.point(piece[i], piece[i + 1]));
                if (pts.length > 0)
                    pts.push(pts[0]);
                paths.push(pts);
            }
            root.wallPaths = paths;
            root.wallVersion = W.plate.version;
        }
        for (let p = 0; p < W.pools.length && p < root.wallHolders.length; p++) {
            // bound: the fixed wall pools
            const pool = W.pools[p];
            const holder = root.wallHolders[p];
            holder.opacity = pool.opacity;
            holder.tint = pool.tint;
            if (pool.def.layer && (holder.width !== pool.rw || holder.height !== pool.rh || holder.x !== pool.rx || holder.y !== pool.ry)) {
                // A new rectangle: the offscreen layer is made again at its new size.
                holder.glow = false;
                holder.x = pool.rx;
                holder.y = pool.ry;
                holder.width = pool.rw;
                holder.height = pool.rh;
                holder.glow = true;
            }
            holder.visible = pool.shown > 0;
            const c = pool.changes;
            const n = pool.nChanges;
            for (let k = 0; k < n; k++) {
                // bound: the pool's cap, twice
                const o = k * Core.REC;
                const mask = c[o + 5];
                const it = root.wallItem(p, c[o]);
                if (it === null)
                    continue;
                if (mask & Core.M_HIDE) {
                    it.visible = false;
                    continue;
                }
                if (mask & Core.M_X)
                    it.x = c[o + 1];
                if (mask & Core.M_Y)
                    it.y = c[o + 2];
                if (mask & Core.M_SIZE) {
                    it.width = c[o + 3];
                    it.height = c[o + 3];
                }
                if (mask & Core.M_OPACITY)
                    it.opacity = c[o + 4];
                if (mask & Core.M_SHOW)
                    it.visible = true;
            }
            pool.nChanges = 0;
        }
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
        running: root.ctrl !== null && !root.faulted && root.tickMs > 0 && !motion.running
        onTriggered: root.step(frameTimer.interval)
    }

    // The moving companion is stepped on every display frame (vsync) with the real time since
    // the last one, clamped to 100 ms: the mockup's simulation takes any time step (sub-stepped
    // by 50 ms at most), so it is drawn at the display rate. The giant wall too while it animates
    // (the pull, the grow and the shrink, a live pointer, ripples, an activity: Core.wallSmooth).
    // Resting, the band and the stage keep the frame timer and its pacing.
    FrameAnimation {
        id: motion
        running: root.ctrl !== null && !root.faulted && ((root.portOut && root.mascotSmooth) || root.wallSmooth)
        onTriggered: root.step(Math.max(1, Math.min(100, motion.frameTime * 1000)))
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

    // One dot of the companion: a pooled Image of its container's disc texture.
    Component {
        id: dotComponent
        Image {
            source: parent ? parent.tex : ""
            smooth: true
            mipmap: true
            asynchronous: false
        }
    }

    // A container of one pool: a plain item, or (a glow) an offscreen layer composited with
    // the fill's alpha, so overlapping glows are lit once, as a canvas fills a path.
    Component {
        id: holderComponent
        Item {
            property string tint: "white"
            property bool glow: false
            readonly property string tex: root.dotTex[tint] !== undefined ? root.dotTex[tint] : root.dotTex.white
            layer.enabled: glow
            visible: false
        }
    }

    // The companion (core mascot*.mjs): back limbs and shadow, the body, then the front.
    Item {
        id: scene
        anchors.fill: parent
        // Above every other item of the module: the companion is drawn over everything (it
        // takes no input, so presses still reach the MouseArea and the locker).
        z: 100
        visible: root.portOut && !root.faulted

        Item {
            id: backFrame
        }
        Item {
            id: bodyFrame
            Shape {
                id: plate
                preferredRendererType: Shape.CurveRenderer
                ShapePath {
                    fillColor: root.plateFill
                    strokeColor: "transparent"
                    fillRule: ShapePath.WindingFill
                    PathMultiline {
                        paths: root.platePaths
                    }
                }
                ShapePath {
                    fillColor: "transparent"
                    strokeColor: root.plateStroke
                    strokeWidth: root.plateStrokeW
                    PathMultiline {
                        paths: root.strokePaths
                    }
                }
            }
            // The body's dots, the shackle and their glows, rendered offscreen and moved as one
            // picture: walking or bobbing moves one item, not every dot.
            Item {
                id: bodyLayer
                visible: false
                layer.enabled: true
                layer.smooth: true
            }
        }
        Item {
            id: frontFrame
            Repeater {
                model: 8
                delegate: Text {
                    z: 10
                    visible: false
                    color: "white"
                    font.family: "JetBrains Mono"
                    font.pixelSize: 10
                    Component.onCompleted: root.textItems.push(this)
                }
            }
        }

        Component.onCompleted: {
            try {
                const holders = [];
                const items = [];
                for (let p = 0; p < Core.POOLS.length; p++) {
                    // bound: the fixed pools
                    const def = Core.POOLS[p];
                    const parentItem = def.frame === "back" ? backFrame : def.frame === "body" ? bodyLayer : frontFrame;
                    holders.push(holderComponent.createObject(parentItem, { glow: def.layer }));
                    items.push([]);
                }
                root.poolHolders = holders;
                root.poolItems = items;
            } catch (e) {
                root.fault();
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
        visible: root.ctrl !== null && !root.faulted && !root.portOut && !root.wallOn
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

    // A container of one wall pool (core/wall.mjs); a glow pool is an offscreen layer of its
    // rectangle only, its items placed inside it.
    Component {
        id: wallHolderComponent
        Item {
            property string tint: "white"
            property bool glow: false
            readonly property string tex: root.dotTex[tint] !== undefined ? root.dotTex[tint] : root.dotTex.white
            property alias inner: innerItem
            layer.enabled: glow
            layer.smooth: true
            visible: false
            Item {
                id: innerItem
                readonly property string tex: parent.tex
            }
        }
    }

    // Giant mode, the pull and the paw: the dim, the plate, the lattice of dots, the fist.
    Item {
        id: wallScene
        anchors.fill: parent
        z: 1
        visible: (root.wallOn || root.pawOn) && !root.faulted

        Rectangle {
            id: wallDim
            anchors.fill: parent
            color: "black"
            visible: root.wallOn
        }
        Shape {
            id: wallPlate
            visible: root.wallOn
            ShapePath {
                fillColor: "#111113"
                strokeColor: "transparent"
                fillRule: ShapePath.WindingFill
                PathMultiline {
                    paths: root.wallPaths
                }
            }
        }
        Item {
            id: wallLattice
            visible: root.wallOn
            transformOrigin: Item.TopLeft
        }
        Image {
            id: wallFog
            visible: false
            source: root.fogTex
            opacity: 0.05
            smooth: true
        }
        Item {
            id: wallHand
            visible: false
        }
        Item {
            id: wallFree
        }

        Component.onCompleted: {
            try {
                const holders = [];
                const items = [];
                for (let p = 0; p < Core.WALL_POOLS.length; p++) {
                    // bound: the fixed wall pools
                    const def = Core.WALL_POOLS[p];
                    const parentItem = def.frame === "lattice" ? wallLattice : def.frame === "hand" ? wallHand : wallFree;
                    holders.push(wallHolderComponent.createObject(parentItem, { glow: def.layer }));
                    items.push([]);
                }
                root.wallHolders = holders;
                root.wallItems = items;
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
        enabled: !root.faulted && root.stage !== null && (band.visible || root.portOut || root.wallOn)
        acceptedButtons: Qt.LeftButton
        preventStealing: false
        hoverEnabled: false
        onPressed: mouse => {
            mouse.accepted = false;
            try {
                const p = root.surfacePoint(mouse.x, mouse.y);
                if (p === null || root.stage === null)
                    return;
                mouse.accepted = (root.portOut ? Core.mascotAccepts(root.mascot, p.x, p.y) : Core.stageAccepts(root.stage, p.x, p.y)) === true;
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

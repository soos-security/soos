/*
 * The LED eyes of GitHub 840 at the top of the screen, simulated and painted by their own core
 * (../SoosLockEyes/core), without the pointer games and the padlock companion: a lock-screen
 * design takes no input (GitHub 1008).
 */

import QtQuick
import "../SoosLockEyes/core/index.mjs" as Core

Item {
    id: eyes

    property string shown: "idle"
    property bool remoteView: false
    property bool reduced: false
    property bool primary: true
    readonly property real bottomEdge: label.y + label.height
    readonly property bool holdsNotice: false
    signal failed()

    readonly property int mediumMs: 260
    readonly property int bandWidth: Math.round(Math.min(960, width * 0.44))
    readonly property int bandHeight: Math.ceil(bandWidth / 7.6)
    readonly property var words: ({idle: "", scanning: "Scanning", not_recognized: "Not recognized", awaiting_intent: "Blink twice to unlock"})

    property var control: null
    property var lastFrame: null
    property var plan: null
    property real startedAt: 0
    property real elapsed: 0
    property real stepCost: 0

    /* The core paces itself, on its own clock. */
    function beat(n) {
    }

    function leave() {
        next.stop();
        slide.restart();
        return mediumMs;
    }

    function stopHere() {
        next.stop();
        control = null;
        failed();
    }

    function build() {
        next.stop();
        control = null;
        if (bandWidth < 1 || height < 1)
            return;
        try {
            startedAt = Date.now();
            control = Core.createController({
                W: bandWidth,
                H: bandWidth / 7.6,
                surfaceW: width,
                surfaceH: height,
                density: Core.DEFAULT_DENSITY,
                seed: Math.floor(Math.random() * 2147483647),
                reduced: reduced
            });
        } catch (e) {
            stopHere();
            return;
        }
        step();
    }

    /* One step of the simulation; only what changed is painted. */
    function step() {
        if (control === null)
            return;
        const start = Date.now();
        try {
            elapsed = start - startedAt;
            Core.tick(control, elapsed, {feed: {state: shown, remoteView: remoteView, alarm: false, eyes: Core.DEFAULT_DENSITY, face: null}});
            lastFrame = Core.frame(control, elapsed);
            plan = Core.planPaint(control, lastFrame, elapsed, 1 / Screen.devicePixelRatio);
            stepCost = Date.now() - start;
            if (plan !== null)
                band.requestPaint();
            /* 0: the eyes sleep deeply, nothing runs until the state changes. */
            const interval = Core.frameInterval(control, elapsed);
            if (interval > 0) {
                next.interval = Math.max(1, interval - stepCost);
                next.restart();
            }
        } catch (e) {
            stopHere();
        }
    }

    function repaintAll() {
        if (control === null)
            return;
        Core.invalidatePaint(control);
        step();
    }

    onShownChanged: step()
    onRemoteViewChanged: step()
    onReducedChanged: build()
    onBandWidthChanged: build()
    onHeightChanged: build()

    Timer {
        id: next
        onTriggered: eyes.step()
    }

    NumberAnimation {
        id: slide
        target: hanging
        property: "y"
        to: -hanging.height
        duration: eyes.mediumMs
        easing.type: Easing.InQuad
    }

    Item {
        id: hanging
        width: eyes.bandWidth
        height: eyes.bandHeight + 8 + label.height
        x: Math.round((eyes.width - width) / 2)

        Canvas {
            id: band
            width: eyes.bandWidth
            height: eyes.bandHeight
            renderStrategy: Canvas.Cooperative
            renderTarget: Canvas.Image
            /* A canvas that lost or resized its image is painted whole again. */
            onCanvasSizeChanged: eyes.repaintAll()
            onAvailableChanged: eyes.repaintAll()
            onPaint: {
                if (eyes.control === null || eyes.lastFrame === null || eyes.plan === null)
                    return;
                const start = Date.now();
                try {
                    const ctx = getContext("2d");
                    if (eyes.plan.full)
                        Core.paintBand(ctx, eyes.lastFrame);
                    else
                        Core.paintPartial(ctx, eyes.lastFrame, eyes.plan);
                    Core.paintedFrame(eyes.control, eyes.lastFrame, eyes.elapsed);
                    eyes.plan = null;
                    Core.reportFrameCost(eyes.control, eyes.stepCost + Date.now() - start);
                    if (Core.faulted(eyes.control))
                        eyes.stopHere();
                } catch (e) {
                    eyes.stopHere();
                }
            }
        }

        Text {
            id: label
            anchors.horizontalCenter: parent.horizontalCenter
            y: eyes.bandHeight + 8
            text: eyes.words[eyes.shown] || ""
            color: "#EDF1FF"
            font.pixelSize: Math.round(38 * Math.min(2, Math.max(0.5, eyes.width / 2560)))
            font.weight: Font.Medium
            textFormat: Text.PlainText
        }
    }
}

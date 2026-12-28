/*
 * An island of a fixed size at the top edge: the logo, or the word of the state in its place, and
 * a line that shows the state (GitHub 1008). The numbers are those of BannerDesign in the GNOME
 * extension.
 */

import QtQuick

Item {
    id: banner

    property string shown: "idle"
    property bool remoteView: false
    property bool reduced: false
    property bool primary: true
    readonly property real bottomEdge: island.height
    readonly property bool holdsNotice: inside
    signal failed()

    readonly property int shortMs: 180
    readonly property int mediumMs: 260
    readonly property int pendingMs: 1200
    readonly property real slidePx: 8

    /* Sizes follow a drawing 2560 pixels wide. */
    readonly property real k: Math.min(2, Math.max(0.5, width / 2560))
    readonly property int lineWidth: 353
    readonly property int lineScan: 176
    readonly property int lineBlink: 92
    /* A stroke of the letters is a whole number of pixels wide: every straight edge is sharp. */
    readonly property int stroke: Math.max(1, Math.round(10 * k))

    readonly property var words: ({idle: "", scanning: "Scanning", not_recognized: "Not recognized", awaiting_intent: "Blink twice to unlock"})
    /* No scan runs: the island itself says that somebody looks through the camera. */
    readonly property bool inside: remoteView && shown === "idle" && !leaving
    readonly property string word: leaving ? "" : inside ? "Remote camera view" : words[shown] || ""

    property bool leaving: false

    function beat(n) {
        if (shown === "scanning") {
            travel.to = n % 2 === 0 ? (lineWidth - lineScan) * k : 0;
            travel.restart();
        } else {
            blink.restart();
        }
    }

    function leave() {
        leaving = true;
        slide.restart();
        return mediumMs;
    }

    /* What was asked for last: the label itself changes only halfway through a fade. */
    property string asked: ""
    property bool askedWarn: false

    function putWord() {
        label.text = word;
        label.warn = inside;
    }

    /* The notice is there at once and leaves at once; everything else fades. */
    function say() {
        if (word === asked && inside === askedWarn)
            return;
        asked = word;
        askedWarn = inside;
        swap.stop();
        if (reduced || inside || label.warn) {
            putWord();
            label.lift = 0;
            label.opacity = word === "" ? 0 : 1;
            logo.opacity = word === "" ? 1 : 0;
            return;
        }
        /* Bindings of the animation would still hold the values before this change. */
        lifted.to = label.text === "" ? 0 : -slidePx;
        shownWord.to = word === "" ? 0 : 1;
        shownLogo.to = word === "" ? 1 : 0;
        swap.restart();
    }

    onWordChanged: say()
    onShownChanged: {
        travel.stop();
        blink.stop();
        first.shift = 0;
        first.shut = 0;
    }
    Component.onCompleted: say()

    NumberAnimation {
        id: slide
        target: island
        property: "y"
        to: -island.height
        duration: banner.mediumMs
        easing.type: Easing.InQuad
    }

    Item {
        id: island

        width: Math.round(753 * banner.k)
        height: Math.round(94 * banner.k)
        x: Math.round((banner.width - width) / 2)

        /* The outline and the logo, painted once per size. */
        Canvas {
            anchors.fill: parent
            onPaint: {
                const ctx = getContext("2d");
                ctx.reset();
                ctx.scale(width / 753, width / 753);
                ctx.fillStyle = "#0047BB";
                ctx.path = "M0 0H753L631 81.6C619.8 89.1 606.7 93.1 593.3 93.1H158.6C145.1 93.1 131.8 89 120.5 81.3Z";
                ctx.fill();
            }
            onWidthChanged: requestPaint()
        }

        Canvas {
            id: logo
            x: Math.round(island.width / 2) - 16 * banner.stroke
            y: Math.round(47 * banner.k) - 2 * banner.stroke
            width: 32 * banner.stroke
            height: 4 * banner.stroke
            onPaint: {
                const ctx = getContext("2d");
                ctx.reset();
                ctx.scale(width / 512, width / 512);
                ctx.fillStyle = "#EDF1FF";
                ctx.path = "M8 0H128V16C128 7.163 135.163 0 144 0H240C248.837 0 256 7.163 256 16C256 7.163 263.163 0 272 0H368C376.837 0 384 7.163 384 16H272V40C272 44.418 275.582 48 280 48H360C364.418 48 368 44.418 368 40V32H400V48H453.836C457.417 48 458.295 43.016 454.93 41.792L384 16V8C384 3.582 387.582 0 392 0H512V32H496V16H442.164C438.583 16 437.705 20.984 441.07 22.208L512 48V56C512 60.418 508.418 64 504 64H384V48C384 56.837 376.837 64 368 64H272C263.163 64 256 56.837 256 48C256 56.837 248.837 64 240 64H144C135.163 64 128 56.837 128 48H240V24C240 19.582 236.418 16 232 16H152C147.582 16 144 19.582 144 24V32H112V16H58.164C54.583 16 53.705 20.984 57.07 22.208L128 48V56C128 60.418 124.418 64 120 64H0V32H16V48H69.836C73.417 48 74.295 43.016 70.93 41.792L0 16V8C0 3.582 3.582 0 8 0ZM256 32H240C248.837 32 256 39.163 256 48ZM256 32H272C263.163 32 256 24.837 256 16Z";
                ctx.fill();
            }
            onWidthChanged: requestPaint()
        }

        Text {
            id: label

            property real lift: 0
            property bool warn: false

            anchors.horizontalCenter: parent.horizontalCenter
            y: Math.round(46 * banner.k - height / 2) + lift
            opacity: 0
            text: ""
            color: warn ? "#F5B547" : "#EDF1FF"
            font.pixelSize: Math.round(35 * banner.k)
            font.weight: Font.Medium
            textFormat: Text.PlainText
        }

        SequentialAnimation {
            id: swap
            ParallelAnimation {
                NumberAnimation { target: label; property: "opacity"; to: 0; duration: banner.shortMs; easing.type: Easing.OutQuad }
                NumberAnimation { id: lifted; target: label; property: "lift"; duration: banner.shortMs; easing.type: Easing.OutQuad }
                NumberAnimation { target: logo; property: "opacity"; to: 0; duration: banner.shortMs; easing.type: Easing.OutQuad }
            }
            ScriptAction {
                script: {
                    banner.putWord();
                    label.lift = banner.word === "" ? 0 : banner.slidePx;
                }
            }
            ParallelAnimation {
                NumberAnimation { id: shownWord; target: label; property: "opacity"; duration: banner.shortMs; easing.type: Easing.OutQuad }
                NumberAnimation { target: label; property: "lift"; to: 0; duration: banner.shortMs; easing.type: Easing.OutQuad }
                NumberAnimation { id: shownLogo; target: logo; property: "opacity"; duration: banner.shortMs; easing.type: Easing.OutQuad }
            }
        }

        Rectangle {
            id: track
            x: Math.round(200 * banner.k)
            y: Math.round(75 * banner.k)
            width: Math.round(banner.lineWidth * banner.k)
            height: Math.max(2, Math.round(6 * banner.k))
            radius: height / 2
            color: "#47EDF1FF"
        }

        Rectangle {
            id: first

            readonly property bool blinking: banner.shown === "awaiting_intent" && !banner.leaving
            readonly property bool whole: banner.inside || banner.leaving || banner.shown === "not_recognized"
            readonly property real span: (whole ? banner.lineWidth : blinking ? banner.lineBlink : banner.shown === "scanning" ? banner.lineScan : 0) * banner.k
            property real shift: 0
            property real shut: 0

            x: Math.round(track.x + (blinking ? 49 * banner.k : 0) + shift + span * shut / 2)
            y: track.y
            width: Math.round(span * (1 - shut))
            height: track.height
            radius: height / 2
            color: banner.leaving ? "#29B53B" : whole ? "#F5B547" : "#EDF1FF"
        }

        Rectangle {
            x: Math.round(track.x + 209 * banner.k + first.span * first.shut / 2)
            y: track.y
            width: first.width
            height: track.height
            radius: height / 2
            visible: first.blinking
            color: "#EDF1FF"
        }

        NumberAnimation {
            id: travel
            target: first
            property: "shift"
            duration: banner.pendingMs
            easing.type: Easing.InOutSine
        }

        SequentialAnimation {
            id: blink
            loops: 2
            NumberAnimation { target: first; property: "shut"; to: 1; duration: banner.pendingMs / 6; easing.type: Easing.InOutSine }
            NumberAnimation { target: first; property: "shut"; to: 0; duration: banner.pendingMs / 6; easing.type: Easing.InOutSine }
        }
    }
}

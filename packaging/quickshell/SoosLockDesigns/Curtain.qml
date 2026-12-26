/*
 * Twelve closed bands over the whole screen with a light that rises in them during a scan
 * (GitHub 1008). The numbers are those of CurtainDesign in the GNOME extension.
 */

import QtQuick

Item {
    id: curtain

    property string shown: "idle"
    property bool remoteView: false
    property bool reduced: false
    property bool primary: true
    readonly property real bottomEdge: 0
    readonly property bool holdsNotice: false
    signal failed()

    readonly property int mediumMs: 260
    readonly property int pendingMs: 1200
    readonly property int bandCount: 12
    /* Levels of the light: 0 dark, 1 lit from top to bottom. One per place, outside to centre. */
    readonly property var lightRest: [0.34, 0.2, 0.27, 0.13, 0.22, 0.1]
    readonly property real lightRise: 0.4
    readonly property real lightBlink: 0.5
    readonly property real lightShut: 0.05
    readonly property real lightLeave: 0.66

    readonly property real unit: height / 1600
    readonly property var words: ({idle: "", scanning: "Scanning", not_recognized: "Not recognized", awaiting_intent: "Blink twice to unlock"})

    property bool leaving: false

    /* Scanning: a wave from the centre outwards, one beat out of two. Prompt: two dips, between. */
    function beat(n) {
        const scanning = shown === "scanning";
        if ((n % 2 === 0) !== scanning)
            return;
        for (let i = 0; i < bands.count; i++) {
            if (scanning)
                bands.itemAt(i).wave();
            else
                bands.itemAt(i).dip();
        }
    }

    /* A scan that ends does not finish its wave: idle and scanning have the same rest. */
    onShownChanged: {
        for (let i = 0; i < bands.count; i++)
            bands.itemAt(i).calm();
    }

    /* The bands rise one after the other from the centre, like the pipes of an organ. */
    function leave() {
        leaving = true;
        for (let i = 0; i < bands.count; i++)
            bands.itemAt(i).rise();
        return pendingMs / 2 + 60 * (bandCount / 2 - 1);
    }

    Repeater {
        id: bands
        model: curtain.bandCount

        Rectangle {
            id: band

            required property int index
            readonly property int place: Math.min(index, curtain.bandCount - 1 - index)
            readonly property real rest: curtain.leaving ? curtain.lightLeave
                : curtain.shown === "not_recognized" ? curtain.lightShut
                : curtain.shown === "awaiting_intent" ? curtain.lightBlink
                : curtain.lightRest[place]
            /* Not a binding: that would show the end of every change before its animation. */
            property real level: 0
            Component.onCompleted: {
                settle.stop();
                level = rest;
            }

            function wave() {
                settle.stop();
                dips.stop();
                waving.restart();
            }

            function dip() {
                settle.stop();
                waving.stop();
                dips.restart();
            }

            function rise() {
                rising.restart();
            }

            onRestChanged: calm()

            function calm() {
                waving.stop();
                dips.stop();
                /* A binding of the animation would still hold the level before this change. */
                settle.to = rest;
                settle.restart();
            }

            x: Math.round(curtain.width * index / curtain.bandCount)
            width: Math.round(curtain.width * (index + 1) / curtain.bandCount) - x
            height: curtain.height
            clip: true
            color: "#0047BB"

            NumberAnimation {
                id: settle
                target: band
                property: "level"
                duration: curtain.reduced ? 0 : curtain.mediumMs
                easing.type: Easing.OutQuad
            }

            SequentialAnimation {
                id: waving
                PauseAnimation { duration: (curtain.bandCount / 2 - 1 - band.place) * 110 }
                NumberAnimation { target: band; property: "level"; to: band.rest + curtain.lightRise; duration: curtain.pendingMs * 0.4; easing.type: Easing.InOutSine }
                NumberAnimation { target: band; property: "level"; to: band.rest; duration: curtain.pendingMs * 0.4; easing.type: Easing.InOutSine }
            }

            SequentialAnimation {
                id: dips
                loops: 2
                NumberAnimation { target: band; property: "level"; to: curtain.lightShut; duration: curtain.pendingMs / 6; easing.type: Easing.InOutSine }
                NumberAnimation { target: band; property: "level"; to: curtain.lightBlink; duration: curtain.pendingMs / 6; easing.type: Easing.InOutSine }
            }

            SequentialAnimation {
                id: rising
                PauseAnimation { duration: (curtain.bandCount / 2 - 1 - band.place) * 60 }
                NumberAnimation { target: band; property: "y"; to: -band.height; duration: curtain.pendingMs / 2; easing.type: Easing.InOutCubic }
            }

            Rectangle {
                anchors.fill: parent
                visible: band.place % 3 === 1
                color: "#0DEDF1FF"
            }

            Rectangle {
                id: pink
                y: Math.round(1.03 * band.height * (1 - band.level))
                width: parent.width
                height: Math.round((992 + 105.6 * band.place) * curtain.unit)
                gradient: Gradient {
                    GradientStop { position: 0; color: "#00E59BDC" }
                    GradientStop { position: 1; color: "#E59BDC" }
                }
            }

            Rectangle {
                y: pink.y + pink.height
                width: parent.width
                height: Math.round((448 + 86.4 * band.place) * curtain.unit)
                gradient: Gradient {
                    GradientStop { position: 0; color: "#E59BDC" }
                    GradientStop { position: 1; color: "#EDF1FF" }
                }
            }

            Rectangle {
                /* How much of the red shows. Not `y`: that also moves when the output changes size. */
                property real share: curtain.shown === "not_recognized" && !curtain.leaving ? 1 : 0
                visible: band.place >= 4
                width: parent.width
                height: Math.round(band.height * (band.place === 5 ? 0.39 : 0.24))
                y: Math.round(band.height - height * share)
                gradient: Gradient {
                    GradientStop { position: 0; color: "#008A1426" }
                    GradientStop { position: 1; color: "#8A1426" }
                }
                Behavior on share {
                    enabled: !curtain.reduced
                    NumberAnimation { duration: curtain.mediumMs; easing.type: Easing.OutQuad }
                }
            }

            Rectangle {
                width: 1
                height: parent.height
                color: "#29EDF1FF"
            }
        }
    }

    Text {
        anchors.horizontalCenter: parent.horizontalCenter
        y: Math.round(curtain.height * 0.69 - height / 2)
        visible: curtain.primary && !curtain.leaving
        text: curtain.words[curtain.shown] || ""
        color: "#EDF1FF"
        font.pixelSize: Math.round(45 * Math.min(2, Math.max(0.5, curtain.width / 2560)))
        font.weight: Font.Medium
        textFormat: Text.PlainText
    }
}

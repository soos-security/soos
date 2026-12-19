/*
 * Status card of the KDE Plasma lock screen wallpaper (GitHub 352 item 5;
 * Docs/LOCKSCREEN_WIDGET.md section 15).
 *
 * The same scene as soos-lock-widget (crates/lock-widget/src/layout.rs): a ring centred at 78 %
 * of the height, the pink brand star inside, the words "Scanning", "Not recognized" or, for the
 * opt-in double-blink gesture, "Blink twice to unlock" below (none while Idle) and, while a soos-remote live camera view runs, a motionless amber line
 * "Remote camera view" below the words. Colours mirror crates/gui/src/theme.rs by value
 * (BLUE 0047BB, PALE EDF1FF, PALE_4 C9D6FA, PINK E59BDC, WARN_BORDER F5B547); motion mirrors
 * Docs/UI_MOTION.md (T_SHORT 180 ms, T_MEDIUM 260 ms, T_PENDING 1200 ms per quarter turn for at
 * most PENDING_LOOP_MAX 4800 ms, SLIDE 8 px). Reduced motion follows the Plasma animation speed
 * (Kirigami.Units.longDuration is 0 at "instant").
 *
 * Nothing here takes input: the whole subtree is disabled, and no pointer, key or touch handler
 * exists. kscreenlocker draws its own lock screen UI above this wallpaper.
 */

import QtQuick
import QtQuick.Shapes
import org.kde.kirigami as Kirigami

Item {
    id: card

    enabled: false

    readonly property color blue: "#0047BB"
    readonly property color pale: "#EDF1FF"
    readonly property color pale4: "#C9D6FA"
    readonly property color pink: "#E59BDC"
    readonly property color warnBorder: "#F5B547"

    readonly property int shortMs: 180
    readonly property int mediumMs: 260
    readonly property int pendingMs: 1200
    readonly property int pendingTurns: 4
    readonly property real slidePx: 8

    readonly property real centerYFraction: 0.78
    readonly property real ringRadius: Math.max(20, Math.min(72, height * 0.045))
    readonly property real ringStroke: Math.max(2, ringRadius / 12)
    readonly property real starSize: ringRadius * 1.1

    readonly property bool reducedMotion: Kirigami.Units.longDuration <= 1

    readonly property string shown: feed.scanState
    readonly property var words: ({idle: "", scanning: "Scanning", not_recognized: "Not recognized", awaiting_intent: "Blink twice to unlock"})
    readonly property var ringColors: ({idle: pale4, scanning: pale, not_recognized: warnBorder, awaiting_intent: pale})
    /* The intent prompt is a running scan: the star turns exactly like Scanning. */
    readonly property bool pending: shown === "scanning" || shown === "awaiting_intent"

    property int turnsLeft: 0
    property real shakeOffset: 0

    SoosFeed {
        id: feed
        active: card.visible && card.width > 0 && card.height > 0
    }

    onShownChanged: {
        if (pending && !reducedMotion) {
            turnsLeft = pendingTurns;
            turnTimer.start();
        }
    }

    Connections {
        target: feed
        function onFailuresChanged() {
            if (!card.reducedMotion)
                shake.restart();
        }
    }

    /* One quarter turn per pendingMs while a scan runs, then rest on a half turn. */
    Timer {
        id: turnTimer
        interval: card.pendingMs
        repeat: true
        triggeredOnStart: true
        onTriggered: {
            if (card.pending && card.turnsLeft > 0 && !card.reducedMotion) {
                card.turnsLeft = card.turnsLeft - 1;
                star.rotation = star.rotation + 90;
            } else if (star.rotation % 180 !== 0) {
                star.rotation = star.rotation + 90;
            } else {
                stop();
            }
        }
    }

    SequentialAnimation {
        id: shake
        NumberAnimation { target: card; property: "shakeOffset"; to: card.slidePx; duration: card.mediumMs / 4; easing.type: Easing.OutQuad }
        NumberAnimation { target: card; property: "shakeOffset"; to: -card.slidePx; duration: card.mediumMs / 4; easing.type: Easing.OutQuad }
        NumberAnimation { target: card; property: "shakeOffset"; to: card.slidePx / 2; duration: card.mediumMs / 4; easing.type: Easing.OutQuad }
        NumberAnimation { target: card; property: "shakeOffset"; to: 0; duration: card.mediumMs / 4; easing.type: Easing.OutQuad }
    }

    Rectangle {
        id: ring
        width: card.ringRadius * 2
        height: width
        radius: card.ringRadius
        x: (card.width - width) / 2 + card.shakeOffset
        y: card.height * card.centerYFraction - card.ringRadius
        color: "transparent"
        border.width: card.ringStroke
        border.color: card.ringColors[card.shown] || card.pale4

        Behavior on border.color {
            ColorAnimation { duration: card.reducedMotion ? 0 : card.shortMs }
        }

        Shape {
            id: star
            width: card.starSize
            height: card.starSize
            anchors.centerIn: parent

            Behavior on rotation {
                NumberAnimation { duration: card.reducedMotion ? 0 : card.pendingMs; easing.type: Easing.OutCubic }
            }

            /* The two spikes of the brand star (STAR_SPIKES of crates/gui/src/brand.rs). */
            ShapePath {
                fillColor: card.pink
                strokeColor: "transparent"
                strokeWidth: -1
                scale: Qt.size(star.width / 508, star.height / 508)
                PathSvg {
                    path: "M 254 0 C 254 140.28 367.72 254 508 254 L 254 254 Z M 0 254 C 140.28 254 254 367.72 254 508 L 254 254 L 0 254 Z"
                }
            }
        }
    }

    Text {
        id: label
        anchors.top: ring.bottom
        anchors.topMargin: card.ringRadius * 0.35
        x: (card.width - width) / 2 + card.shakeOffset
        text: card.words[card.shown] || ""
        visible: text.length > 0
        color: card.pale
        font.pixelSize: Math.max(14, Math.round(card.ringRadius * 0.45))
        font.bold: true
        textFormat: Text.PlainText
    }

    /* Motionless: never shaken, never animated. */
    Rectangle {
        id: remoteLine
        anchors.top: label.visible ? label.bottom : ring.bottom
        anchors.topMargin: card.ringRadius * 0.35
        anchors.horizontalCenter: parent.horizontalCenter
        visible: feed.remoteView === true
        width: remoteText.implicitWidth + 28
        height: remoteText.implicitHeight + 12
        radius: height / 2
        color: card.blue
        border.width: 2
        border.color: card.warnBorder

        Text {
            id: remoteText
            anchors.centerIn: parent
            text: "Remote camera view"
            color: card.warnBorder
            font.pixelSize: Math.max(14, Math.round(card.ringRadius * 0.4))
            font.bold: true
            textFormat: Text.PlainText
        }
    }
}

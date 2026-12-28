/*
 * The soos lock-screen designs for the lockers that load QML (GitHub 1008,
 * Docs/LOCKSCREEN_WIDGET.md section 17): the KDE Plasma wallpaper and quickshell lockers.
 *
 * One item, placed behind the locker's own clock and prompt. It shows the design it is told to,
 * the banner when that one does not load or stops, and always the notice of a remote camera view.
 * The drawing mirrors the GNOME extension (packaging/gnome-shell/soos-lockscreen@soos).
 *
 * Nothing here takes input: the whole subtree is disabled. It reads nothing by itself, cannot
 * unlock or start a scan, and never logs.
 */

import QtQuick

Item {
    id: host

    enabled: false

    /* curtain, banner, eyes or off; empty while the setting is not read yet. */
    property string design: ""
    /* idle, scanning, not_recognized or awaiting_intent. */
    property string shown: "idle"
    property bool remoteView: false
    property bool reduced: false
    /* The words and the island belong to this screen. */
    property bool primary: true
    /* Paint what is behind the design: the locker has no picture of its own. */
    property bool ground: false
    /* Something else already hangs at the top of the screen (the eyes companion). */
    property bool topTaken: false

    /* Motion tokens of Docs/UI_MOTION.md. */
    readonly property int pendingMs: 1200
    readonly property int pendingBeats: 4

    /* A design that did not load or stopped: the banner takes its place until the next lock. */
    property bool designBroken: false
    property bool bannerBroken: false
    readonly property string picked: designBroken ? "banner" : design
    readonly property bool hidden: (picked !== "curtain" && (topTaken || !primary)) || bannerBroken
    readonly property var files: ({curtain: "Curtain.qml", banner: "Banner.qml", eyes: "Eyes.qml"})
    readonly property bool pending: shown === "scanning" || shown === "awaiting_intent"

    property int beats: 0

    /*
     * The session is unlocked: plays the exit. Returns for how many milliseconds the locker should
     * keep its surface, 0 when nothing moves.
     */
    function leave() {
        beat.stop();
        if (reduced || part.item === null)
            return 0;
        return part.item.leave();
    }

    function check() {
        if (part.status !== Loader.Error && !part.stopped)
            return;
        part.stopped = false;
        if (picked === "banner")
            bannerBroken = true;
        else
            designBroken = true;
    }

    function startBeats() {
        beats = 0;
        if (pending && !reduced)
            beat.restart();
        else
            beat.stop();
    }

    onPendingChanged: startBeats()
    onReducedChanged: startBeats()

    Rectangle {
        anchors.fill: parent
        visible: host.ground
        color: host.picked === "banner" ? "#101820" : "#0047BB"
    }

    Loader {
        id: part
        property bool stopped: false
        anchors.fill: parent
        source: host.hidden || host.files[host.picked] === undefined ? "" : Qt.resolvedUrl(host.files[host.picked])
        /* From one file that fails to the next, the status stays Error and does not change. */
        onSourceChanged: checking.restart()
        onStatusChanged: checking.restart()
        onLoaded: {
            item.reduced = Qt.binding(() => host.reduced);
            item.primary = Qt.binding(() => host.primary);
            item.remoteView = Qt.binding(() => host.remoteView);
            item.shown = Qt.binding(() => host.shown);
            host.startBeats();
        }
    }

    Connections {
        target: part.item
        function onFailed() {
            part.stopped = true;
            checking.restart();
        }
    }

    /* Not at once: `picked` may be what is changing when a part fails. */
    Timer {
        id: checking
        interval: 1
        onTriggered: host.check()
    }

    /* One beat of the design per pendingMs while a scan runs, at most pendingBeats. */
    Timer {
        id: beat
        interval: host.pendingMs
        repeat: true
        triggeredOnStart: true
        onTriggered: {
            if (host.beats >= host.pendingBeats || part.item === null) {
                stop();
                return;
            }
            part.item.beat(host.beats);
            host.beats = host.beats + 1;
        }
    }

    /* Motionless, with every design and with none; the banner says it itself while no scan runs. */
    Rectangle {
        id: notice
        anchors.horizontalCenter: parent.horizontalCenter
        y: part.item !== null && part.item.bottomEdge > 0 ? part.item.bottomEdge + 10 : 48
        visible: host.remoteView && host.primary && !(part.item !== null && part.item.holdsNotice)
        width: noticeText.implicitWidth + 28
        height: noticeText.implicitHeight + 12
        radius: 14
        color: "#0047BB"
        border.width: 2
        border.color: "#F5B547"

        Text {
            id: noticeText
            anchors.centerIn: parent
            text: "Remote camera view"
            color: "#F5B547"
            font.pixelSize: 15
            font.bold: true
            textFormat: Text.PlainText
        }
    }
}

/*
 * What the KDE Plasma lock screen wallpaper shows (GitHub 352 item 5 and GitHub 1008;
 * Docs/LOCKSCREEN_WIDGET.md section 15): the design of the user, drawn by the module that KDE
 * and quickshell share, <prefix>/share/soos/quickshell/SoosLockDesigns. The wallpaper sits in
 * <prefix>/share/plasma/wallpapers/org.soos.lockscreen/contents/ui, so the path between the two is
 * always the same.
 *
 * The module is reached through a Loader: when it is missing or broken, the brand background of
 * main.qml stays, and the notice of a remote camera view is still shown. Reduced motion follows
 * the Plasma animation speed (Kirigami.Units.longDuration is 0 at "instant").
 *
 * Nothing here takes input: the whole subtree is disabled, and no pointer, key or touch handler
 * exists. kscreenlocker draws its own lock screen UI above this wallpaper.
 */

import QtQuick
import org.kde.kirigami as Kirigami

Item {
    id: card

    enabled: false

    readonly property bool reducedMotion: Kirigami.Units.longDuration <= 1

    SoosFeed {
        id: feed
        active: card.visible && card.width > 0 && card.height > 0
    }

    Loader {
        id: designs
        anchors.fill: parent
        source: Qt.resolvedUrl("../../../../../soos/quickshell/SoosLockDesigns/SoosDesigns.qml")
        onLoaded: {
            item.ground = true;
            item.reduced = Qt.binding(() => card.reducedMotion);
            item.design = Qt.binding(() => feed.switchedOff ? "off" : feed.design);
            item.remoteView = Qt.binding(() => feed.remoteView);
            item.shown = Qt.binding(() => feed.scanState);
        }
    }

    /* Motionless: never animated. */
    Text {
        id: remoteLine
        anchors.horizontalCenter: parent.horizontalCenter
        y: 48
        visible: feed.remoteView === true && designs.status !== Loader.Ready
        text: "Remote camera view"
        color: "#F5B547"
        font.pixelSize: 15
        font.bold: true
        textFormat: Text.PlainText
    }
}

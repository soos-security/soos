/*
 * soos lock screen for KDE Plasma 6 (GitHub 352 item 5; ADR 2026-12-18 "KDE Plasma 6
 * Lock-Screen Adapter as a Wallpaper Plugin"; user documentation Docs/LOCKSCREEN_WIDGET.md
 * section 15).
 *
 * A Plasma/Wallpaper package, chosen as the lock screen wallpaper in System Settings, Screen
 * Locking, Appearance. kscreenlocker_greet loads it behind its own lock screen UI (z -1000);
 * nothing of the stock lock screen is replaced.
 *
 * Crash guard: kscreenlocker_greet does not check the wallpaper component before using it, so
 * a file that fails to compile here would crash the greeter. This root file therefore imports
 * only the two modules every Plasma wallpaper needs, draws the brand background and loads the
 * status card through a Loader: a Loader that fails (a missing module such as Plasma5Support, a
 * syntax error) leaves only the background, and the stock lock screen, password and presence
 * unlock work exactly as before.
 */

import QtQuick
import org.kde.plasma.plasmoid

WallpaperItem {
    id: root

    Rectangle {
        anchors.fill: parent
        color: "#0047BB"
    }

    Loader {
        anchors.fill: parent
        source: Qt.resolvedUrl("SoosCard.qml")
    }
}

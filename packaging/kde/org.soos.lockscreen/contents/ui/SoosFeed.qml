/*
 * Read-only state feed of the KDE Plasma lock screen wallpaper (GitHub 352 item 5;
 * Docs/LOCKSCREEN_WIDGET.md section 15).
 *
 * While `active`, runs `soos-lockstatus --once --format text` every POLL_INTERVAL_MS through the
 * Plasma5Support "executable" engine, at most one run at a time, and publishes `scanState`
 * (idle, scanning, not_recognized or awaiting_intent) and `remoteView`. The command is a fixed
 * absolute path without shell metacharacters, so KProcess runs it directly, without a shell.
 * A second fixed command, `soos-lockstatus --design`, gives the user's design once.
 * Every failure reads Idle: a run that does not finish within WATCHDOG_TICKS polls is dropped,
 * and a view older than STALE_TICKS polls is cleared.
 *
 * Kill switch: while /etc/soos/lockwidget.disable exists (a regular file), nothing runs and
 * Idle is shown. The feed reads a coarse state and one flag, nothing else: it cannot unlock,
 * start a scan, wake the camera or send input, and it never logs.
 */

import QtQuick
import Qt.labs.folderlistmodel
import org.kde.plasma.plasma5support as P5Support
import "once.js" as Once

Item {
    id: feed

    /* Set by the card: true while the wallpaper is shown. */
    property bool active: false

    readonly property int pollIntervalMs: 500
    readonly property int watchdogTicks: 6
    readonly property int staleTicks: 6
    readonly property string command: Once.commandFor(Qt.resolvedUrl("."))
    readonly property string designCommand: Once.designCommandFor(Qt.resolvedUrl("."))

    property string scanState: "idle"
    property bool remoteView: false
    /* The user's design, empty until it is read: once, like the greeter itself lives once. */
    property string design: ""
    /* Counts the transitions into not_recognized (one shake each). */
    property int failures: 0

    property int pendingTicks: 0
    property int idleTicks: 0
    property int designTicks: 0

    readonly property bool switchedOff: killSwitch.status !== FolderListModel.Ready || killSwitch.count > 0
    readonly property bool running: active && !switchedOff

    function applyView(view) {
        const next = Once.STATE_NAMES.indexOf(view.state) >= 0 ? view.state : "idle";
        if (next === "not_recognized" && scanState !== "not_recognized")
            failures = failures + 1;
        scanState = next;
        remoteView = view.remoteView === true;
    }

    function stopAll() {
        const sources = bridge.connectedSources.slice();
        for (let i = 0; i < sources.length; i++)
            bridge.disconnectSource(sources[i]);
        pendingTicks = 0;
        idleTicks = 0;
        designTicks = 0;
        applyView(Once.idleView());
    }

    function tick() {
        idleTicks = idleTicks + 1;
        if (idleTicks > staleTicks)
            applyView(Once.idleView());
        if (design === "") {
            if (bridge.connectedSources.indexOf(designCommand) < 0)
                bridge.connectSource(designCommand);
            designTicks = designTicks + 1;
            if (designTicks > watchdogTicks) {
                bridge.disconnectSource(designCommand);
                design = Once.DEFAULT_DESIGN;
            }
        }
        if (bridge.connectedSources.indexOf(command) >= 0) {
            pendingTicks = pendingTicks + 1;
            if (pendingTicks <= watchdogTicks)
                return;
            bridge.disconnectSource(command);
            applyView(Once.idleView());
        }
        pendingTicks = 0;
        bridge.connectSource(command);
    }

    onRunningChanged: {
        if (!running)
            stopAll();
    }

    /* Lists only /etc/soos/lockwidget.disable (a regular file), read-only. */
    FolderListModel {
        id: killSwitch
        folder: "file:///etc/soos"
        nameFilters: ["lockwidget.disable"]
        showDirs: false
        showDotAndDotDot: false
        showHidden: false
        showFiles: true
    }

    P5Support.DataSource {
        id: bridge
        engine: "executable"
        connectedSources: []
        onNewData: (sourceName, data) => {
            bridge.disconnectSource(sourceName);
            if (sourceName === feed.designCommand) {
                if (feed.running && feed.design === "")
                    feed.design = Once.designFrom(data);
                return;
            }
            feed.pendingTicks = 0;
            if (!feed.running || sourceName !== feed.command)
                return;
            feed.idleTicks = 0;
            feed.applyView(Once.fromExecutable(data));
        }
    }

    Timer {
        interval: feed.pollIntervalMs
        repeat: true
        triggeredOnStart: true
        running: feed.running
        onTriggered: feed.tick()
    }
}

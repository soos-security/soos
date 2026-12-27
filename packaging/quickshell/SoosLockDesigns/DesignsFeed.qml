/*
 * The state and the setting of the lock-screen designs for a quickshell locker (GitHub 1008,
 * Docs/LOCKSCREEN_WIDGET.md section 17). Loaded by the locker through a constant file: URL, never
 * imported. Runs two fixed argument lists without a shell: the bridge while the screen is locked,
 * restarted after 1, 2, 4, then 8 s when it ends, and the setting once. Stderr is not read. Every
 * failure is Idle and the banner. Destroying this object stops both.
 */

import QtQuick
import Quickshell
import Quickshell.Io
import "designs.js" as Designs

Scope {
    id: feed

    /* The installed helper; a constant, never built from file or feed content. */
    readonly property string lockstatusPath: "soos-lockstatus"

    property string shown: "idle"
    property bool remoteView: false
    /* Empty until the setting is read. */
    property string design: ""
    readonly property bool reduced: Quickshell.env("SOOS_REDUCE_MOTION") === "1"

    property int backoffMs: 1000

    function accept(line) {
        const view = Designs.parseLine(line);
        if (view === null)
            return;
        feed.shown = view.state;
        feed.remoteView = view.remoteView;
        feed.backoffMs = 1000;
    }

    Process {
        id: bridge
        running: true
        command: [feed.lockstatusPath, "--watch", "--remote-view"]
        stdout: SplitParser {
            onRead: data => feed.accept(data)
        }
        onExited: {
            feed.shown = "idle";
            feed.remoteView = false;
            restart.interval = feed.backoffMs;
            feed.backoffMs = Math.min(feed.backoffMs * 2, 8000);
            restart.restart();
        }
    }

    Timer {
        id: restart
        onTriggered: bridge.running = true
    }

    Process {
        running: true
        command: [feed.lockstatusPath, "--design"]
        stdout: StdioCollector {
            onStreamFinished: feed.design = Designs.designFrom(text)
        }
    }

    /* A setting that is never answered (the helper is missing) is the banner. */
    Timer {
        interval: 3000
        running: true
        onTriggered: {
            if (feed.design === "")
                feed.design = Designs.DEFAULT_DESIGN;
        }
    }
}

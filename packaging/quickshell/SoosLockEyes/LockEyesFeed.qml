// The state feed of the lock-screen eyes (GitHub #840, Docs/LOCKSCREEN_WIDGET.md section 14).
// Loaded by the locker through its own constant file: URL, never imported. Runs the fixed
// soos-lockstatus argv (no shell, no environment), parses each line with Core.parseFeedLine
// (fail-off: anything invalid is eyes 0) and restarts the helper with a 1, 2, 4, 8, 16, 30 s
// back-off. Stderr is not read. Destroying this object stops the helper; soos-lockstatus also
// exits on its own once its stdout pipe closes.

import QtQuick
import Quickshell
import Quickshell.Io
import "core/index.mjs" as Core

Scope {
    id: root

    // The installed helper; a constant, never built from file or feed content.
    readonly property string lockstatusPath: "soos-lockstatus"

    // The feed of spec section 4.2: eyes is 0 until the first valid line.
    property string state: "idle"
    property bool remoteView: false
    property bool alarm: false
    property int eyes: 0
    // The face-in-view bit (GitHub #840): true or false from soos-daemon, null without a signal.
    property var face: null

    property int backoffMs: 1000
    property real startedAt: 0

    function off() {
        root.state = "idle";
        root.remoteView = false;
        root.alarm = false;
        root.eyes = 0;
        root.face = null;
    }

    function accept(line) {
        let parsed;
        let valid = false;
        let face = null;
        try {
            parsed = Core.parseFeedLine(line);
            valid = Core.validFeedLine(line);
            face = Core.parseFeedFace(line);
        } catch (e) {
            root.off();
            return;
        }
        // The end of a scan is judged with the face of that scan: the face changes after the state,
        // but for the first line, which has no face before it (GitHub #1049).
        if (root.face === null)
            root.face = face;
        root.state = parsed.state;
        root.remoteView = parsed.remoteView;
        root.alarm = parsed.alarm;
        root.eyes = parsed.eyes;
        root.face = face;
        // Any valid line (the setting off included) proves the helper works: reset the back-off.
        if (valid)
            root.backoffMs = 1000;
    }

    Process {
        id: helper
        running: true
        command: [root.lockstatusPath, "--watch", "--remote-view", "--alarm", "--eyes"]
        stdout: SplitParser {
            onRead: data => root.accept(data)
        }
        onStarted: root.startedAt = Date.now()
        onExited: {
            root.off();
            if (Date.now() - root.startedAt >= 30000)
                root.backoffMs = 1000;
            restart.interval = root.backoffMs;
            root.backoffMs = Math.min(root.backoffMs * 2, 30000);
            restart.restart();
        }
    }

    Timer {
        id: restart
        interval: 1000
        repeat: false
        onTriggered: helper.running = true
    }
}

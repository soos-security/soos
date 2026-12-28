.pragma library
/*
 * Readers of `soos-lockstatus` for the quickshell feed of the lock-screen designs (GitHub 1008,
 * Docs/LOCKSCREEN_WIDGET.md section 17). A line of `--watch --remote-view` has exactly four keys;
 * anything else is ignored. A design outside the closed set is the banner.
 */

var MAX_LINE_CHARS = 256;
var LINE_KEYS = "available,remote_view,sequence,state";
var STATE_NAMES = ["idle", "scanning", "not_recognized", "awaiting_intent"];
var DESIGN_NAMES = ["curtain", "banner", "eyes", "off"];
var DEFAULT_DESIGN = "banner";

/* {state, remoteView} of one line, null for a line to ignore. */
function parseLine(text) {
    if (typeof text !== "string" || text.length > MAX_LINE_CHARS)
        return null;
    var line;
    try {
        line = JSON.parse(text);
    } catch (e) {
        return null;
    }
    if (line === null || typeof line !== "object" || Object.keys(line).sort().join(",") !== LINE_KEYS)
        return null;
    if (typeof line.available !== "boolean" || typeof line.remote_view !== "boolean")
        return null;
    if (typeof line.sequence !== "number" || STATE_NAMES.indexOf(line.state) < 0)
        return null;
    return {state: line.available ? line.state : "idle", remoteView: line.remote_view};
}

function designFrom(word) {
    return DESIGN_NAMES.indexOf(word) >= 0 ? word : DEFAULT_DESIGN;
}

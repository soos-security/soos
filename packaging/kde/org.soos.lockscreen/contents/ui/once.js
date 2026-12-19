.pragma library
/*
 * Reader of `soos-lockstatus --once --format text` for the KDE Plasma lock screen wallpaper
 * (GitHub 352 item 5; Docs/LOCKSCREEN_WIDGET.md sections 5 and 15).
 *
 * The bridge prints one of a closed set of strings: nothing (idle, and every transport error),
 * "Scanning", "Not recognized" or "Blink twice to unlock", optionally followed by two spaces
 * and "Remote camera view" (or that line alone while idle). Anything else, a non-zero exit or
 * a crash reads Idle. "Blink twice to unlock" is the dedicated prompt of the opt-in double-blink
 * gesture (GitHub 680, owner decision 2026-12-19): shown with its own words, never as Scanning.
 */

var MAX_OUTPUT_CHARS = 64;
var REMOTE_VIEW_TEXT = "Remote camera view";
var REMOTE_VIEW_SEPARATOR = "  ";

/* Root-owned locations only, picked by where the package itself is installed. */
var SYSTEM_COMMAND = "/usr/bin/soos-lockstatus --once --format text";
var LOCAL_COMMAND = "/usr/local/bin/soos-lockstatus --once --format text";
var LOCAL_PACKAGE_PREFIX = "file:///usr/local/share/";

/* The only states ever shown. */
var STATE_NAMES = ["idle", "scanning", "not_recognized", "awaiting_intent"];

function idleView() {
    return {state: "idle", remoteView: false};
}

/* The command for a package installed at `packageUrl` (a file: URL string). */
function commandFor(packageUrl) {
    var url = String(packageUrl);
    if (url.indexOf(LOCAL_PACKAGE_PREFIX) === 0)
        return LOCAL_COMMAND;
    return SYSTEM_COMMAND;
}

function scanState(words) {
    switch (words) {
    case "":
        return "idle";
    case "Scanning":
        return "scanning";
    case "Blink twice to unlock":
        return "awaiting_intent";
    case "Not recognized":
        return "not_recognized";
    default:
        return null;
    }
}

/* One `--once --format text` output; Idle for anything outside the closed set. */
function parse(stdout) {
    if (typeof stdout !== "string" || stdout.length > MAX_OUTPUT_CHARS)
        return idleView();
    if (stdout === REMOTE_VIEW_TEXT)
        return {state: "idle", remoteView: true};
    var suffix = REMOTE_VIEW_SEPARATOR + REMOTE_VIEW_TEXT;
    var words = stdout;
    var remote = false;
    if (stdout.length > suffix.length && stdout.slice(stdout.length - suffix.length) === suffix) {
        words = stdout.slice(0, stdout.length - suffix.length);
        remote = true;
    }
    var state = scanState(words);
    if (state === null || (remote && state === "idle"))
        return idleView();
    return {state: state, remoteView: remote};
}

/*
 * The view of one finished run of the Plasma5Support "executable" engine. Only "exit code",
 * "exit status" and "stdout" are read; "stderr" never is.
 */
function fromExecutable(data) {
    if (data === null || typeof data !== "object")
        return idleView();
    /* Numbers or enum values: QProcess::NormalExit is 0. Missing keys read NaN. */
    if (Number(data["exit code"]) !== 0 || Number(data["exit status"]) !== 0)
        return idleView();
    return parse(data["stdout"]);
}

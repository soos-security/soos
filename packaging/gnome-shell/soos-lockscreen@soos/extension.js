/*
 * soos lock-screen extension (GitHub 405 and 924; ADR 2026-10-17 "GNOME Shell Lock-Screen
 * Extension", ADR 2026-12-26 "Three Lock-Screen Designs on GNOME"; user documentation
 * Docs/LOCKSCREEN_WIDGET.md section 11).
 *
 * While the session is locked, runs `soos-lockstatus --watch --remote-view` (fixed argv, no
 * shell), reads its JSON lines with a bounded length and draws the state in the design chosen in
 * ~/.config/soos/lock-screen.toml: "curtain", "banner" (without a choice), "eyes" or "off". Only
 * four states exist (Idle, Scanning, Not recognized, and the prompt of the opt-in double-blink
 * gesture, GitHub 680: a running scan shown with its own words, never as Scanning);
 * `available: false` looks exactly like Idle. While a soos-remote live camera view runs, the
 * motionless amber words "Remote camera view" show in every design and with "off" (GitHub 763;
 * ADR 2026-12-12 "On-Screen Remote View Indicator": no setting hides them).
 *
 * The extension reads a coarse state and one flag, nothing else: it cannot unlock, start a scan,
 * wake the camera or send input, and it connects no input signal at all. No actor is reactive.
 * After the unlock, when GNOME has given the desktop back, a design may play one short exit.
 *
 * Kill switch: when /etc/soos/lockwidget.disable exists at lock time, nothing is shown and no
 * process is started. Reduced motion follows org.gnome.desktop.interface enable-animations
 * through the shell's St.Settings mirror.
 */

import GLib from 'gi://GLib';
import Gio from 'gi://Gio';
import St from 'gi://St';
import Clutter from 'gi://Clutter';
import Meta from 'gi://Meta';

import * as Layout from 'resource:///org/gnome/shell/ui/layout.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

/* Root-owned locations only: no PATH lookup, no home directory. */
const SOOS_LOCKSTATUS_CANDIDATES = ['/usr/bin/soos-lockstatus', '/usr/local/bin/soos-lockstatus'];
const KILL_SWITCH_PATH = '/etc/soos/lockwidget.disable';
/* The core of the lock-screen eyes (GitHub 840), installed with soos for quickshell. */
const EYES_CORE_DIRS = [
    '/usr/share/soos/quickshell/SoosLockEyes/core',
    '/usr/local/share/soos/quickshell/SoosLockEyes/core'];

/*
 * The setting, written by crates/lock-eyes/src/design.rs: one line `design = "<word>"`. Without a
 * file, or with one that is not valid or not ours, the design is DEFAULT_DESIGN.
 */
const DESIGNS = ['curtain', 'banner', 'eyes', 'off'];
const DEFAULT_DESIGN = 'banner';
const SETTING_DIR_NAME = 'soos';
const SETTING_FILE_NAME = 'lock-screen.toml';
const MAX_SETTING_BYTES = 512;

/*
 * The `--watch --remote-view` line contract (Docs/LOCKSCREEN_WIDGET.md section 6), keys sorted.
 * The fourth key is always present in that mode: a line without it is a protocol error.
 */
const WATCH_KEYS = ['available', 'remote_view', 'sequence', 'state'];
const STATES = ['idle', 'scanning', 'not_recognized', 'awaiting_intent'];
/* A bridge line is at most 128 bytes; anything longer than this bound is a protocol error. */
const MAX_LINE_BYTES = 256;
const READ_CHUNK_BYTES = 256;
const RESPAWN_DELAYS_MS = [1000, 2000, 4000, 8000];
/* A scan older than this reads Idle in the daemon (Docs/IPC_PROTOCOL.md section 14). */
const SCAN_MAX_AGE_MS = 10000;

/* Motion tokens mirrored from Docs/UI_MOTION.md (as in soos-lock-widget). */
const T_SHORT_MS = 180;
const T_MEDIUM_MS = 260;
const T_PENDING_MS = 1200;
const SLIDE_PX = 8;
const PENDING_LOOP_MAX_MS = 4800;

/*
 * The exit after the unlock never lasts longer than this, on the clock of the shell itself: at the unlock
 * GNOME turns the extensions of the desktop on and draws nothing meanwhile, for a second or more. That
 * time counts for one tick of the limit, and for one step of the movement, which waits for it.
 */
const LEAVE_MAX_MS = 1200;
const LEAVE_TICK_MS = 100;
const LEAVE_STEP_MS = 50;

/* The drawings are in the pixels of a screen of this width and scale with the monitor. */
const DRAWN_WIDTH = 2560;
const DRAWN_HEIGHT = 1600;
const BANNER_WIDTH = 753;
const BANNER_HEIGHT = 94;
const LINE_X = 200;
const LINE_WIDTH = 353;
const LINE_Y = 75;
const LINE_HEIGHT = 6;
const LINE_SCAN = 176;
const LINE_BLINK = 92;
const BANDS = 12;
/* Light of a band at rest, from the edge of the screen to its centre, and in the other states. */
const LIGHT_REST = [0.34, 0.2, 0.27, 0.13, 0.22, 0.1];
const LIGHT_RISE = 0.4;
const LIGHT_BLINK = 0.5;
const LIGHT_SHUT = 0.05;
const LIGHT_LEAVE = 0.66;
const EYES_MAX_WIDTH = 960;
const EYES_SHARE = 0.44;
const EYES_RATIO = 7.6;
const EYES_DENSITY = 124;

/* The wordmark (WORDMARK of crates/gui/src/brand.rs, view box 512 x 64): one shape, so no line
 * shows where two parts meet. */
const WORDMARK_WIDTH = 512;
const WORDMARK = [
    ['M', 8, 0, 'H', 128, 'V', 16, 'C', 128, 7.163, 135.163, 0, 144, 0, 'H', 240, 'C', 248.837,
        0, 256, 7.163, 256, 16, 'C', 256, 7.163, 263.163, 0, 272, 0, 'H', 368, 'C', 376.837, 0,
        384, 7.163, 384, 16, 'H', 272, 'V', 40, 'C', 272, 44.418, 275.582, 48, 280, 48, 'H', 360,
        'C', 364.418, 48, 368, 44.418, 368, 40, 'V', 32, 'H', 400, 'V', 48, 'H', 453.836, 'C',
        457.417, 48, 458.295, 43.016, 454.93, 41.792, 'L', 384, 16, 'V', 8, 'C', 384, 3.582,
        387.582, 0, 392, 0, 'H', 512, 'V', 32, 'H', 496, 'V', 16, 'H', 442.164, 'C', 438.583, 16,
        437.705, 20.984, 441.07, 22.208, 'L', 512, 48, 'V', 56, 'C', 512, 60.418, 508.418, 64,
        504, 64, 'H', 384, 'V', 48, 'C', 384, 56.837, 376.837, 64, 368, 64, 'H', 272, 'C',
        263.163, 64, 256, 56.837, 256, 48, 'C', 256, 56.837, 248.837, 64, 240, 64, 'H', 144, 'C',
        135.163, 64, 128, 56.837, 128, 48, 'H', 240, 'V', 24, 'C', 240, 19.582, 236.418, 16, 232,
        16, 'H', 152, 'C', 147.582, 16, 144, 19.582, 144, 24, 'V', 32, 'H', 112, 'V', 16, 'H',
        58.164, 'C', 54.583, 16, 53.705, 20.984, 57.07, 22.208, 'L', 128, 48, 'V', 56, 'C', 128,
        60.418, 124.418, 64, 120, 64, 'H', 0, 'V', 32, 'H', 16, 'V', 48, 'H', 69.836, 'C',
        73.417, 48, 74.295, 43.016, 70.93, 41.792, 'L', 0, 16, 'V', 8, 'C', 0, 3.582, 3.582, 0,
        8, 0, 'Z', 'M', 256, 32, 'H', 240, 'C', 248.837, 32, 256, 39.163, 256, 48, 'Z', 'M', 256,
        32, 'H', 272, 'C', 263.163, 32, 256, 24.837, 256, 16, 'Z'],
];

const LABELS = {
    idle: '',
    scanning: 'Scanning',
    not_recognized: 'Not recognized',
    awaiting_intent: 'Blink twice to unlock',
};
/**
 * Whether a scan runs: Scanning, or the double-blink prompt (GitHub 680).
 *
 * @param {string} shown - one of STATES
 * @returns {boolean} true while a scan runs
 */
function isPending(shown) {
    return shown === 'scanning' || shown === 'awaiting_intent';
}
const REMOTE_VIEW_LABEL = 'Remote camera view';
/* Every actor of this extension lets everything through. */
const INERT = {reactive: false, can_focus: false, track_hover: false};
const IDLE_VIEW = {state: 'idle', available: false, sequence: 0, remoteView: false};

/**
 * Parses one `--watch --remote-view` line; returns null for anything but an object with exactly
 * the four keys and valid values. Only `state`, `available`, `sequence` and `remote_view` are
 * ever read.
 *
 * @param {string} text - one line without its newline
 * @returns {object|null} the view
 */
function parseLine(text) {
    let value;
    try {
        value = JSON.parse(text);
    } catch {
        return null;
    }
    if (value === null || typeof value !== 'object' || Array.isArray(value))
        return null;
    const keys = Object.keys(value).sort();
    if (keys.length !== WATCH_KEYS.length)
        return null;
    for (let i = 0; i < WATCH_KEYS.length; i++) {
        if (keys[i] !== WATCH_KEYS[i])
            return null;
    }
    if (!STATES.includes(value.state) || typeof value.available !== 'boolean')
        return null;
    if (!Number.isSafeInteger(value.sequence) || value.sequence < 0)
        return null;
    if (typeof value.remote_view !== 'boolean')
        return null;
    return {
        state: value.state,
        available: value.available,
        sequence: value.sequence,
        remoteView: value.remote_view,
    };
}

/**
 * The state drawn on the screen: a transport error is drawn exactly like Idle.
 *
 * @param {object} view - a parsed view
 * @returns {string} one of STATES
 */
function present(view) {
    return view.available ? view.state : 'idle';
}

/**
 * @returns {number} CLOCK_MONOTONIC in milliseconds
 */
function nowMs() {
    return GLib.get_monotonic_time() / 1000;
}

/**
 * The first candidate that is a root-owned regular file, not writable by group or others, and
 * executable; null when none is.
 *
 * @returns {string|null} absolute path of soos-lockstatus
 */
function findLockstatus() {
    for (const path of SOOS_LOCKSTATUS_CANDIDATES) {
        try {
            const info = Gio.File.new_for_path(path).query_info(
                'standard::type,unix::uid,unix::mode,access::can-execute',
                Gio.FileQueryInfoFlags.NONE, null);
            if (info.get_file_type() === Gio.FileType.REGULAR &&
                info.get_attribute_uint32('unix::uid') === 0 &&
                (info.get_attribute_uint32('unix::mode') & 0o022) === 0 &&
                info.get_attribute_boolean('access::can-execute'))
                return path;
        } catch {
            /* Missing or unreadable: try the next candidate. */
        }
    }
    return null;
}

/**
 * Whether `path` is a `type` owned by root and not writable by group or others.
 *
 * @param {string} path - absolute path
 * @param {Gio.FileType} type - the expected type
 * @returns {boolean} true when it can be trusted
 */
function isRootOwned(path, type) {
    try {
        const info = Gio.File.new_for_path(path).query_info(
            'standard::type,unix::uid,unix::mode',
            Gio.FileQueryInfoFlags.NOFOLLOW_SYMLINKS, null);
        return info.get_file_type() === type &&
            info.get_attribute_uint32('unix::uid') === 0 &&
            (info.get_attribute_uint32('unix::mode') & 0o022) === 0;
    } catch {
        return false;
    }
}

/**
 * What tells one version of a file from the next; null unless only root can write it and its folder.
 *
 * @param {string} path - absolute path
 * @returns {string|null} the mark of the file that is there now
 */
function stampOf(path) {
    if (!isRootOwned(GLib.path_get_dirname(path), Gio.FileType.DIRECTORY) ||
        !isRootOwned(path, Gio.FileType.REGULAR))
        return null;
    try {
        const info = Gio.File.new_for_path(path).query_info(
            'unix::inode,time::changed,time::changed-usec', Gio.FileQueryInfoFlags.NONE, null);
        return ['unix::inode', 'time::changed', 'time::changed-usec'].map(function (name) {
            return info.get_attribute_as_string(name);
        }).join(' ');
    } catch {
        return null;
    }
}

/*
 * This file, the version of it that was tried last, and the path of the next try. GNOME Shell reads an
 * extension only at login, and GJS keeps one module for each path: `/proc/self/root` is the same root
 * folder under another name.
 * shortcut: the kernel follows 40 links, so about 19 updates in one login; then the version stays.
 */
const OWN_PATH = GLib.filename_from_uri(import.meta.url)[0];
/** The `/proc/self/root` in front of it, one for each update of this login. */
const OWN_ROOT = /^(?:\/proc\/self\/root)*/.exec(OWN_PATH)[0];
let nextPath = OWN_PATH;
let lastStamp = stampOf(OWN_PATH);

/**
 * The entry of the eyes core in the first trusted directory; null when none is.
 *
 * @returns {string|null} absolute path of index.mjs
 */
function findEyesCore() {
    for (const dir of EYES_CORE_DIRS) {
        const entry = `${dir}/index.mjs`;
        if (isRootOwned(dir, Gio.FileType.DIRECTORY) && isRootOwned(entry, Gio.FileType.REGULAR))
            return entry;
    }
    return null;
}

/**
 * The word of a setting file: blank lines, comment lines and exactly one `design = "<word>"`.
 *
 * @param {string} text - the whole file
 * @returns {string|null} one of DESIGNS
 */
function parseDesign(text) {
    let word = null;
    for (const raw of text.split('\n')) {
        const line = raw.replace(/\r$/, '').replace(/^[ \t]+|[ \t]+$/g, '');
        if (line === '' || line.startsWith('#'))
            continue;
        const found = /^design[ \t]*=[ \t]*"([a-z]+)"$/.exec(line);
        if (word !== null || found === null || !DESIGNS.includes(found[1]))
            return null;
        word = found[1];
    }
    return word;
}

/**
 * The chosen design: a regular file of this user, not writable by group or others, bounded.
 *
 * @returns {string} one of DESIGNS
 */
function readDesign() {
    try {
        const file = Gio.File.new_for_path(GLib.build_filenamev(
            [GLib.get_user_config_dir(), SETTING_DIR_NAME, SETTING_FILE_NAME]));
        const info = file.query_info('standard::type,standard::size,unix::uid,unix::mode',
            Gio.FileQueryInfoFlags.NOFOLLOW_SYMLINKS, null);
        if (info.get_file_type() !== Gio.FileType.REGULAR ||
            info.get_attribute_uint32('unix::uid') !== Gio.Credentials.new().get_unix_user() ||
            (info.get_attribute_uint32('unix::mode') & 0o022) !== 0 ||
            info.get_size() > MAX_SETTING_BYTES)
            return DEFAULT_DESIGN;
        const stream = file.read(null);
        const bytes = stream.read_bytes(MAX_SETTING_BYTES + 1, null).toArray();
        stream.close(null);
        if (bytes.length > MAX_SETTING_BYTES)
            return DEFAULT_DESIGN;
        return parseDesign(new TextDecoder('utf-8', {fatal: true}).decode(bytes)) ?? DEFAULT_DESIGN;
    } catch {
        /* No file, or not readable: no choice. */
        return DEFAULT_DESIGN;
    }
}

/**
 * The background group of the unlock dialog, below its clock and its prompt; null when the
 * shield is not built as expected.
 *
 * @returns {Clutter.Actor|null} the background group
 */
function findDialogBackground() {
    for (const group of Main.layoutManager.screenShieldGroup.get_children()) {
        if (group.name !== 'lockDialogGroup')
            continue;
        const dialog = group.get_first_child();
        if (dialog === null || dialog.get_n_children() < 2)
            return null;
        return dialog.get_first_child();
    }
    return null;
}

/**
 * The place and the size of every monitor, to notice that one came or went.
 *
 * @returns {string} a text to compare
 */
function monitorLayout() {
    const places = [String(Main.layoutManager.primaryIndex)];
    for (const {x, y, width, height} of Main.layoutManager.monitors)
        places.push(`${x},${y},${width},${height}`);
    return places.join(' ');
}

/**
 * Pixels of the screen for one pixel of the drawings.
 *
 * @param {object} monitor - a monitor of the layout manager
 * @returns {number} the scale
 */
function drawnScale(monitor) {
    return Math.min(2, Math.max(0.5, monitor.width / DRAWN_WIDTH));
}

/**
 * The same level of light in every band.
 *
 * @param {number} level - 0 to 1
 * @returns {number[]} one level per place
 */
function evenly(level) {
    return new Array(BANDS / 2).fill(level);
}

/**
 * A label of the state, `size` pixels of the screen high.
 *
 * @param {number} size - font size in pixels of the screen
 * @returns {St.Label} the label
 */
function makeWord(size) {
    const factor = St.ThemeContext.get_for_stage(global.stage).scale_factor;
    return new St.Label({
        ...INERT,
        style_class: 'soos-word',
        style: `font-size: ${Math.round(size / factor)}px;`,
        text: '',
        x_expand: true,
        y_expand: true,
        x_align: Clutter.ActorAlign.CENTER,
        y_align: Clutter.ActorAlign.CENTER,
    });
}

/**
 * Fills the outline of the island in the foreground colour of the area.
 *
 * @param {St.DrawingArea} area - the island
 */
function drawIsland(area) {
    const [width] = area.get_surface_size();
    const color = area.get_theme_node().get_foreground_color();
    const cr = area.get_context();
    try {
        cr.scale(width / BANNER_WIDTH, width / BANNER_WIDTH);
        cr.setSourceRGBA(color.red / 255, color.green / 255, color.blue / 255, color.alpha / 255);
        cr.moveTo(0, 0);
        cr.lineTo(BANNER_WIDTH, 0);
        cr.lineTo(631, 81.6);
        cr.curveTo(619.8, 89.1, 606.7, 93.1, 593.3, 93.1);
        cr.lineTo(158.6, 93.1);
        cr.curveTo(145.1, 93.1, 131.8, 89, 120.5, 81.3);
        cr.closePath();
        cr.fill();
    } finally {
        cr.$dispose();
    }
}

/**
 * Fills the wordmark in the foreground colour of the area.
 *
 * @param {St.DrawingArea} area - the logo
 */
function drawWordmark(area) {
    const [width] = area.get_surface_size();
    const color = area.get_theme_node().get_foreground_color();
    const cr = area.get_context();
    try {
        cr.scale(width / WORDMARK_WIDTH, width / WORDMARK_WIDTH);
        cr.setSourceRGBA(color.red / 255, color.green / 255, color.blue / 255, color.alpha / 255);
        for (const path of WORDMARK) {
            let x = 0;
            let y = 0;
            for (let i = 0; i < path.length;) {
                switch (path[i]) {
                case 'M':
                    [x, y] = path.slice(i + 1, i + 3);
                    cr.moveTo(x, y);
                    i += 3;
                    break;
                case 'L':
                    [x, y] = path.slice(i + 1, i + 3);
                    cr.lineTo(x, y);
                    i += 3;
                    break;
                case 'H':
                    x = path[i + 1];
                    cr.lineTo(x, y);
                    i += 2;
                    break;
                case 'V':
                    y = path[i + 1];
                    cr.lineTo(x, y);
                    i += 2;
                    break;
                case 'C':
                    [x, y] = path.slice(i + 5, i + 7);
                    cr.curveTo(...path.slice(i + 1, i + 7));
                    i += 7;
                    break;
                default:
                    cr.closePath();
                    i += 1;
                }
            }
            cr.fill();
        }
    } finally {
        cr.$dispose();
    }
}

/*
 * What the painter of the eyes core (paintBand) needs of a canvas context, on a cairo context.
 * The outline of the band is the only path with arcTo: the layer that only holds the moving dots
 * leaves it to the still layer below.
 */
class EyesCanvas {
    constructor(cr, outline) {
        this._cr = cr;
        this._outline = outline;
        this._skip = false;
        this.globalAlpha = 1;
        this.lineWidth = 1;
        this.fillStyle = '';
        this.strokeStyle = '';
    }

    beginPath() {
        this._skip = false;
        this._cr.newPath();
    }

    closePath() {
        this._cr.closePath();
    }

    moveTo(x, y) {
        this._cr.moveTo(x, y);
    }

    lineTo(x, y) {
        this._cr.lineTo(x, y);
    }

    arc(x, y, r, from, to) {
        this._cr.arc(x, y, r, from, to);
    }

    /* The two arcs of the band turn clockwise, by less than half a turn. */
    arcTo(x1, y1, x2, y2, r) {
        this._skip = !this._outline;
        const [x0, y0] = this._cr.getCurrentPoint();
        const from = Math.atan2(y0 - y1, x0 - x1);
        let turn = Math.atan2(y2 - y1, x2 - x1) - from;
        turn -= 2 * Math.PI * Math.round(turn / (2 * Math.PI));
        const middle = from + turn / 2;
        const far = r / Math.sin(Math.abs(turn) / 2);
        const near = r / Math.tan(Math.abs(turn) / 2);
        const cx = x1 + Math.cos(middle) * far;
        const cy = y1 + Math.sin(middle) * far;
        const to = from + turn;
        this._cr.arc(cx, cy, r,
            Math.atan2(y1 + Math.sin(from) * near - cy, x1 + Math.cos(from) * near - cx),
            Math.atan2(y1 + Math.sin(to) * near - cy, x1 + Math.cos(to) * near - cx));
    }

    clearRect() {
        /* A repaint of an St.DrawingArea starts from an empty surface. */
    }

    _use(style) {
        const hex = /^#(..)(..)(..)$/.exec(style);
        const parts = hex
            ? [parseInt(hex[1], 16), parseInt(hex[2], 16), parseInt(hex[3], 16), 1]
            : style.slice(style.indexOf('(') + 1, -1).split(',');
        this._cr.setSourceRGBA(parts[0] / 255, parts[1] / 255, parts[2] / 255,
            (parts[3] ?? 1) * this.globalAlpha);
    }

    fill() {
        if (this._skip)
            return;
        this._use(this.fillStyle);
        this._cr.fillPreserve();
    }

    stroke() {
        if (this._skip)
            return;
        this._use(this.strokeStyle);
        this._cr.setLineWidth(this.lineWidth);
        this._cr.strokePreserve();
    }
}

/*
 * A design has: show(shown, remote), which draws a state and says whether the design itself holds
 * the words of the remote view; beat(n), called every T_PENDING_MS while a scan runs; leave(ms),
 * which draws its exit `ms` after its start, from 0 on, and says whether it is over; destroy(). `actor`
 * is what the extension hangs at the top, or null.
 */

/* How far a movement of `duration` is after `ms`, from 0 to 1: slow first. */
function easeIn(ms, duration) {
    return Math.min(1, ms / duration) ** 2;
}

/* The same, slow at both ends. */
function easeInOut(ms, duration) {
    const t = Math.max(0, Math.min(1, ms / duration));
    return t < 0.5 ? 4 * t ** 3 : 1 - 4 * (1 - t) ** 3;
}

/* An island of a fixed size at the top edge: the logo, or the word of the state, and a line. */
class BannerDesign {
    constructor(monitor) {
        const k = drawnScale(monitor);
        this._k = k;
        this._word = '';
        this._warn = false;
        this._shown = null;
        const width = Math.round(BANNER_WIDTH * k);
        const height = Math.round(BANNER_HEIGHT * k);
        this._height = height;
        this.actor = new St.Widget({...INERT, width, height, x_align: Clutter.ActorAlign.CENTER});
        this._island = new St.DrawingArea({...INERT, style_class: 'soos-island', width, height});
        this._island.connect('repaint', area => {
            try {
                drawIsland(area);
            } catch {
                console.warn('soos-lockscreen: drawing the banner failed');
            }
        });
        /* A stroke of the letters is a whole number of pixels wide: every straight edge is sharp. */
        const stroke = Math.max(1, Math.round(10 * k));
        this._logo = new St.DrawingArea({
            ...INERT,
            style_class: 'soos-wordmark',
            x: Math.round(width / 2) - 16 * stroke,
            y: Math.round(47 * k) - 2 * stroke,
            width: 32 * stroke,
            height: 4 * stroke,
        });
        this._logo.connect('repaint', area => {
            try {
                drawWordmark(area);
            } catch {
                console.warn('soos-lockscreen: drawing the logo failed');
            }
        });
        const slot = new St.Widget({
            ...INERT,
            layout_manager: new Clutter.BinLayout(),
            y: Math.round(20 * k),
            width,
            height: Math.round(52 * k),
        });
        this._label = makeWord(35 * k);
        this._label.opacity = 0;
        slot.add_child(this._label);
        this.actor.add_child(this._island);
        this.actor.add_child(this._logo);
        this.actor.add_child(slot);
        this.actor.add_child(this._makeLine('soos-line-track'));
        this._first = this._makeLine('');
        this._second = this._makeLine('');
        this.actor.add_child(this._first);
        this.actor.add_child(this._second);
    }

    _makeLine(style) {
        const k = this._k;
        const height = Math.max(2, Math.round(LINE_HEIGHT * k));
        const line = new St.Widget({
            ...INERT,
            style_class: `soos-line ${style}`,
            x: Math.round(LINE_X * k),
            y: Math.round(LINE_Y * k),
            width: Math.round(LINE_WIDTH * k),
            height,
        });
        line.set_pivot_point(0.5, 0.5);
        return line;
    }

    /* Puts a segment at rest: `x` and `width` in pixels of the drawing. */
    _place(line, x, width, style) {
        line.remove_all_transitions();
        line.translation_x = 0;
        line.scale_x = 1;
        line.x = Math.round((LINE_X + x) * this._k);
        line.width = Math.round(width * this._k);
        line.style_class = `soos-line ${style}`;
        line.opacity = width > 0 ? 255 : 0;
    }

    show(shown, remote) {
        const inside = remote && shown === 'idle';
        const key = `${shown} ${inside}`;
        if (key !== this._shown) {
            this._shown = key;
            this._say(inside ? REMOTE_VIEW_LABEL : LABELS[shown], inside);
            this._place(this._second, 0, 0, '');
            if (inside || shown === 'not_recognized') {
                this._place(this._first, 0, LINE_WIDTH, 'soos-line-warn');
            } else if (shown === 'scanning') {
                this._place(this._first, 0, LINE_SCAN, '');
            } else if (shown === 'awaiting_intent') {
                this._place(this._first, 49, LINE_BLINK, '');
                this._place(this._second, 209, LINE_BLINK, '');
            } else {
                this._place(this._first, 0, 0, '');
            }
        }
        return remote && shown === 'idle';
    }

    /*
     * The word leaves upwards, the next one or the logo comes in its place. The notice of the
     * remote view (`warn`) is there at once, and leaves at once: it never moves.
     */
    _say(word, warn) {
        if (word === this._word)
            return;
        const visible = this._word !== '';
        const still = warn || this._warn;
        this._word = word;
        this._warn = warn;
        if (still) {
            this._logo.remove_all_transitions();
            this._logo.opacity = word === '' ? 255 : 0;
            this._label.remove_all_transitions();
            this._putWord();
            this._label.translation_y = 0;
            this._label.opacity = word === '' ? 0 : 255;
            return;
        }
        this._logo.ease({
            opacity: word === '' ? 255 : 0,
            duration: T_SHORT_MS,
            delay: word === '' ? T_SHORT_MS : 0,
            mode: Clutter.AnimationMode.EASE_OUT_QUAD,
        });
        this._label.ease({
            opacity: 0,
            translation_y: visible ? -SLIDE_PX : 0,
            duration: T_SHORT_MS,
            mode: Clutter.AnimationMode.EASE_OUT_QUAD,
            onComplete: () => {
                try {
                    this._putWord();
                    this._label.translation_y = this._word === '' ? 0 : SLIDE_PX;
                    this._label.ease({
                        opacity: this._word === '' ? 0 : 255,
                        translation_y: 0,
                        duration: T_SHORT_MS,
                        mode: Clutter.AnimationMode.EASE_OUT_QUAD,
                    });
                } catch {
                    console.warn('soos-lockscreen: showing a word failed');
                }
            },
        });
    }

    _putWord() {
        this._label.text = this._word;
        if (this._warn)
            this._label.add_style_class_name('soos-word-warn');
        else
            this._label.remove_style_class_name('soos-word-warn');
    }

    beat(n) {
        if (this._shown.startsWith('scanning')) {
            this._first.ease({
                translation_x: n % 2 === 0 ? Math.round((LINE_WIDTH - LINE_SCAN) * this._k) : 0,
                duration: T_PENDING_MS,
                mode: Clutter.AnimationMode.EASE_IN_OUT_SINE,
            });
            return;
        }
        for (const line of [this._first, this._second]) {
            line.scale_x = 1;
            line.ease({
                scale_x: 0,
                duration: T_PENDING_MS / 6,
                mode: Clutter.AnimationMode.EASE_IN_OUT_SINE,
                autoReverse: true,
                repeatCount: 3,
            });
        }
    }

    leave(ms) {
        if (ms === 0) {
            this._say('', false);
            this._label.remove_all_transitions();
            this._label.opacity = 0;
            this._place(this._second, 0, 0, '');
            this._place(this._first, 0, LINE_WIDTH, 'soos-line-good');
        }
        this.actor.translation_y = -this._height * easeIn(ms, T_MEDIUM_MS);
        return ms >= T_MEDIUM_MS;
    }

    destroy() {
        this.actor.destroy();
    }
}

/* Twelve closed bands on every monitor, behind the clock and the prompt. */
class CurtainDesign {
    constructor(background) {
        this.actor = null;
        this._shown = null;
        this._curtains = [];
        this._label = null;
        const monitors = Main.layoutManager.monitors;
        try {
            for (let index = 0; index < monitors.length; index++) {
                const curtain = this._makeCurtain(monitors[index], index);
                this._curtains.push(curtain);
                background.get_parent().insert_child_above(curtain.actor, background);
            }
            this._light(LIGHT_REST, 0);
        } catch (error) {
            /* No design owns them yet: the caller cannot remove them. */
            this.destroy();
            throw error;
        }
    }

    _makeCurtain(monitor, index) {
        const {width, height} = monitor;
        const actor = new St.Widget({
            ...INERT,
            clip_to_allocation: true,
            constraints: new Layout.MonitorConstraint({index}),
        });
        const curtain = {actor, height, bands: []};
        for (let i = 0; i < BANDS; i++) {
            const place = Math.min(i, BANDS - 1 - i);
            const x = Math.round(width * i / BANDS);
            const size = Math.round(width * (i + 1) / BANDS) - x;
            const band = new St.Widget({
                ...INERT,
                style_class: 'soos-band',
                clip_to_allocation: true,
                x,
                width: size,
                height,
            });
            if (place % 3 === 1) {
                band.add_child(new St.Widget({
                    ...INERT, style_class: 'soos-band-tint', width: size, height}));
            }
            const unit = height / DRAWN_HEIGHT;
            const pink = Math.round((992 + 105.6 * place) * unit);
            const pale = Math.round((448 + 86.4 * place) * unit);
            const light = new St.Widget({...INERT, width: size, height: pink + pale});
            light.translation_y = height;
            light.add_child(new St.Widget({
                ...INERT, style_class: 'soos-light-pink', width: size, height: pink}));
            light.add_child(new St.Widget({
                ...INERT, style_class: 'soos-light-pale', y: pink, width: size, height: pale}));
            band.add_child(light);
            let refusal = null;
            if (place >= 4) {
                refusal = new St.Widget({
                    ...INERT,
                    style_class: 'soos-refusal',
                    y: height,
                    width: size,
                    height: Math.round(height * (place === 5 ? 0.39 : 0.24)),
                });
                band.add_child(refusal);
            }
            band.add_child(new St.Widget({
                ...INERT, style_class: 'soos-band-edge', width: 1, height}));
            actor.add_child(band);
            curtain.bands.push({band, light, refusal, place});
        }
        if (index === Main.layoutManager.primaryIndex) {
            const slot = new St.Widget({
                ...INERT,
                layout_manager: new Clutter.BinLayout(),
                y: Math.round(height * 0.66),
                width,
                height: Math.round(height * 0.06),
            });
            this._label = makeWord(45 * drawnScale(monitor));
            slot.add_child(this._label);
            actor.add_child(slot);
        }
        return curtain;
    }

    /* Moves the light of every band to its level, 0 dark and 1 lit from top to bottom. */
    _light(levels, duration) {
        for (const {height, bands} of this._curtains) {
            for (const {light, place} of bands) {
                light.ease({
                    translation_y: Math.round(1.03 * height * (1 - levels[place])),
                    duration,
                    mode: Clutter.AnimationMode.EASE_OUT_QUAD,
                });
            }
        }
    }

    _refuse(refused) {
        for (const {bands} of this._curtains) {
            for (const {refusal} of bands) {
                refusal?.ease({
                    translation_y: refused ? -refusal.height : 0,
                    duration: T_MEDIUM_MS,
                    mode: Clutter.AnimationMode.EASE_OUT_QUAD,
                });
            }
        }
    }

    show(shown) {
        if (shown !== this._shown) {
            this._shown = shown;
            if (this._label !== null)
                this._label.text = LABELS[shown];
            this._refuse(shown === 'not_recognized');
            if (shown === 'not_recognized')
                this._light(evenly(LIGHT_SHUT), T_MEDIUM_MS);
            else if (shown === 'awaiting_intent')
                this._light(evenly(LIGHT_BLINK), T_MEDIUM_MS);
            else
                this._light(LIGHT_REST, T_MEDIUM_MS);
        }
        return false;
    }

    /* Scanning: a wave from the centre outwards, one beat out of two. Prompt: two dips, between. */
    beat(n) {
        const scanning = this._shown === 'scanning';
        if ((n % 2 === 0) !== scanning)
            return;
        for (const {height, bands} of this._curtains) {
            for (const {light, place} of bands) {
                const level = scanning ? LIGHT_REST[place] + LIGHT_RISE : LIGHT_SHUT;
                light.remove_all_transitions();
                light.translation_y = Math.round(
                    1.03 * height * (1 - (scanning ? LIGHT_REST[place] : LIGHT_BLINK)));
                light.ease({
                    translation_y: Math.round(1.03 * height * (1 - level)),
                    duration: scanning ? T_PENDING_MS * 0.4 : T_PENDING_MS / 6,
                    delay: scanning ? (BANDS / 2 - 1 - place) * 110 : 0,
                    mode: Clutter.AnimationMode.EASE_IN_OUT_SINE,
                    autoReverse: true,
                    repeatCount: scanning ? 1 : 3,
                });
            }
        }
    }

    /* The bands rise one after the other from the centre, like the pipes of an organ. */
    leave(ms) {
        if (ms === 0) {
            this._refuse(false);
            this._label?.hide();
            this._light(evenly(LIGHT_LEAVE), T_MEDIUM_MS);
            for (const {actor} of this._curtains) {
                actor.get_parent().remove_child(actor);
                Main.layoutManager.uiGroup.add_child(actor);
            }
        }
        let over = true;
        for (const {height, bands} of this._curtains) {
            for (const {band, place} of bands) {
                const done = easeInOut(ms - (BANDS / 2 - 1 - place) * 60, T_PENDING_MS / 2);
                band.translation_y = -height * done;
                over &&= done === 1;
            }
        }
        return over;
    }

    destroy() {
        for (const {actor} of this._curtains)
            actor.destroy();
        this._curtains = [];
        this._label = null;
    }
}

/* The band of LED eyes of GitHub 840, simulated and painted by its own core. */
class EyesDesign {
    constructor(core, monitor, reduced, broken) {
        const factor = St.ThemeContext.get_for_stage(global.stage).scale_factor;
        const width = Math.round(Math.min(EYES_MAX_WIDTH * factor, monitor.width * EYES_SHARE));
        const height = Math.ceil(width / EYES_RATIO);
        this._core = core;
        this._broken = broken;
        this._timerId = 0;
        this._failed = false;
        this._start = nowMs();
        this._feed = {state: 'idle', remoteView: false, alarm: false, eyes: EYES_DENSITY, face: null};
        this._control = core.createController({
            W: width,
            H: width / EYES_RATIO,
            surfaceW: monitor.width,
            surfaceH: monitor.height,
            density: EYES_DENSITY,
            seed: GLib.random_int(),
            reduced,
        });
        this.actor = new St.Widget({
            ...INERT,
            x_align: Clutter.ActorAlign.CENTER,
            layout_manager: new Clutter.BoxLayout({
                orientation: Clutter.Orientation.VERTICAL,
                spacing: Math.round(SLIDE_PX * factor),
            }),
        });
        const eyes = new St.Widget({...INERT, width, height});
        const still = new St.DrawingArea({...INERT, width, height});
        still.connect('repaint', area => {
            try {
                this._paintStill(area);
            } catch {
                this._fail();
            }
        });
        this._area = new St.DrawingArea({...INERT, width, height});
        this._area.connect('repaint', area => {
            try {
                this._paint(area);
            } catch {
                this._fail();
            }
        });
        eyes.add_child(still);
        eyes.add_child(this._area);
        this._label = makeWord(38 * drawnScale(monitor));
        this.actor.add_child(eyes);
        this.actor.add_child(this._label);
    }

    /* Another painting later, or the end of the design: never from inside a painting. */
    _later(delay) {
        if (this._timerId !== 0)
            GLib.Source.remove(this._timerId);
        this._timerId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, delay, () => {
            try {
                this._timerId = 0;
                if (this._failed)
                    this._broken();
                else
                    this._area.queue_repaint();
            } catch {
                console.warn('soos-lockscreen: the next frame of the eyes failed');
            }
            return GLib.SOURCE_REMOVE;
        });
    }

    _fail() {
        this._failed = true;
        this._later(0);
    }

    /* The band and its dots, all dark: painted once. */
    _paintStill(area) {
        const cr = area.get_context();
        try {
            const {frame, paintBand} = this._core;
            const dots = frame(this._control, 0);
            const n = dots.count;
            paintBand(new EyesCanvas(cr, true), {
                ...dots,
                cls: new Uint8Array(n),
                glow: new Float32Array(n),
                bucket: new Uint8Array(n),
                mood: 'idle',
            });
        } finally {
            cr.$dispose();
        }
    }

    /*
     * One step and the dots that are not dark. The next step is asked from here, so nothing runs
     * while the screen is off, and nothing at all once the core sleeps deeply (interval 0).
     */
    _paint(area) {
        const {tick, frame, paintBand, reportFrameCost, faulted, frameInterval} = this._core;
        const started = nowMs();
        const time = started - this._start;
        tick(this._control, time, {feed: this._feed});
        const cr = area.get_context();
        try {
            paintBand(new EyesCanvas(cr, false), this._litDots(frame(this._control, time)));
        } finally {
            cr.$dispose();
        }
        reportFrameCost(this._control, nowMs() - started);
        if (faulted(this._control)) {
            this._fail();
            return;
        }
        const interval = frameInterval(this._control, time);
        /* The still layer may have failed in this same frame: its end is not put off. */
        if (interval > 0 && !this._failed)
            this._later(Math.max(1, interval - (nowMs() - started)));
    }

    /* The same frame without its dark dots, which the still layer already shows. */
    _litDots(dots) {
        const {CLASS} = this._core;
        const kept = [];
        for (let i = 0; i < dots.count; i++) {
            const c = dots.cls[i];
            if (c === CLASS.ON || c === CLASS.HEART || c === CLASS.OFF && dots.glow[i] > 0.05)
                kept.push(i);
        }
        const n = kept.length;
        const lit = {
            ...dots,
            count: n,
            xs: new Float32Array(n),
            ys: new Float32Array(n),
            cls: new Uint8Array(n),
            glow: new Float32Array(n),
            bucket: new Uint8Array(n),
        };
        for (let i = 0; i < n; i++) {
            const from = kept[i];
            lit.xs[i] = dots.xs[from];
            lit.ys[i] = dots.ys[from];
            lit.cls[i] = dots.cls[from];
            lit.glow[i] = dots.glow[from];
        }
        return lit;
    }

    show(shown, remote) {
        this._label.text = LABELS[shown];
        this._feed.state = shown;
        this._feed.remoteView = remote;
        this._area.queue_repaint();
        return false;
    }

    beat() {
        /* The core paces itself. */
    }

    leave(ms) {
        /* No scan runs any more; the word keeps its place, so that the band does not jump. */
        this._label.opacity = 0;
        this.actor.translation_y = -this.actor.height * easeIn(ms, T_MEDIUM_MS);
        return ms >= T_MEDIUM_MS;
    }

    destroy() {
        if (this._timerId !== 0)
            GLib.Source.remove(this._timerId);
        this._timerId = 0;
        this.actor.destroy();
    }
}

export default class SoosLockscreenExtension extends Extension {
    enable() {
        try {
            if (this._next) {
                this._next.enable();
                return;
            }
            this._view = IDLE_VIEW;
            this._frame = null;
            this._column = null;
            this._remoteLabel = null;
            this._design = null;
            this._designName = DEFAULT_DESIGN;
            this._monitors = '';
            this._build = null;
            this._bridge = null;
            this._respawnId = 0;
            this._respawnIndex = 0;
            this._beatId = 0;
            this._beatCount = 0;
            this._leaveId = 0;
            this._exit = null;
            this._scanStartMs = 0;
            this._scanSequence = -1;
            this._sessionId = 0;
            this._animationsId = 0;
            this._settings = St.Settings.get();
            this._sessionId = Main.sessionMode.connect('updated', () => {
                try {
                    this._onSessionUpdated();
                } catch {
                    console.warn('soos-lockscreen: session update failed');
                }
            });
            this._animationsId = this._settings.connect('notify::enable-animations', () => {
                try {
                    this._onAnimationsChanged();
                } catch {
                    console.warn('soos-lockscreen: animation setting update failed');
                }
            });
            this._sync();
        } catch {
            console.warn('soos-lockscreen: enable failed');
            this._stopAll();
        }
    }

    disable() {
        // This extension declares the unlock-dialog session mode because its only purpose is to
        // show read-only face-scan status on the lock screen and the unlock dialog, so it must
        // stay enabled while the session is locked. It cannot unlock and connects no input
        // signal. Everything it created is removed here: the bridge process and its cancellable,
        // every GLib source, both signal handlers and every actor, also in the middle of an exit.
        if (this._next) {
            this._next.disable();
            return;
        }
        try {
            if (this._sessionId)
                Main.sessionMode.disconnect(this._sessionId);
        } catch {
            console.warn('soos-lockscreen: disconnecting the session signal failed');
        }
        this._sessionId = 0;
        try {
            if (this._animationsId && this._settings)
                this._settings.disconnect(this._animationsId);
        } catch {
            console.warn('soos-lockscreen: disconnecting the animation signal failed');
        }
        this._animationsId = 0;
        this._endLeave();
        this._removeSources();
        this._stopBridge();
        this._destroyDesign();
        this._settings = null;
        this._view = IDLE_VIEW;
    }

    _onSessionUpdated() {
        try {
            this._sync();
        } catch {
            console.warn('soos-lockscreen: session update failed');
            this._stopAll();
        }
    }

    /* Turned off while a scan runs: the beat stops. The next lock reads it for the rest. */
    _onAnimationsChanged() {
        try {
            this._applyMotionClass();
            if (this._reducedMotion()) {
                this._stopBeat();
                this._endLeave();
            }
        } catch {
            console.warn('soos-lockscreen: animation setting update failed');
        }
    }

    /* Shows the design while locked (and the kill switch is absent), lets it leave otherwise. */
    _sync() {
        try {
            const wanted = Main.sessionMode.isLocked && !this._killSwitchSet();
            if (wanted && (this._frame === null || this._leaveId !== 0)) {
                this._endLeave();
                this._buildFrame();
                this._tryDesign(readDesign());
                this._startBridge();
                this._lookForNewer();
            } else if (!wanted && this._frame !== null && this._leaveId === 0) {
                this._leave();
            }
        } catch {
            console.warn('soos-lockscreen: showing the design failed');
            this._stopAll();
        }
    }

    /* soos was updated since this file was loaded: the new version takes this lock over. */
    _lookForNewer() {
        const stamp = stampOf(OWN_PATH);
        if (stamp === null || stamp === lastStamp)
            return;
        lastStamp = stamp;
        nextPath = `/proc/self/root${nextPath}`;
        const path = nextPath;
        import(GLib.filename_to_uri(path, null)).then(module => {
            try {
                /* Another version was tried since, or runs already. */
                if (path !== nextPath || this._next)
                    return;
                /* The shell has this extension off for a moment, or nothing is locked any more, so that a
                 * version could not show that it starts: the next look tries again. */
                if (!this._settings || !Main.sessionMode.isLocked) {
                    lastStamp = null;
                    return;
                }
                this._handOver(module.default, stamp);
            } catch {
                console.warn('soos-lockscreen: starting the new version failed');
            }
        }, () => {
            try {
                console.warn('soos-lockscreen: loading the new version failed');
            } catch {
                /* Nothing to undo: this version stays. */
            }
        });
    }

    /* From here on the shell's calls go to the new version, see enable() and disable(). One that does
     * not start is dropped, and this version comes back with what it showed. */
    _handOver(Newer, stamp) {
        const next = new Newer(this.metadata);
        const view = this._view;
        this.disable();
        this._next = next;
        try {
            if (next.takeOver(view, stamp) !== true)
                throw new Error('not shown');
        } catch (error) {
            this._next = null;
            try {
                next.disable();
            } catch {
                console.warn('soos-lockscreen: stopping the new version failed');
            }
            this.enable();
            this._applyView(view);
            throw error;
        }
        this._reloadStyle();
    }

    /* Called by the version before, with what it showed and the mark of this file. Returns whether the
     * lock shows what it must: enable() keeps its own errors. */
    takeOver(view, stamp) {
        lastStamp = stamp;
        this.enable();
        this._applyView(view);
        const wanted = Main.sessionMode.isLocked && !this._killSwitchSet();
        return this._settings !== null && (this._frame !== null || !wanted);
    }

    /* The style sheet of the new version. One that cannot be read leaves the one before. */
    _reloadStyle() {
        try {
            /* The address that the shell itself loaded, and will unload. */
            const style = this.dir.get_child('stylesheet.css');
            const theme = St.ThemeContext.get_for_stage(global.stage).get_theme();
            const trial = Gio.File.new_for_path(`/proc/self/root${style.get_path()}`);
            theme.load_stylesheet(trial);
            theme.unload_stylesheet(trial);
            theme.unload_stylesheet(style);
            theme.load_stylesheet(style);
        } catch {
            console.warn('soos-lockscreen: loading the new style failed');
        }
    }

    _killSwitchSet() {
        return GLib.file_test(KILL_SWITCH_PATH, GLib.FileTest.EXISTS);
    }

    _reducedMotion() {
        return !this._settings || !this._settings.enable_animations;
    }

    /* What hangs at the top of the primary monitor: the design, if it has such an actor, and below
     * it the notice of the remote view, which belongs to no design. */
    _buildFrame() {
        /* Covers the primary monitor, like the shell's own unlock dialog box. */
        const frame = new St.Widget({
            ...INERT,
            layout_manager: new Clutter.BinLayout(),
            /* The exit slides out of this monitor, not over the one above it. */
            clip_to_allocation: true,
            constraints: new Layout.MonitorConstraint({primary: true}),
        });
        const column = new St.Widget({
            ...INERT,
            x_align: Clutter.ActorAlign.CENTER,
            /* Without y_expand, Clutter.BinLayout ignores y_align and centres the column. */
            y_expand: true,
            y_align: Clutter.ActorAlign.START,
            layout_manager: new Clutter.BoxLayout({
                orientation: Clutter.Orientation.VERTICAL,
            }),
        });
        const remoteLabel = new St.Label({
            ...INERT,
            style_class: 'soos-lock-remote',
            text: REMOTE_VIEW_LABEL,
            visible: false,
            x_align: Clutter.ActorAlign.CENTER,
        });
        column.add_child(remoteLabel);
        frame.add_child(column);
        this._frame = frame;
        this._column = column;
        this._remoteLabel = remoteLabel;
        this._applyMotionClass();
        /* Last child of the shield group: drawn above the shell's own lock screen content. */
        Main.layoutManager.screenShieldGroup.add_child(frame);
    }

    _applyMotionClass() {
        if (this._reducedMotion())
            this._frame?.add_style_class_name('soos-reduced-motion');
        else
            this._frame?.remove_style_class_name('soos-reduced-motion');
    }

    /*
     * Builds the design; the banner when that fails. Whatever happens here, the frame stays with the
     * notice of the remote view, and the bridge runs.
     */
    _tryDesign(name) {
        /* Not a number: at a lock the shell enables this extension again several times, and an import
         * of an earlier time must never be taken for one of this time. */
        this._build = {};
        this._designName = name;
        try {
            this._monitors = monitorLayout();
            this._buildDesign(name);
        } catch {
            this._dropDesign();
            if (name !== DEFAULT_DESIGN)
                this._tryDesign(DEFAULT_DESIGN);
        }
    }

    /* The design cannot be used any more. */
    _dropDesign() {
        console.warn('soos-lockscreen: the design failed');
        const design = this._design;
        this._design = null;
        try {
            design?.destroy();
        } catch {
            console.warn('soos-lockscreen: removing the design failed');
        }
    }

    _buildDesign(name) {
        const monitor = Main.layoutManager.primaryMonitor;
        if (!monitor)
            return;
        switch (name) {
        case 'off':
            return;
        case 'eyes':
            this._loadEyes(monitor);
            return;
        case 'curtain': {
            const background = findDialogBackground();
            if (background !== null) {
                this._setDesign(new CurtainDesign(background));
                return;
            }
            console.warn('soos-lockscreen: no place for the curtain, showing the banner');
        }
        }
        this._setDesign(new BannerDesign(monitor));
    }

    _setDesign(design) {
        this._design?.destroy();
        this._design = design;
        if (design.actor !== null)
            this._column.insert_child_at_index(design.actor, 0);
        this._applyView(this._view);
    }

    /* The eyes could not be shown, or stopped: the banner takes their place for this lock. */
    _useBanner() {
        console.warn('soos-lockscreen: the eyes are not available, showing the banner');
        if (this._leaveId !== 0) {
            this._endLeave();
            return;
        }
        this._design?.destroy();
        this._design = null;
        this._tryDesign(DEFAULT_DESIGN);
    }

    _loadEyes(monitor) {
        const entry = findEyesCore();
        if (entry === null) {
            this._useBanner();
            return;
        }
        const build = this._build;
        /* Under the root of this version: an update brings its own eyes. */
        import(GLib.filename_to_uri(`${OWN_ROOT}${entry}`, null)).then(core => {
            try {
                /* Unlocked, locked again or built again while the core was loading. */
                if (this._build !== build || this._frame === null || this._leaveId !== 0)
                    return;
                this._setDesign(new EyesDesign(core, monitor, this._reducedMotion(), () => {
                    try {
                        this._useBanner();
                    } catch {
                        console.warn('soos-lockscreen: showing the banner failed');
                    }
                }));
            } catch {
                this._useBanner();
            }
        }, () => {
            try {
                if (this._build === build && this._frame !== null && this._leaveId === 0)
                    this._useBanner();
            } catch {
                console.warn('soos-lockscreen: showing the banner failed');
            }
        });
    }

    _applyView(view) {
        this._view = view;
        if (this._frame === null || this._leaveId !== 0)
            return;
        if (Main.layoutManager.primaryMonitor && this._monitors !== monitorLayout()) {
            /* A monitor came or went since the design was built: it is built again. Without any
             * monitor, it waits as it is. */
            this._design?.destroy();
            this._design = null;
            this._tryDesign(this._designName);
        }
        const shown = present(view);
        const remote = view.remoteView === true;
        let inside = false;
        try {
            if (this._design !== null)
                inside = this._design.show(shown, remote) === true;
        } catch {
            this._dropDesign();
            if (this._designName !== DEFAULT_DESIGN) {
                this._tryDesign(DEFAULT_DESIGN);
                if (this._design !== null)
                    return;
            }
        }
        /* Below the design, else below the top panel. */
        this._remoteLabel.style_class = this._design?.actor
            ? 'soos-lock-remote soos-lock-remote-below' : 'soos-lock-remote';
        this._remoteLabel.visible = remote && !inside;
        if (!isPending(shown)) {
            this._stopBeat();
            return;
        }
        const now = nowMs();
        if (view.sequence !== this._scanSequence || now - this._scanStartMs > SCAN_MAX_AGE_MS) {
            this._scanSequence = view.sequence;
            this._scanStartMs = now;
        }
        this._startBeat();
    }

    /* One beat of the design per T_PENDING_MS while a scan runs, at most PENDING_LOOP_MAX_MS. */
    _startBeat() {
        if (this._beatId !== 0 || this._design === null || this._reducedMotion())
            return;
        this._beatCount = 0;
        if (this._onBeat() === GLib.SOURCE_REMOVE)
            return;
        this._beatId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, T_PENDING_MS, () => {
            try {
                return this._onBeat();
            } catch {
                this._beatId = 0;
                return GLib.SOURCE_REMOVE;
            }
        });
    }

    _onBeat() {
        try {
            if (this._design !== null && isPending(present(this._view)) && !this._reducedMotion() &&
                nowMs() - this._scanStartMs < PENDING_LOOP_MAX_MS) {
                this._design.beat(this._beatCount);
                this._beatCount++;
                return GLib.SOURCE_CONTINUE;
            }
        } catch {
            console.warn('soos-lockscreen: moving the design failed');
        }
        this._beatId = 0;
        return GLib.SOURCE_REMOVE;
    }

    _stopBeat() {
        if (this._beatId !== 0)
            GLib.Source.remove(this._beatId);
        this._beatId = 0;
    }

    /* The exit of the design: only once GNOME has unlocked, and never longer than LEAVE_MAX_MS. */
    _leave() {
        if (Main.sessionMode.isLocked || this._design === null || this._reducedMotion()) {
            this._stopAll();
            return;
        }
        this._stopBridge();
        this._removeSources();
        this._remoteLabel.visible = false;
        let ticks = LEAVE_MAX_MS / LEAVE_TICK_MS;
        this._leaveId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, LEAVE_TICK_MS, () => {
            try {
                if (--ticks > 0)
                    return GLib.SOURCE_CONTINUE;
                this._leaveId = 0;
                this._stopAll();
            } catch {
                console.warn('soos-lockscreen: ending the exit failed');
            }
            return GLib.SOURCE_REMOVE;
        });
        /* The shell hides its shield before it draws again. */
        Main.layoutManager.screenShieldGroup.remove_child(this._frame);
        Main.layoutManager.uiGroup.add_child(this._frame);
        let passed = 0;
        let last = null;
        const move = () => {
            try {
                const now = nowMs();
                if (last !== null)
                    passed += Math.max(1, Math.min(LEAVE_STEP_MS, now - last));
                last = now;
                if (this._design.leave(passed))
                    this._endLeave();
            } catch {
                console.warn('soos-lockscreen: the exit failed');
                this._endLeave();
            }
        };
        move();
        if (this._leaveId === 0)
            return;
        this._compose(true);
        /* It only asks for frames, longer than any exit: the time and the limit are counted above. */
        this._exit = new Clutter.Timeline({actor: Main.layoutManager.uiGroup, duration: 60000});
        this._exit.connect('new-frame', move);
        this._exit.start();
    }

    /* A full-screen window may be shown past the shell, which would then hide the exit. */
    _compose(always) {
        if (always === Boolean(this._composed))
            return;
        this._composed = always;
        const word = always ? 'disable' : 'enable';
        /* GNOME 48 moved the two calls to the compositor. */
        if (global.compositor?.disable_unredirect)
            global.compositor[`${word}_unredirect`]();
        else
            Meta[`${word}_unredirect_for_display`](global.display);
    }

    _endLeave() {
        if (this._leaveId === 0)
            return;
        GLib.Source.remove(this._leaveId);
        this._leaveId = 0;
        this._stopAll();
    }

    _startBridge() {
        if (this._bridge !== null || this._frame === null)
            return;
        const path = findLockstatus();
        if (path === null) {
            console.warn('soos-lockscreen: no root-owned soos-lockstatus in /usr/bin or /usr/local/bin');
            return;
        }
        let proc;
        try {
            proc = Gio.Subprocess.new([path, '--watch', '--remote-view'],
                Gio.SubprocessFlags.STDOUT_PIPE | Gio.SubprocessFlags.STDERR_SILENCE);
        } catch {
            console.warn('soos-lockscreen: starting soos-lockstatus failed');
            this._scheduleRespawn();
            return;
        }
        const bridge = {
            proc,
            stdout: proc.get_stdout_pipe(),
            cancellable: new Gio.Cancellable(),
            pending: new Uint8Array(0),
            decoder: new TextDecoder('utf-8', {fatal: true}),
        };
        this._bridge = bridge;
        proc.wait_async(bridge.cancellable, (source, result) => {
            try {
                this._onBridgeExited(bridge, source, result);
            } catch {
                this._bridgeFailed(bridge);
            }
        });
        this._readNext(bridge);
    }

    _readNext(bridge) {
        bridge.stdout.read_bytes_async(READ_CHUNK_BYTES, GLib.PRIORITY_DEFAULT,
            bridge.cancellable, (stream, result) => {
                try {
                    this._onBridgeBytes(bridge, stream, result);
                } catch {
                    console.warn('soos-lockscreen: reading soos-lockstatus failed');
                    this._bridgeFailed(bridge);
                }
            });
    }

    _onBridgeBytes(bridge, stream, result) {
        try {
            let bytes;
            try {
                bytes = stream.read_bytes_finish(result);
            } catch {
                this._bridgeFailed(bridge);
                return;
            }
            if (bridge !== this._bridge)
                return;
            const data = bytes.get_data();
            if (data === null || data.length === 0) {
                this._bridgeFailed(bridge);
                return;
            }
            if (!this._consume(bridge, data)) {
                this._bridgeFailed(bridge);
                return;
            }
            this._readNext(bridge);
        } catch {
            console.warn('soos-lockscreen: reading soos-lockstatus failed');
            this._bridgeFailed(bridge);
        }
    }

    _onBridgeExited(bridge, proc, result) {
        try {
            proc.wait_finish(result);
        } catch {
            /* Cancelled by _stopBridge, or the wait failed: either way the bridge is gone. */
        }
        this._bridgeFailed(bridge);
    }

    /*
     * Appends bytes and applies every complete line; false on a line longer than MAX_LINE_BYTES.
     * The pending buffer never exceeds MAX_LINE_BYTES + READ_CHUNK_BYTES.
     */
    _consume(bridge, data) {
        const joined = new Uint8Array(bridge.pending.length + data.length);
        joined.set(bridge.pending, 0);
        joined.set(data, bridge.pending.length);
        let start = 0;
        let end = joined.indexOf(10, start);
        while (end !== -1) {
            if (end - start > MAX_LINE_BYTES)
                return false;
            let view = null;
            try {
                view = parseLine(bridge.decoder.decode(joined.subarray(start, end)));
            } catch {
                view = null;
            }
            if (view !== null) {
                this._respawnIndex = 0;
                this._applyView(view);
            }
            start = end + 1;
            end = joined.indexOf(10, start);
        }
        bridge.pending = joined.slice(start);
        return bridge.pending.length <= MAX_LINE_BYTES;
    }

    /* The bridge ended or misbehaved: draw Idle and restart it later while still locked. */
    _bridgeFailed(bridge) {
        if (bridge !== this._bridge)
            return;
        this._stopBridge();
        this._applyView(IDLE_VIEW);
        this._scheduleRespawn();
    }

    _scheduleRespawn() {
        if (this._respawnId !== 0 || this._frame === null)
            return;
        const index = Math.min(this._respawnIndex, RESPAWN_DELAYS_MS.length - 1);
        this._respawnIndex = Math.min(this._respawnIndex + 1, RESPAWN_DELAYS_MS.length);
        this._respawnId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, RESPAWN_DELAYS_MS[index], () => {
            try {
                return this._onRespawn();
            } catch {
                this._respawnId = 0;
                return GLib.SOURCE_REMOVE;
            }
        });
    }

    _onRespawn() {
        try {
            this._respawnId = 0;
            if (this._frame !== null && this._bridge === null)
                this._startBridge();
        } catch {
            console.warn('soos-lockscreen: restarting soos-lockstatus failed');
        }
        return GLib.SOURCE_REMOVE;
    }

    _stopBridge() {
        const bridge = this._bridge;
        this._bridge = null;
        if (!bridge)
            return;
        try {
            bridge.cancellable.cancel();
        } catch {
            console.warn('soos-lockscreen: cancelling the bridge read failed');
        }
        try {
            bridge.proc.force_exit();
        } catch {
            console.warn('soos-lockscreen: stopping soos-lockstatus failed');
        }
    }

    _removeSources() {
        this._exit?.stop();
        this._exit = null;
        try {
            this._compose(false);
        } catch {
            console.warn('soos-lockscreen: ending the exit failed');
        }
        for (const key of ['_beatId', '_respawnId', '_leaveId']) {
            try {
                if (this[key])
                    GLib.Source.remove(this[key]);
            } catch {
                console.warn('soos-lockscreen: removing a timer failed');
            }
            this[key] = 0;
        }
    }

    _destroyDesign() {
        const design = this._design;
        const frame = this._frame;
        this._design = null;
        this._frame = null;
        this._column = null;
        this._remoteLabel = null;
        this._scanSequence = -1;
        try {
            design?.destroy();
        } catch {
            console.warn('soos-lockscreen: removing the design failed');
        }
        try {
            frame?.destroy();
        } catch {
            console.warn('soos-lockscreen: removing the frame failed');
        }
    }

    _stopAll() {
        this._removeSources();
        this._stopBridge();
        this._destroyDesign();
        this._respawnIndex = 0;
        this._view = IDLE_VIEW;
    }
}

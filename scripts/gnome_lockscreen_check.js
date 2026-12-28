/*
 * Driver of scripts/gnome_lockscreen_check.sh (GitHub 924, LKD11): runs only inside its sandbox,
 * never installed. It locks and unlocks a shield built from the shell's own classes.
 */
import GLib from 'gi://GLib';
import Gio from 'gi://Gio';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {ScreenShield} from 'resource:///org/gnome/shell/ui/screenShield.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const OUT = '/tmp/out';
const UUID = 'soos-lockscreen@soos';
const lines = [];
const failures = [];
const wait = ms => new Promise(resolve => GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
    resolve();
    return GLib.SOURCE_REMOVE;
}));

function say(line) {
    lines.push(line);
    GLib.file_set_contents(`${OUT}/progress.txt`, `${lines.join('\n')}\n`);
}

function check(ok, what) {
    if (!ok)
        failures.push(what);
    say(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
}

let sequence = 0;
async function state(word, remote = false, settle = 700) {
    GLib.file_set_contents(`${GLib.get_home_dir()}/state`, JSON.stringify(
        {state: word, available: true, sequence: ++sequence, remote_view: remote}));
    await wait(settle);
}

async function shot(name) {
    const [content] = await new Promise((resolve, reject) => {
        new Shell.Screenshot().screenshot_stage_to_content((source, result) => {
            try {
                resolve(source.screenshot_stage_to_content_finish(result));
            } catch (error) {
                reject(error);
            }
        });
    });
    const stream = Gio.File.new_for_path(`${OUT}/${name}.png`).replace(null, false, 0, null);
    await new Promise((resolve, reject) => {
        Shell.Screenshot.composite_to_stream(content.get_texture(), 0, 0, -1, -1, 1, null, 0, 0, 1,
            stream, (source, result) => {
                try {
                    Shell.Screenshot.composite_to_stream_finish(result);
                    resolve();
                } catch (error) {
                    reject(error);
                }
            });
    });
    stream.close(null);
}

/* Every actor below `actor` with a soos style. */
function ours(actor, found = []) {
    if (typeof actor.style_class === 'string' && actor.style_class.includes('soos-'))
        found.push(actor);
    for (const child of actor.get_children())
        ours(child, found);
    return found;
}

const drawn = name => ours(global.stage).filter(a => a.style_class.split(' ').includes(name));
const notices = () => [...drawn('soos-lock-remote'), ...drawn('soos-word')].filter(
    a => a.text === 'Remote camera view' && a.mapped);
const notice = () => notices().some(a => a.get_paint_opacity() === 255);

/*
 * Asks for the notice and looks at it in every frame that is drawn: it is only seen whole, and in at
 * most `most` places (two when it goes from its own line into the banner, at once).
 */
async function noticeIsStill(word, most = 1) {
    const places = new Set();
    let whole = true;
    const id = global.stage.connect('after-paint', () => {
        for (const a of notices()) {
            const r = a.get_transformed_extents();
            whole &&= a.get_paint_opacity() === 255;
            places.add([r.get_x(), r.get_y()].join(' '));
        }
    });
    await state(word, true);
    global.stage.disconnect(id);
    return whole && places.size <= most && notice();
}

export default class Driver extends Extension {
    enable() {
        if (this._ran)
            return;
        this._ran = true;
        this._run().catch(error => check(false, `driver: ${error}\n${error.stack}`)).finally(() => {
            say(`RESULT ${failures.length === 0 ? 'ok' : 'failed'}`);
            GLib.file_set_contents(`${OUT}/result.txt`, `${lines.join('\n')}\n`);
            global.context.terminate();
        });
    }

    disable() {
    }

    async _lock(design) {
        const path = `${GLib.get_user_config_dir()}/soos/lock-screen.toml`;
        if (design === null)
            GLib.unlink(path);
        else
            GLib.file_set_contents_full(path, `design = "${design}"\n`, 0, 0o600);
        const shield = this._shield ??= new ScreenShield();
        shield.lock(false);
        await wait(300);
        shield._longLightbox.lightOff();
        shield._shortLightbox.lightOff();
        await state('idle');
        check(shield._lockDialogGroup.translation_y === 0, 'the shell shows its own lock screen');
        return shield;
    }

    /* Counts the frames of `ms` and the longest one, on the clock of the machine. */
    async _pace(ms, what) {
        const times = [];
        const id = global.stage.connect('after-paint', () => times.push(GLib.get_monotonic_time()));
        const cpu = GLib.file_get_contents('/proc/self/stat')[1];
        await wait(ms);
        global.stage.disconnect(id);
        const used = text => {
            const f = new TextDecoder().decode(text).split(') ')[1].split(' ');
            return Number(f[11]) + Number(f[12]);
        };
        const spent = used(GLib.file_get_contents('/proc/self/stat')[1]) - used(cpu);
        say(`     ${what}: ${times.length} frames in ${ms} ms, processor ${(spent * 1000 / ms).toFixed(0)} %`);
        return times.length;
    }

    /* Breaks what a design is built of: the banner or at least the notice must stay. */
    async _faults() {
        const extension = Main.extensionManager.lookup(UUID).stateObj;
        const real = Main.layoutManager.monitors;
        let shield = await this._lock('curtain');
        const curtains = () => shield._dialog.get_children().filter(c => ours(c).length > 0).length;
        const whole = curtains();
        /* A monitor more or less, as the shell would say it. */
        Main.layoutManager.monitors = [...real, real[0]];
        await state('scanning');
        check(curtains() === whole + 1, 'a monitor more: the curtain follows');
        Main.layoutManager.monitors = real;
        await state('idle');
        check(curtains() === whole, 'a monitor less: the curtain follows');
        /* A state while there is no monitor at all, then the same monitor again. */
        const primary = Main.layoutManager.primaryMonitor;
        const without = async () => {
            Main.layoutManager.monitors = [];
            Main.layoutManager.primaryMonitor = null;
            await state('scanning', false, 200);
            return () => {
                Main.layoutManager.monitors = real;
                Main.layoutManager.primaryMonitor = primary;
            };
        };
        (await without())();
        await state('idle');
        check(curtains() === whole, 'no monitor for a moment: the curtain is still there');
        extension._design.show = () => {
            throw new Error('fault');
        };
        await state('scanning', true);
        check(drawn('soos-band').length === 0 && drawn('soos-island').length === 1 && notice(),
            'a design that fails leaves the banner and the notice');
        await state('idle');
        shield.deactivate(false);
        await wait(1500);

        /* The second look at this monitor fails: the one of the curtain that is being built. */
        let looks = 0;
        const {x, y, width, height} = real[0];
        Main.layoutManager.monitors = [...real, {x, y, width, get height() {
            if (++looks === 2)
                throw new Error('fault');
            return height;
        }}];
        shield = await this._lock('curtain');
        Main.layoutManager.monitors = real;
        await state('scanning', true);
        check(looks >= 2 && drawn('soos-band').length === 0 && drawn('soos-island').length === 1 && notice(),
            'a design that cannot be built leaves the banner and the notice');
        await state('idle');
        shield.deactivate(false);
        await wait(1500);
        for (const [name, mark] of [['banner', 'soos-island'], ['curtain', 'soos-band'], ['eyes', 'soos-word']]) {
            /* Locked without a monitor, for the design: the shell itself already has its dialog. */
            shield = await this._lock(name);
            const back = await without();
            extension._tryDesign(name);
            extension._tryDesign(name);
            back();
            await state('scanning');
            const words = drawn('soos-word').filter(a => a.text === 'Scanning');
            check(drawn(mark).length > 0 && words.length === 1, `${name}: comes with the monitor, once`);
            shield.deactivate(false);
            await wait(1500);
        }
        /* An exit that fails in its first step leaves no clock behind for the next lock. */
        shield = await this._lock('banner');
        extension._design.leave = () => {
            throw new Error('fault');
        };
        shield.deactivate(false);
        await wait(300);
        check(!extension._exit && !extension._composed && ours(global.stage).length === 0,
            'an exit that fails at once leaves nothing');
        /* Reduced motion, turned on during the exit. */
        shield = await this._lock('curtain');
        shield.deactivate(false);
        check(extension._exit && extension._composed, 'the exit runs and is composed');
        extension._reducedMotion = () => true;
        extension._onAnimationsChanged();
        delete extension._reducedMotion;
        check(!extension._exit && !extension._composed && ours(global.stage).length === 0,
            'reduced motion ends the exit at once');
        await wait(1500);
        check(ours(global.stage).length === 0, 'nothing is left after the faults');
    }

    /* Writes the installed file again, as an update of soos does. */
    _install(change, {mode = 0o644, style = text => text} = {}) {
        const dir = Main.extensionManager.lookup(UUID).dir.get_path();
        this._shipped ??= ['extension.js', 'stylesheet.css'].map(
            name => new TextDecoder().decode(GLib.file_get_contents(`${dir}/${name}`)[1]));
        this._replace(`${dir}/extension.js`, change(this._shipped[0]), mode);
        const text = style(this._shipped[1]);
        if (text === null)
            GLib.unlink(`${dir}/stylesheet.css`);
        else
            this._replace(`${dir}/stylesheet.css`, text, mode);
    }

    /* Renamed into place, as the installer does it. */
    _replace(path, text, mode = 0o644) {
        GLib.file_set_contents(`${path}.new`, text);
        GLib.chmod(`${path}.new`, mode);
        Gio.File.new_for_path(`${path}.new`).move(Gio.File.new_for_path(path),
            Gio.FileCopyFlags.OVERWRITE, null, null);
    }

    /* The updates of soos while the session is open (LKD14). */
    async _updates() {
        const manager = Main.extensionManager;
        const says = async (word, what) => {
            const shield = await this._lock('banner');
            await state('scanning', true);
            const words = drawn('soos-word').filter(a => a.visible && a.text !== 'Remote camera view');
            check(words.length === 1 && words[0].text === word && notice(), what);
            check(drawn('soos-island').length === 1, `${what}: one design`);
            await state('idle');
            return shield;
        };
        const leave = async shield => {
            shield.deactivate(false);
            await wait(1500);
            check(ours(global.stage).length === 0, 'nothing is left after an update');
        };
        const named = word => code => code.replace("'Scanning'", `'${word}'`);
        const wide = px => ({style: text => `${text}.soos-word { spacing: ${px}px; }`});
        const spacing = () => drawn('soos-word')[0].get_theme_node().get_length('spacing');
        await leave(await says('Scanning', 'without an update: the shipped version'));
        this._install(named('Second'), wide(7));
        let shield = await says('Second', 'an update: the next lock shows it');
        check(spacing() === 7, 'an update: its style too');
        await leave(shield);
        this._install(named('Third'), wide(9));
        shield = await says('Third', 'a second update');
        check(spacing() === 9, 'a second update: its style, not the one before');
        await leave(shield);
        this._install(() => 'export default class {', wide(9));
        await leave(await says('Third', 'a broken file: the version before stays'));
        this._install(named('Writable'), {...wide(9), mode: 0o666});
        await leave(await says('Third', 'a file that others can write: the version before stays'));
        /* Versions that load and do not start, while somebody watches: the notice stays. */
        for (const [what, change] of [
            ['no enable()', () => 'export default class { constructor() {} }'],
            ['a frame that cannot be built', code => named('Fifth')(code)
                .replace('_buildFrame() {', "_buildFrame() { throw new Error('fault');")],
            ['an enable() that fails', code => named('Sixth')(code)
                .replace('this._view = IDLE_VIEW;', "throw new Error('fault');")],
        ]) {
            this._install(change, wide(9));
            await leave(await says('Third', `${what}: the version before comes back`));
            await leave(await says('Third', `${what}: and stays at the next lock`));
        }
        /* A version that is loaded after the unlock is not taken untried. */
        let running = manager.lookup(UUID).stateObj;
        while (running._next)
            running = running._next;
        shield = await says('Third', 'before an update at the unlock');
        this._install(code => named('Late')(code)
            .replace('_buildFrame() {', "_buildFrame() { throw new Error('fault');"), wide(9));
        running._lookForNewer();
        await leave(shield);
        await leave(await says('Third', 'an update at the unlock that does not start: the version before stays'));
        /* An update that arrives in the middle of a view: no frame without the notice. */
        shield = await says('Third', 'before the next good update');
        await state('scanning', true);
        this._install(named('Fourth'), wide(11));
        const frames = [];
        const id = global.stage.connect('after-paint', () => frames.push(notice()));
        /* Two looks in a row: only one version takes over. */
        running._lookForNewer();
        this._install(named('Fourth'), wide(11));
        running._lookForNewer();
        await wait(1200);
        global.stage.disconnect(id);
        check(frames.length > 0 && frames.every(Boolean), `a take-over during a view: the notice is in all ${frames.length} frames`);
        check(drawn('soos-word').some(a => a.text === 'Fourth' && a.visible) && drawn('soos-island').length === 1,
            'a take-over during a view: the new version, once');
        check(spacing() === 11, 'a take-over during a view: its style');
        /* What the shell does at the first lock with other extensions. */
        await manager._callExtensionDisable(UUID);
        check(ours(global.stage).length === 0, 'turned off after an update: nothing is left');
        await manager._callExtensionEnable(UUID);
        await state('scanning');
        check(drawn('soos-word').some(a => a.text === 'Fourth' && a.visible), 'turned on again: the last version');
        await leave(shield);
        for (const [what, style] of [['missing', () => null], ['not valid', () => '.soos-word { spacing: 3px; } }}} {']]) {
            this._install(named(`Style ${what}`), {style});
            shield = await says(`Style ${what}`, `a style that is ${what}: the new version shows`);
            check(spacing() === 11, `a style that is ${what}: the one before stays`);
            await leave(shield);
        }
        /* The eyes come with their version. */
        const core = '/usr/share/soos/quickshell/SoosLockEyes/core/index.mjs';
        const shipped = new TextDecoder().decode(GLib.file_get_contents(core)[1]);
        this._replace(core, `${shipped}\nglobalThis.soosCore = 'new';\n`);
        this._install(named('Eyes'), wide(5));
        await leave(await says('Eyes', 'an update of the eyes'));
        shield = await this._lock('eyes');
        await wait(600);
        check(globalThis.soosCore === 'new', 'an update of the eyes: the new ones are loaded');
        await leave(shield);
    }

    async _run() {
        await wait(2500);
        Main.overview.hide();
        await wait(600);
        check(Main.extensionManager.lookup(UUID)?.state === 1, 'the extension is active');
        /* The eyes first: they load during the only lock where the shell restarts the extension. */
        const manager = Main.extensionManager;
        /* The shell loads the extensions in any order: ours goes after the others. */
        await manager._callExtensionDisable(UUID);
        await manager._callExtensionEnable(UUID);
        const extension = manager.lookup(UUID).stateObj;
        const enable = extension.enable;
        let restarts = 0;
        extension.enable = function () {
            restarts++;
            enable.call(this);
        };
        for (const design of ['eyes', null, 'curtain', 'off']) {
            const name = design ?? 'banner';
            const shield = await this._lock(design);
            check(extension._column.get_n_children() === (['banner', 'eyes'].includes(name) ? 2 : 1),
                `${name}: one design at the top`);
            const mark = {banner: 'soos-island', curtain: 'soos-band'}[name];
            if (mark)
                check(drawn(mark).length > 0, `${name}: drawn`);
            if (name !== 'banner')
                check(drawn('soos-island').length === 0, `${name}: not the banner`);
            check(ours(global.stage).every(a => !a.reactive && !a.can_focus), `${name}: lets input through`);
            const dialog = shield._dialog;
            if (name === 'eyes')
                check(restarts >= 2, `the shell restarted the extension ${restarts} times at the first lock`);
            if (name === 'curtain') {
                const children = dialog.get_children();
                const last = children.findLastIndex(c => ours(c).length > 0);
                check(last > 0 && last < children.length - 1, 'curtain: behind the prompt');
                check(children.filter(c => ours(c).length > 0).length === Main.layoutManager.monitors.length,
                    'curtain: one for each monitor');
            }
            const extent = () => drawn('soos-island').map(a => {
                const r = a.get_transformed_extents();
                return [r.get_x(), r.get_y(), r.get_width(), r.get_height()].join(' ');
            }).join('|');
            const before = extent();
            await shot(`${name}-1-idle`);
            await wait(600);
            if (name !== 'eyes')
                check(await this._pace(1500, `${name} at rest`) <= 3, `${name}: still at rest`);
            else
                await this._pace(3000, 'eyes at rest');
            dialog._showPrompt();
            await wait(500);
            const words = [['scanning', 'Scanning'], ['awaiting_intent', 'Blink twice to unlock'],
                ['not_recognized', 'Not recognized']];
            for (const [word, label] of words) {
                await state(word, false, 750);
                if (name !== 'off')
                    check(drawn('soos-word').some(a => a.text === label && a.visible), `${name}: ${label}`);
                check(!notice(), `${name}: no notice without a view`);
                check(extent() === before, `${name}: the island keeps its place and size`);
                await shot(`${name}-2-${word}`);
                if (word === 'scanning')
                    await this._pace(2000, `${name} scanning`);
            }
            check(await noticeIsStill('scanning'), `${name}: notice during a scan, motionless`);
            await shot(`${name}-3-view-scan`);
            check(await noticeIsStill('idle', name === 'banner' ? 2 : 1), `${name}: notice at rest, motionless`);
            await shot(`${name}-3-view`);
            await state('idle');
            check(notices().length === 0, `${name}: no notice after the view`);
            check(await noticeIsStill('idle'), `${name}: notice from rest, motionless`);
            await state('scanning');
            await wait(4600);
            if (name === 'banner' || name === 'curtain')
                check(await this._pace(1000, `${name} long scan`) <= 3, `${name}: a long scan comes to rest`);
            /* What the shell does when the login manager says that the session is unlocked. */
            const seen = new Set();
            let wordLeft = false;
            const frames = global.stage.connect('after-paint', () => {
                wordLeft ||= !Main.sessionMode.isLocked &&
                    drawn('soos-word').some(a => a.mapped && a.text !== '' && a.get_paint_opacity() > 0);
                for (const a of drawn({banner: 'soos-island', curtain: 'soos-band', eyes: 'soos-word'}[name])) {
                    const moved = name === 'curtain' ? a : a.get_parent();
                    if (moved.translation_y < 0 && moved.translation_y > -moved.height)
                        seen.add(moved.translation_y);
                }
            });
            shield.deactivate(false);
            check(!Main.sessionMode.isLocked, `${name}: unlocked`);
            await wait(330);
            check(Main.modalCount === 0, `${name}: the desktop has the input during the exit`);
            await shot(`${name}-4-exit`);
            await wait(1300);
            global.stage.disconnect(frames);
            check(ours(global.stage).length === 0, `${name}: nothing is left after the exit`);
            check(!wordLeft, `${name}: no word of a scan over the desktop`);
            if (name !== 'off')
                check(seen.size >= 5, `${name}: the exit is seen although the shell stood still (${seen.size} places)`);
        }
        await this._faults();
        await this._updates();
        /* A new lock in the middle of an exit, then the extension is turned off while locked. */
        let shield = await this._lock('curtain');
        shield.deactivate(false);
        await wait(250);
        shield = await this._lock('banner');
        check(drawn('soos-band').length === 0 && drawn('soos-island').length === 1,
            'a new lock ends the exit');
        Main.extensionManager.disableExtension(UUID);
        await wait(300);
        check(ours(global.stage).length === 0, 'turned off while locked: nothing is left');
        shield.deactivate(false);
    }
}

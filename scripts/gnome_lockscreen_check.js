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
        check(ours(global.stage).length === 0, 'nothing is left after the faults');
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
            shield.deactivate(false);
            check(!Main.sessionMode.isLocked, `${name}: unlocked`);
            await wait(330);
            check(Main.modalCount === 0, `${name}: the desktop has the input during the exit`);
            await shot(`${name}-4-exit`);
            await wait(1300);
            check(ours(global.stage).length === 0, `${name}: nothing is left after the exit`);
        }
        await this._faults();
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

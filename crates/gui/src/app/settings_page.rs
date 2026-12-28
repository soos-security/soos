//! What the window does for its Settings page and for its own preferences (GitHub #920).

use std::borrow::Cow;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use soos_settings::{Entry, Value};

use super::{sentence, Dialog, Failure, SoosApp};
use crate::feature_control::{FeatureAction, FeatureOutcome, FeatureRunnerError};
use crate::interface::controls::Kind;
use crate::interface::dialogs::{self, LinkAnswer, Question, MAKE_ROOM};
use crate::interface::grid::{Grid, Unit};
use crate::interface::live::Layers;
use crate::interface::shell::Page;
use crate::interface::Ask;
use crate::interface::{phone, settings};
use crate::own_settings::{Asked, Waiting};
use crate::phone_link::{Pace, PhoneLink, Step};
use crate::preferences::{preferences_path, Preferences, PreferencesStore};
use crate::proximity_status::{proximity_rows, ProximityView};
use crate::reveal::RevealPhase;
use crate::settings_state::{done, Reading, Sheet, Turn};

/// The public address of the phone page.
const FUNNEL: &str = "remote.allow_funnel";
/// The longest that closing the window waits for a setting on its way.
const CLOSING: Duration = Duration::from_secs(15);

/// The preferences of the person who runs the app: their file and what it holds. A file in the
/// folder of someone else (a root session with the user's HOME) is never used.
pub(super) fn own_preferences() -> (Option<PreferencesStore>, Preferences) {
    let path = preferences_path(
        std::env::var_os("XDG_CONFIG_HOME").as_deref(),
        std::env::var_os("HOME").as_deref(),
    )
    .filter(|path| crate::onboarding::owned_by_euid(path, nix::unistd::geteuid().as_raw()));
    match path.map(|path| PreferencesStore::open(&path)) {
        Some((store, found)) => (Some(store), found),
        None => (None, Preferences::default()),
    }
}

impl SoosApp {
    /// Draws the Settings page.
    pub(super) fn settings_page(&mut self, page: &mut Page<'_>) -> Option<Ask> {
        let service = self.service();
        let nearby = match self.proximity.view_at(Instant::now()) {
            ProximityView::Off => None,
            view => proximity_rows(view).into_iter().next(),
        };
        let view = settings::View {
            reading: self.reading.as_ref(),
            service,
            busy: self.changes_wait(),
            own: &self.own,
            preferences: self.preferences,
            motion_forced: self.motion.is_forced(),
            motion_reduced: crate::motion::prefs(page.ui.ctx()).reduced,
            warned: self.warning(&self.render_notices()),
            models_verified: self.models_verified,
            nearby,
            zone: &self.zone,
        };
        settings::show(page, &view, &mut self.look.settings)
    }

    /// Whether the switches wait: for the administrator password, for a change to start or to end, or
    /// for the state after it, so that no click answers to the state before.
    pub(super) fn changes_wait(&self) -> bool {
        self.prompt_open()
            || self.feature_runner.is_changing()
            || self.waiting_action.is_some()
            || self.settling
    }

    /// Reads the features again, then the settings, when the window gets the focus back: another
    /// program may have changed them.
    pub(super) fn follow_focus(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.focused);
        if focused && !std::mem::replace(&mut self.focused, focused) {
            self.refresh_features();
        }
        self.focused = focused;
    }

    /// Starts a background probe of every feature (no-op while a feature action runs; the
    /// action's outcome triggers a probe itself).
    pub(super) fn refresh_features(&mut self) {
        match self.feature_runner.submit(FeatureAction::Refresh) {
            Ok(()) => self.refresh_pending = false,
            // Coalesced: submitted once the runner is idle (no message).
            Err(FeatureRunnerError::Busy) => self.refresh_pending = true,
            Err(e) => tracing::warn!("feature refresh not started: {e}"),
        }
    }

    /// Applies finished feature actions and readings (non-blocking, GitHub #379).
    pub(super) fn handle_feature_outcomes(&mut self) {
        let mut refresh = false;
        for outcome in self.feature_runner.poll() {
            match outcome {
                FeatureOutcome::Refreshed(snapshot) => {
                    self.features = snapshot;
                    self.reader.read(snapshot);
                }
                FeatureOutcome::Applied { action, result } => {
                    if matches!(action, FeatureAction::SetSystemFlag { .. }) {
                        self.refresh_daemon_state();
                    }
                    if let FeatureAction::SaveOwn(asked) = &action {
                        match result {
                            Ok(()) => self.own.written(Instant::now()),
                            Err(_) => self.own.not_written(Instant::now()),
                        }
                        self.after_saving(asked, result.is_ok());
                    }
                    let asked = self.changing.take();
                    self.note_result(asked, result, done(action));
                    refresh = true;
                    self.settling = true;
                }
            }
        }
        if let Some(reading) = self.reader.poll() {
            self.intruder = reading.alarm;
            self.reading = Some(reading);
        }
        if self.feature_runner.is_busy() {
            return;
        }
        if let Some((action, ask)) = self.waiting_action.take() {
            // The click came while the features were being read.
            self.submit_feature(action, ask);
        } else if refresh || self.refresh_pending {
            self.refresh_features();
        } else if !self.reader.is_reading() {
            self.settling = false;
            self.own.read_again();
        }
    }

    /// Turning the public address off leaves the listener of Tailscale: its commands are shown.
    fn after_saving(&mut self, asked: &[Asked], saved: bool) {
        let off = |change: &&Asked| change.to == Value::Switch(false);
        let funnel = asked.iter().filter(off).find(|c| c.name == FUNNEL);
        if funnel.is_some() && saved && self.dialog.is_none() {
            let entry = soos_settings::entry(FUNNEL);
            let sheet = self.reading.as_ref().zip(entry);
            self.dialog = sheet.map(|(r, entry)| Dialog::Commands(r.sheet(entry, Some(false))));
        }
    }

    /// Writes what the person asked for in their own settings, once they have stopped changing it
    /// and nothing else runs.
    pub(super) fn save_own(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let Some(left) = self.own.due(now) else {
            return;
        };
        if left > Duration::ZERO {
            ctx.request_repaint_after(left);
            return;
        }
        // Each of them asks for a new frame when it ends.
        if self.feature_runner.is_busy() || self.waiting_action.is_some() || self.settling {
            return;
        }
        let Some(asked) = self.own.take(now) else {
            return;
        };
        if let Err(e) = self.feature_runner.submit(FeatureAction::SaveOwn(asked)) {
            self.own.not_written(now);
            self.own.read_again();
            self.failure = Some(Failure::of(sentence(&e.to_string()), None));
        }
    }

    /// Whether closing the window waits for a setting that is on its way, at most [`CLOSING`].
    pub(super) fn finishes_first(&mut self, ctx: &egui::Context) -> bool {
        let asked = ctx.input(|i| i.viewport().close_requested());
        let now = Instant::now();
        if asked && self.closing.is_none() && !self.own.is_empty() {
            self.closing = Some(now);
            // From here on, only something new keeps the window open.
            (self.failure, self.dialog) = (None, None);
        }
        let Some(since) = self.closing else {
            return false;
        };
        if self.failure.is_some() || self.dialog.is_some() {
            // What went wrong is to be read first.
            self.closing = None;
        } else if self.own.is_empty() || now.saturating_duration_since(since) >= CLOSING {
            self.closing = None;
            self.own = Waiting::default();
            if !asked {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            // A press in this very frame goes on to the question about the paused service.
            return false;
        }
        if asked {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        true
    }

    /// Carries out a feature change in the background. Only one at a time: it never takes the place
    /// of one that runs or waits.
    pub(super) fn submit_feature(&mut self, action: FeatureAction, ask: Ask) {
        if self.tasks.is_busy()
            || self.feature_runner.is_changing()
            || self.waiting_action.is_some()
        {
            let text = sentence("another operation is in progress; try again in a moment");
            self.failure = Some(Failure::of(text, Some(ask)));
            return;
        }
        match self.feature_runner.submit(action.clone()) {
            Ok(()) => self.changing = Some(ask),
            // Only a reading is running: the change follows it.
            Err(FeatureRunnerError::Busy) => self.waiting_action = Some((action, ask)),
            Err(e) => {
                self.failure = Some(Failure::of(sentence(&e.to_string()), Some(ask)));
            }
        }
    }

    /// The person turned the row `name` on or off. `sure`: they answered its question.
    pub(super) fn turn(&mut self, name: &'static str, on: bool, sure: bool) {
        let (Some(reading), Some(entry)) = (&self.reading, soos_settings::entry(name)) else {
            return;
        };
        match reading.turn(entry, on) {
            // The commands of Tailscale come first, then the app does the rest.
            Turn::Show(sheet) if sure && sheet.then == Some(name) => {
                self.set(name, Value::Switch(on), true);
            }
            Turn::Show(sheet) => self.dialog = Some(Dialog::Commands(sheet)),
            Turn::No(why) => self.failure = Some(Failure::of(why.to_owned(), None)),
            Turn::Own(to) => self.set(name, to, sure),
            Turn::Do(action) => {
                if sure || !self.asks(entry, &Value::Switch(on)) {
                    self.submit_feature(action, Ask::Turn(name, on));
                }
            }
        }
    }

    /// What was read, with what the writer has taken: a change asked meanwhile starts from there.
    fn reading_to_come(&self) -> Option<Cow<'_, Reading>> {
        let mut reading = Cow::Borrowed(self.reading.as_ref()?);
        for change in self.own.being_written() {
            let values = &mut reading.to_mut().known.values;
            values.insert(change.name, change.to.clone());
        }
        Some(reading)
    }

    /// Shows the question of `to` for `entry`, when it has one.
    fn asks(&mut self, entry: &'static Entry, to: &Value) -> bool {
        let reading = self.reading_to_come();
        let question = reading.and_then(|reading| reading.question_to(entry, to));
        let Some((title, text)) = question else {
            return false;
        };
        self.dialog = Some(Dialog::Turn {
            name: entry.name,
            to: to.clone(),
            title: title.to_owned(),
            text,
        });
        true
    }

    /// The person asked for this value of the row `name`, in a file of their own. `sure`: they
    /// answered its question.
    pub(super) fn set(&mut self, name: &'static str, to: Value, sure: bool) {
        let (Some(reading), Some(entry)) = (self.reading_to_come(), soos_settings::entry(name))
        else {
            return;
        };
        let asked = match reading.own(entry, to.clone()) {
            Turn::Own(to) => reading.asked(entry, &to),
            Turn::No(why) => {
                self.failure = Some(Failure::of(why.to_owned(), None));
                return;
            }
            Turn::Do(_) | Turn::Show(_) => return,
        };
        let number = matches!(to, Value::Number(_));
        if !sure && !(number && self.sure.contains(&name)) && self.asks(entry, &to) {
            return;
        }
        if sure && number {
            self.sure.push(name);
        }
        self.own.ask(asked, Instant::now());
    }

    /// The person picked the choice at `index` in the row `name`.
    pub(super) fn choose(&mut self, name: &'static str, index: usize) {
        let entry = soos_settings::entry(name);
        let Some((reading, entry)) = self.reading.as_ref().zip(entry) else {
            return;
        };
        match reading.choose(entry, index) {
            Turn::Do(action) => self.submit_feature(action, Ask::Choose(name, index)),
            Turn::Own(to) => self.set(name, to, false),
            Turn::Show(sheet) => self.dialog = Some(Dialog::Commands(sheet)),
            Turn::No(why) => self.failure = Some(Failure::of(why.to_owned(), None)),
        }
    }

    /// Shows the commands of the row `name`.
    pub(super) fn show_commands(&mut self, name: &str) {
        let entry = soos_settings::entry(name);
        if let Some((reading, entry)) = self.reading.as_ref().zip(entry) {
            self.dialog = Some(Dialog::Commands(reading.sheet(entry, None)));
        }
    }

    /// Asks for a code that links a phone. The one on screen, if any, goes.
    pub(super) fn link_phone(&mut self, ctx: &egui::Context) {
        let ctx = ctx.clone();
        let notify = Arc::new(move || ctx.request_repaint());
        self.link = Some(PhoneLink::start(self.companion, Pace::default(), notify));
        self.link_on_phone = false;
    }

    /// Draws the phone at the edge of the window, and does what it asks for.
    pub(super) fn render_phone(&mut self, ctx: &egui::Context) {
        let grid = Grid::new(ctx.content_rect(), 0.0);
        let on_phone = self.link_on_phone;
        let left = self.link.as_ref().map(PhoneLink::left).unwrap_or_default();
        let code = self.link.as_ref().filter(|_| on_phone).map(PhoneLink::last);
        let view = phone::View {
            // It waits for the end of the start-up.
            reading: self
                .reading
                .as_ref()
                .filter(|_| self.reveal.phase() == RevealPhase::Finished),
            zone: &self.zone,
            code: code.map(|step| (step, left)),
            busy: self.changes_wait() || !self.own.is_empty(),
            free: self.dialog.is_none()
                && !self.tour.is_open()
                && !self.prompt_open()
                && !self.pause_guard.is_asking()
                && !self.pause_guard.is_resuming()
                && (self.link.is_none() || on_phone),
            corner: egui::pos2(grid.body.max.x, grid.window.max.y),
        };
        let asked = phone::show(ctx, grid.unit, &view, &mut self.look.phone);
        if on_phone && self.link.is_some() {
            match self.link.as_ref().map(PhoneLink::last) {
                Some(Step::Linked) => {
                    self.link = None;
                    self.message.say("Phone linked");
                }
                // The dialog says what to do, and shows a code that is too small here.
                Some(Step::Full | Step::Failed) => self.link_on_phone = false,
                Some(Step::Code(picture)) if !phone::fits(ctx, grid.unit, picture) => {
                    self.link_on_phone = false;
                }
                _ => {}
            }
            if !self.look.phone.raised() {
                self.link = None;
            }
        }
        if let Some(ask) = asked {
            self.carry_out(ctx, ask);
        }
    }

    /// Looks where the code on screen stands. Once a phone is linked, the list of the phones is read
    /// again.
    pub(super) fn follow_link(&mut self) {
        let Some(link) = &mut self.link else {
            return;
        };
        let waited = !matches!(link.last(), Step::Linked);
        if waited && matches!(link.step(), Step::Linked) {
            self.refresh_features();
        }
    }

    /// The code that links a phone, until the person leaves it.
    pub(super) fn render_link(&mut self, ctx: &egui::Context, unit: Unit) {
        self.follow_link();
        let Some(link) = &self.link else {
            return;
        };
        match dialogs::link(ctx, unit, link.last(), link.left()) {
            Some(LinkAnswer::Close) => self.link = None,
            Some(LinkAnswer::Again) => self.link_phone(ctx),
            Some(LinkAnswer::Copy(step)) => {
                if let Some((_, run)) = MAKE_ROOM.get(step) {
                    ctx.copy_text((*run).to_owned());
                    self.message.say("Command copied");
                }
            }
            None => {}
        }
    }

    /// The commands on screen, until the person leaves them. Each step is copied by itself: some are
    /// a check to read first, or the two directions of one thing.
    pub(super) fn render_commands(&mut self, ctx: &egui::Context, unit: Unit, sheet: &Sheet) {
        let does = match sheet.then {
            Some(_) => "Turn on",
            None => "Check again",
        };
        let answers = [(Kind::Quiet, "Cancel"), (Kind::Primary, does)];
        let question = Question {
            title: sheet.title.to_owned(),
            text: sheet.text.clone(),
            commands: &sheet.steps,
            answers: &answers,
            ..Question::default()
        };
        let Some(answer) = dialogs::ask(ctx, unit, &question) else {
            return;
        };
        if let Some(step) = answer.checked_sub(answers.len()) {
            if let Some((_, lines)) = sheet.steps.get(step) {
                ctx.copy_text(lines.clone());
                self.message.say(if lines.contains('\n') {
                    "Commands copied"
                } else {
                    "Command copied"
                });
            }
            return;
        }
        self.dialog = None;
        match sheet.then {
            _ if answer != 1 => {}
            Some(name) => self.turn(name, true, true),
            None => self.refresh_features(),
        }
    }

    /// Keeps `preferences`, now and in their file, on a short-lived thread (never on the
    /// interface thread).
    pub(super) fn prefer(&mut self, preferences: Preferences) {
        self.preferences = preferences;
        self.look.layers = Layers(preferences.shown_at_start);
        self.motion.choose(preferences.reduce_motion);
        let Some(store) = self.preferences_store.clone() else {
            return;
        };
        store.keep(preferences);
        let spawned = std::thread::Builder::new()
            .name("soos-gui-preferences".to_owned())
            .spawn(move || {
                if let Err(e) = store.write() {
                    tracing::warn!("could not keep the preferences of the app: {e}");
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("could not start the writer of the preferences: {e}");
        }
    }

    /// Plays the start-up again. The page does not offer it while nothing moves.
    pub(super) fn play_opening(&mut self, ctx: &egui::Context) {
        if crate::motion::prefs(ctx).reduced {
            return;
        }
        self.opening_asked = true;
        self.reveal.play();
    }

    /// The models of this start were checked against the hashes of this version.
    pub fn note_models_verified(&mut self) {
        self.models_verified = true;
    }
}

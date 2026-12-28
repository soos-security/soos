//! What the window does for its Settings page and for its own preferences (GitHub #920).

use std::sync::Arc;
use std::time::Instant;

use eframe::egui;

use super::{sentence, Dialog, Failure, SoosApp};
use crate::feature_control::{FeatureAction, FeatureOutcome, FeatureRunnerError};
use crate::interface::controls::Kind;
use crate::interface::dialogs::{self, LinkAnswer, Question, MAKE_ROOM};
use crate::interface::grid::{Grid, Unit};
use crate::interface::live::Layers;
use crate::interface::shell::Page;
use crate::interface::Ask;
use crate::interface::{phone, settings};
use crate::phone_link::{Pace, PhoneLink, Step};
use crate::preferences::{preferences_path, Preferences, PreferencesStore};
use crate::proximity_status::{proximity_rows, ProximityView};
use crate::reveal::RevealPhase;
use crate::settings_state::{done, Sheet, Turn};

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
                    let also = self.also_off.take();
                    let message = match also {
                        Some(also) => format!("{}. {also}", done(action)),
                        None => done(action),
                    };
                    let asked = self.changing.take();
                    self.note_result(asked, result, message);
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
        }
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
        // What the success will also say, unless it is refused.
        self.also_off = self.reading.as_ref().and_then(|r| r.also_off(action));
        match self.feature_runner.submit(action) {
            Ok(()) => self.changing = Some(ask),
            // Only a reading is running: the change follows it.
            Err(FeatureRunnerError::Busy) => self.waiting_action = Some((action, ask)),
            Err(e) => {
                self.also_off = None;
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
            Turn::Show(sheet) => self.dialog = Some(Dialog::Commands(sheet)),
            Turn::No(why) => self.failure = Some(Failure::of(why.to_owned(), None)),
            Turn::Do(action) => {
                if let Some((title, text)) = reading.question(entry, on).filter(|_| !sure) {
                    let title = title.to_owned();
                    self.dialog = Some(Dialog::Turn {
                        name,
                        on,
                        title,
                        text,
                    });
                    return;
                }
                self.submit_feature(action, Ask::Turn(name, on));
            }
        }
    }

    /// The person picked the choice at `index` in the row `name`.
    pub(super) fn choose(&mut self, name: &'static str, index: usize) {
        let entry = soos_settings::entry(name);
        let Some((reading, entry)) = self.reading.as_ref().zip(entry) else {
            return;
        };
        match reading.choose(entry, index) {
            Turn::Do(action) => self.submit_feature(action, Ask::Choose(name, index)),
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
            busy: self.changes_wait(),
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
        let answers = [(Kind::Quiet, "Cancel"), (Kind::Primary, "Check again")];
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
        if answer == 1 {
            self.refresh_features();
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

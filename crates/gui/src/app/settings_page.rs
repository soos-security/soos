//! What the window does for its Settings page and for its own preferences (GitHub #920).

use eframe::egui;
use soos_settings::Fact;

use super::{sentence, Dialog, SoosApp};
use crate::daemon_control::DaemonState;
use crate::feature_control::{FeatureAction, FeatureOutcome, FeatureRunnerError};
use crate::interface::controls::Kind;
use crate::interface::dialogs::{self, Question};
use crate::interface::grid::Unit;
use crate::interface::live::Layers;
use crate::interface::settings;
use crate::interface::shell::Page;
use crate::interface::Ask;
use crate::preferences::{preferences_path, Preferences, PreferencesStore};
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
        let runs = match self.daemon_state() {
            DaemonState::Active => Some(true),
            DaemonState::Inactive => Some(false),
            DaemonState::Unknown => None,
        };
        let service = self.service();
        if let Some(reading) = &mut self.reading {
            // The state of the service moves by itself, without a new reading.
            match runs {
                Some(runs) => reading.known.facts.insert(Fact::ServiceRuns, runs),
                None => reading.known.facts.remove(&Fact::ServiceRuns),
            };
        }
        let view = settings::View {
            reading: self.reading.as_ref(),
            service,
            busy: self.prompt_open() || self.feature_runner.is_changing(),
            preferences: self.preferences,
            motion_forced: self.motion.is_forced(),
            models_verified: self.models_verified,
        };
        settings::show(page, &view, &mut self.look.settings)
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
                    self.features_loaded = true;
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
                    self.note_result(result, message);
                    refresh = true;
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
        if let Some(action) = self.waiting_action.take() {
            // The click came while the features were being read.
            self.submit_feature(action);
        } else if refresh || self.refresh_pending {
            self.refresh_features();
        }
    }

    /// Carries out a feature change in the background.
    pub(super) fn submit_feature(&mut self, action: FeatureAction) {
        if self.tasks.is_busy() || self.feature_runner.is_changing() {
            self.failure = Some(sentence(
                "another operation is in progress; try again in a moment",
            ));
            return;
        }
        match self.feature_runner.submit(action) {
            Ok(()) => {}
            // Only a reading is running: the change follows it.
            Err(FeatureRunnerError::Busy) => self.waiting_action = Some(action),
            Err(e) => self.failure = Some(sentence(&e.to_string())),
        }
    }

    /// The person turned the row `name` on or off. `sure`: they answered its question.
    pub(super) fn turn(&mut self, name: &'static str, on: bool, sure: bool) {
        let (Some(reading), Some(entry)) = (&self.reading, soos_settings::entry(name)) else {
            return;
        };
        match reading.turn(entry, on) {
            Turn::Show(sheet) => self.dialog = Some(Dialog::Commands(sheet)),
            Turn::No(why) => self.failure = Some(why.to_owned()),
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
                self.also_off = reading.also_off(action);
                self.asked = Some(Ask::Turn(name, on));
                self.submit_feature(action);
            }
        }
    }

    /// Shows the commands of the row `name`.
    pub(super) fn show_commands(&mut self, name: &str) {
        let entry = soos_settings::entry(name);
        if let Some((reading, entry)) = self.reading.as_ref().zip(entry) {
            self.dialog = Some(Dialog::Commands(reading.sheet(entry, None)));
        }
    }

    /// The commands on screen, until the person leaves them.
    pub(super) fn render_commands(&mut self, ctx: &egui::Context, unit: Unit, sheet: &Sheet) {
        let lines: Vec<&str> = sheet
            .steps
            .iter()
            .map(|(_, lines)| lines.as_str())
            .filter(|lines| !lines.is_empty())
            .collect();
        let copy = if lines.len() == 1 && !lines.iter().any(|lines| lines.contains('\n')) {
            "Copy command"
        } else {
            "Copy commands"
        };
        let question = Question {
            title: sheet.title.to_owned(),
            text: sheet.text.clone(),
            commands: &sheet.steps,
            answers: &[
                (Kind::Quiet, "Cancel"),
                (Kind::Plain, copy),
                (Kind::Primary, "Check again"),
            ],
            ..Question::default()
        };
        match dialogs::ask(ctx, unit, &question) {
            None => {}
            Some(1) => {
                ctx.copy_text(lines.join("\n"));
                self.message.say(if copy == "Copy command" {
                    "Command copied"
                } else {
                    "Commands copied"
                });
            }
            Some(answer) => {
                self.dialog = None;
                if answer == 2 {
                    self.refresh_features();
                }
            }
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

    /// Plays the start-up again, unless nothing moves.
    pub(super) fn play_opening(&mut self, ctx: &egui::Context) {
        if crate::motion::prefs(ctx).reduced {
            self.message
                .say("Reduce motion is on: the opening does not play");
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

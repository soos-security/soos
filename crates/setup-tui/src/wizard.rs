//! State machine of the interactive full-screen wizard (second slice of GitHub #707). It is
//! driven only by [`Key`]s and by the result of each `scripts/setup.sh` run, so it is tested
//! without a terminal; the binary turns [`Action::Run`] into one run of the script.

use crate::answers::{Answers, Mode};
use crate::command::{
    companion_retry_args, enrollment_retry_args, root_phase_retry_args, run_args, valid_rp_id,
    valid_tailscale_login, RootPhase, SetupOutcome, MAX_HOST_LEN, MAX_LOGIN_LEN,
};
use crate::decisions::{questions, Decision, KEY_UNLOCK_MODES, KEY_UNLOCK_WITH_FACE};
use crate::flow::{Choice, Flow, FlowState};
use crate::progress::{failure_step, RunReport, StepStatus};
use crate::steps::Step;
use crate::WizardError;

/// Exit code when the wizard ends before any run (nothing changed), as `setup.sh` when its plan
/// is declined.
pub const EXIT_NOTHING_CHANGED: u8 = 1;

/// Failed runs of the whole session after which no new run is started (retry is no longer
/// offered and a skip that would need a run ends the wizard). `Flow`'s `MAX_ATTEMPTS` bounds
/// one step; this bounds steps that fail in turn.
pub const MAX_FAILED_RUNS: u8 = 6;

/// What a retry of the failed step runs (third slice of GitHub #707).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryScope {
    /// The face enrollment alone (`setup.sh --only-phase enrollment`): offered after exit 3,
    /// when every other phase finished.
    Enrollment,
    /// The phone companion alone (`setup.sh --only-phase companion`, GitHub #707.8): offered
    /// after exit 5, when every other phase finished.
    Companion,
    /// One root flag phase alone (`setup.sh --only-phase access|presence|lock-widget`, GitHub
    /// #707.8 second PR): offered after exit 1 when that phase failed in the run. Its success is
    /// followed by the full command, run at once without a new confirmation (owner decision of
    /// 2026-12-12), because the later phases of that run never ran.
    RootPhase(RootPhase),
    /// The full command again; `setup.sh` is idempotent, so finished phases are only checked.
    FullRun,
}

/// A key press, independent of the terminal library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Previous option.
    Up,
    /// Next option.
    Down,
    /// Confirm.
    Enter,
    /// Previous screen (Esc).
    Back,
    /// Delete the last typed character.
    Backspace,
    /// A typed character.
    Char(char),
    /// Ctrl-C: leave before any run, abort on a failed step.
    Quit,
}

/// What the binary has to do after a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Nothing; draw again.
    None,
    /// Run the setup script with these arguments, then call [`Wizard::run_finished`].
    Run(Vec<String>),
    /// Leave the wizard with this exit code.
    Quit(u8),
}

/// The screen shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// Mode choice.
    Welcome,
    /// One decision.
    Question(Decision),
    /// The exact command, before it runs.
    Review,
    /// The script runs (the full screen is left meanwhile).
    Running,
    /// A step failed: retry, skip or abort.
    Result,
    /// The end: finished, aborted or ended early.
    Done,
}

/// True for the decisions answered with a text.
pub fn is_text(d: Decision) -> bool {
    matches!(d, Decision::TailscaleLogin | Decision::RpId)
}

/// True for the decisions answered by a choice among names (GitHub #817: the security key
/// unlock mode).
pub fn is_choice(d: Decision) -> bool {
    d == Decision::KeyUnlock
}

/// Options of a choice question: keep the current setting, then each name of
/// [`KEY_UNLOCK_MODES`] (empty for any other decision).
pub fn choice_options(d: Decision) -> Vec<Option<&'static str>> {
    if !is_choice(d) {
        return Vec::new();
    }
    std::iter::once(None)
        .chain(KEY_UNLOCK_MODES.iter().copied().map(Some))
        .collect()
}

fn is_companion_option(d: Decision) -> bool {
    !matches!(
        d,
        Decision::Companion
            | Decision::Enroll
            | Decision::Presence
            | Decision::AbsenceLock
            | Decision::Sonar
            | Decision::EyeModel
            | Decision::KeyUnlock
            | Decision::KeyPlainStick
            | Decision::LockWidget
    )
}

/// True when the decision is asked given the answers so far: the companion options only when
/// the companion is not turned off, push only when password alerts are not off, offline alerts
/// only when push is asked and not off, the camera view over Funnel only when the camera view
/// and Funnel are not off, the absence lock only when presence is not off, the experimental
/// sonar only when the absence lock is answered on (GitHub #819 PR 4), the eye-state model only
/// when presence is not off (and, in the interactive wizard, only when `daemon.toml` asks for
/// the double blink, GitHub #881), the plain stick only when the security key unlock is answered
/// `key_and_face`.
pub fn applies(d: Decision, a: &Answers) -> bool {
    if is_companion_option(d) && a.companion == Some(false) {
        return false;
    }
    match d {
        Decision::Push => a.password_alerts != Some(false),
        Decision::OfflineAlerts => applies(Decision::Push, a) && a.push != Some(false),
        Decision::CameraViewFunnel => a.camera_view != Some(false) && a.funnel != Some(false),
        Decision::AbsenceLock => a.presence != Some(false),
        Decision::Sonar => applies(Decision::AbsenceLock, a) && a.absence_lock == Some(true),
        Decision::EyeModel => a.presence != Some(false),
        Decision::KeyPlainStick => a.key_unlock.as_deref() == Some(KEY_UNLOCK_WITH_FACE),
        _ => true,
    }
}

fn bool_slot(a: &mut Answers, d: Decision) -> Option<&mut Option<bool>> {
    Some(match d {
        Decision::Companion => &mut a.companion,
        Decision::Funnel => &mut a.funnel,
        Decision::RemoteUnlock => &mut a.remote_unlock,
        Decision::Enroll => &mut a.enroll,
        Decision::Presence => &mut a.presence,
        Decision::AbsenceLock => &mut a.absence_lock,
        Decision::Sonar => &mut a.sonar,
        Decision::EyeModel => &mut a.eye_model,
        Decision::KeyPlainStick => &mut a.key_plain_stick,
        Decision::LockWidget => &mut a.lock_widget,
        Decision::PasswordAlerts => &mut a.password_alerts,
        Decision::Push => &mut a.push,
        Decision::OfflineAlerts => &mut a.offline_alerts,
        Decision::CameraView => &mut a.camera_view,
        Decision::CameraViewFunnel => &mut a.camera_view_funnel,
        Decision::Ring => &mut a.ring,
        Decision::TailscaleLogin | Decision::RpId | Decision::KeyUnlock => return None,
    })
}

fn text_slot(a: &mut Answers, d: Decision) -> Option<&mut Option<String>> {
    match d {
        Decision::TailscaleLogin => Some(&mut a.tailscale_login),
        Decision::RpId => Some(&mut a.rp_id),
        _ => None,
    }
}

fn choice_slot(a: &mut Answers, d: Decision) -> Option<&mut Option<String>> {
    match d {
        Decision::KeyUnlock => Some(&mut a.key_unlock),
        _ => None,
    }
}

fn clear(a: &mut Answers, d: Decision) {
    if let Some(slot) = bool_slot(a, d) {
        *slot = None;
    }
    if let Some(slot) = text_slot(a, d) {
        *slot = None;
    }
    if let Some(slot) = choice_slot(a, d) {
        *slot = None;
    }
}

/// The current boolean answer of a decision (`None` = keep the current setting).
pub fn bool_answer(a: &Answers, d: Decision) -> Option<bool> {
    let mut copy = a.clone();
    bool_slot(&mut copy, d).and_then(|slot| *slot)
}

fn catalogue_index(d: Decision) -> usize {
    Decision::ALL.iter().position(|x| *x == d).unwrap_or(0)
}

fn step_index(s: Step) -> usize {
    Step::ALL.iter().position(|x| *x == s).unwrap_or(0)
}

/// Options of a yes/no question: keep the current setting, on, off.
const BOOL_OPTIONS: [Option<bool>; 3] = [None, Some(true), Some(false)];

/// The interactive wizard.
#[derive(Debug, Clone)]
pub struct Wizard {
    script: String,
    screen: Screen,
    mode: Mode,
    answers: Answers,
    cursor: usize,
    input: String,
    error: Option<String>,
    flow: Flow,
    report: RunReport,
    outcome: Option<SetupOutcome>,
    last_code: Option<i32>,
    ran: bool,
    skip_packages: bool,
    skipped: Vec<Step>,
    last_args: Vec<String>,
    failed_runs: u8,
    last_failed_marker: Option<Step>,
    running_scope: Option<RetryScope>,
    continuation: Option<Vec<String>>,
    double_blink: bool,
}

impl Wizard {
    /// A wizard on the welcome screen; `script` is the path shown in the command line.
    pub fn new(script: &str) -> Self {
        Self {
            script: script.to_string(),
            screen: Screen::Welcome,
            mode: Mode::Normal,
            answers: Answers::default(),
            cursor: 0,
            input: String::new(),
            error: None,
            flow: Flow::new(&Step::ALL),
            report: RunReport::new(),
            outcome: None,
            last_code: None,
            ran: false,
            skip_packages: false,
            skipped: Vec::new(),
            last_args: Vec::new(),
            failed_runs: 0,
            last_failed_marker: None,
            running_scope: None,
            continuation: None,
            double_blink: false,
        }
    }

    /// The same wizard told whether `daemon.toml` already asks for the double blink (GitHub
    /// #881): only then is the eye-state model question asked (Advanced mode).
    #[must_use]
    pub fn with_double_blink(mut self, configured: bool) -> Self {
        self.double_blink = configured;
        self
    }

    /// True when `d` is asked in this mode with the answers so far.
    fn is_asked(&self, d: Decision) -> bool {
        questions(self.mode).contains(&d)
            && applies(d, &self.answers)
            && (d != Decision::EyeModel || self.double_blink)
    }

    /// The screen shown.
    pub fn screen(&self) -> Screen {
        self.screen
    }

    /// The question set.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The answers so far.
    pub fn answers(&self) -> &Answers {
        &self.answers
    }

    /// The highlighted option (mode, yes/no option or choice).
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// The text typed for a text question.
    pub fn input(&self) -> &str {
        &self.input
    }

    /// The fixed English error of the last confirmation, if any.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The step flow.
    pub fn flow(&self) -> &Flow {
        &self.flow
    }

    /// The merged report of every run.
    pub fn report(&self) -> &RunReport {
        &self.report
    }

    /// The steps the user skipped, in order.
    pub fn skipped(&self) -> &[Step] {
        &self.skipped
    }

    /// The outcome of the last run.
    pub fn outcome(&self) -> Option<SetupOutcome> {
        self.outcome
    }

    /// The choices offered for the failed step: those of the flow, without retry once
    /// [`MAX_FAILED_RUNS`] runs failed.
    pub fn choices(&self) -> Vec<Choice> {
        let capped = !self.may_run();
        self.flow
            .choices()
            .into_iter()
            .filter(|c| !(capped && *c == Choice::Retry))
            .collect()
    }

    /// What a retry runs on the result screen (`None` outside it): the enrollment alone when
    /// the flow waits on the enrollment after exit 3, the phone companion alone when it waits
    /// on the companion after exit 5 (and the companion is not answered off), a root flag phase
    /// alone when the flow waits on its step after exit 1 and the run's own first `[FAIL]`
    /// marker is that step, otherwise the full command.
    pub fn retry_scope(&self) -> Option<RetryScope> {
        let FlowState::AwaitingChoice { step, .. } = self.flow.state() else {
            return None;
        };
        if step == Step::Enrollment && self.outcome == Some(SetupOutcome::EnrollmentFailed) {
            Some(RetryScope::Enrollment)
        } else if step == Step::Companion
            && self.outcome == Some(SetupOutcome::CompanionFailed)
            && self.answers.companion != Some(false)
        {
            Some(RetryScope::Companion)
        } else if let Some(phase) = RootPhase::of_step(step).filter(|_| {
            self.outcome == Some(SetupOutcome::Failed) && self.last_failed_marker == Some(step)
        }) {
            Some(RetryScope::RootPhase(phase))
        } else {
            Some(RetryScope::FullRun)
        }
    }

    /// The full command queued after a successful root-flag-phase retry, taken once: the binary
    /// runs it at once, without a new confirmation, then calls [`Wizard::run_finished`].
    pub fn take_continuation(&mut self) -> Option<Vec<String>> {
        self.continuation.take()
    }

    /// Failed runs so far.
    pub fn failed_runs(&self) -> u8 {
        self.failed_runs
    }

    fn may_run(&self) -> bool {
        self.failed_runs < MAX_FAILED_RUNS
    }

    /// Steps done or skipped (by `setup.sh` or by the user).
    pub fn completed_steps(&self) -> usize {
        Step::ALL
            .into_iter()
            .filter(|s| {
                self.skipped.contains(s)
                    || matches!(
                        self.report.status(*s),
                        StepStatus::Done | StepStatus::Skipped
                    )
            })
            .count()
    }

    /// The questions asked with the answers so far.
    pub fn asked(&self) -> Vec<Decision> {
        Decision::ALL
            .into_iter()
            .filter(|d| self.is_asked(*d))
            .collect()
    }

    /// Position (from 1) and count of the current question.
    pub fn question_position(&self) -> Option<(usize, usize)> {
        let Screen::Question(d) = self.screen else {
            return None;
        };
        let asked = self.asked();
        let pos = asked.iter().position(|x| *x == d)?;
        Some((pos.saturating_add(1), asked.len()))
    }

    /// The options of the current yes/no question (empty for a text or choice question).
    pub fn option_values(&self) -> Vec<Option<bool>> {
        match self.screen {
            Screen::Question(d) if !is_text(d) && !is_choice(d) => BOOL_OPTIONS.to_vec(),
            _ => Vec::new(),
        }
    }

    /// The options of the current choice question (empty for any other screen).
    pub fn choice_values(&self) -> Vec<Option<&'static str>> {
        match self.screen {
            Screen::Question(d) => choice_options(d),
            _ => Vec::new(),
        }
    }

    /// The exact command shown on the review screen.
    pub fn command_line(&self) -> String {
        match run_args(&self.answers, self.skip_packages) {
            Ok(args) => format!("{} {}", self.script, args.join(" ")),
            Err(e) => e.to_string(),
        }
    }

    /// Handles one key.
    pub fn handle(&mut self, key: Key) -> Action {
        match self.screen {
            Screen::Welcome => self.on_welcome(key),
            Screen::Question(d) => self.on_question(d, key),
            Screen::Review => self.on_review(key),
            Screen::Running => Action::None,
            Screen::Result => self.on_result(key),
            Screen::Done => match key {
                Key::Enter | Key::Back | Key::Quit | Key::Char('q') => {
                    Action::Quit(self.exit_code())
                }
                _ => Action::None,
            },
        }
    }

    fn on_welcome(&mut self, key: Key) -> Action {
        match key {
            Key::Up => self.cursor = 0,
            Key::Down => self.cursor = 1,
            Key::Enter => {
                self.mode = if self.cursor == 1 {
                    Mode::Advanced
                } else {
                    Mode::Normal
                };
                self.next_question(None);
            }
            Key::Back | Key::Quit | Key::Char('q') => return Action::Quit(EXIT_NOTHING_CHANGED),
            _ => {}
        }
        Action::None
    }

    fn on_question(&mut self, d: Decision, key: Key) -> Action {
        match key {
            Key::Quit => return Action::Quit(EXIT_NOTHING_CHANGED),
            Key::Back => self.previous_question(d),
            _ if is_text(d) => self.on_text(d, key),
            Key::Char('q') => return Action::Quit(EXIT_NOTHING_CHANGED),
            Key::Up => self.cursor = self.cursor.saturating_sub(1),
            Key::Down => {
                let count = if is_choice(d) {
                    choice_options(d).len()
                } else {
                    BOOL_OPTIONS.len()
                };
                self.cursor = self.cursor.saturating_add(1).min(count.saturating_sub(1));
            }
            Key::Enter if is_choice(d) => {
                let value = choice_options(d).get(self.cursor).copied().flatten();
                if let Some(slot) = choice_slot(&mut self.answers, d) {
                    *slot = value.map(str::to_string);
                }
                self.next_question(Some(d));
            }
            Key::Enter => {
                let value = BOOL_OPTIONS.get(self.cursor).copied().flatten();
                if let Some(slot) = bool_slot(&mut self.answers, d) {
                    *slot = value;
                }
                self.next_question(Some(d));
            }
            _ => {}
        }
        Action::None
    }

    fn on_text(&mut self, d: Decision, key: Key) {
        let max = if d == Decision::RpId {
            MAX_HOST_LEN
        } else {
            MAX_LOGIN_LEN
        };
        match key {
            Key::Char(c) if c.is_ascii_graphic() && self.input.len() < max => {
                self.input.push(c);
                self.error = None;
            }
            Key::Backspace => {
                self.input.pop();
                self.error = None;
            }
            Key::Enter => {
                let value = if self.input.is_empty() {
                    None
                } else {
                    let ok = if d == Decision::RpId {
                        valid_rp_id(&self.input)
                    } else {
                        valid_tailscale_login(&self.input)
                    };
                    if !ok {
                        self.error = Some(WizardError::InvalidValue { field: d.key() }.to_string());
                        return;
                    }
                    Some(self.input.clone())
                };
                if let Some(slot) = text_slot(&mut self.answers, d) {
                    *slot = value;
                }
                self.next_question(Some(d));
            }
            _ => {}
        }
    }

    fn on_review(&mut self, key: Key) -> Action {
        match key {
            Key::Enter => match run_args(&self.answers, self.skip_packages) {
                Ok(args) => {
                    self.error = None;
                    self.last_args = args.clone();
                    self.running_scope = Some(RetryScope::FullRun);
                    self.screen = Screen::Running;
                    return Action::Run(args);
                }
                Err(e) => self.error = Some(e.to_string()),
            },
            Key::Back => match self.asked().last().copied() {
                Some(d) => self.enter_question(d),
                None => self.go_welcome(),
            },
            Key::Quit | Key::Char('q') => return Action::Quit(EXIT_NOTHING_CHANGED),
            _ => {}
        }
        Action::None
    }

    fn on_result(&mut self, key: Key) -> Action {
        let choices = self.choices();
        let choice = match key {
            Key::Up => {
                self.cursor = self.cursor.saturating_sub(1);
                return Action::None;
            }
            Key::Down => {
                self.cursor = self
                    .cursor
                    .saturating_add(1)
                    .min(choices.len().saturating_sub(1));
                return Action::None;
            }
            Key::Enter => match choices.get(self.cursor) {
                Some(c) => *c,
                None => return Action::None,
            },
            Key::Char('r') => Choice::Retry,
            Key::Char('s') => Choice::Skip,
            Key::Char('a') | Key::Char('q') | Key::Quit => Choice::Abort,
            _ => return Action::None,
        };
        self.apply_choice(choice)
    }

    fn apply_choice(&mut self, choice: Choice) -> Action {
        let FlowState::AwaitingChoice { step, .. } = self.flow.state() else {
            return Action::None;
        };
        let scope = self.retry_scope();
        let retry_args = match scope {
            Some(RetryScope::Enrollment) => match enrollment_retry_args(&self.answers) {
                Ok(args) => args,
                Err(_) => return Action::None,
            },
            Some(RetryScope::Companion) => match companion_retry_args(&self.answers) {
                Ok(args) => args,
                Err(_) => return Action::None,
            },
            Some(RetryScope::RootPhase(phase)) => {
                match root_phase_retry_args(&self.answers, phase) {
                    Ok(args) => args,
                    Err(_) => return Action::None,
                }
            }
            Some(RetryScope::FullRun) | None => self.last_args.clone(),
        };
        if !self.choices().contains(&choice) || self.flow.choose(choice).is_err() {
            return Action::None;
        }
        self.cursor = 0;
        match choice {
            // The full command stays in `last_args`, so a later full retry or skip starts from it.
            Choice::Retry => {
                self.running_scope = scope;
                self.screen = Screen::Running;
                Action::Run(retry_args)
            }
            Choice::Abort => {
                self.screen = Screen::Done;
                Action::None
            }
            Choice::Skip => self.skip(step),
        }
    }

    fn skip(&mut self, step: Step) -> Action {
        self.skipped.push(step);
        let others_finished = matches!(
            self.outcome,
            Some(SetupOutcome::EnrollmentFailed | SetupOutcome::CompanionFailed)
        );
        if others_finished || step == Step::PamStatus {
            self.finish_flow();
            self.screen = Screen::Done;
            return Action::None;
        }
        match step {
            Step::Packages => self.skip_packages = true,
            Step::Presence => {
                // The absence lock and key unlock steps report under Presence and retry with it.
                self.answers.presence = None;
                self.answers.absence_lock = None;
                self.answers.absence_lock_delay_s = None;
                self.answers.sonar = None;
                self.answers.eye_model = None;
                self.answers.key_unlock = None;
                self.answers.key_plain_stick = None;
            }
            Step::LockScreen => self.answers.lock_widget = None,
            Step::Enrollment => self.answers.enroll = Some(false),
            Step::Companion => {
                for d in Decision::ALL
                    .into_iter()
                    .filter(|d| is_companion_option(*d))
                {
                    clear(&mut self.answers, d);
                }
                self.answers.companion = Some(false);
            }
            _ => {}
        }
        match run_args(&self.answers, self.skip_packages) {
            Ok(args) if args != self.last_args && self.may_run() => {
                self.last_args = args.clone();
                self.running_scope = Some(RetryScope::FullRun);
                self.screen = Screen::Running;
                Action::Run(args)
            }
            _ => {
                self.screen = Screen::Done;
                Action::None
            }
        }
    }

    /// Records the result of one run of the setup script: its exit code (`None` = killed by a
    /// signal) and the markers it printed.
    pub fn run_finished(&mut self, code: Option<i32>, run: &RunReport) {
        self.ran = true;
        self.last_code = code;
        let outcome = SetupOutcome::from_exit(code);
        self.outcome = Some(outcome);
        self.last_failed_marker = run.first_failed();
        self.report.merge(run);
        self.cursor = 0;
        self.error = None;
        self.continuation = None;
        let scope = self.running_scope.take();
        if outcome != SetupOutcome::Done {
            self.failed_runs = self.failed_runs.saturating_add(1);
        }
        // A root flag phase retried alone succeeded: its step is done, and the full command runs
        // next, at once (owner decision of 2026-12-12), for the phases that run never reached.
        if outcome == SetupOutcome::Done
            && matches!(scope, Some(RetryScope::RootPhase(_)))
            && self.may_run()
            && !self.last_args.is_empty()
            && matches!(self.flow.state(), FlowState::Running(_))
        {
            let _ = self.flow.step_succeeded();
            self.continuation = Some(self.last_args.clone());
            self.running_scope = Some(RetryScope::FullRun);
            self.screen = Screen::Running;
            return;
        }
        if outcome == SetupOutcome::Done {
            self.finish_flow();
            self.screen = Screen::Done;
            return;
        }
        let start = match self.flow.state() {
            FlowState::Running(s) | FlowState::Aborted(s) => step_index(s),
            FlowState::AwaitingChoice { step, .. } => step_index(step),
            FlowState::Finished => 0,
        };
        let not_done = |s: &Step| !matches!(run.status(*s), StepStatus::Done | StepStatus::Skipped);
        let failed = failure_step(outcome, run)
            .or_else(|| Step::ALL.into_iter().skip(start).find(not_done))
            .or_else(|| Step::ALL.into_iter().find(not_done))
            .unwrap_or(Step::PamStatus);
        self.fail_at(failed);
        self.screen = Screen::Result;
    }

    fn fail_at(&mut self, target: Step) {
        let t = step_index(target);
        let restart = match self.flow.state() {
            FlowState::Running(s) => step_index(s) > t,
            _ => true,
        };
        if restart {
            self.flow = Flow::new(Step::ALL.get(t..).unwrap_or(&[]));
        }
        for _ in 0..Step::ALL.len() {
            match self.flow.state() {
                FlowState::Running(s) if step_index(s) < t => {
                    let _ = self.flow.step_succeeded();
                }
                _ => break,
            }
        }
        let _ = self.flow.step_failed();
    }

    fn finish_flow(&mut self) {
        for _ in 0..=Step::ALL.len() {
            if !matches!(self.flow.state(), FlowState::Running(_)) {
                break;
            }
            let _ = self.flow.step_succeeded();
        }
    }

    fn go_welcome(&mut self) {
        self.screen = Screen::Welcome;
        self.cursor = usize::from(self.mode == Mode::Advanced);
        self.error = None;
    }

    fn enter_question(&mut self, d: Decision) {
        self.screen = Screen::Question(d);
        self.error = None;
        self.cursor = 0;
        self.input.clear();
        if let Some(slot) = text_slot(&mut self.answers, d) {
            self.input = slot.clone().unwrap_or_default();
        } else if is_choice(d) {
            let current = choice_slot(&mut self.answers, d).and_then(|slot| slot.clone());
            self.cursor = choice_options(d)
                .iter()
                .position(|o| o.map(str::to_string) == current)
                .unwrap_or(0);
        } else {
            let value = bool_answer(&self.answers, d);
            self.cursor = BOOL_OPTIONS.iter().position(|o| *o == value).unwrap_or(0);
        }
    }

    fn next_question(&mut self, after: Option<Decision>) {
        let from = after.map_or(0, |d| catalogue_index(d).saturating_add(1));
        match self
            .asked()
            .into_iter()
            .find(|d| catalogue_index(*d) >= from)
        {
            Some(d) => self.enter_question(d),
            None => {
                for d in Decision::ALL {
                    if !self.is_asked(d) {
                        clear(&mut self.answers, d);
                    }
                }
                self.screen = Screen::Review;
                self.cursor = 0;
                self.error = None;
            }
        }
    }

    fn previous_question(&mut self, d: Decision) {
        let current = catalogue_index(d);
        match self
            .asked()
            .into_iter()
            .rev()
            .find(|x| catalogue_index(*x) < current)
        {
            Some(prev) => self.enter_question(prev),
            None => self.go_welcome(),
        }
    }

    /// Exit code of the wizard: 0 when every step finished or was skipped, otherwise the last
    /// exit code of `setup.sh` (1 when there was none, or it was 0).
    pub fn exit_code(&self) -> u8 {
        if self.ran && self.flow.state() == FlowState::Finished {
            return 0;
        }
        match self.last_code {
            Some(c) if c != 0 => u8::try_from(c).unwrap_or(EXIT_NOTHING_CHANGED),
            _ => EXIT_NOTHING_CHANGED,
        }
    }

    /// Fixed English lines printed after the full screen is left.
    pub fn final_summary(&self) -> Vec<String> {
        if !self.ran {
            return vec!["soos-setup: setup was not run; nothing was changed.".to_string()];
        }
        let titles = |steps: &[Step]| {
            steps
                .iter()
                .map(|s| s.title())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut out = Vec::new();
        let rest_from = match self.flow.state() {
            FlowState::Finished => {
                out.push("soos-setup: Setup finished.".to_string());
                None
            }
            FlowState::Aborted(s) => {
                out.push(format!(
                    "soos-setup: Setup aborted on the step {}.",
                    s.title()
                ));
                Some(step_index(s))
            }
            FlowState::Running(s) | FlowState::AwaitingChoice { step: s, .. } => {
                out.push("soos-setup: Setup ended before every step ran.".to_string());
                Some(step_index(s))
            }
        };
        if let Some(outcome) = self.outcome {
            out.push(format!("Last run: {}", outcome.summary()));
        }
        if !self.skipped.is_empty() {
            out.push(format!("Skipped: {}.", titles(&self.skipped)));
        }
        if let Some(i) = rest_from {
            let rest: Vec<Step> = Step::ALL
                .into_iter()
                .skip(i)
                .filter(|s| !self.skipped.contains(s))
                .collect();
            if !rest.is_empty() {
                out.push(format!("Did not run or did not finish: {}.", titles(&rest)));
            }
            out.push("Run soos-setup again to resume: finished steps are kept.".to_string());
        }
        out.push("Password login keeps working: setup never edits the PAM stack.".to_string());
        out
    }
}

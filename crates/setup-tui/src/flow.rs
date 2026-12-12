//! Retry/skip/abort state machine of the step list: a failed step stops the wizard on that
//! step until the user chooses; retries are bounded and the core steps are never skipped.

use crate::steps::Step;
use crate::WizardError;

/// Attempts of one step before only skip (optional steps) or abort remain.
pub const MAX_ATTEMPTS: u8 = 3;

/// The user's choice after a failed step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Run the step again.
    Retry,
    /// Leave the step and go on (optional steps only).
    Skip,
    /// Stop the wizard on this step.
    Abort,
}

/// State of the flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowState {
    /// The step runs.
    Running(Step),
    /// The step failed `attempts` times and waits for a [`Choice`].
    AwaitingChoice {
        /// The failed step.
        step: Step,
        /// Failed attempts of this step so far.
        attempts: u8,
    },
    /// Every step succeeded or was skipped.
    Finished,
    /// The user aborted on this step (final).
    Aborted(Step),
}

/// The flow over an ordered list of steps.
#[derive(Debug, Clone)]
pub struct Flow {
    steps: Vec<Step>,
    index: usize,
    attempts: u8,
    state: FlowState,
    skipped: Vec<Step>,
}

impl Flow {
    /// A flow that starts on the first step (finished at once when `steps` is empty).
    pub fn new(steps: &[Step]) -> Self {
        let state = steps
            .first()
            .map_or(FlowState::Finished, |s| FlowState::Running(*s));
        Self {
            steps: steps.to_vec(),
            index: 0,
            attempts: 0,
            state,
            skipped: Vec::new(),
        }
    }

    /// The current state.
    pub fn state(&self) -> FlowState {
        self.state
    }

    /// The steps skipped so far, in order.
    pub fn skipped(&self) -> &[Step] {
        &self.skipped
    }

    /// The running step succeeded: go to the next step or finish.
    pub fn step_succeeded(&mut self) -> Result<(), WizardError> {
        match self.state {
            FlowState::Running(_) => {
                self.advance();
                Ok(())
            }
            _ => Err(WizardError::NotRunning),
        }
    }

    /// The running step failed: wait for a choice.
    pub fn step_failed(&mut self) -> Result<(), WizardError> {
        match self.state {
            FlowState::Running(step) => {
                self.attempts = self.attempts.saturating_add(1);
                self.state = FlowState::AwaitingChoice {
                    step,
                    attempts: self.attempts,
                };
                Ok(())
            }
            _ => Err(WizardError::NotRunning),
        }
    }

    /// The choices offered for the failed step (empty outside `AwaitingChoice`).
    pub fn choices(&self) -> Vec<Choice> {
        let FlowState::AwaitingChoice { step, attempts } = self.state else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(3);
        if attempts < MAX_ATTEMPTS {
            out.push(Choice::Retry);
        }
        if step.skippable() {
            out.push(Choice::Skip);
        }
        out.push(Choice::Abort);
        out
    }

    /// Applies the user's choice; a choice that is not offered is refused.
    pub fn choose(&mut self, choice: Choice) -> Result<(), WizardError> {
        let FlowState::AwaitingChoice { step, .. } = self.state else {
            return Err(WizardError::NotAwaitingChoice);
        };
        if !self.choices().contains(&choice) {
            return Err(WizardError::ChoiceUnavailable);
        }
        match choice {
            Choice::Retry => self.state = FlowState::Running(step),
            Choice::Skip => {
                self.skipped.push(step);
                self.advance();
            }
            Choice::Abort => self.state = FlowState::Aborted(step),
        }
        Ok(())
    }

    fn advance(&mut self) {
        self.attempts = 0;
        self.index = self.index.saturating_add(1);
        self.state = self
            .steps
            .get(self.index)
            .map_or(FlowState::Finished, |s| FlowState::Running(*s));
    }
}

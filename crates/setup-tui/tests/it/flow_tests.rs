//! STW8–STW9: step catalogue and the retry/skip/abort state machine.

use soos_setup_tui::flow::{Choice, Flow, FlowState, MAX_ATTEMPTS};
use soos_setup_tui::steps::Step;
use soos_setup_tui::WizardError;

/// STW8: the steps follow setup.sh's phase order; only optional steps can be skipped.
#[test]
fn test_stw8_step_catalogue() {
    use Step::*;
    assert_eq!(
        Step::ALL,
        [
            Packages,
            Toolchain,
            Build,
            System,
            Access,
            Presence,
            LockScreen,
            DaemonCheck,
            Enrollment,
            Companion,
            PamStatus
        ]
    );
    let skippable: Vec<Step> = Step::ALL.into_iter().filter(|s| s.skippable()).collect();
    assert_eq!(
        skippable,
        [Packages, Presence, LockScreen, Enrollment, Companion, PamStatus]
    );
    let mut titles = std::collections::BTreeSet::new();
    for s in Step::ALL {
        assert!(!s.title().is_empty() && s.title().is_ascii());
        let e = s.explanation();
        assert!(!e.is_empty() && e.is_ascii() && e.ends_with('.'));
        titles.insert(s.title());
    }
    assert_eq!(titles.len(), Step::ALL.len());
}

/// STW9: success walks every step to Finished; an empty flow is Finished at once.
#[test]
fn test_stw9_success_path() {
    let mut flow = Flow::new(&Step::ALL);
    for s in Step::ALL {
        assert_eq!(flow.state(), FlowState::Running(s));
        flow.step_succeeded().unwrap();
    }
    assert_eq!(flow.state(), FlowState::Finished);
    assert!(flow.skipped().is_empty());
    assert_eq!(flow.step_succeeded(), Err(WizardError::NotRunning));
    assert_eq!(flow.step_failed(), Err(WizardError::NotRunning));
    assert_eq!(Flow::new(&[]).state(), FlowState::Finished);
}

/// STW9: a failure stops on the step and offers retry (bounded), skip (optional steps only)
/// and abort; an unavailable choice is refused.
#[test]
fn test_stw9_failure_offers_bounded_retry_skip_abort() {
    let mut flow = Flow::new(&[Step::Build, Step::Enrollment]);
    assert_eq!(
        flow.choose(Choice::Retry),
        Err(WizardError::NotAwaitingChoice)
    );
    for attempt in 1..=MAX_ATTEMPTS {
        flow.step_failed().unwrap();
        assert_eq!(
            flow.state(),
            FlowState::AwaitingChoice {
                step: Step::Build,
                attempts: attempt
            }
        );
        assert_eq!(flow.step_succeeded(), Err(WizardError::NotRunning));
        if attempt < MAX_ATTEMPTS {
            assert_eq!(flow.choices(), vec![Choice::Retry, Choice::Abort]);
            assert_eq!(
                flow.choose(Choice::Skip),
                Err(WizardError::ChoiceUnavailable),
                "a mandatory step is never skipped"
            );
            flow.choose(Choice::Retry).unwrap();
            assert_eq!(flow.state(), FlowState::Running(Step::Build));
        }
    }
    assert_eq!(flow.choices(), vec![Choice::Abort], "retries are bounded");
    assert_eq!(
        flow.choose(Choice::Retry),
        Err(WizardError::ChoiceUnavailable)
    );
    flow.choose(Choice::Abort).unwrap();
    assert_eq!(flow.state(), FlowState::Aborted(Step::Build));
    assert!(flow.choices().is_empty());
    assert_eq!(
        flow.choose(Choice::Abort),
        Err(WizardError::NotAwaitingChoice)
    );
    assert_eq!(flow.step_succeeded(), Err(WizardError::NotRunning));
}

/// STW9: an optional step can be skipped; the skip is recorded and the attempt counter resets
/// for the next step.
#[test]
fn test_stw9_skip_records_and_moves_on() {
    let mut flow = Flow::new(&[Step::Enrollment, Step::Companion]);
    flow.step_failed().unwrap();
    assert_eq!(
        flow.choices(),
        vec![Choice::Retry, Choice::Skip, Choice::Abort]
    );
    flow.choose(Choice::Skip).unwrap();
    assert_eq!(flow.state(), FlowState::Running(Step::Companion));
    assert_eq!(flow.skipped(), [Step::Enrollment]);
    flow.step_failed().unwrap();
    assert_eq!(
        flow.state(),
        FlowState::AwaitingChoice {
            step: Step::Companion,
            attempts: 1
        }
    );
    flow.choose(Choice::Retry).unwrap();
    flow.step_succeeded().unwrap();
    assert_eq!(flow.state(), FlowState::Finished);
    assert_eq!(flow.skipped(), [Step::Enrollment]);
}

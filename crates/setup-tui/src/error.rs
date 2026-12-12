//! Errors of the setup wizard engine: fixed English texts that never echo user content.

/// Every refusal of the wizard engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WizardError {
    /// The answers file is longer than [`crate::answers::MAX_ANSWERS_BYTES`].
    #[error("the answers file is larger than {max} bytes")]
    AnswersTooLarge {
        /// The bound in bytes.
        max: usize,
    },
    /// The answers path is a symbolic link, a directory, a FIFO or another non-regular file.
    #[error("the answers file is not a regular file")]
    AnswersNotRegularFile,
    /// The answers file cannot be read or is not UTF-8.
    #[error("the answers file cannot be read")]
    AnswersUnreadable,
    /// The answers file is not TOML, has a wrong type or an unknown key.
    #[error("the answers file is not valid: TOML with documented keys only")]
    AnswersInvalid,
    /// A text answer does not pass its validator.
    #[error("invalid value for {field}")]
    InvalidValue {
        /// The answers-file key.
        field: &'static str,
    },
    /// Two explicit answers contradict each other.
    #[error("{dependent} = true needs {requirement} = true")]
    Conflict {
        /// The answers-file key that needs the other one.
        dependent: &'static str,
        /// The answers-file key that is explicitly false.
        requirement: &'static str,
    },
    /// `companion = false` together with a companion option.
    #[error("companion options are set while companion = false")]
    CompanionOff,
    /// The choice is not offered for the failed step.
    #[error("this choice is not available for the failed step")]
    ChoiceUnavailable,
    /// A choice was made while no step waits for one.
    #[error("no failed step is waiting for a choice")]
    NotAwaitingChoice,
    /// A step result was reported while no step runs.
    #[error("no step is running")]
    NotRunning,
}

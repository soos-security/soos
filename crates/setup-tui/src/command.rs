//! Maps the answers to the exact `scripts/setup.sh` options and its exit codes to fixed
//! summaries. Only answered keys emit an option: `setup.sh` keeps its own rule for the rest.

use crate::answers::Answers;
use crate::decisions::{check_consistency, KEY_UNLOCK_MODES};
use crate::steps::Step;
use crate::WizardError;

/// Longest account name (`MAX_USER_LEN` of `setup.sh`).
pub const MAX_USER_LEN: usize = 32;
/// Longest Tailscale login (`MAX_LOGIN_LEN` of `setup.sh`).
pub const MAX_LOGIN_LEN: usize = 254;
/// Longest node name (`MAX_HOST_LEN` of `setup.sh`).
pub const MAX_HOST_LEN: usize = 253;

/// A local account name: `^[a-z_][a-z0-9_-]*[$]?$`, 1 to 32 characters, not `root`.
pub fn valid_user_name(name: &str) -> bool {
    if name.is_empty() || name.len() > MAX_USER_LEN || name == "root" {
        return false;
    }
    let body = name.strip_suffix('$').unwrap_or(name);
    let mut chars = body.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_lowercase() || first == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// A Tailscale login: `^[A-Za-z0-9._%+@-]+$`, 1 to 254 characters, never a leading `-`.
pub fn valid_tailscale_login(login: &str) -> bool {
    !login.is_empty()
        && login.len() <= MAX_LOGIN_LEN
        && !login.starts_with('-')
        && login
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '@' | '-'))
}

fn valid_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= 63
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The full node name `<pc>.<tailnet>.ts.net`: lowercase, at most 253 characters, at least two
/// labels before `.ts.net`, each `^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$`.
pub fn valid_rp_id(host: &str) -> bool {
    if host.len() > MAX_HOST_LEN {
        return false;
    }
    let Some(prefix) = host.strip_suffix(".ts.net") else {
        return false;
    };
    let labels: Vec<&str> = prefix.split('.').collect();
    labels.len() >= 2 && labels.into_iter().all(valid_label)
}

fn switch(value: bool) -> String {
    if value { "on" } else { "off" }.to_string()
}

fn push_switch(args: &mut Vec<String>, option: &str, value: Option<bool>) {
    if let Some(v) = value {
        args.push(option.to_string());
        args.push(switch(v));
    }
}

/// Largest `--absence-lock-delay` value `setup.sh` takes (one to three digits); the daemon's
/// range is checked by `soos-admin absence-lock`, never copied here.
pub const MAX_ABSENCE_LOCK_DELAY_DIGITS_VALUE: u32 = 999;

/// `--absence-lock on|off` and `--absence-lock-delay <s>` (GitHub #811), then `--sonar on|off`
/// (GitHub #819 PR 4), when answered.
fn push_absence_lock(args: &mut Vec<String>, a: &Answers) -> Result<(), WizardError> {
    push_switch(args, "--absence-lock", a.absence_lock);
    if let Some(delay) = a.absence_lock_delay_s {
        if delay == 0 || delay > MAX_ABSENCE_LOCK_DELAY_DIGITS_VALUE {
            return Err(WizardError::InvalidValue {
                field: "absence_lock_delay_s",
            });
        }
        args.push("--absence-lock-delay".to_string());
        args.push(delay.to_string());
    }
    // GitHub #819 PR 4: the experimental sonar, after the absence lock it depends on.
    push_switch(args, "--sonar", a.sonar);
    Ok(())
}

/// `--key-unlock <mode>` and `--key-plain-stick on|off` (GitHub #817), when answered; the mode
/// must be one of [`KEY_UNLOCK_MODES`].
fn push_key_unlock(args: &mut Vec<String>, a: &Answers) -> Result<(), WizardError> {
    if let Some(mode) = &a.key_unlock {
        if !KEY_UNLOCK_MODES.contains(&mode.as_str()) {
            return Err(WizardError::InvalidValue {
                field: "key_unlock",
            });
        }
        args.push("--key-unlock".to_string());
        args.push(mode.clone());
    }
    push_switch(args, "--key-plain-stick", a.key_plain_stick);
    Ok(())
}

/// The `scripts/setup.sh` arguments of a non-interactive run: always `--yes` first, then one
/// option per answered key in a fixed order. Inconsistent answers or an invalid value yield no
/// command at all.
pub fn setup_args(a: &Answers) -> Result<Vec<String>, WizardError> {
    check_consistency(a)?;
    let mut args = vec!["--yes".to_string()];
    if let Some(user) = &a.user {
        if !valid_user_name(user) {
            return Err(WizardError::InvalidValue { field: "user" });
        }
        args.push("--user".to_string());
        args.push(user.clone());
    }
    if a.enroll == Some(false) {
        args.push("--no-enroll".to_string());
    }
    push_switch(&mut args, "--presence", a.presence);
    push_absence_lock(&mut args, a)?;
    push_key_unlock(&mut args, a)?;
    // GitHub #881: the opt-in eye-state model, reported under the presence step.
    push_switch(&mut args, "--eye-model", a.eye_model);
    push_switch(&mut args, "--lock-widget", a.lock_widget);
    if a.companion == Some(false) {
        args.push("--no-remote".to_string());
        return Ok(args);
    }
    push_companion_options(&mut args, a)?;
    Ok(args)
}

/// The phone companion options of [`setup_args`], in its order, each validated.
fn push_companion_options(args: &mut Vec<String>, a: &Answers) -> Result<(), WizardError> {
    if let Some(login) = &a.tailscale_login {
        if !valid_tailscale_login(login) {
            return Err(WizardError::InvalidValue {
                field: "tailscale_login",
            });
        }
        args.push("--tailscale-login".to_string());
        args.push(login.clone());
    }
    if let Some(host) = &a.rp_id {
        if !valid_rp_id(host) {
            return Err(WizardError::InvalidValue { field: "rp_id" });
        }
        args.push("--rp-id".to_string());
        args.push(host.clone());
    }
    push_switch(args, "--funnel", a.funnel);
    push_switch(args, "--remote-unlock", a.remote_unlock);
    push_switch(args, "--password-alerts", a.password_alerts);
    push_switch(args, "--push", a.push);
    push_switch(args, "--offline-alerts", a.offline_alerts);
    push_switch(args, "--camera-view", a.camera_view);
    push_switch(args, "--camera-view-funnel", a.camera_view_funnel);
    push_switch(args, "--ring", a.ring);
    Ok(())
}

/// The arguments of an interactive run: [`setup_args`], plus `--skip-packages` right after
/// `--yes` when the user skipped the packages step.
pub fn run_args(a: &Answers, skip_packages: bool) -> Result<Vec<String>, WizardError> {
    let mut args = setup_args(a)?;
    if skip_packages {
        let at = args.len().min(1);
        args.insert(at, "--skip-packages".to_string());
    }
    Ok(args)
}

/// The phase value of `--only-phase` for the enrollment retry (the allow-list of `setup.sh`).
pub const ONLY_PHASE_ENROLLMENT: &str = "enrollment";

/// The arguments of the enrollment-only retry (third slice of GitHub #707): `--yes
/// --only-phase enrollment`, plus `--user` when answered. `setup.sh` then runs the daemon check
/// and the enrollment of the installed soos only; no other answer reaches it, because every
/// other phase option is refused with `--only-phase`.
pub fn enrollment_retry_args(a: &Answers) -> Result<Vec<String>, WizardError> {
    let mut args = vec![
        "--yes".to_string(),
        "--only-phase".to_string(),
        ONLY_PHASE_ENROLLMENT.to_string(),
    ];
    if let Some(user) = &a.user {
        if !valid_user_name(user) {
            return Err(WizardError::InvalidValue { field: "user" });
        }
        args.push("--user".to_string());
        args.push(user.clone());
    }
    Ok(args)
}

/// The phase value of `--only-phase` for the phone companion retry (the allow-list of
/// `setup.sh`, GitHub #707.8).
pub const ONLY_PHASE_COMPANION: &str = "companion";

/// The arguments of the companion-only retry (GitHub #707.8, spec
/// `AI/architect_spec_setup_phase_model.md`): `--yes --only-phase companion`, `--user` when
/// answered, then exactly the companion options of [`setup_args`], in its order and validated
/// the same way. `setup.sh` then runs the phone companion alone, as the user, without
/// escalation; it refuses every option of another phase, so none is emitted. With
/// `companion = false` there is no companion to retry: [`WizardError::CompanionOff`].
pub fn companion_retry_args(a: &Answers) -> Result<Vec<String>, WizardError> {
    check_consistency(a)?;
    if a.companion == Some(false) {
        return Err(WizardError::CompanionOff);
    }
    let mut args = vec![
        "--yes".to_string(),
        "--only-phase".to_string(),
        ONLY_PHASE_COMPANION.to_string(),
    ];
    if let Some(user) = &a.user {
        if !valid_user_name(user) {
            return Err(WizardError::InvalidValue { field: "user" });
        }
        args.push("--user".to_string());
        args.push(user.clone());
    }
    push_companion_options(&mut args, a)?;
    Ok(args)
}

/// A root flag phase of `setup.sh` that runs alone with a journal of its own (GitHub #707.8
/// second PR, spec `AI/architect_spec_setup_root_phase_retry.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootPhase {
    /// Socket access: the account joins the `soos` group.
    Access,
    /// Presence auto-unlock flag.
    Presence,
    /// Lock-screen widget flag.
    LockWidget,
}

impl RootPhase {
    /// Every root flag phase, in the phase order of `setup.sh`.
    pub const ALL: [RootPhase; 3] = [
        RootPhase::Access,
        RootPhase::Presence,
        RootPhase::LockWidget,
    ];

    /// The value of `--only-phase` (the allow-list of `setup.sh`).
    pub fn only_phase(self) -> &'static str {
        match self {
            RootPhase::Access => "access",
            RootPhase::Presence => "presence",
            RootPhase::LockWidget => "lock-widget",
        }
    }

    /// The wizard step that shows the phase (its `[DONE]`/`[FAIL]` marker).
    pub fn step(self) -> Step {
        match self {
            RootPhase::Access => Step::Access,
            RootPhase::Presence => Step::Presence,
            RootPhase::LockWidget => Step::LockScreen,
        }
    }

    /// The root flag phase of a step, if it has one.
    pub fn of_step(step: Step) -> Option<RootPhase> {
        RootPhase::ALL.into_iter().find(|p| p.step() == step)
    }
}

/// The arguments of a root-flag-phase retry: `--yes --only-phase <phase>`, a validated `--user`,
/// then `--presence on|off` (and `--absence-lock on|off`, `--absence-lock-delay <s>`, GitHub
/// #811, `--key-unlock <mode>`, `--key-plain-stick on|off`, GitHub #817, `--eye-model on|off`,
/// GitHub #881) for the presence phase or `--lock-widget on|off` for the lock widget phase when
/// answered, exactly as [`setup_args`] emits them. `setup.sh` refuses every option of
/// another phase with `--only-phase`, so none is emitted.
pub fn root_phase_retry_args(a: &Answers, phase: RootPhase) -> Result<Vec<String>, WizardError> {
    check_consistency(a)?;
    let mut args = vec![
        "--yes".to_string(),
        "--only-phase".to_string(),
        phase.only_phase().to_string(),
    ];
    if let Some(user) = &a.user {
        if !valid_user_name(user) {
            return Err(WizardError::InvalidValue { field: "user" });
        }
        args.push("--user".to_string());
        args.push(user.clone());
    }
    match phase {
        RootPhase::Access => {}
        RootPhase::Presence => {
            push_switch(&mut args, "--presence", a.presence);
            push_absence_lock(&mut args, a)?;
            push_key_unlock(&mut args, a)?;
            push_switch(&mut args, "--eye-model", a.eye_model);
        }
        RootPhase::LockWidget => push_switch(&mut args, "--lock-widget", a.lock_widget),
    }
    Ok(args)
}

/// Result of one `scripts/setup.sh` run, from its documented exit codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupOutcome {
    /// 0: every phase done, already done or skipped.
    Done,
    /// 1: runtime failure, setup's own changes of this run rolled back.
    Failed,
    /// 2: usage or preflight error, nothing changed.
    UsageError,
    /// 3: installed, enrollment failed.
    EnrollmentFailed,
    /// 4: system phase refused before any system change.
    SystemPhaseRefused,
    /// 5: installed, companion setup failed and rolled back.
    CompanionFailed,
    /// 6: installed, but the PAM activation failed and the PAM stack was restored (ADR
    /// 2026-12-18 "Setup Activates the Distribution PAM Profile by Default").
    PamRolledBack,
    /// 40: build failed, nothing installed.
    BuildFailed,
    /// 70: installed, daemon not ready.
    DaemonNotReady,
    /// 8: installed, but the Funnel exposure of the phone companion did not answer from the
    /// Internet (ADR 2026-12-18 "Setup Exposes the Phone Companion Through Tailscale").
    FunnelUnverified,
    /// 129, 130, 131, 143 or a signal: interrupted, changes of this run rolled back.
    Interrupted,
    /// Any other code.
    Unknown,
}

impl SetupOutcome {
    /// Maps an exit code (`None` = killed by a signal).
    pub fn from_exit(code: Option<i32>) -> Self {
        match code {
            Some(0) => SetupOutcome::Done,
            Some(1) => SetupOutcome::Failed,
            Some(2) => SetupOutcome::UsageError,
            Some(3) => SetupOutcome::EnrollmentFailed,
            Some(4) => SetupOutcome::SystemPhaseRefused,
            Some(5) => SetupOutcome::CompanionFailed,
            Some(6) => SetupOutcome::PamRolledBack,
            Some(8) => SetupOutcome::FunnelUnverified,
            Some(40) => SetupOutcome::BuildFailed,
            Some(70) => SetupOutcome::DaemonNotReady,
            Some(129 | 130 | 131 | 143) | None => SetupOutcome::Interrupted,
            Some(_) => SetupOutcome::Unknown,
        }
    }

    /// True when running the wizard again can finish the setup.
    pub fn retry_makes_sense(self) -> bool {
        matches!(
            self,
            SetupOutcome::Failed
                | SetupOutcome::EnrollmentFailed
                | SetupOutcome::CompanionFailed
                | SetupOutcome::PamRolledBack
                | SetupOutcome::BuildFailed
                | SetupOutcome::DaemonNotReady
                | SetupOutcome::FunnelUnverified
                | SetupOutcome::Interrupted
        )
    }

    /// Fixed English summary printed after the run.
    pub fn summary(self) -> &'static str {
        match self {
            SetupOutcome::Done => "Setup finished: every step is done, already done or skipped.",
            SetupOutcome::Failed => {
                "Setup failed: its changes of this run were rolled back; password login is unchanged."
            }
            SetupOutcome::UsageError => "Setup refused the options or the host; nothing was changed.",
            SetupOutcome::EnrollmentFailed => {
                "soos is installed, but face enrollment failed; run the wizard again to retry it."
            }
            SetupOutcome::SystemPhaseRefused => {
                "The system phase was refused before any system change."
            }
            SetupOutcome::CompanionFailed => {
                "soos is installed, but the phone companion setup failed and was rolled back."
            }
            SetupOutcome::PamRolledBack => {
                "soos is installed, but the PAM activation failed and the PAM stack was restored; password login is unchanged."
            }
            SetupOutcome::BuildFailed => "The build failed; nothing was installed.",
            SetupOutcome::DaemonNotReady => "soos is installed, but the daemon is not ready yet.",
            SetupOutcome::FunnelUnverified => {
                "soos is installed, but the phone companion does not answer through Funnel; see Docs/REMOTE_COMPANION.md section 2q."
            }
            SetupOutcome::Interrupted => {
                "Setup was interrupted: its changes of this run were rolled back."
            }
            SetupOutcome::Unknown => "Setup ended with an undocumented exit code.",
        }
    }
}

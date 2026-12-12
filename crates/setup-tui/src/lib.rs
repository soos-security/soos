//! Setup wizard engine of soos (GitHub #707, first slice; architect spec
//! `AI/architect_spec_setup_wizard.md`; `Docs/SETUP_TUI_CRATE.md`).
//!
//! The wizard drives the existing `scripts/setup.sh` phases (migration option (a) of the issue):
//! [`answers`] reads the strict non-interactive answers file, [`decisions`] holds the questions
//! with their recommended defaults, [`command`] maps the answers to the exact `setup.sh` options
//! and its exit codes to fixed summaries, [`steps`] and [`flow`] hold the step list and the
//! retry/skip/abort state machine of the full-screen front end, [`platform`] detects NixOS and
//! the effective uid. The second slice (`AI/architect_spec_setup_tui_screen.md`) adds the
//! full-screen front end: [`progress`] reads the phase markers of a `setup.sh` run, [`wizard`]
//! is the key-driven state machine on top of [`flow::Flow`] and [`ui`] draws it with ratatui.
//! [`input`] reads the wizard's keys on a helper thread, one read per request, and ends on a
//! closed terminal instead of spinning. Only [`answers::load_answers`], [`progress::relay`] and
//! [`input::KeyReader`] (on the streams they are given) and the `soos-setup` binary do I/O.

#![forbid(unsafe_code)]

pub mod answers;
pub mod command;
pub mod decisions;
pub mod error;
pub mod flow;
pub mod input;
pub mod platform;
pub mod progress;
pub mod steps;
pub mod ui;
pub mod wizard;

pub use error::WizardError;

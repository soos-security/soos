//! `soos-cli`: the one terminal entry point of soos (GitHub #832 PR 2; ADR 2026-12-18 "Two
//! User-Facing Entry Points: `soos` and `soos-cli`"; `Docs/SOOS_CLI_CRATE.md`).
//!
//! [`args`] reads the command line: no argument is the interactive menu, `admin …`,
//! `enroll …`, `setup …`, `lights …` and `lockstatus …` (PR 3) forward the rest of the line
//! unchanged. [`forward`] holds the forwarding rule: the program run is the sibling
//! `soos-admin`, `soos-enroll`, `soos-setup`, `soos-lights` or `soos-lockstatus` in the
//! directory of the running `soos-cli` (`/proc/self/exe`), never a `PATH` lookup, and the process is replaced by it
//! (`execv`), so the exit code, the signals, the terminal and the privileges are the program's
//! own. [`menu`] is the pure model of the menu, [`ui`] draws its pages with ratatui in the look of
//! `./setup.sh` ([`style`], [`slats`], [`padlock`]), [`report`] cleans and lays out what a program
//! wrote, [`elevate`] holds the `sudo` commands of the root entries, [`input`] reads the keys and
//! [`privilege`] reads the effective uid. Only [`forward::exec`], [`input::KeyReader`] (on the
//! stream it is given) and the binary do I/O; [`elevate::find_sudo`] and [`style::Look::detect`]
//! look at the PC and at the terminal.

#![forbid(unsafe_code)]

pub mod args;
pub mod elevate;
pub mod forward;
pub mod input;
pub mod menu;
pub mod padlock;
pub mod privilege;
pub mod report;
pub mod slats;
pub mod style;
pub mod ui;

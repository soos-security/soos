//! Fixed-text audit lines of the soos remote companion (GitHub #671, the next cut of the split
//! of the companion; spec `AI/architect_spec_split_remote_daemon.md` sections 4 and 5; ADR
//! 2026-12-19 "Pure Locate Types in `soos-locate-types` and Extraction of
//! `soos-companion-audit` From `soos-remote`").
//!
//! The single module `audit` moved whole, verbatim except its `use` lines, from `soos-remote`,
//! which re-exports it at its former path (`soos_remote::audit`). Every line keeps its
//! constant message, its level, its fixed-vocabulary fields and its target
//! `soos_remote::audit`, which the service filter and the journal show; only the
//! `module_path` and `file` metadata, which the service never prints, now name this crate.
//! Nothing here reads a file, opens a socket, talks to a bus, spawns a task or a process, or
//! runs a runtime; the lines go to the subscriber the companion installs.

#![forbid(unsafe_code)]

pub mod audit;

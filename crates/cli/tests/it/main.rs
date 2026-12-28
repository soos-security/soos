//! Integration tests of `soos-cli` (GitHub #832 PR 2, matrix SCL1–SCL8; PR 3, SCF1–SCF4; the style of `./setup.sh`, SCM1–SCM11). One test binary
//! (AGENTS.md "Crate Granularity").

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Test assertions"
)]

mod args_tests;
mod elevate_tests;
mod forward_binary_tests;
mod forward_tests;
mod input_tests;
mod menu_tests;
mod more_tools_tests;
mod privilege_tests;
mod report_tests;
mod screen_tests;
mod terminal_tests;
mod ui_tests;

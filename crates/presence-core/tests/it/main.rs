//! The integration test target of `soos-presence-core` (GitHub #671, spec
//! `AI/architect_spec_split_remote_daemon.md` sections 4 and 5, PR 10, matrix SPL16 and SPL17).
//!
//! The presence suites whose imports are all inside this crate moved here from `soos-daemon`
//! with their test bodies unchanged (only `use` lines and, per owner answer Q4, the clock-seam
//! error type `DaemonError` → `PresenceError` changed). Each module keeps the stem of the file
//! it was, so a test is named `<old_file_stem>::<test name>` and a filter such as
//! `cargo test -p soos-presence-core --test it presence_account_tests::` selects one suite.
//! The crate has no shared test helpers, so no `common` module.
//!
//! `absence_lock_tests` (GitHub #811, matrix ABL1) is the first suite written here directly;
//! `sonar_scheduler_tests` (GitHub #819 PR 3, matrix SPI3–SPI4) the second.

mod absence_lock_tests;
mod lost_mode_persistence_tests;
mod presence_account_tests;
mod presence_display_tests;
mod presence_followups_pam_conf_tests;
mod sonar_scheduler_tests;

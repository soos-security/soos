//! The integration test target of `soos-companion-identity` (GitHub #671, spec
//! `AI/architect_spec_split_remote_daemon.md` section 4, matrix SPL16 and SPL23).
//!
//! Each suite is one module of this single test binary and keeps the stem of the file it was in
//! `crates/remote/tests/it/` (`identity_tests.rs` is `mod identity_tests`), so a test is named
//! `<old_file_stem>::<test name>` as before the move.

mod challenge_tests;
mod identity_tests;

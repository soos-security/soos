//! User-level audio helper of the experimental, opt-in ultrasonic sonar presence sensing (GitHub
//! #819 PR 2; ADR 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing";
//! `Docs/SONAR_HELPER_CRATE.md`). A thin adapter around the pure DSP of `soos-sonar`.
//!
//! - [`route`]: the internal-speaker rule, read-only `pactl` queries; anything but the built-in
//!   speaker and microphone means no emission.
//! - [`tools`]: fixed absolute tool paths (never `PATH`), cleared environment, deadlines and
//!   output bounds, children killed and reaped with their run.
//! - [`audio`]: the [`audio::AudioBackend`] seam, the ping train, the `pw-cat` stream arguments
//!   and the production [`audio::SystemAudio`].
//! - [`sync`]: alignment of a ping run on the direct path.
//! - [`flow`]: self-test, calibration and the monitor loop.
//! - [`message`]: [`message::SonarReport`], the verdict message sent to the daemon.
//! - [`link`]: the one-way link to the daemon socket of `--monitor` (GitHub #819 PR 3): frame,
//!   send schedule and sender thread.
//! - [`baseline`]: the codec of the calibrated baseline kept between starts (GitHub #819 PR 4):
//!   echo magnitudes bound to the configuration and the route, never audio.
//! - [`store`]: the baseline file, the only file the helper writes (owner-only, 0600, atomic).
//! - [`buffer`]: wiped, bounded sample buffers.
//! - [`cli`]: the command line.
//!
//! No audio is stored, logged or sent: samples live only in [`buffer::SampleBuf`]s and the
//! capture chunks, all wiped after use; the only file the crate writes is the baseline of
//! [`store`] (echo magnitudes), and it has no logger. The sonar
//! never unlocks and never locks: its reports only map to `soos_sonar::SonarHint`s.

#![forbid(unsafe_code)]

pub mod audio;
pub mod baseline;
pub mod buffer;
pub mod cli;
pub mod error;
pub mod flow;
pub mod link;
pub mod message;
pub mod route;
pub mod store;
pub mod sync;
pub mod tools;

#[cfg(feature = "mock-audio")]
pub mod mock;

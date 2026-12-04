//! Find-my-PC ring of the remote companion (GitHub #678, architect spec
//! `AI/architect_spec_remote_ring.md`): bounded request, state machine, supervisor thread,
//! PipeWire and PulseAudio adapters, generated alarm tone.
//!
//! TDD Red scaffolding: the public API is declared as the spec fixes it and returns wrong
//! values on purpose; the behaviour is implemented in Phase 4. The scripted sink and the
//! manual clock behind the `mock-audio` feature are the test seam of the spec (sections
//! 3.4, 3.5) and are complete.

#![forbid(unsafe_code)]

pub mod pipewire;
pub mod pulse;
pub mod request;
pub mod restore_file;
pub mod routing;
pub mod sink;
pub mod supervisor;
pub mod tone;
pub mod tools;

#[cfg(feature = "mock-audio")]
pub mod mock;

pub use request::*;
pub use restore_file::*;
pub use routing::choose_sink;
pub use sink::*;
pub use supervisor::*;
pub use tone::*;

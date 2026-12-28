//! `soos-scene`: the pure drawings of the soos desktop interface (architect spec
//! `AI/architect_spec_desktop_interface.md` section 2, normative look `Docs/UI_DESIGN.md`).
//!
//! Numbers in, triangles out: no clock, no I/O, no egui, no dependency. Time, readings and states come
//! from the caller; a drawing never decides anything. Every public function accepts any number and
//! returns finite ones, and the functions called for each frame allocate nothing after the first one.

#![forbid(unsafe_code)]

mod avatar;
mod bands;
mod glass;
mod horizon;
mod opening;
mod paint;
mod pipes;

pub use avatar::{light_table, Avatar, Pose, View, LIGHT_SIZE};
pub use bands::{Bands, Fit, FRAME};
pub use glass::{Glass, GLASS_PALE, GLASS_SIZE};
pub use horizon::{Horizon, Reading};
pub use opening::{
    bar, status_line, tile, tile_light, Arrival, Opening, BAR_AT_S, OPENING_END_S, OPENING_START_S,
    STATUS_AT_S,
};
pub use paint::{Mesh, Vertex};
pub use pipes::{tube, Pipes, Stage, Tube, PIPES};

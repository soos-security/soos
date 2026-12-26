//! The two drawn shapes of the banner, flattened once: the island of the GNOME extension and the
//! wordmark of `crates/gui/src/brand.rs` (GitHub #1008).

use std::sync::LazyLock;

/// Width of the drawing of the island.
pub const ISLAND_WIDTH: f32 = 753.0;
/// Height of the drawing of the island.
pub const ISLAND_HEIGHT: f32 = 94.0;
/// The island, in a view box of [`ISLAND_WIDTH`] x [`ISLAND_HEIGHT`].
pub const ISLAND_PATH: &str =
    "M0 0H753L631 81.6C619.8 89.1 606.7 93.1 593.3 93.1H158.6C145.1 93.1 131.8 89 120.5 81.3Z";
/// Width of the drawing of the wordmark; it is an eighth as high.
pub const WORDMARK_WIDTH: f32 = 512.0;
/// The wordmark, one shape in a view box of 512 x 64: the same path as the web page.
pub const WORDMARK_PATH: &str = "M8 0H128V16C128 7.163 135.163 0 144 0H240C248.837 0 256 7.163 256 16C256 7.163 263.163 0 272 0H368C376.837 0 384 7.163 384 16H272V40C272 44.418 275.582 48 280 48H360C364.418 48 368 44.418 368 40V32H400V48H453.836C457.417 48 458.295 43.016 454.93 41.792L384 16V8C384 3.582 387.582 0 392 0H512V32H496V16H442.164C438.583 16 437.705 20.984 441.07 22.208L512 48V56C512 60.418 508.418 64 504 64H384V48C384 56.837 376.837 64 368 64H272C263.163 64 256 56.837 256 48C256 56.837 248.837 64 240 64H144C135.163 64 128 56.837 128 48H240V24C240 19.582 236.418 16 232 16H152C147.582 16 144 19.582 144 24V32H112V16H58.164C54.583 16 53.705 20.984 57.07 22.208L128 48V56C128 60.418 124.418 64 120 64H0V32H16V48H69.836C73.417 48 74.295 43.016 70.93 41.792L0 16V8C0 3.582 3.582 0 8 0ZM256 32H240C248.837 32 256 39.163 256 48ZM256 32H272C263.163 32 256 24.837 256 16Z";

/// Straight parts of one curve.
const CURVE_STEPS: u8 = 12;

/// One straight edge `[x0, y0, x1, y1]` in units of the drawing.
pub type Edge = [f32; 4];

/// The edges of [`ISLAND_PATH`].
pub static ISLAND: LazyLock<Vec<Edge>> = LazyLock::new(|| flatten(ISLAND_PATH));
/// The edges of [`WORDMARK_PATH`].
pub static WORDMARK: LazyLock<Vec<Edge>> = LazyLock::new(|| flatten(WORDMARK_PATH));

/// The edges of a path made of the absolute commands M, L, H, V, C and Z, each written out.
#[must_use]
pub fn flatten(path: &str) -> Vec<Edge> {
    let is_command = |c: char| c.is_ascii_alphabetic();
    // Every command letter ends a part; the space gives the last one a part too.
    let padded = format!("{path} ");
    let arguments = padded.split_inclusive(is_command).skip(1);
    let mut edges = Vec::new();
    let (mut at, mut start) = ((0.0, 0.0), (0.0, 0.0));
    for (command, part) in path.chars().filter(|c| is_command(*c)).zip(arguments) {
        let numbers: Vec<f32> = part
            .trim_end_matches(is_command)
            .split([' ', ','])
            .filter_map(|n| n.parse().ok())
            .collect();
        let to: Vec<(f32, f32)> = match (command, numbers.as_slice()) {
            ('M', &[x, y]) => {
                at = (x, y);
                start = at;
                Vec::new()
            }
            ('L', &[x, y]) => vec![(x, y)],
            ('H', &[x]) => vec![(x, at.1)],
            ('V', &[y]) => vec![(at.0, y)],
            ('C', &[x1, y1, x2, y2, x3, y3]) => (1..=CURVE_STEPS)
                .map(|step| {
                    let t = f32::from(step) / f32::from(CURVE_STEPS);
                    let u = 1.0 - t;
                    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    (
                        a * at.0 + b * x1 + c * x2 + d * x3,
                        a * at.1 + b * y1 + c * y2 + d * y3,
                    )
                })
                .collect(),
            ('Z', _) => vec![start],
            _ => Vec::new(),
        };
        for point in to {
            edges.push([at.0, at.1, point.0, point.1]);
            at = point;
        }
    }
    edges
}

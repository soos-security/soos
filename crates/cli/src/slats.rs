//! The slats of the soos lock screen with the pixel logo on them: the band at the top of a page, and
//! the opening. Same drawing, colours and timing as `scripts/setup_slats.awk`, which draws them for
//! `./setup.sh` where no soos program is built yet. The colours are looks, not measures: `f32`.

#![allow(
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "sizes come from u16 and colours are clamped to 0..=255 before a cast"
)]

use ratatui::buffer::Buffer;
use ratatui::style::Color;

use crate::style::{Look, PALE};
use crate::ui::{measure, Page};

/// Length of the opening, in milliseconds.
pub const OPENING_MS: u64 = 1800;

const SLATS: usize = 12;
type Rgb = [f32; 3];
const PINK: Rgb = [229.0, 155.0, 220.0];
const WHITE: Rgb = [237.0, 241.0, 255.0];
const BASES: [Rgb; 3] = [[0.0, 71.0, 187.0], [10.0, 80.0, 197.0], [0.0, 67.0, 177.0]];
/// The light of each slat at rest, from the edge to the centre.
const REST: [f32; 6] = [0.34, 0.2, 0.27, 0.13, 0.22, 0.1];
/// The propeller of the brand: pink, nearly white.
const BRIGHT: Rgb = [255.0, 214.0, 245.0];

/// The wordmark (W) and the propeller (L), as pixels.
const LOGO: [&[u8; 76]; 12] = [
    b"............................................................................",
    b"............................................................................",
    b".WWWWWWWWWWW.....WWWWWWWWWWW.....WWWWWWWWWWW.....WWWWWWWWWWW...........L....",
    b"WWWWWWWWWWWWW...WWWWWWWWWWWWW...WWWWWWWWWWWWW...WWWWWWWWWWWWW..........L....",
    b"WW..............WW.........WW...WW.........WW...WW.....................LL...",
    b"WWWWWWWWWWWW....WW.........WW...WW.........WW...WWWWWWWWWWWW...........LLLL.",
    b".WWWWWWWWWWWW...WW.........WW...WW.........WW....WWWWWWWWWWWW......LLLLLLLLL",
    b"...........WW...WW.........WW...WW.........WW..............WW.......LLLL....",
    b"WWWWWWWWWWWWW...WWWWWWWWWWWWW...WWWWWWWWWWWWW...WWWWWWWWWWWWW.........LL....",
    b".WWWWWWWWWWW.....WWWWWWWWWWW.....WWWWWWWWWWW.....WWWWWWWWWWW...........L....",
    b".......................................................................L....",
    b"............................................................................",
];

fn mix(look: Look, from: Rgb, to: Rgb, t: f32) -> Color {
    let [r, g, b] = [0, 1, 2].map(|i| {
        let (a, b) = (
            from.get(i).copied().unwrap_or(0.0),
            to.get(i).copied().unwrap_or(0.0),
        );
        (a + (b - a) * t + 0.5).clamp(0.0, 255.0) as u8
    });
    if look == Look::Rgb {
        return Color::Rgb(r, g, b);
    }
    // The levels of the 6 x 6 x 6 cube are 0, 95, 135, 175, 215 and 255.
    let level = |v: u8| match v {
        0..48 => 0,
        48..115 => 1,
        _ => (v - 35) / 40,
    };
    Color::Indexed(16 + 36 * level(r) + 6 * level(g) + level(b))
}

/// Where each slat ends and its logo starts, in half rows, and its light.
struct Slats {
    ends: [i32; SLATS],
    marks: [i32; SLATS],
    light: [f32; 6],
    /// Columns of the logo that are written.
    columns: i32,
}

/// The colour of a slat at the height `y`: 0 at its top, 1 at its end.
fn shade(look: Look, place: usize, y: f32, light: f32) -> Color {
    let depth = place as f32;
    let k = ((y - 1.03 * (1.0 - light)) / (0.9 + 0.12 * depth)).clamp(0.0, 1.0);
    // Where the pink is full.
    let turn = (0.62 + 0.066 * depth) / (0.9 + 0.12 * depth);
    let base = BASES.get(place % 3).copied().unwrap_or(PINK);
    if k < turn {
        mix(look, base, PINK, k / turn)
    } else {
        mix(look, PINK, WHITE, (k - turn) / (1.0 - turn))
    }
}

fn draw_row(buf: &mut Buffer, page: &Page, look: Look, slats: &Slats, row: u16) {
    let scale = i32::from(page.scale);
    let pale = look.colour(PALE);
    for (i, (&end, &mark)) in slats.ends.iter().zip(&slats.marks).enumerate() {
        let place = i.min(SLATS - 1 - i);
        let light = slats.light.get(place).copied().unwrap_or(0.0);
        let edge = |i: usize| (usize::from(page.cols) * i / SLATS) as u16;
        // The two halves of a cell: the colour of the slat, then the row of the logo.
        let half = [0, 1].map(|k| {
            let y = 2 * i32::from(row) + k;
            if y >= end {
                return (pale, None);
            }
            let colour = shade(look, place, (y as f32 + 0.5) / end as f32, light);
            let pixels = usize::try_from((y - mark).div_euclid(scale)).ok();
            (colour, pixels.and_then(|at| LOGO.get(at)))
        });
        for x in edge(i)..edge(i + 1) {
            let at = (i32::from(x) - i32::from(page.left)).div_euclid(scale);
            let [up, down] = half.map(|(colour, pixels)| {
                let pixel = (at < slats.columns)
                    .then(|| usize::try_from(at).ok())
                    .flatten()
                    .and_then(|at| pixels?.get(at));
                match pixel {
                    Some(b'W') => pale,
                    Some(b'L') => mix(look, BRIGHT, WHITE, 0.0),
                    _ => colour,
                }
            });
            if let Some(cell) = buf.cell_mut((x, row)) {
                cell.reset();
                cell.set_symbol(if up == down { " " } else { "▄" });
                cell.set_bg(up).set_fg(down);
            }
        }
    }
}

/// Draws the band of `page` and its two round corners.
pub fn band(buf: &mut Buffer, page: &Page, look: Look) {
    let slats = Slats {
        ends: [2 * i32::from(page.head); SLATS],
        marks: [0; SLATS],
        light: REST,
        columns: 76,
    };
    for row in 0..page.head {
        draw_row(buf, page, look, &slats, row);
    }
    let edge = shade(look, 0, 1.0, REST[0]);
    for (x, sign) in [(0, "▛"), (page.cols.saturating_sub(1), "▜")] {
        if let Some(cell) = buf.cell_mut((x, page.head)) {
            cell.set_symbol(sign).set_fg(edge);
        }
    }
}

/// Draws the opening at `ms` over the page: the slats cover the window, the logo writes itself, then
/// they rise one after the other from the centre and become the band. Nothing without a band.
pub fn opening(buf: &mut Buffer, look: Look, ms: u64) {
    let page = measure(buf.area, look);
    if page.scale == 0 || ms >= OPENING_MS {
        return;
    }
    let t = ms as f32;
    // The light goes up for the start, then back down to its rest.
    let glow = if t < 1200.0 {
        ((t - 640.0) / 260.0).clamp(0.0, 1.0)
    } else {
        ((1800.0 - t) / 600.0).clamp(0.0, 1.0)
    };
    let (rows, head) = (f32::from(page.rows), f32::from(page.head));
    // 0.6 s for each slat, 60 ms apart, slow at both ends.
    let risen: [f32; SLATS] = std::array::from_fn(|i| {
        let turn = if i < 6 { 5 - i } else { i - 6 };
        let p = ((t - 900.0 - turn as f32 * 60.0) / 600.0).clamp(0.0, 1.0);
        if p < 0.5 {
            4.0 * p.powi(3)
        } else {
            1.0 - 4.0 * (1.0 - p).powi(3)
        }
    });
    let slats = Slats {
        ends: risen.map(|e| (2.0 * rows - 2.0 * (rows - head) * e + 0.5) as i32),
        marks: risen.map(|e| ((rows - head) * (1.0 - e) + 0.5) as i32),
        light: REST.map(|rest| rest + (0.66 - rest) * glow),
        columns: (76.0 * (t / 500.0).min(1.0)) as i32,
    };
    let lowest = slats.ends.iter().copied().max().unwrap_or(0);
    for row in (0..page.rows).take_while(|row| 2 * i32::from(*row) < lowest) {
        draw_row(buf, &page, look, &slats, row);
    }
}

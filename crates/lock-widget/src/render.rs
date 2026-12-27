//! Paints a [`FrameSpec`] with a [`Layout`] onto a [`Canvas`]: the curtain or the banner of the
//! GNOME extension (GitHub #1008), and the remote camera view line (GitHub #763).

use soos_lock_eyes::design::Design;

use crate::layout::{px_f32, Layout, Rect, NOTICE_BORDER_PX};
use crate::palette::{ground, mix, Rgb, BLUE, DANGER_TEXT, LABEL, PALE, PINK, REMOTE_VIEW};
use crate::raster::Canvas;
use crate::scene::{FrameSpec, Line, PLACES};
use crate::shapes::{ISLAND, ISLAND_WIDTH, WORDMARK, WORDMARK_WIDTH};
use crate::vignette::{paint_vignette, VignetteCache};

/// Bands of the curtain: two mirrored halves.
const BANDS: u32 = 12;
/// Height of the screen the light of the curtain is drawn for.
const DRAWN_HEIGHT: f32 = 1600.0;
/// The light starts this far down when it is dark, as a share of the height.
const DARK: f32 = 1.03;
/// How pale every third band is.
const TINT: f32 = 0.05;
/// How pale the first column of a band is.
const EDGE: f32 = 0.16;
/// How pale the track of the line of the banner is.
const TRACK: f32 = 0.28;
/// Length of the line of the banner, of its travelling segment and of one blinking segment, and
/// where the two blinking ones start, in units of the drawing.
const LINE_WIDTH: f32 = 353.0;
const LINE_SCAN: f32 = 176.0;
const LINE_BLINK: f32 = 92.0;
const BLINK_STARTS: [f32; 2] = [49.0, 209.0];

/// Fills the whole canvas with what lies behind the design, then paints the design.
pub fn paint_full(canvas: &mut Canvas<'_>, layout: &Layout, frame: &FrameSpec) {
    paint_full_over(canvas, layout, frame, None);
}

/// Repaints only `layout.widget`. No pixel outside it is written.
pub fn paint_widget(canvas: &mut Canvas<'_>, layout: &Layout, frame: &FrameSpec) {
    paint_widget_over(canvas, layout, frame, None);
}

/// `paint_full` with the vignette under the design when `vignette` is `Some((cache, true))`
/// (GitHub #743 part 4b). Without the vignette, or with it off, the bytes equal `paint_full`.
pub fn paint_full_over(
    canvas: &mut Canvas<'_>,
    layout: &Layout,
    frame: &FrameSpec,
    vignette: Option<(&VignetteCache, bool)>,
) {
    let all = Rect {
        x: 0,
        y: 0,
        w: canvas.width(),
        h: canvas.height(),
    };
    canvas.fill_rect(all, ground(layout.design));
    if let Some((cache, true)) = vignette {
        paint_vignette(canvas, cache, true, all);
    }
    paint_widget_over(canvas, layout, frame, vignette);
}

/// `paint_widget` with the vignette repainted under the design inside `layout.widget`: what lies
/// behind (the bands of the curtain included), the vignette clipped to the box when `vignette` is
/// `Some((cache, true))`, then the island, the words and the remote camera view line. No pixel
/// outside `layout.widget` is written.
pub fn paint_widget_over(
    canvas: &mut Canvas<'_>,
    layout: &Layout,
    frame: &FrameSpec,
    vignette: Option<(&VignetteCache, bool)>,
) {
    let clip = layout.widget;
    if layout.design == Design::Curtain {
        paint_curtain(canvas, layout, frame);
    } else {
        canvas.fill_rect(clip, ground(layout.design));
    }
    if let Some((cache, true)) = vignette {
        paint_vignette(canvas, cache, true, clip);
    }
    let mut said = false;
    match layout.design {
        Design::Curtain => {
            canvas.text(
                layout.cx,
                layout.word_top,
                layout.word_scale,
                frame.label,
                LABEL,
                clip,
            );
        }
        Design::Banner => said = paint_banner(canvas, layout, frame),
        _ => {}
    }
    if !said && !frame.remote_label.is_empty() {
        paint_notice(canvas, layout, frame.remote_label);
    }
}

/// The twelve bands and their light; every pixel of a row of a band has one colour.
fn paint_curtain(canvas: &mut Canvas<'_>, layout: &Layout, frame: &FrameSpec) {
    let height = px_f32(layout.height);
    let unit = height / DRAWN_HEIGHT;
    let left = |band: u32| {
        // At most MAX_SURFACE_DIM * BANDS.
        layout.width.saturating_mul(band) / BANDS
    };
    for y in 0..layout.height {
        let at = px_f32(y);
        for band in 0..BANDS {
            let place = band.min((BANDS - 1).saturating_sub(band));
            let color = band_color(place, at, height, unit, frame);
            let x = left(band);
            let row = Rect {
                x,
                y,
                w: left(band.saturating_add(1)).saturating_sub(x),
                h: 1,
            };
            canvas.fill_rect(row, color);
            canvas.fill_rect(
                Rect {
                    w: row.w.min(1),
                    ..row
                },
                mix(color, PALE, EDGE),
            );
        }
    }
}

/// The colour of the row `at` of the bands at `place`.
fn band_color(place: u32, at: f32, height: f32, unit: f32, frame: &FrameSpec) -> Rgb {
    let index = usize::try_from(place).unwrap_or(PLACES);
    let level = frame.levels.get(index).copied().unwrap_or(0.0);
    let mut color = if place % 3 == 1 {
        mix(BLUE, PALE, TINT)
    } else {
        BLUE
    };
    let pink = (992.0 + 105.6 * px_f32(place)) * unit;
    let pale = (448.0 + 86.4 * px_f32(place)) * unit;
    let lit = at - DARK * height * (1.0 - level);
    if lit >= pink {
        color = mix(PINK, PALE, (lit - pink) / pale);
    } else if lit > 0.0 {
        color = mix(color, PINK, lit / pink);
    }
    let refusal = height
        * match place {
            5 => 0.39,
            4 => 0.24,
            _ => 0.0,
        };
    let red = at - (height - refusal * frame.refusal);
    if refusal > 0.0 && red > 0.0 {
        color = mix(color, DANGER_TEXT, red / refusal);
    }
    color
}

/// The island, the logo or the words, and the line. Returns whether the island itself says that a
/// remote view runs.
fn paint_banner(canvas: &mut Canvas<'_>, layout: &Layout, frame: &FrameSpec) -> bool {
    let clip = layout.widget;
    canvas.shape(&ISLAND, ISLAND_WIDTH, layout.island, BLUE, 1.0, clip);
    let inside = frame.label.is_empty() && !frame.remote_label.is_empty();
    let words = |canvas: &mut Canvas<'_>, text: &str, color: Rgb, opacity: f32| {
        // The island has one colour behind the words.
        let color = mix(BLUE, color, opacity);
        canvas.text(
            layout.cx,
            layout.word_top,
            layout.word_scale,
            text,
            color,
            clip,
        );
    };
    let content = |canvas: &mut Canvas<'_>, text: &'static str, opacity: f32| {
        if text.is_empty() {
            canvas.shape(&WORDMARK, WORDMARK_WIDTH, layout.logo, PALE, opacity, clip);
        } else {
            words(canvas, text, LABEL, opacity);
        }
    };
    if inside {
        words(canvas, frame.remote_label, REMOTE_VIEW, 1.0);
    } else if frame.fade < 0.5 {
        // What was there leaves first, then the new content comes.
        content(canvas, frame.from_label, 1.0 - 2.0 * frame.fade);
    } else {
        content(canvas, frame.label, 2.0 * frame.fade - 1.0);
    }

    let line = layout.line;
    let scale = px_f32(line.w) / LINE_WIDTH;
    let segment = |from: f32, width: f32| Rect {
        x: line
            .x
            .saturating_add(crate::layout::to_px((from * scale).round())),
        w: crate::layout::to_px((width * scale).round()),
        ..line
    };
    canvas.fill_rect(line.intersect(&clip), mix(BLUE, PALE, TRACK));
    match frame.line {
        _ if inside => canvas.fill_rect(line.intersect(&clip), REMOTE_VIEW),
        Line::Rest => {}
        Line::Warn => canvas.fill_rect(line.intersect(&clip), REMOTE_VIEW),
        Line::Travel(t) => {
            let at = segment((LINE_WIDTH - LINE_SCAN) * t, LINE_SCAN);
            canvas.fill_rect(at.intersect(&clip), PALE);
        }
        Line::Blink(open) => {
            for start in BLINK_STARTS {
                let at = segment(start + LINE_BLINK * (1.0 - open) / 2.0, LINE_BLINK * open);
                canvas.fill_rect(at.intersect(&clip), PALE);
            }
        }
    }
    inside
}

/// The remote camera view line on its own: amber on brand blue, with an amber border.
fn paint_notice(canvas: &mut Canvas<'_>, layout: &Layout, text: &str) {
    let at = layout.notice;
    canvas.fill_rect(at, REMOTE_VIEW);
    let inner = Rect {
        x: at.x.saturating_add(NOTICE_BORDER_PX),
        y: at.y.saturating_add(NOTICE_BORDER_PX),
        w: at.w.saturating_sub(2 * NOTICE_BORDER_PX),
        h: at.h.saturating_sub(2 * NOTICE_BORDER_PX),
    };
    canvas.fill_rect(inner, BLUE);
    let scale = Layout::notice_scale(layout.width);
    canvas.text(
        layout.cx,
        px_f32(inner.y.saturating_add(scale.saturating_mul(2))),
        scale,
        text,
        REMOTE_VIEW,
        inner,
    );
}

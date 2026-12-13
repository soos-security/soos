//! Paints a [`FrameSpec`] with a [`Layout`] onto a [`Canvas`].

use crate::layout::{Layout, Rect};
use crate::palette::{BACKGROUND, LABEL, REMOTE_VIEW, STAR};
use crate::raster::Canvas;
use crate::scene::FrameSpec;
use crate::vignette::VignetteCache;

/// Fills the whole canvas with the background, then paints the widget.
pub fn paint_full(canvas: &mut Canvas<'_>, layout: &Layout, frame: &FrameSpec) {
    let all = Rect {
        x: 0,
        y: 0,
        w: canvas.width(),
        h: canvas.height(),
    };
    canvas.fill_rect(all, BACKGROUND);
    paint_widget(canvas, layout, frame);
}

/// Repaints only `layout.widget`: background, ring, star, label and the remote camera view line
/// (GitHub #763) shifted by the shake offset. No pixel outside `layout.widget` is written.
pub fn paint_widget(canvas: &mut Canvas<'_>, layout: &Layout, frame: &FrameSpec) {
    let clip = layout.widget;
    canvas.fill_rect(clip, BACKGROUND);
    let cx = layout.cx + frame.offset_x;
    canvas.ring(
        cx,
        layout.cy,
        layout.radius,
        layout.stroke,
        frame.ring,
        clip,
    );
    canvas.star(
        cx,
        layout.cy,
        layout.star_half,
        frame.star_angle_deg,
        STAR,
        clip,
    );
    canvas.text(
        cx,
        layout.label_top,
        layout.label_scale,
        frame.label,
        LABEL,
        clip,
    );
    canvas.text(
        cx,
        layout.remote_top,
        layout.label_scale,
        frame.remote_label,
        REMOTE_VIEW,
        clip,
    );
}

/// `paint_full` with the vignette under the widget when `vignette` is `Some((cache, true))`.
///
/// TDD Red stub (GitHub #743 part 4b): ignores the vignette.
pub fn paint_full_over(
    canvas: &mut Canvas<'_>,
    layout: &Layout,
    frame: &FrameSpec,
    vignette: Option<(&VignetteCache, bool)>,
) {
    let _ = vignette;
    paint_full(canvas, layout, frame);
}

/// `paint_widget` with the vignette repainted under the widget inside `layout.widget`.
///
/// TDD Red stub (GitHub #743 part 4b): ignores the vignette.
pub fn paint_widget_over(
    canvas: &mut Canvas<'_>,
    layout: &Layout,
    frame: &FrameSpec,
    vignette: Option<(&VignetteCache, bool)>,
) {
    let _ = vignette;
    paint_widget(canvas, layout, frame);
}

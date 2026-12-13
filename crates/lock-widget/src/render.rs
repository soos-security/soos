//! Paints a [`FrameSpec`] with a [`Layout`] onto a [`Canvas`].

use crate::layout::{Layout, Rect};
use crate::palette::{BACKGROUND, LABEL, REMOTE_VIEW, STAR};
use crate::raster::Canvas;
use crate::scene::FrameSpec;
use crate::vignette::{paint_vignette, VignetteCache};

/// Fills the whole canvas with the background, then paints the widget.
pub fn paint_full(canvas: &mut Canvas<'_>, layout: &Layout, frame: &FrameSpec) {
    paint_full_over(canvas, layout, frame, None);
}

/// Repaints only `layout.widget`: background, ring, star, label and the remote camera view line
/// (GitHub #763) shifted by the shake offset. No pixel outside `layout.widget` is written.
pub fn paint_widget(canvas: &mut Canvas<'_>, layout: &Layout, frame: &FrameSpec) {
    paint_widget_over(canvas, layout, frame, None);
}

/// `paint_full` with the vignette under the widget when `vignette` is `Some((cache, true))`
/// (GitHub #743 part 4b): background over the whole canvas, the vignette, then the widget as
/// [`paint_widget_over`]. Without the vignette, or with it off, the bytes equal `paint_full`.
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
    canvas.fill_rect(all, BACKGROUND);
    if let Some((cache, true)) = vignette {
        paint_vignette(canvas, cache, true, all);
    }
    paint_widget_over(canvas, layout, frame, vignette);
}

/// `paint_widget` with the vignette repainted under the widget inside `layout.widget`: the box
/// background, the vignette clipped to the box when `vignette` is `Some((cache, true))`, then
/// the ring, star, label and remote camera view line. No pixel outside `layout.widget` is written.
pub fn paint_widget_over(
    canvas: &mut Canvas<'_>,
    layout: &Layout,
    frame: &FrameSpec,
    vignette: Option<(&VignetteCache, bool)>,
) {
    let clip = layout.widget;
    canvas.fill_rect(clip, BACKGROUND);
    if let Some((cache, true)) = vignette {
        paint_vignette(canvas, cache, true, clip);
    }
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

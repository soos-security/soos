//! Face overlay of the live video (detections, PAD crop area, landmarks).
//!
//! Truthful by construction (`Docs/UI_MOTION.md` §7 G9): every box, landmark and liveness colour
//! is drawn from the frame being painted, on that same frame. Nothing here is animated or
//! interpolated, so a verdict that flips from live to spoof shows `FACE_SPOOF` at once, at the
//! latest detection.

#![forbid(unsafe_code)]
#![allow(
    unknown_lints,
    clippy::arithmetic_side_effects,
    clippy::cast_precision_loss,
    reason = "Video coordinate mapping on bounded f32 values"
)]

use eframe::egui::{self, Color32, Pos2, Rect, Stroke};

use soos_inference_ort::FaceDetection;

use crate::interface::grid::Unit;
use crate::state::LatestFrameData;
use crate::theme;

/// Which overlay layers are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayToggles {
    /// Face boxes.
    pub bbox: bool,
    /// The five landmarks and the eye axis.
    pub landmarks: bool,
    /// The 2.7× PAD context crop area.
    pub pad_crop: bool,
}

/// Face box colour of the pipeline liveness decision (GitHub #215): `verdict` is `None` when the
/// only face could not be judged, and no face is judged when there are several.
pub fn face_box_color(faces: usize, verdict: Option<bool>) -> Color32 {
    match (faces, verdict) {
        (0 | 1, Some(true)) => theme::FACE_LIVE,
        (0 | 1, Some(false)) => theme::FACE_SPOOF,
        (0 | 1, None) => theme::PALE,
        _ => theme::DOT_WATCH,
    }
}

/// Maps frame pixel `(x, y)` of a `frame_w` × `frame_h` frame to the screen `video` rectangle.
pub fn frame_to_screen(video: Rect, frame_w: u32, frame_h: u32, x: f32, y: f32) -> Pos2 {
    Pos2::new(
        video.min.x + (x / frame_w as f32) * video.width(),
        video.min.y + (y / frame_h as f32) * video.height(),
    )
}

/// Where `face` of `frame` is in the `video` rectangle.
pub fn face_rect(video: Rect, frame: &LatestFrameData, face: &FaceDetection) -> Rect {
    let to_screen = |x: f32, y: f32| frame_to_screen(video, frame.width, frame.height, x, y);
    Rect::from_two_pos(
        to_screen(face.box_.x1, face.box_.y1),
        to_screen(face.box_.x2, face.box_.y2),
    )
}

/// Paints the detections of `frame` over the `video` rectangle with `painter`.
pub fn paint_detections(
    painter: &egui::Painter,
    video: Rect,
    frame: &LatestFrameData,
    toggles: OverlayToggles,
    unit: Unit,
) {
    let to_screen = |x: f32, y: f32| frame_to_screen(video, frame.width, frame.height, x, y);
    // Liveness color comes only from the pipeline decision (GitHub #215).
    let verdict = frame.pad_result.as_ref().map(|_| frame.pad_live);
    let box_color = face_box_color(frame.detections.len(), verdict);
    for det in &frame.detections {
        // PAD 2.7x expanded bounding box context crop (drawn under the face box)
        if toggles.pad_crop {
            let pad_box =
                soos_vision::crop::expand_bbox_for_pad(&det.box_, 2.7, frame.width, frame.height);
            let (min, max) = (
                to_screen(pad_box.x1, pad_box.y1),
                to_screen(pad_box.x2, pad_box.y2),
            );
            let corners = [
                min,
                Pos2::new(max.x, min.y),
                max,
                Pos2::new(min.x, max.y),
                min,
            ];
            painter.extend(egui::Shape::dashed_line(
                &corners,
                Stroke::new(unit.line(3.0), theme::PALE),
                unit.line(12.0),
                unit.line(10.0),
            ));
        }

        if toggles.bbox {
            painter.rect_stroke(
                face_rect(video, frame, det),
                unit.corner(7.0),
                Stroke::new(unit.line(3.5).max(1.6), box_color),
                egui::StrokeKind::Outside,
            );
        }

        // Authentic 5-point landmarks
        if toggles.landmarks {
            if let Some(lmk) = &det.landmarks {
                // Eye axis first so the dots sit on top of it.
                painter.line_segment(
                    [
                        to_screen(lmk.left_eye.x, lmk.left_eye.y),
                        to_screen(lmk.right_eye.x, lmk.right_eye.y),
                    ],
                    Stroke::new(unit.line(2.5), theme::EYE_AXIS),
                );
                let pts = [
                    (lmk.left_eye, theme::EYE),
                    (lmk.right_eye, theme::EYE),
                    (lmk.nose, theme::NOSE),
                    (lmk.mouth_left, theme::MOUTH),
                    (lmk.mouth_right, theme::MOUTH),
                ];
                for (pt, color) in pts {
                    painter.circle(
                        to_screen(pt.x, pt.y),
                        unit.line(7.5),
                        color,
                        Stroke::new(unit.line(3.0), theme::INK),
                    );
                }
            }
        }
    }
}

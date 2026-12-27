//! The Enrollment page: the picture with one pipe for each sample, the form, and the avatar that
//! grows with the samples.

#![allow(
    unknown_lints,
    clippy::arithmetic_side_effects,
    clippy::cast_precision_loss,
    reason = "GUI coordinate calculations on bounded f32 values"
)]

use std::f32::consts::FRAC_PI_2;
use std::time::Duration;

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    pos2, vec2, Align, Align2, Color32, Context, Id, Label, Pos2, Rect, RichText, ScrollArea,
    Sense, Shape, Stroke, TextureId, Ui, UiBuilder, Vec2, WidgetInfo, WidgetType,
};
use soos_enrollment_cli::guided_enrollment::{EnrollmentStep, EnrollmentStepFeedback as Feedback};
use soos_scene::{Pipes, Stage};
use soos_vision::FaceQualityRejection;

use super::controls::{self, Kind, BUTTON_H};
use super::feed::{self, Feed, Fresh};
use super::glass::RADIUS;
use super::grid::Unit;
use super::head::{self, Head};
use super::shell::{Face, Page, Veil};
use super::stage::Triangles;
use super::{icons, Ask};
use crate::enrollment_target::{EnrollmentTarget, EnrollmentTargetError};
use crate::state::{EnrollmentGuiState, EnrollmentPhase, LatestFrameData};
use crate::worker::{is_centered, EnrollmentReading, GuiEnrollmentFeedback, GUI_GUIDED_SAMPLES};
use crate::{motion, overlay, theme};

/// The angles in their order: step of the session, name in the list, what the person is asked.
const ANGLES: [(EnrollmentStep, &str, &str); 4] = [
    (
        EnrollmentStep::Frontal,
        "Straight ahead",
        "Look straight ahead",
    ),
    (
        EnrollmentStep::TurnLeft,
        "To the left",
        "Turn slowly to the left",
    ),
    (
        EnrollmentStep::TurnRight,
        "To the right",
        "Turn slowly to the right",
    ),
    (
        EnrollmentStep::TiltUp,
        "Chin up",
        "Raise your chin slightly",
    ),
];
/// Samples of one angle.
const EACH: u8 = GUI_GUIDED_SAMPLES / 4;
/// How long a refused picture is said.
const REFUSED_S: f64 = 1.5;
/// Fill of the guidance over the picture (`#0A1C55` at `0xE0` of 255), and its second line.
const GUIDANCE_FILL: Color32 = Color32::from_rgba_premultiplied(9, 25, 75, 224);
const GUIDANCE_LINE: Color32 = Color32::from_rgb(0xD9, 0xE2, 0xFF);
/// Fill of a step that waits (blue at `0x14` of 255) and of one that is done (green at `0x17`).
const STEP_FILL: Color32 = Color32::from_rgba_premultiplied(0, 6, 15, 20);
const STEP_DONE: Color32 = Color32::from_rgba_premultiplied(1, 8, 5, 23);

/// Where the enrolment stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Nothing has started.
    Ready,
    /// The session takes samples.
    Running,
    /// Repeated photos ended the session: nothing is left of it.
    Stopped,
    /// The four angles are there and wait for Save.
    Captured,
    /// The profile is being written.
    Saving,
    /// The profile was written.
    Saved,
    /// The profile was not written. The samples are still there.
    NotSaved,
}

impl State {
    /// Where `enrollment` stands, from its phase and from what its session said last.
    pub fn of(enrollment: &EnrollmentGuiState) -> Self {
        let reading = enrollment.reading.as_deref();
        match enrollment.phase {
            EnrollmentPhase::Ready => Self::Ready,
            EnrollmentPhase::Running if reading.is_some_and(|r| r.stopped) => Self::Stopped,
            EnrollmentPhase::Running
                if reading.is_some_and(|r| r.step == EnrollmentStep::Completed) =>
            {
                Self::Captured
            }
            EnrollmentPhase::Running => Self::Running,
            EnrollmentPhase::Saving => Self::Saving,
            EnrollmentPhase::Saved(_) => Self::Saved,
            EnrollmentPhase::NotSaved(_) => Self::NotSaved,
        }
    }

    /// Whether the session belongs to the account of the field, which then cannot change: until
    /// the profile is saved or the session is cancelled.
    pub fn locked(self) -> bool {
        match self {
            Self::Running | Self::Captured | Self::Saving | Self::NotSaved => true,
            Self::Ready | Self::Stopped | Self::Saved => false,
        }
    }
}

/// Everything the page shows.
pub struct View<'a> {
    /// What the camera gives.
    pub feed: Feed<'a>,
    /// The account, the session, and where they stand.
    pub enrollment: &'a EnrollmentGuiState,
    /// Profiles are saved in the developer store, which unlocks nothing.
    pub developer: bool,
    /// What a saved face opens now; `None` when that is not known, or while the service does not
    /// run.
    pub unlocks: Option<Face>,
    /// The profile that was just saved can be read, so the face can be compared with it on Live.
    pub testable: bool,
    /// Lines of the analysis on Live: the avatar stays where it is when the page changes.
    pub rows: usize,
}

impl View<'_> {
    fn frame(&self) -> Option<&LatestFrameData> {
        self.feed.picture.map(|(frame, _)| frame)
    }

    fn reading(&self) -> Option<&EnrollmentReading> {
        self.enrollment.reading.as_deref()
    }

    /// Whether the account that was typed is not one of this PC. An empty field is not a mistake.
    fn wrong_account(&self) -> bool {
        self.account().is_some_and(|account| {
            account
                .as_ref()
                .is_err_and(|error| *error != EnrollmentTargetError::EmptyUsername)
        })
    }

    fn account(&self) -> Option<&Result<EnrollmentTarget, EnrollmentTargetError>> {
        let resolved = self.enrollment.resolved_target.as_ref();
        resolved.map(|(_, account)| account)
    }

    /// Samples that the session holds, and the angle being captured (0 to 3).
    fn samples(&self, state: State) -> (u8, Option<usize>) {
        match state {
            State::Ready | State::Stopped => (0, None),
            State::Running => {
                let step = self.reading().map_or(EnrollmentStep::Frontal, |r| r.step);
                let current = ANGLES.iter().position(|(angle, ..)| *angle == step);
                (self.reading().map_or(0, |r| r.taken), current)
            }
            State::Captured | State::Saving | State::Saved | State::NotSaved => {
                (GUI_GUIDED_SAMPLES, None)
            }
        }
    }
}

/// What the page draws with, kept from one frame to the next.
#[derive(Default)]
pub struct Organ {
    pipes: Pipes,
    drawn: Triangles,
    /// Refusals of the session that were said, and the time until which the last one is.
    refusals: usize,
    refused_until: f64,
    shown: Fresh,
    /// Number of the frame that the person sees and that the session may go on from. To take after
    /// each frame of the window: it is `None` when the page did not show the whole picture.
    pub seen: Option<u64>,
}

impl Organ {
    /// Whether a refusal is being said. It comes from one frame of the camera, too short to be
    /// read: it stays for a moment, and the session waits meanwhile ([`Self::seen`]).
    fn refused(&mut self, ctx: &Context, refusals: usize) -> bool {
        let now = ctx.input(|i| i.time);
        if refusals > self.refusals {
            self.refused_until = now + REFUSED_S;
        }
        self.refusals = refusals;
        let left = self.refused_until - now;
        let refused = refusals > 0 && left > 0.0;
        if refused {
            ctx.request_repaint_after(Duration::from_secs_f64(left));
        }
        refused
    }
}

/// Paints the page.
pub fn show(
    page: &mut Page<'_>,
    view: &View<'_>,
    organ: &mut Organ,
    head: &mut Head,
) -> Option<Ask> {
    let tiles = page.grid.enroll(view.rows);
    let state = State::of(view.enrollment);
    let fresh = organ.shown.frame(page.ui.ctx(), view.frame());
    let picture = picture_tile(page, tiles.get(0), view, state, organ, fresh);
    let form = page.tile_that(view.wrong_account(), tiles.get(1), |ui, unit| {
        form(ui, unit, tiles.get(1), view, state)
    });
    if let Some(tile) = tiles.all.get(2).copied().flatten() {
        let built = match state {
            State::Running => f32::from(view.samples(state).0) / f32::from(GUI_GUIDED_SAMPLES),
            _ => 1.0,
        };
        let id = Id::new("soos_head_built");
        let built = motion::tween_value(
            page.ui.ctx(),
            id,
            built,
            theme::T_LONG,
            theme::EASE_STANDARD,
        );
        head::show(page, tile, fresh, head, built);
    }
    picture.or(form)
}

// ---------------------------------------------------------------------------------------------
// Picture
// ---------------------------------------------------------------------------------------------

fn picture_tile(
    page: &mut Page<'_>,
    tile: Rect,
    view: &View<'_>,
    state: State,
    organ: &mut Organ,
    fresh: Option<&LatestFrameData>,
) -> Option<Ask> {
    let ctx = page.ui.ctx().clone();
    let refusals = match state {
        State::Running => view.reading().map_or(0, |r| r.refusals),
        _ => 0,
    };
    let refused = organ.refused(&ctx, refusals);
    let (taken, angle) = view.samples(state);
    let stage = match state {
        State::Ready | State::Stopped => Stage::Idle,
        State::Running if refused => Stage::Refused,
        State::Running => Stage::Running { taken },
        State::Captured | State::Saving | State::Saved | State::NotSaved => Stage::Done,
    };
    let yaw = head::pose(fresh).map_or(0.0, |pose| pose.yaw);
    let (dt, still) = (ctx.input(|i| i.stable_dt), motion::prefs(&ctx).reduced);
    organ.pipes.clear(fresh.and_then(face));
    if organ.pipes.step(stage, yaw, dt, still) {
        ctx.request_repaint();
    }

    let whole = page.shared.picture == Some(Veil::FULL) && !refused;
    organ.seen = view.frame().filter(|_| whole).map(|frame| frame.sequence);
    let (place, ask) = match feed::show(page, tile, &view.feed) {
        Ok(place) => (Some(place), None),
        Err(ask) => (None, ask),
    };
    if let Some(place) = place {
        page.over(|ui, unit| {
            let pixel = 1.0 / ui.ctx().pixels_per_point();
            organ.pipes.round(unit.px(RADIUS));
            let mesh = organ.pipes.draw(place.width(), place.height(), pixel);
            organ.drawn.set(mesh, place.min, TextureId::default());
            organ.drawn.paint(&ui.painter_at(place));
            let said = format!("{taken} of {GUI_GUIDED_SAMPLES} samples");
            label(ui, place, "samples", &said);
        });
    }

    // What is not about the picture is said without one too.
    let foot = place.unwrap_or_else(|| tile.shrink(page.unit.px(15.4)));
    let black = organ.shown.black(&ctx);
    match (state, &view.enrollment.phase, view.frame()) {
        (State::Running, ..) if refused => page.warning(|ui, unit| {
            let line = "Photos and screens are refused";
            guidance_box(ui, unit, foot, "A live face is required", line);
        }),
        (State::Running, _, Some(_)) if fresh.is_none() => page.warning(|ui, unit| {
            let line = "No new picture from the camera.";
            guidance_box(ui, unit, foot, "No reading", line);
        }),
        (State::Running, _, Some(frame)) if frame.failed => page.warning(|ui, unit| {
            let line = "This picture could not be analysed.";
            guidance_box(ui, unit, foot, "No reading", line);
        }),
        (State::Ready | State::Running, ..) if fresh.is_some() && black => {
            page.warning(|ui, unit| sentence(ui, unit, foot, feed::BLACK));
        }
        (State::Ready, _, Some(_)) => page.over(|ui, unit| {
            marks(ui, foot);
            sentence(ui, unit, foot, CENTER);
        }),
        (State::Running, _, Some(frame)) => page.over(|ui, unit| {
            let (step, feedback) =
                view.reading()
                    .map_or((EnrollmentStep::Frontal, None), |reading| {
                        // What was said of another frame is over.
                        let fresh = reading.sequence == frame.sequence;
                        (reading.step, reading.feedback.as_ref().filter(|_| fresh))
                    });
            let centered = is_centered(&frame.detections, frame.width, frame.height);
            let title = guidance(step, feedback, centered, frame.quality_rejection);
            let count = format!("{} of {}", angle.map_or(0, |a| a + 1), ANGLES.len());
            guidance_box(ui, unit, foot, title, &count);
        }),
        (State::Stopped, ..) => page.warning(|ui, unit| {
            let line = "A photo or a screen was shown several times. Nothing was kept.";
            guidance_box(ui, unit, foot, "Enrollment stopped", line);
        }),
        (State::Captured | State::Saving, ..) => {
            page.over(|ui, unit| sentence(ui, unit, foot, "All four angles are captured"));
        }
        (_, EnrollmentPhase::Saved(target), _) => page.over(|ui, unit| {
            let enrolled = format!("{} is enrolled", target.username);
            let text = match view.unlocks {
                _ if view.developer => "Saved in the developer store. It does not unlock this PC.",
                Some(Face::Alone) => "You can now unlock this PC with your face",
                Some(Face::WithKey) => "Your face now unlocks this PC, with your security key",
                Some(Face::Unused) => "Your face is not used to unlock. The security key is.",
                Some(Face::Off) => "Face unlock is turned off in Settings.",
                None => &enrolled,
            };
            sentence(ui, unit, foot, text);
        }),
        (_, EnrollmentPhase::NotSaved(cause), _) => page.warning(|ui, unit| {
            guidance_box(ui, unit, foot, "The profile was not saved", cause);
        }),
        // No picture: the tile says why.
        _ => {}
    }
    place
        .and_then(|place| feed::paused(page, place, &view.feed))
        .or(ask)
}

/// Left side, right side and lower edge of the faces of `frame` together, as shares of the picture.
fn face(frame: &LatestFrameData) -> Option<[f32; 3]> {
    let whole = Rect::from_min_size(Pos2::ZERO, Vec2::splat(1.0));
    let places = frame.detections.iter();
    let all = places
        .map(|face| overlay::face_rect(whole, frame, face))
        .reduce(|all, face| all.union(face))?;
    Some([all.min.x, all.max.x, all.max.y])
}

const CENTER: &str = "Center your face in the frame";

/// What the person is asked: what the session says of the frame, or the sentence of the angle when
/// it says nothing. `centered` and `rejection` are readings of that frame.
pub fn guidance(
    step: EnrollmentStep,
    feedback: Option<&GuiEnrollmentFeedback>,
    centered: bool,
    rejection: Option<FaceQualityRejection>,
) -> &'static str {
    const HOLD: &str = "Hold still";
    let angle = ANGLES
        .iter()
        .find(|(angle, ..)| *angle == step)
        .map_or(HOLD, |(.., asked)| *asked);
    let feedback = match feedback {
        // Nobody is there, or not where the session can use the face.
        None if !centered => return CENTER,
        None => return angle,
        Some(GuiEnrollmentFeedback::OneFaceOnly) => return "Only one person at a time",
        Some(GuiEnrollmentFeedback::Step(feedback)) => feedback,
    };
    match feedback {
        // The session also says this of a head that does not look straight ahead.
        Feedback::PromptCenterFace if !centered => CENTER,
        Feedback::IdentityMismatch => "Only the person being enrolled may face the camera",
        Feedback::PoseOutOfRange => "Turn your head back slightly",
        Feedback::FaceQualityTooLow => match rejection {
            Some(FaceQualityRejection::TooClose) => "Move back a little",
            Some(FaceQualityRejection::TooSmall | FaceQualityRejection::Blurred) => {
                "Come closer and hold still"
            }
            // A colour camera gives a grey picture when there is too little light.
            Some(FaceQualityRejection::NoColour) => "Turn on more light",
            Some(FaceQualityRejection::InconsistentGeometry) | None => HOLD,
        },
        Feedback::PromptHoldStill
        | Feedback::SampleAccepted { .. }
        | Feedback::InvalidEmbedding => HOLD,
        Feedback::PromptCenterFace
        | Feedback::PromptTurnLeft
        | Feedback::PromptTurnRight
        | Feedback::PromptTiltUp
        | Feedback::StepCompleted { .. }
        | Feedback::AllStepsCompleted
        | Feedback::SpoofDetected
        | Feedback::SessionAborted => angle,
    }
}

/// Four corner marks round the place of the face.
fn marks(ui: &Ui, place: Rect) {
    /// On the picture of the design, 1647.2 x 1243.2: half the box of the marks, how far above the
    /// middle it stands, the radius of its corners and the length of their sides.
    const HALF: Vec2 = vec2(299.5, 388.0);
    const ABOVE: f32 = 85.6;
    const RADIUS: f32 = 44.0;
    const SIDE: f32 = 74.0;
    let k = (place.width() / 1647.2).min(place.height() / 1243.2);
    let line = Stroke::new(9.0 * k, theme::BLUE);
    let middle = place.center() - vec2(0.0, ABOVE * k);
    for out in [
        vec2(-1.0, -1.0),
        vec2(1.0, -1.0),
        vec2(1.0, 1.0),
        vec2(-1.0, 1.0),
    ] {
        let at = |back: Vec2| middle + (HALF - back) * out * k;
        let arc = (0..=8u8).map(|step| {
            let (sin, cos) = (f32::from(step) / 8.0 * FRAC_PI_2).sin_cos();
            at(vec2(RADIUS * (1.0 - cos), RADIUS * (1.0 - sin)))
        });
        let ends = [at(vec2(0.0, RADIUS + SIDE)), at(vec2(RADIUS + SIDE, 0.0))];
        let points = [ends[0]].into_iter().chain(arc).chain([ends[1]]).collect();
        ui.painter().add(Shape::line(points, line));
        for end in ends {
            ui.painter()
                .circle_filled(end, line.width / 2.0, line.color);
        }
    }
}

/// One sentence at the foot of the picture.
fn sentence(ui: &Ui, unit: Unit, place: Rect, text: &str) {
    feed::caption(ui, unit, place, text, 34.0);
    label(ui, place, "words", text);
}

/// What to do, in letters that can be read from a distance, and one line under it.
fn guidance_box(ui: &Ui, unit: Unit, place: Rect, title: &str, line: &str) {
    label(ui, place, "words", &format!("{title}. {line}"));
    let width = place.width() - unit.px(148.0);
    let layout = |text: &str, size: f32, height: f32, color: Color32| {
        let format = TextFormat {
            line_height: Some(unit.line(height)),
            ..TextFormat::simple(unit.medium(size), color)
        };
        let mut job = LayoutJob::single_section(text.to_owned(), format);
        job.wrap.max_width = width;
        job.halign = Align::Center;
        ui.painter().layout_job(job)
    };
    let title = layout(title, 46.0, 56.0, theme::WHITE);
    let line = layout(line, 26.0, 34.0, GUIDANCE_LINE);
    let size = vec2(
        title.size().x.max(line.size().x) + unit.px(88.0),
        title.size().y + line.size().y + unit.px(38.0),
    );
    let foot = place.center_bottom() - vec2(size.x / 2.0, unit.px(34.0) + size.y);
    let rect = Rect::from_min_size(foot, size);
    ui.painter()
        .rect_filled(rect, unit.corner(20.0), GUIDANCE_FILL);
    let mut at = rect.center_top() + vec2(0.0, unit.px(20.0));
    for galley in [title, line] {
        let height = galley.size().y;
        ui.painter().galley(at, galley, theme::WHITE);
        at.y += height;
    }
}

/// Says to assistive tools what is painted at `place`.
fn label(ui: &Ui, place: Rect, salt: &str, text: &str) {
    ui.interact(place, ui.id().with(salt), Sense::hover())
        .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
}

// ---------------------------------------------------------------------------------------------
// Form
// ---------------------------------------------------------------------------------------------

fn form(ui: &mut Ui, unit: Unit, tile: Rect, view: &View<'_>, state: State) -> Option<Ask> {
    let margin = unit.px(34.0);
    let inner = tile.shrink2(vec2(margin, unit.px(32.0)));
    let row = |top: f32, height: f32| {
        Rect::from_min_size(pos2(inner.min.x, top), vec2(inner.width(), height))
    };
    let text = |ui: &Ui, place: Rect, words: &str, font, color| {
        ui.painter()
            .text(place.left_center(), Align2::LEFT_CENTER, words, font, color);
    };
    let title = row(inner.min.y, unit.line(42.0));
    text(ui, title, "Enroll a face", unit.medium(34.0), theme::BLUE);
    let line = row(title.max.y + unit.px(4.0), unit.line(32.0));
    let words = "Four angles, about twenty seconds.";
    text(ui, line, words, unit.font(24.0), theme::INK_SECOND);
    let mut ask = None;

    let name = "Account on this PC";
    let line = row(line.max.y + unit.px(14.0), unit.line(32.0));
    text(ui, line, name, unit.medium(25.0), theme::INK);
    let field = row(line.max.y + unit.px(6.0), unit.px(58.0));
    let mut typed = view.enrollment.target_username.clone();
    if controls::field(ui, unit, field, &mut typed, "", !state.locked(), name).changed() {
        ask = Some(Ask::Account(typed));
    }
    let (found, color) = match view.account() {
        Some(Ok(target)) => (
            format!("Profile for {}, user {}", target.username, target.uid),
            theme::INK_SECOND,
        ),
        Some(Err(EnrollmentTargetError::EmptyUsername)) => (
            EnrollmentTargetError::EmptyUsername.to_string(),
            theme::INK_SECOND,
        ),
        Some(Err(error)) => (error.to_string(), theme::WINE),
        None => (String::new(), theme::INK_SECOND),
    };
    let button = Rect::from_min_max(
        pos2(inner.min.x, tile.max.y - margin - unit.px(BUTTON_H)),
        pos2(inner.max.x, tile.max.y - margin),
    );
    let step = unit.px(58.0 + 8.0);
    let mut top = button.min.y - unit.px(14.0 - 8.0) - step * ANGLES.len() as f32;
    let gap = unit.px(8.0);
    // Two long names in a low window take more lines than there are: the sentence scrolls.
    let room = field.with_min_y(field.max.y + gap).with_max_y(top - gap);
    let mut under = ui.new_child(UiBuilder::new().max_rect(room));
    ScrollArea::vertical()
        .auto_shrink([false, true])
        .min_scrolled_height(0.0)
        .show(&mut under, |ui| {
            let found = RichText::new(found).font(unit.font(24.0)).color(color);
            ui.add(Label::new(found).selectable(false));
        });

    let (taken, current) = view.samples(state);
    for (index, (_, angle, _)) in ANGLES.iter().enumerate() {
        let before = EACH * u8::try_from(index).unwrap_or(0);
        let dots = taken.saturating_sub(before).min(EACH);
        let place = row(top, unit.px(58.0));
        step_row(
            ui,
            unit,
            place,
            (index + 1, angle),
            dots,
            current == Some(index),
        );
        top += step;
    }

    if matches!(state, State::Captured | State::NotSaved) {
        let width = controls::button_width(ui, unit, "Cancel");
        let place = Rect::from_center_size(
            pos2(title.max.x - width / 2.0, title.center().y),
            vec2(width, unit.px(50.0)),
        );
        if controls::button(ui, unit, place, Kind::Quiet, "Cancel", true, "form").clicked() {
            ask = Some(Ask::CancelEnrollment);
        }
    }
    let ready = view.feed.picture.is_some() && matches!(view.account(), Some(Ok(_)));
    let (kind, words, enabled, wanted) = match (state, &view.enrollment.phase) {
        (State::Running, _) => (Kind::Plain, "Cancel", true, Ask::CancelEnrollment),
        (State::Captured | State::Saving | State::NotSaved, _) => {
            let free = state != State::Saving && !view.feed.busy;
            (Kind::Primary, "Save profile", free, Ask::Save)
        }
        (State::Saved, EnrollmentPhase::Saved(target)) if view.testable => (
            Kind::Primary,
            "Test it live",
            true,
            Ask::TestLive(target.uid),
        ),
        (State::Stopped, _) => (Kind::Primary, "Start again", ready, Ask::StartEnrollment),
        (State::Ready | State::Saved, _) => (Kind::Primary, "Start", ready, Ask::StartEnrollment),
    };
    if controls::button(ui, unit, button, kind, words, enabled, "enrollment").clicked() {
        ask = Some(wanted);
    }
    ask
}

/// One angle of the list: its number or a check, its name, and one dot for each of its samples.
fn step_row(
    ui: &Ui,
    unit: Unit,
    place: Rect,
    (number, name): (usize, &str),
    dots: u8,
    current: bool,
) {
    let done = dots == EACH;
    let (fill, color) = match (current, done) {
        (true, _) => (theme::BLUE, theme::WHITE),
        (false, true) => (STEP_DONE, theme::GOOD),
        (false, false) => (STEP_FILL, theme::INK),
    };
    ui.painter().rect_filled(place, unit.radius(), fill);
    let middle = place.center().y;
    let mark = pos2(place.min.x + unit.px(18.0 + 15.0), middle);
    if done {
        let square = Rect::from_center_size(mark, Vec2::splat(unit.line(30.0)));
        icons::paint(ui.painter(), square, &icons::CHECK, unit.line(2.6), color);
    } else {
        ui.painter().text(
            mark,
            Align2::CENTER_CENTER,
            number,
            unit.medium(25.0),
            color,
        );
    }
    ui.painter().text(
        pos2(place.min.x + unit.px(18.0 + 30.0 + 14.0), middle),
        Align2::LEFT_CENTER,
        name,
        unit.medium(25.0),
        color,
    );
    let radius = unit.px(7.5);
    for dot in 0..EACH {
        let back = f32::from(EACH - 1 - dot) * unit.px(15.0 + 8.0);
        let center = pos2(place.max.x - unit.px(18.0) - radius - back, middle);
        if dot < dots {
            ui.painter().circle_filled(center, radius, color);
        } else {
            // egui draws the line of a circle outside its radius.
            let line = Stroke::new(unit.px(2.5), color.gamma_multiply(0.75));
            ui.painter()
                .circle_stroke(center, radius - line.width, line);
        }
    }
    label(
        ui,
        place,
        name,
        &format!("{name}: {dots} of {EACH} samples"),
    );
}

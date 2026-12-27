//! The Live page: the picture with its layers, the analysis in numbers, the score, the avatar.

#![allow(
    unknown_lints,
    clippy::arithmetic_side_effects,
    clippy::cast_precision_loss,
    reason = "GUI coordinate calculations on bounded f32 values"
)]

use eframe::egui::epaint::RectShape;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind, TextureId, Ui,
    Vec2, WidgetInfo, WidgetType,
};
use soos_enrollment_cli::service::EnrolledUserSummary;
use soos_scene::{Horizon, Reading};
use soos_vision::FaceQualityRejection;

use super::controls::{self, Choice, Tone};
use super::feed::{self, Feed, Fresh, WHOLE};
use super::grid::Unit;
use super::head::{self, Head, DASH};
use super::shell::{self, Page};
use super::stage::Triangles;
use super::Ask;
use crate::overlay::{self, OverlayToggles};
use crate::proximity_status::{RowTone, StatusRow};
use crate::state::LatestFrameData;
use crate::{motion, theme};

/// One layer over the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// The box round each face.
    FaceBox,
    /// The five points of the face.
    Landmarks,
    /// The part of the picture that the liveness check looks at.
    Liveness,
    /// The small picture that the recognition reads.
    Aligned,
}

/// The layers in the order of their buttons.
pub const LAYERS: [(Layer, &str); 4] = [
    (Layer::FaceBox, "Face box"),
    (Layer::Landmarks, "Landmarks"),
    (Layer::Liveness, "Liveness area"),
    (Layer::Aligned, "Aligned face"),
];

/// Which layers are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layers(pub [bool; 4]);

impl Default for Layers {
    fn default() -> Self {
        Self([true, true, false, false])
    }
}

impl Layers {
    /// Whether `layer` is shown.
    pub fn has(&self, layer: Layer) -> bool {
        let shown = LAYERS.iter().zip(self.0);
        shown.into_iter().any(|((l, _), on)| *l == layer && on)
    }

    /// Shows a hidden layer, hides a shown one.
    pub fn toggle(&mut self, layer: Layer) {
        for ((l, _), on) in LAYERS.iter().zip(&mut self.0) {
            *on ^= *l == layer;
        }
    }
}

/// What the face can be compared with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Comparison<'a> {
    /// Nothing: the score tile shows the liveness, and the list says why.
    Nothing {
        /// Why there is no comparison.
        why: &'a str,
    },
    /// The chosen profile was made with another model.
    Older {
        /// The person.
        name: &'a str,
    },
    /// The chosen profile.
    With {
        /// The person.
        name: &'a str,
        /// Likeness of the frame just analysed; `None` when it gave nothing to compare.
        score: Option<f32>,
        /// Likeness from which soos recognizes a person.
        threshold: f32,
    },
}

/// What the score tile says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict<'a> {
    /// The likeness with a person.
    Match {
        /// The reading.
        reading: Reading,
        /// The person.
        name: &'a str,
    },
    /// The liveness of the face.
    Live(Reading),
    /// No number, and why: title and sentence.
    Nothing(&'static str, Words<'a>),
}

/// A sentence, or the one about the profile of a person.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Words<'a> {
    /// The sentence itself.
    Say(&'static str),
    /// "The profile of {name} was made with an older model."
    OlderModel(&'a str),
}

impl std::fmt::Display for Words<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Say(text) => f.write_str(text),
            Self::OlderModel(name) => {
                write!(f, "The profile of {name} was made with an older model.")
            }
        }
    }
}

/// What can be said of the frame just analysed. Everything comes from that frame: nothing is an
/// average, nothing is left of the frame before.
pub fn verdict<'a>(frame: Option<&LatestFrameData>, with: &Comparison<'a>) -> Verdict<'a> {
    let nothing = |title, text| Verdict::Nothing(title, Words::Say(text));
    let Some(frame) = frame else {
        return nothing("No comparison", "The camera is not available.");
    };
    if frame.failed {
        return nothing("No reading", "This picture could not be analysed.");
    }
    match frame.detections.len() {
        0 => return nothing("No comparison", "Waiting for a face."),
        1 => {}
        _ => return nothing("No comparison", "Only one person at a time."),
    }
    let Some(pad) = &frame.pad_result else {
        return nothing("No reading", advice(frame.quality_rejection));
    };
    match with {
        Comparison::Nothing { .. } => Verdict::Live(Reading {
            score: pad.score,
            threshold: frame.pad_threshold,
            accepted: frame.pad_live,
        }),
        _ if !frame.pad_live => nothing("Refused", "This is not a live face."),
        Comparison::Older { name } => Verdict::Nothing("Enroll again", Words::OlderModel(name)),
        Comparison::With { score: None, .. } => nothing("No reading", advice(None)),
        Comparison::With {
            name,
            score: Some(score),
            threshold,
        } => Verdict::Match {
            reading: Reading {
                score: *score,
                threshold: *threshold,
                accepted: *score >= *threshold,
            },
            name,
        },
    }
}

/// What to do about a face that cannot be judged.
fn advice(rejection: Option<FaceQualityRejection>) -> &'static str {
    match rejection {
        Some(FaceQualityRejection::TooClose) => "Move back a little.",
        // A colour camera gives a grey picture when there is too little light.
        Some(FaceQualityRejection::NoColour) => "The picture has no colour. Turn on more light.",
        _ => "Come closer and hold still.",
    }
}

impl Verdict<'_> {
    /// A face that is refused, a profile that no longer opens anything, or a camera or a picture that
    /// gives nothing to judge: a warning, never faded.
    fn warns(&self) -> bool {
        match self {
            Verdict::Nothing(title, _) => {
                matches!(*title, "Refused" | "No reading" | "Enroll again")
            }
            Verdict::Live(reading) => !reading.accepted,
            Verdict::Match { .. } => false,
        }
    }
}

/// The camera has stopped sending pictures.
const SILENT: Verdict<'static> =
    Verdict::Nothing("No reading", Words::Say("No new picture from the camera."));

/// The reliefs of the score, kept from one frame to the next.
#[derive(Default)]
pub struct Score {
    horizon: Horizon,
    relief: Triangles,
    /// Sequence of the frame whose reading they were given last.
    read: Option<u64>,
    /// The person they compare with; `None` for the liveness.
    with: Option<String>,
    /// The frame of the window that showed them last.
    drawn: u64,
    shown: Fresh,
}

impl Score {
    /// Gives the reliefs the reading of `frame`, once, lets the time pass and gives back what is still
    /// true: without a reading they go at once, and without a new one for a second they go as well.
    fn follow<'a>(
        &mut self,
        ctx: &egui::Context,
        frame: Option<&LatestFrameData>,
        said: Verdict<'a>,
    ) -> Verdict<'a> {
        let reading = match said {
            Verdict::Match { reading, .. } | Verdict::Live(reading) => Some(reading),
            Verdict::Nothing(..) => None,
        };
        let with = match said {
            Verdict::Match { name, .. } => Some(name),
            _ => None,
        };
        let now = ctx.cumulative_frame_nr();
        // Another page was shown, or something else is compared: nothing is left of what was read.
        if now > self.drawn.saturating_add(1) || self.with.as_deref() != with {
            self.horizon.read(None);
            self.read = None;
            self.with = with.map(str::to_owned);
        }
        self.drawn = now;
        let sequence = frame.map(|f| f.sequence).filter(|_| reading.is_some());
        if reading.is_none() || sequence != self.read {
            self.horizon.read(reading);
            self.read = sequence;
        }
        let dt = ctx.input(|i| i.stable_dt);
        if self.horizon.step(dt, motion::prefs(ctx).reduced) {
            ctx.request_repaint();
        }
        if reading.is_some() && self.horizon.figure().is_none() {
            return SILENT;
        }
        said
    }
}

/// Everything the page shows.
pub struct View<'a> {
    /// What the camera gives.
    pub feed: Feed<'a>,
    /// The aligned face of the frame.
    pub aligned: Option<TextureId>,
    /// The layers over the picture.
    pub layers: Layers,
    /// What the face is compared with.
    pub with: Comparison<'a>,
    /// The people of the list of profiles; empty before it was read.
    pub people: &'a [EnrolledUserSummary],
    /// The states of the service that concern the person now.
    pub lines: &'a [StatusRow],
}

impl View<'_> {
    fn frame(&self) -> Option<&LatestFrameData> {
        self.feed.picture.map(|(frame, _)| frame)
    }
}

/// Rows of the analysis that are always there.
pub const ROWS: usize = 6;

/// Paints the page.
pub fn show(
    page: &mut Page<'_>,
    view: &View<'_>,
    score: &mut Score,
    head: &mut Head,
) -> Option<Ask> {
    let tiles = page.grid.live(ROWS + view.lines.len());
    let fresh = score.shown.frame(page.ui.ctx(), view.frame());
    let said = match (view.frame(), fresh) {
        (Some(_), None) => SILENT,
        _ => verdict(fresh, &view.with),
    };
    let said = score.follow(page.ui.ctx(), fresh, said);
    let black = score.shown.black(page.ui.ctx());
    let picture = picture_tile(page, tiles.get(0), view, fresh, black);
    let warns = rows(fresh)
        .iter()
        .filter_map(|(_, (_, tone))| *tone)
        .chain(view.lines.iter().map(|line| tone(line.tone)))
        .any(Tone::warns);
    let compare = page.tile_that(warns, tiles.get(1), |ui, unit| {
        analysis(ui, unit, tiles.get(1), view, fresh)
    });
    let tell = |ui: &mut Ui, unit: Unit| {
        let fade = score_fade(ui, &said);
        motion::with_opacity(ui, fade, |ui| {
            score_tile(ui, unit, tiles.get(2), &said, score);
        });
    };
    page.tile_that(said.warns(), tiles.get(2), tell);
    if let Some(tile) = tiles.all.get(3).copied().flatten() {
        head::show(page, tile, fresh, head, 1.0);
    }
    picture.or(compare)
}

// ---------------------------------------------------------------------------------------------
// Picture
// ---------------------------------------------------------------------------------------------

/// `fresh`: the frame, while it is a reading of the present.
fn picture_tile(
    page: &mut Page<'_>,
    tile: Rect,
    view: &View<'_>,
    fresh: Option<&LatestFrameData>,
    black: bool,
) -> Option<Ask> {
    let place = match feed::show(page, tile, &view.feed) {
        Ok(place) => place,
        Err(ask) => return ask,
    };
    let ask = page.over(|ui, unit| {
        if let Some(frame) = fresh {
            layers(ui, unit, place, frame, view);
        }
        layer_buttons(ui, unit, place, view)
    });
    let sentence = fresh.and_then(|frame| match frame.detections.len() {
        _ if frame.failed => None,
        0 if black => Some(feed::BLACK),
        0 => Some("No face in view"),
        1 => None,
        _ => Some("Several faces in view. Only one person at a time."),
    });
    if let Some(sentence) = sentence {
        let caption = |ui: &mut Ui, unit: Unit| feed::caption(ui, unit, place, sentence, 104.0);
        let warns = sentence == feed::BLACK || fresh.is_some_and(|f| f.detections.len() > 1);
        if warns && page.ui.is_enabled() {
            page.warning(caption);
        } else {
            page.over(caption);
        }
    }
    feed::paused(page, place, &view.feed).or(ask)
}

/// The layers of the frame being shown, on that same frame.
fn layers(ui: &mut Ui, unit: Unit, place: Rect, frame: &LatestFrameData, view: &View<'_>) {
    let painter = ui.painter_at(place);
    let toggles = OverlayToggles {
        bbox: view.layers.has(Layer::FaceBox),
        landmarks: view.layers.has(Layer::Landmarks),
        pad_crop: view.layers.has(Layer::Liveness),
    };
    overlay::paint_detections(&painter, place, frame, toggles, unit);
    if toggles.bbox {
        for (index, face) in frame.detections.iter().enumerate() {
            let rect = overlay::face_rect(place, frame, face).intersect(place);
            if rect.is_positive() {
                ui.interact(rect, ui.id().with(("face", index)), Sense::hover())
                    .on_hover_text(format!("Detection {:.1} %", face.score * 100.0));
            }
        }
    }
    if let (true, Some(aligned)) = (view.layers.has(Layer::Aligned), view.aligned) {
        let side = Vec2::splat(unit.px(224.0));
        let rect = Rect::from_min_size(place.max - side - Vec2::splat(unit.px(20.0)), side);
        painter.add(
            RectShape::filled(rect, unit.radius(), Color32::WHITE).with_texture(aligned, WHOLE),
        );
        painter.rect_stroke(
            rect,
            unit.radius(),
            Stroke::new(unit.px(4.0), theme::PALE),
            StrokeKind::Inside,
        );
        ui.interact(rect, ui.id().with("aligned"), Sense::hover())
            .on_hover_text("The small picture that the recognition reads");
    }
}

fn layer_buttons(ui: &mut Ui, unit: Unit, place: Rect, view: &View<'_>) -> Option<Ask> {
    let font = unit.medium(24.0);
    let widths =
        LAYERS.map(|(_, name)| controls::text_width(ui, name, font.clone()) + unit.px(36.0));
    let all: f32 = widths.iter().map(|w| w + unit.px(6.0)).sum::<f32>() + unit.px(6.0);
    let bar = Rect::from_min_size(
        pos2(
            place.min.x + unit.px(20.0),
            place.max.y - unit.px(20.0 + 58.0),
        ),
        vec2(all, unit.px(58.0)),
    );
    ui.painter()
        .rect_filled(bar, unit.radius(), theme::PALE.gamma_multiply(0.9));
    let mut x = bar.min.x + unit.px(6.0);
    let mut ask = None;
    for ((layer, name), width) in LAYERS.into_iter().zip(widths) {
        let rect = Rect::from_min_size(
            pos2(x, bar.min.y + unit.px(6.0)),
            vec2(width, unit.px(46.0)),
        );
        x += width + unit.px(6.0);
        if controls::chip(ui, unit, rect, name, view.layers.has(layer)).clicked() {
            ask = Some(Ask::Layer(layer));
        }
    }
    ask
}

// ---------------------------------------------------------------------------------------------
// Analysis
// ---------------------------------------------------------------------------------------------

/// The value of a row: its words and, for a state, its colour.
type Value = (String, Option<Tone>);

/// The six rows that are always there. A value that is not known is a dash.
pub fn rows(frame: Option<&LatestFrameData>) -> [(&'static str, Value); ROWS] {
    let read = frame.filter(|f| !f.failed);
    let largest = read.and_then(|f| {
        let area = |face: &soos_inference_ort::FaceDetection| {
            (face.box_.x2 - face.box_.x1) * (face.box_.y2 - face.box_.y1)
        };
        f.detections
            .iter()
            .max_by(|a, b| area(a).total_cmp(&area(b)))
    });
    let alone = read.filter(|f| f.detections.len() == 1);
    let liveness = alone.and_then(|f| {
        let pad = f.pad_result.as_ref()?;
        let (word, tone) = if f.pad_live {
            ("Live", Tone::Good)
        } else {
            ("Refused", Tone::Bad)
        };
        Some((format!("{word} · {:.2}", pad.score), Some(tone)))
    });
    let plain = |value: Option<String>| (value.unwrap_or_else(|| DASH.to_owned()), None);
    [
        ("Faces", plain(read.map(|f| f.detections.len().to_string()))),
        (
            "Detection",
            plain(largest.map(|face| format!("{:.1} %", face.score * 100.0))),
        ),
        ("Liveness", liveness.unwrap_or_else(|| plain(None))),
        (
            "Analysis time",
            plain(
                read.and_then(|f| f.pipeline_latency_ms)
                    .map(|ms| format!("{ms:.0} ms")),
            ),
        ),
        (
            "Frame rate",
            plain(
                frame
                    .and_then(|f| f.fps)
                    .map(|rate| format!("{rate:.0} per second")),
            ),
        ),
        (
            "Picture",
            plain(frame.map(|f| format!("{} × {}", f.width, f.height))),
        ),
    ]
}

fn tone(tone: RowTone) -> Tone {
    match tone {
        RowTone::Muted => Tone::Quiet,
        RowTone::Good => Tone::Good,
        RowTone::Warning => Tone::Watch,
        RowTone::Bad => Tone::Bad,
    }
}

fn analysis(
    ui: &mut Ui,
    unit: Unit,
    tile: Rect,
    view: &View<'_>,
    fresh: Option<&LatestFrameData>,
) -> Option<Ask> {
    let inner = tile.shrink2(vec2(unit.px(34.0), unit.px(30.0)));
    let head = Rect::from_min_size(inner.min, vec2(inner.width(), unit.px(50.0)));
    ui.painter().text(
        head.left_center(),
        Align2::LEFT_CENTER,
        "Analysis",
        unit.medium(34.0),
        theme::BLUE,
    );
    let ask = compare(ui, unit, head, view);
    let list = inner.with_min_y(head.max.y + unit.px(8.0));
    let values = rows(fresh)
        .into_iter()
        .map(|(label, value)| (label, value, ""));
    let lines = view.lines.iter().map(|line| {
        (
            line.label,
            (line.value.to_owned(), Some(tone(line.tone))),
            line.note,
        )
    });
    let count = ROWS + view.lines.len();
    let height = list.height() / count as f32;
    for (index, (label, (value, tone), note)) in values.chain(lines).enumerate() {
        let rect = Rect::from_min_size(
            pos2(list.min.x, list.min.y + height * index as f32),
            vec2(list.width(), height),
        );
        row(ui, unit, rect, label, (&value, tone), note);
        if index + 1 < count {
            shell::hairline(ui, unit, rect.left_bottom(), rect.max.x);
        }
    }
    ask
}

/// One line of a tile: a name on the left, its value on the right. Profiles has the same ones.
pub(super) fn row(
    ui: &Ui,
    unit: Unit,
    rect: Rect,
    label: &str,
    value: (&str, Option<Tone>),
    note: &str,
) {
    let (words, tone) = value;
    let width = match tone {
        Some(tone) => {
            let width = controls::tag_width(ui, unit, words);
            let at = pos2(rect.max.x - width, rect.center().y);
            controls::tag(ui, unit, at, tone, words);
            width
        }
        None => {
            let color = if words == DASH {
                theme::INK_QUIET
            } else {
                theme::INK
            };
            controls::line(ui, rect, Align::Max, words, unit.medium(25.0), color);
            controls::text_width(ui, words, unit.medium(25.0))
        }
    };
    let left = rect.with_max_x(rect.max.x - width - unit.px(16.0));
    controls::line(ui, left, Align::Min, label, unit.font(25.0), theme::INK);
    let response = ui.interact(rect, ui.id().with(("row", label)), Sense::hover());
    response.widget_info(|| {
        WidgetInfo::labeled(WidgetType::Label, true, format!("{label}: {words}. {note}"))
    });
    if !note.is_empty() {
        response.on_hover_text(note);
    }
}

/// The list "Compare with". It says why there is nothing to choose.
fn compare(ui: &mut Ui, unit: Unit, head: Rect, view: &View<'_>) -> Option<Ask> {
    let name = match view.with {
        Comparison::With { name, .. } | Comparison::Older { name } => Some(name),
        Comparison::Nothing { .. } => None,
    };
    let shown = name.map_or("Compare with".to_owned(), |name| {
        format!("Compare with {name}")
    });
    let texts: Vec<String> = view
        .people
        .iter()
        .map(|p| format!("Compare with {}", p.username))
        .collect();
    let choices: Vec<Choice<'_>> = texts
        .iter()
        .map(|text| Choice {
            text,
            enabled: true,
        })
        .collect();
    let note = match view.with {
        Comparison::Nothing { why } if name.is_none() && !why.is_empty() => Some(why),
        _ => None,
    };
    let widest = texts.iter().map(String::as_str).chain([shown.as_str()]);
    let free =
        head.width() - controls::text_width(ui, "Analysis", unit.medium(34.0)) - unit.px(20.0);
    let width = controls::menu_width(ui, unit, widest).min(free);
    let rect = Rect::from_min_max(pos2(head.max.x - width, head.min.y), head.max);
    let picked = controls::menu(ui, unit, rect, &shown, &choices, note, "Compare with")?;
    view.people.get(picked).map(|p| Ask::Compare(p.uid))
}

// ---------------------------------------------------------------------------------------------
// Score
// ---------------------------------------------------------------------------------------------

/// Opacity of what the tile says: it fades in when the tile begins to speak of something else, never
/// when a face comes and goes at the rate of the camera (`Docs/UI_MOTION.md`, G4).
fn score_fade(ui: &Ui, said: &Verdict<'_>) -> f32 {
    let subject = match said {
        // It does not wait.
        said if said.warns() => return 1.0,
        Verdict::Nothing(title, _) => title,
        Verdict::Match { name, .. } => name,
        Verdict::Live(_) => "Liveness",
    };
    let id = Id::new("soos_score");
    motion::fade_in_on_stable_change(ui.ctx(), id, id.with(subject).value(), theme::T_SHORT)
}

fn score_tile(ui: &mut Ui, unit: Unit, tile: Rect, said: &Verdict<'_>, score: &mut Score) {
    let inner = tile.shrink(unit.px(15.4));
    let (label, word, reading) = match said {
        Verdict::Nothing(title, text) => {
            let left = tile.min.x + unit.px(34.0);
            let width = inner.max.x - left;
            let font = unit.font(24.0);
            let text = text.to_string();
            ui.painter().text(
                pos2(left, inner.center().y - unit.line(4.0)),
                Align2::LEFT_BOTTOM,
                *title,
                unit.medium(31.0),
                theme::BLUE,
            );
            let at = pos2(left, inner.center().y + unit.line(4.0));
            controls::paragraph(ui, at, width, &text, font, theme::INK_SECOND);
            score_name(ui, inner, format!("{title}. {text}"));
            return;
        }
        Verdict::Match { reading, name } => (
            format!("Match with {name}"),
            if reading.accepted {
                "Recognized"
            } else {
                "No match"
            },
            *reading,
        ),
        Verdict::Live(reading) => (
            "Liveness".to_owned(),
            if reading.accepted {
                "Live face"
            } else {
                "Not a live face"
            },
            *reading,
        ),
    };
    // The design of this drawing is 692 x 189. The figure follows the height of the tile and leaves half
    // of its width to the relief.
    let k = (inner.height() / 189.0).min(inner.width() / 346.0);
    let pixel = 1.0 / ui.ctx().pixels_per_point();
    score.horizon.round(12.5 * k);
    let mesh = score.horizon.draw(inner.width(), inner.height(), pixel);
    score.relief.set(mesh, inner.min, TextureId::default());
    score.relief.paint(&ui.painter_at(inner));

    let at = |x: f32, y: f32| inner.min + vec2(x, y) * k;
    if let Some(figure) = score.horizon.figure() {
        let font = |size: f32| egui::FontId::new(size * k, unit.medium(1.0).family);
        let base = at(26.0, 116.0);
        let digits = controls::on_baseline(ui, base, &figure.to_string(), font(112.0), theme::BLUE);
        let after = pos2(digits.max.x + 5.0 * k, base.y);
        controls::on_baseline(ui, after, "%", font(47.0), theme::BLUE.gamma_multiply(0.8));
    }
    controls::on_baseline(ui, at(31.0, 160.0), word, unit.medium(24.0), theme::INK);
    ui.painter().text(
        tile.right_top() + vec2(-unit.px(26.0), unit.px(30.0)),
        Align2::RIGHT_CENTER,
        &label,
        unit.medium(24.0),
        theme::SCORE_LABEL,
    );
    let exact = format!(
        "{word}. {label}: {:.4}, needed {:.4}",
        reading.score, reading.threshold
    );
    score_name(ui, inner, exact.clone()).on_hover_text(exact);
}

/// What the score tile says to assistive tools.
fn score_name(ui: &Ui, inner: Rect, text: String) -> egui::Response {
    let response = ui.interact(inner, ui.id().with("score"), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &text));
    response
}

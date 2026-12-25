//! One page of the interface without a window (GitHub #920): what it says, what a click asks for,
//! and a picture for the eye.
//!
//! With `SOOS_PAGE_PICTURES=<folder>`, [`Bench::picture`] writes what was drawn as a PNG file.

#![allow(
    dead_code,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Shared test helper: each suite uses the parts it needs"
)]

#[path = "../readme_capture/png_io.rs"]
mod png_io;
#[path = "../readme_capture/raster.rs"]
mod raster;

use std::time::Duration;

use eframe::egui::epaint::{ClippedShape, Shape};
use eframe::egui::{self, pos2, Event, PointerButton, Pos2, Rect, Vec2, ViewportId, ViewportInfo};
use soos_gui::interface::controls;
use soos_gui::interface::grid::Grid;
use soos_gui::interface::shell::{self, Page, Shared, Veil};
use soos_gui::interface::stage::Stage;
use soos_gui::motion::{self, MotionPrefs};
use soos_gui::reveal::RevealDriver;
use soos_gui::theme;

/// The window of the approved pictures, which are 2559 x 1449 pixels at two pixels per point.
pub const DESIGN: [f32; 2] = [2559.0 / 2.0, 1449.0 / 2.0];

/// Draws one page the way the window does.
pub struct Bench {
    pub ctx: egui::Context,
    stage: Stage,
    size: Vec2,
    /// Pixels per point.
    pub scale: f32,
    time: f64,
    events: Vec<Event>,
    shapes: Vec<ClippedShape>,
    rasterizer: raster::Rasterizer,
    /// When egui wants the next frame.
    pub repaint: Duration,
    /// The start-up, for a bench that plays it.
    pub start: Option<RevealDriver>,
}

impl Bench {
    /// A window of `size` points, still when `prefs` asks for it.
    pub fn new(size: [f32; 2], prefs: MotionPrefs) -> Self {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        motion::install_prefs(&ctx, prefs);
        Self {
            ctx,
            stage: Stage::default(),
            size: size.into(),
            scale: 2.0,
            time: 0.0,
            events: Vec::new(),
            shapes: Vec::new(),
            rasterizer: raster::Rasterizer::default(),
            repaint: Duration::MAX,
            start: None,
        }
    }

    /// Draws one frame, a sixtieth of a second after the last one.
    pub fn show<R>(&mut self, mut add: impl FnMut(&mut Page<'_>) -> R) -> R {
        self.time += 1.0 / 60.0;
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            max_texture_side: Some(raster::MAX_SIDE),
            time: Some(self.time),
            predicted_dt: 1.0 / 60.0,
            focused: true,
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        input.viewports.insert(
            ViewportId::ROOT,
            ViewportInfo {
                native_pixels_per_point: Some(self.scale),
                ..Default::default()
            },
        );
        let (stage, start) = (&mut self.stage, &mut self.start);
        let mut answer = None;
        let output = self.ctx.run_ui(input, |ui| {
            let prefs = motion::prefs(ui.ctx());
            let opening = start.as_mut().and_then(|start| {
                start.begin_frame(ui.ctx(), prefs, false);
                start.at()
            });
            controls::note_input(ui.ctx());
            egui::CentralPanel::no_frame().show(ui, |ui| {
                let grid = Grid::new(ui.max_rect(), 0.0);
                let glass = stage.paint(ui, opening);
                let places = Page::places(ui);
                let shared = Shared::own(Veil::FULL);
                let mut page = Page::new(ui, grid, glass, Veil::FULL, shared, places);
                page.opening = opening;
                answer = Some(add(&mut page));
            });
            shell::dialogs_done(ui.ctx());
            if let Some(start) = start {
                start.paint(ui.ctx());
            }
        });
        self.rasterizer.apply(&output.textures_delta);
        self.repaint = output
            .viewport_output
            .get(&ViewportId::ROOT)
            .map_or(Duration::MAX, |v| v.repaint_delay);
        self.shapes = output.shapes;
        answer.expect("the page was drawn")
    }

    /// What was painted in the last frame.
    pub fn shapes(&self) -> &[ClippedShape] {
        &self.shapes
    }

    /// Every text of the last frame, with its place.
    pub fn words(&self) -> Vec<(String, Rect)> {
        fn collect(shape: &Shape, out: &mut Vec<(String, Rect)>) {
            match shape {
                Shape::Text(text) => {
                    out.push((text.galley.text().to_owned(), text.visual_bounding_rect()));
                }
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        for clipped in &self.shapes {
            collect(&clipped.shape, &mut out);
        }
        out
    }

    /// Whether the last frame says exactly `text` somewhere.
    pub fn says(&self, text: &str) -> bool {
        self.words().iter().any(|(said, _)| said == text)
    }

    /// Every text of the last frame, one per line, for a failed assertion.
    pub fn said(&self) -> String {
        let lines: Vec<String> = self.words().into_iter().map(|(text, _)| text).collect();
        lines.join("\n")
    }

    /// The place of `text` in the last frame.
    pub fn place(&self, text: &str) -> Rect {
        self.words()
            .into_iter()
            .find_map(|(said, place)| (said == text).then_some(place))
            .unwrap_or_else(|| panic!("nothing says {text:?}:\n{}", self.said()))
    }

    /// Clicks on `text` and returns what the page asked for.
    pub fn click<R>(
        &mut self,
        text: &str,
        add: impl FnMut(&mut Page<'_>) -> Option<R>,
    ) -> Option<R> {
        let at = self.place(text).center();
        self.click_at(at, add)
    }

    /// Clicks at `at` and returns what the page asked for.
    pub fn click_at<R>(
        &mut self,
        at: Pos2,
        mut add: impl FnMut(&mut Page<'_>) -> Option<R>,
    ) -> Option<R> {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut asked = None;
        for event in [Event::PointerMoved(at), button(true), button(false)] {
            self.events.push(event);
            asked = self.show(&mut add).or(asked);
        }
        self.events.push(Event::PointerMoved(pos2(-1.0, -1.0)));
        asked
    }

    /// Presses and releases `key`.
    pub fn key<R>(
        &mut self,
        key: egui::Key,
        mut add: impl FnMut(&mut Page<'_>) -> Option<R>,
    ) -> Option<R> {
        let mut asked = None;
        for pressed in [true, false] {
            self.events.push(Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
            asked = self.show(&mut add).or(asked);
        }
        asked
    }

    /// Writes the last frame as `<SOOS_PAGE_PICTURES>/<name>.png`, when that folder is given.
    pub fn picture(&self, name: &str) {
        let Some(folder) = std::env::var_os("SOOS_PAGE_PICTURES") else {
            return;
        };
        let path = std::path::Path::new(&folder).join(format!("{name}.png"));
        std::fs::write(path, png_io::encode_png(&self.image())).expect("the picture is written");
    }

    /// The pixels of the last frame.
    pub fn image(&self) -> raster::RgbaImage {
        let primitives = self.ctx.tessellate(self.shapes.clone(), self.scale);
        let size = (self.size * self.scale).round();
        self.rasterizer.render(
            &primitives,
            self.scale,
            [size.x as u32, size.y as u32],
            self.ctx.global_style().visuals.panel_fill,
        )
    }
}

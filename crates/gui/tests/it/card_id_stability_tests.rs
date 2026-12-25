//! The ids of the controls stay stable whatever is drawn before them.
//!
//! A notice, a layer over the picture or a second pass of egui in the same frame changes how many
//! widgets come before a tile. When the ids of the widgets inside a tile came from a counter, they
//! shifted with it: debug builds logged "Widget rect changed id between passes" and egui lost what
//! it keeps for each widget (hover, scroll, keyboard) for that frame. The id of a control depends on
//! its page, its name and its row only.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Contractual integration tests use assertions"
)]

use eframe::egui::{pos2, vec2, Id, Rect, Ui};
use soos_gui::interface::controls::{self, Kind};
use soos_gui::interface::grid::Unit;
use soos_gui::interface::shell;
use soos_gui::motion::MotionPrefs;

use crate::common::page_bench::{Bench, DESIGN};

/// Draws `extra_before` throwaway widgets, then what `add` draws on a tile.
fn on_a_tile<R>(extra_before: usize, mut add: impl FnMut(&mut Ui, Unit, Rect) -> R) -> (Bench, R) {
    let mut bench = Bench::new(DESIGN, MotionPrefs::REDUCED);
    let tile = Rect::from_min_size(pos2(10.0, 200.0), vec2(300.0, 400.0));
    let answer = bench.show(|page| {
        for i in 0..extra_before {
            page.over(|ui, _| ui.label(format!("before {i}")));
        }
        page.tile(tile, |ui, unit| add(ui, unit, tile))
    });
    (bench, answer)
}

#[test]
fn test_control_ids_ignore_preceding_widgets() {
    let ids = |extra_before| {
        on_a_tile(extra_before, |ui, unit, tile| {
            let row = |line: f32| {
                Rect::from_min_size(tile.min + vec2(0.0, 40.0 * line), vec2(200.0, 30.0))
            };
            let mut name = String::new();
            let icon = &soos_gui::interface::icons::CLOSE;
            let ink = soos_gui::theme::INK;
            [
                controls::button(ui, unit, row(0.0), Kind::Plain, "inside", true, 0).id,
                controls::switch(ui, unit, row(1.0), Some(true), true, "inside").id,
                controls::chip(ui, unit, row(2.0), "inside", true).id,
                controls::icon_button(ui, unit, row(3.0), icon, ink, "inside").id,
                controls::field(ui, unit, row(4.0), &mut name, "", true, "inside").id,
            ]
        })
        .1
    };
    let alone = ids(0);
    for (index, id) in alone.iter().enumerate() {
        assert_ne!(*id, Id::NULL);
        assert!(!alone.iter().skip(index + 1).any(|other| other == id));
    }
    assert_eq!(alone, ids(2));
    assert_eq!(alone, ids(7));
}

#[test]
fn test_dialog_button_ids_ignore_preceding_widgets() {
    // The first button of a dialog takes the keyboard when the dialog opens: that tells its id.
    let first = |extra_before| {
        let (bench, ()) = on_a_tile(extra_before, |ui, unit, _| {
            let ctx = ui.ctx().clone();
            let _ = shell::dialog(&ctx, unit, "Delete?", shell::DIALOG_W, |ui, opens| {
                let buttons = [
                    (Kind::Plain, "Cancel", true),
                    (Kind::Danger, "Delete", true),
                ];
                shell::dialog_buttons(ui, unit, &buttons, opens.then_some(0));
            });
        });
        bench.ctx.memory(|m| m.focused())
    };
    assert!(first(0).is_some());
    assert_eq!(first(0), first(3));
}

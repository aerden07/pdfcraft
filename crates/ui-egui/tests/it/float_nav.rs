//! The floating navigation bar over the page area: its shape when turned, its view buttons acting on the document,
//! folding it away and View ▸ Floating navigation bar.

use egui::{Rect, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use pdfcraft_ui_egui::PdfCraftApp;
use pdfcraft_ui_egui::float_nav::area_id;

/// The app with a three-page document open.
fn harness() -> Harness<'static, PdfCraftApp> {
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(|cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::control::new_app();
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        app.open_bytes(&egui::Context::default(), "pages.pdf", None, crate::support::fixtures::pdf_pages(3)).unwrap();
        app
    });
    crate::support::settle(&mut h);
    h.run_steps(5);
    h
}

/// The bar's size in its own layer, as egui laid it out last.
fn bar(h: &Harness<'static, PdfCraftApp>) -> Vec2 {
    let id = area_id(&h.state().float_nav, h.state().views[0].view_key());
    h.ctx.memory(|m| m.area_rect(id)).unwrap_or(Rect::NOTHING).size()
}

/// Turned to a column the bar is narrow and tall, not the row's width grown tall too (a large empty panel); turned
/// back it is a short row again.
#[test]
fn the_bar_keeps_its_shape_when_turned() {
    let mut h = harness();
    let row = bar(&h);
    assert!(row.x > 2.0 * row.y, "a row is wider than tall: {row:?}");
    h.state_mut().float_nav.vertical = true;
    h.run_steps(4);
    let column = bar(&h);
    assert!(column.y > 2.0 * column.x, "a column is taller than wide: {column:?}");
    assert!(column.x < row.x / 3.0, "and as narrow as one button, not the row: {column:?} after {row:?}");
    h.state_mut().float_nav.vertical = false;
    h.run_steps(4);
    let again = bar(&h);
    assert!(again.y < column.y / 3.0, "a row again: {again:?}");
}

/// The bar's buttons are the view commands: both rotations turn the view, the other way from each other.
#[test]
fn the_bar_rotates_both_ways() {
    let mut h = harness();
    let before = h.state().views[0].view.rotation;
    h.get_by_label("Rotate view counterclockwise").click();
    h.run_steps(3);
    let turned = h.state().views[0].view.rotation;
    assert_ne!(turned, before, "counter-clockwise turns the view");
    // The rail has a clockwise button too: either does.
    h.get_all_by_label("Rotate view clockwise").next().expect("a clockwise button").click();
    h.run_steps(3);
    assert_eq!(h.state().views[0].view.rotation, before, "clockwise turns it back");
}

/// Hide folds the bar to one button that brings it back; View ▸ Floating navigation bar takes it away altogether and
/// brings back the whole bar.
#[test]
fn the_bar_folds_and_turns_off() {
    let mut h = harness();
    h.get_by_label("Hide floating bar").click();
    h.run_steps(3);
    assert!(h.query_by_label("Rotate view counterclockwise").is_none(), "folded: the buttons are gone");
    h.get_by_label("Show floating bar").click();
    h.run_steps(3);
    assert!(h.query_by_label("Rotate view counterclockwise").is_some(), "unfolded");
    h.state_mut().float_nav.collapsed = true;
    h.state_mut().execute(&egui::Context::default(), "view.float_nav");
    h.run_steps(3);
    assert!(!h.state().float_nav.enabled);
    assert!(h.query_by_label("Show floating bar").is_none(), "off: not even the folded button");
    h.state_mut().execute(&egui::Context::default(), "view.float_nav");
    h.run_steps(3);
    assert!(h.query_by_label("Rotate view counterclockwise").is_some(), "on again: the whole bar, not the folded button");
}

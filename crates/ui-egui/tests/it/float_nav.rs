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
        // Off by default: these tests are about the bar.
        app.float_nav.enabled = true;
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

/// Chooses View ▸ Show/Hide ▸ Floating navigation bar.
fn view_menu_toggle(h: &mut Harness<'static, PdfCraftApp>) {
    use egui::accesskit::Role;
    crate::support::open_menu(h, "View");
    // The submenu opens under the pointer.
    let row = h.get_by(|n| n.label().as_deref() == Some("Show/Hide") && n.role() == Role::MenuItem).rect();
    h.hover_at(row.center());
    h.run_steps(4);
    h.get_by(|n| {
        n.label().as_deref() == Some("Floating navigation bar") && matches!(n.role(), Role::MenuItem | Role::MenuItemCheckBox | Role::MenuItemRadio)
    })
    .click();
    h.run_steps(4);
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
    view_menu_toggle(&mut h);
    assert!(!h.state().float_nav.enabled);
    assert!(h.query_by_label("Show floating bar").is_none(), "off: not even the folded button");
    view_menu_toggle(&mut h);
    assert!(h.query_by_label("Rotate view counterclockwise").is_some(), "on again: the whole bar, not the folded button");
}

/// Drags the pointer from `from` by `by` with the primary button, in steps, as a hand would.
fn drag(h: &mut Harness<'static, PdfCraftApp>, from: egui::Pos2, by: Vec2) {
    use egui::{Event, Modifiers, PointerButton};
    h.event(Event::PointerMoved(from));
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(1);
    for k in 1..=10 {
        h.event(Event::PointerMoved(from + by * (k as f32 / 10.0)));
        h.run_steps(1);
    }
    h.event(Event::PointerButton { pos: from + by, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
}

/// The first page's rect on screen.
fn first_page(h: &Harness<'static, PdfCraftApp>) -> Rect {
    h.state().views[0].visible_page_rects().first().map_or(Rect::NOTHING, |(_, r)| *r)
}

/// Zoomed out until the page is smaller than the window, the Hand still moves it; however far it is dragged, some of
/// it stays in sight; a fit puts it back.
#[test]
fn a_page_smaller_than_the_window_still_pans() {
    let mut h = harness();
    h.state_mut().set_option(&egui::Context::default(), "zoom", "30").unwrap();
    h.run_steps(6);
    h.state_mut().quick_tool = pdfcraft_ui_egui::QuickTool::Hand;
    h.state_mut().float_nav.enabled = false;
    h.run_steps(2);
    let before = first_page(&h);
    let area = h.state().views[0].viewport_rect();
    assert!(before.width() < area.width() / 2.0, "the page fits with room to spare: {before:?} in {area:?}");
    drag(&mut h, before.center(), egui::vec2(-200.0, 60.0));
    let after = first_page(&h);
    let moved = after.center() - before.center();
    assert!(moved.x < -150.0, "the page followed the hand left: {moved:?}");
    drag(&mut h, after.center(), egui::vec2(-5000.0, 0.0));
    let far = first_page(&h);
    assert!(far.right() > area.left() + 20.0, "some of the page stays in sight: {far:?} in {area:?}");
    h.state_mut().execute(&egui::Context::default(), "view.zoom.fit_width");
    h.run_steps(6);
    assert_eq!(h.state().views[0].pan, Vec2::ZERO, "a fit puts it back");
}

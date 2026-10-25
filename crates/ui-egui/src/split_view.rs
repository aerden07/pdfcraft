//! Two tabs in one window, and one tab in a window of its own.
//!
//! **Split view** shows two open documents side by side, each a page view of its own with its
//! own zoom, page and scroll (unlike Compare's side by side, which moves both halves together).
//! A press in a half makes its tab the active one, so the rail, the floating bar, the keyboard
//! and the menus act on the half last pointed at. The divider between them can be dragged. It
//! shows while either of its two tabs is the active one; another tab shows alone, and coming back
//! to either tab shows the pair again. It ends from a half's ×, the tab menu or View ▸ Split view,
//! or when either tab closes.
//!
//! **Move to New Window** reopens a saved document in a second PdfCraft window
//! (`pdfcraft --new-window`) at the page and zoom it showed, then closes its tab here. A tab
//! dragged down out of the tab strip and released does the same. A document with unsaved work
//! stays where it is: the new window reads the file from disk.

#[cfg(test)]
use egui::Vec2;
use egui::{Rect, Sense, Stroke, pos2, vec2};
use pdfcraft_engine::DocId;

use crate::PdfCraftApp;
use crate::theme::Tokens;

/// The narrowest a half may be dragged, in points.
const MIN_HALF: f32 = 160.0;
/// Height of a half's caption (its document's name and ×).
const CAPTION: f32 = 24.0;
/// Width of the draggable divider.
const DIVIDER: f32 = 6.0;
/// How far below the tab strip a dragged tab must be let go to move to a new window.
pub(crate) const TEAR_OFF: f32 = 60.0;

/// The two tabs of a split view, by document, and the share of the width the left one has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Split {
    pub left: DocId,
    pub right: DocId,
    pub ratio: f32,
}

impl Split {
    /// The left half's width in a window `width` wide: the ratio, kept so neither half is
    /// narrower than [`MIN_HALF`] when the window allows, and finite whatever it is given.
    fn left_width(&self, width: f32) -> f32 {
        let width = if width.is_finite() { width.max(0.0) } else { 0.0 };
        let usable = (width - DIVIDER).max(0.0);
        let ratio = if self.ratio.is_finite() { self.ratio.clamp(0.0, 1.0) } else { 0.5 };
        let (lo, hi) = (MIN_HALF.min(usable / 2.0), (usable - MIN_HALF).max(usable / 2.0));
        (usable * ratio).clamp(lo, hi)
    }
}

/// The split's halves as view indexes (left, right), when tab `index` is one of them and both are
/// open; `None` shows `index` on its own.
pub(crate) fn pair(app: &PdfCraftApp, index: usize) -> Option<(usize, usize)> {
    let split = app.split?;
    let id = app.views.get(index)?.id;
    if id != split.left && id != split.right {
        return None;
    }
    let left = app.views.iter().position(|v| v.id == split.left)?;
    let right = app.views.iter().position(|v| v.id == split.right)?;
    (left != right).then_some((left, right))
}

/// The document area for tab `index`: Compare's side by side, the split view, or the tab alone.
pub(crate) fn show(app: &mut PdfCraftApp, index: usize, ui: &mut egui::Ui) {
    if let Some((old, new)) = crate::compare_ui::side_by_side(app, index) {
        crate::compare_ui::compare_area(app, old, new, ui);
    } else if let Some((left, right)) = pair(app, index) {
        split_area(app, left, right, ui);
    } else {
        crate::canvas::document_area(app, index, ui);
    }
}

/// The other tab shown beside the active one this frame (Compare's or the split's), which keeps
/// rendering while it is not the active tab.
pub(crate) fn partner(app: &PdfCraftApp) -> Option<usize> {
    let active = app.active?;
    if let Some((old, new)) = crate::compare_ui::side_by_side(app, active) {
        return Some(if old == active { new } else { old });
    }
    pair(app, active).map(|(left, right)| if left == active { right } else { left })
}

impl PdfCraftApp {
    /// Show the active tab and tab `other` side by side, the active one on the left. Nothing
    /// happens without an active tab, or when `other` is it or isn't open.
    pub(crate) fn split_with(&mut self, other: usize) {
        let Some((active, left)) = self.active_ids() else { return };
        let Some(right) = self.views.get(other).map(|v| v.id) else { return };
        if other == active {
            return;
        }
        self.split = Some(Split { left, right, ratio: 0.5 });
    }

    /// Split the active tab with the next one (or the one before it, for the last tab).
    pub(crate) fn split_with_neighbour(&mut self) {
        let Some(active) = self.active else { return };
        let n = self.views.len();
        if n < 2 {
            return;
        }
        let other = if active + 1 < n { active + 1 } else { active.saturating_sub(1) };
        self.split_with(other);
    }

    pub(crate) fn close_split(&mut self) {
        self.split = None;
    }

    /// Whether the active tab is shown in a split view right now.
    pub(crate) fn split_showing(&self) -> bool {
        self.active.is_some_and(|i| pair(self, i).is_some())
    }

    /// Reopen tab `index`'s document in a window of its own and close it here (desktop only).
    pub(crate) fn move_to_new_window(&mut self, index: usize) {
        let Some(view) = self.views.get(index) else { return };
        let Some(doc) = self.session.get(view.id) else { return };
        let path = doc.path.clone();
        let (page, zoom) = (view.current, (view.fit == crate::canvas::Fit::None).then_some(view.zoom));
        let Some(path) = path.filter(|_| !self.has_unsaved_work(index)) else {
            self.notify_tr("Save the document before moving it to a new window.");
            return;
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let spawned = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).args(new_window_args(&path, page, zoom)).spawn());
            match spawned {
                Ok(_) => self.close_tab(index),
                Err(e) => self.notify_fmt("Couldn't open a new window: {error}", &[("error", &e.to_string())]),
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = (path, page, zoom);
    }
}

/// The arguments that reopen `path` in a new window at 0-based `page` and, when the view had a
/// zoom of its own rather than a fit, at `zoom`. The path goes last. It is absolute (the session
/// keeps paths so), so it never starts with `--` and can't be taken for an option.
pub(crate) fn new_window_args(path: &str, page: usize, zoom: Option<f32>) -> Vec<String> {
    let mut args = vec!["--new-window".to_string(), "--page".to_string(), page.saturating_add(1).to_string()];
    if let Some(zoom) = zoom.filter(|z| z.is_finite() && *z > 0.0) {
        args.push("--zoom".to_string());
        // A percentage to a hundredth, as `DocView::parse_zoom_percent` reads it back.
        args.push(format!("{}", (f64::from(zoom) * 10_000.0).round() / 100.0));
    }
    args.push(path.to_string());
    args
}

/// The split view: a caption and a page view per half, and the divider between them.
fn split_area(app: &mut PdfCraftApp, left: usize, right: usize, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    let rect = ui.available_rect_before_wrap();
    let Some(mut split) = app.split else { return };
    let left_w = split.left_width(rect.width());
    let halves =
        [Rect::from_min_size(rect.min, vec2(left_w, rect.height())), Rect::from_min_max(pos2(rect.min.x + left_w + DIVIDER, rect.min.y), rect.max)];
    // A press in a half makes its tab the active one before either is drawn, so the press acts on
    // that page as if it had been the only one shown.
    let pressed = ui.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None });
    let ids = [app.views[left].id, app.views[right].id];
    if let Some(p) = pressed
        && let Some(k) = halves.iter().position(|h| h.contains(p))
        && ui.ctx().layer_id_at(p) == Some(ui.layer_id())
    {
        app.active = app.views.iter().position(|v| v.id == ids[k]);
    }
    // The divider: drag to share the width out differently, double-click for halves again.
    let divider = Rect::from_min_size(pos2(rect.min.x + left_w, rect.min.y), vec2(DIVIDER, rect.height()));
    let resp = ui.interact(divider, ui.id().with("split-divider"), Sense::click_and_drag());
    let usable = (rect.width() - DIVIDER).max(1.0);
    if resp.dragged() {
        let ratio = (left_w + resp.drag_delta().x) / usable;
        if ratio.is_finite() {
            split.ratio = ratio.clamp(0.0, 1.0);
        }
    }
    if resp.double_clicked() {
        split.ratio = 0.5;
    }
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    ui.painter().rect_filled(divider, 0.0, if resp.hovered() || resp.dragged() { t.accent } else { t.border });
    app.split = Some(split);

    let active_id = app.active_ids().map(|(_, id)| id);
    let mut close = false;
    for (k, half) in halves.into_iter().enumerate() {
        // Drawing a half can close a tab (its snapshot bar's Close, #3915): find each again by id.
        let Some(index) = app.views.iter().position(|v| v.id == ids[k]) else { return };
        let caption = Rect::from_min_size(half.min, vec2(half.width(), CAPTION));
        let focused = active_id == Some(ids[k]);
        ui.painter().rect_filled(caption, 0.0, t.panel);
        if focused {
            ui.painter().hline(caption.x_range(), caption.bottom() - 1.0, Stroke::new(2.0, t.accent));
        }
        let name = crate::canvas::tab_label(app, index).unwrap_or_default();
        let close_rect = Rect::from_center_size(pos2(caption.right() - CAPTION / 2.0, caption.center().y), vec2(CAPTION - 4.0, CAPTION - 4.0));
        crate::widgets::paint_left(
            ui,
            pos2(caption.min.x + 10.0, caption.center().y),
            &name,
            egui::FontId::proportional(12.0),
            if focused { t.text } else { t.text_muted },
            (caption.width() - 20.0 - CAPTION).max(0.0),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(close_rect).id_salt(("split-close", k)));
        if crate::icons::button(&mut child, "x", CAPTION - 4.0, false, tl!("Close Split View")).clicked() {
            close = true;
        }
        let body = Rect::from_min_max(pos2(half.min.x, half.min.y + CAPTION), half.max);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt(("split-half", k)));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        crate::canvas::document_area(app, index, &mut child);
    }
    if close {
        app.close_split();
    }
    ui.allocate_rect(rect, Sense::hover());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Halves share the width by the ratio, never narrower than the minimum while the window
    /// has room for two, and nonsense ratios or widths still give a usable split.
    #[test]
    fn the_divider_stays_where_both_halves_fit() {
        let s = |ratio| Split { left: DocId(1), right: DocId(2), ratio };
        assert_eq!(s(0.5).left_width(1006.0), 500.0);
        assert_eq!(s(0.0).left_width(1006.0), MIN_HALF);
        assert_eq!(s(1.0).left_width(1006.0), 1000.0 - MIN_HALF);
        // Too narrow for two minimum halves: equal halves.
        assert_eq!(s(0.1).left_width(206.0), 100.0);
        for ratio in [f32::NAN, f32::INFINITY, -3.0] {
            let w = s(ratio).left_width(1006.0);
            assert!(w.is_finite() && (MIN_HALF..=1000.0 - MIN_HALF).contains(&w), "{ratio} → {w}");
        }
        for width in [f32::NAN, f32::NEG_INFINITY, -10.0, 0.0] {
            assert_eq!(s(0.5).left_width(width), 0.0, "{width}");
        }
    }

    /// The new window opens at the same page (1-based on the command line) and zoom, with the
    /// file last; a fit mode passes no zoom.
    #[test]
    fn a_moved_tab_opens_at_its_page_and_zoom() {
        assert_eq!(new_window_args("/d/a.pdf", 0, None), ["--new-window", "--page", "1", "/d/a.pdf"]);
        assert_eq!(new_window_args("/d/a.pdf", 4, Some(0.6425)), ["--new-window", "--page", "5", "--zoom", "64.25", "/d/a.pdf"]);
        assert_eq!(new_window_args("/a.pdf", 0, Some(f32::NAN)), ["--new-window", "--page", "1", "/a.pdf"]);
        assert_eq!(new_window_args("/a.pdf", 0, Some(-1.0)), ["--new-window", "--page", "1", "/a.pdf"]);
        assert_eq!(new_window_args("/a.pdf", usize::MAX, None)[2], usize::MAX.to_string());
        let zoom = new_window_args("/a.pdf", 0, Some(1.5)).get(4).cloned().unwrap_or_default();
        assert_eq!(crate::canvas::DocView::parse_zoom_percent(&zoom), Some(1.5));
    }

    // ---- End to end: the real shell, driven through egui_kittest. ----

    use egui::{Event, Modifiers, PointerButton, Pos2};
    use egui_kittest::kittest::Queryable;

    type Harness = egui_kittest::Harness<'static, PdfCraftApp>;

    /// The shell with `docs` blank three-page A4 documents open, the first one active.
    fn shell(docs: usize, paths: bool) -> Harness {
        egui_kittest::Harness::builder().with_size(vec2(1400.0, 900.0)).build_eframe(move |_cc| {
            let mut app = PdfCraftApp::new();
            for n in 0..docs {
                let bytes = app.session.create_blank(595.0, 842.0, 3).map(|b| b.to_vec()).unwrap_or_default();
                let path = paths.then(|| format!("/tmp/pdfcraft-split-test-{n}.pdf"));
                app.open_bytes(&format!("doc{n}.pdf"), path, bytes).unwrap();
            }
            app.active = Some(0);
            app
        })
    }

    /// Run until `ready` holds (pages render on worker threads), or give up after a few seconds.
    fn run_until(h: &mut Harness, ready: impl Fn(&PdfCraftApp) -> bool) -> bool {
        for _ in 0..600 {
            h.run_steps(2);
            if ready(h.state()) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        false
    }

    fn drag(h: &mut Harness, button: PointerButton, from: Pos2, to: Pos2) {
        h.event(Event::PointerMoved(from));
        h.event(Event::PointerButton { pos: from, button, pressed: true, modifiers: Modifiers::NONE });
        h.run_steps(1);
        for k in 1..=10 {
            h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 10.0)));
            h.run_steps(1);
        }
        h.event(Event::PointerButton { pos: to, button, pressed: false, modifiers: Modifiers::NONE });
        h.run_steps(2);
    }

    fn click(h: &mut Harness, at: Pos2) {
        h.event(Event::PointerMoved(at));
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        h.run_steps(1);
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        h.run_steps(2);
    }

    /// Split view draws both tabs, each with its own pages, left and right of each other; a
    /// click in a half makes its tab the active one; a half's × ends the split.
    #[test]
    fn split_view_shows_two_tabs_and_follows_the_pointer() {
        let mut h = shell(2, false);
        h.state_mut().split_with(1);
        assert!(h.state().split_showing());
        let both = |app: &PdfCraftApp| app.views[0].page_screen_rect(0).is_some() && app.views[1].page_screen_rect(0).is_some();
        assert!(run_until(&mut h, both), "both halves draw their first page");
        let (left, right) = (h.state().views[0].page_screen_rect(0).unwrap(), h.state().views[1].page_screen_rect(0).unwrap());
        assert!(left.max.x <= right.min.x, "left {left:?}, right {right:?}");
        // Each half has its own floating bar, inside that half.
        h.run_steps(3);
        let bars: Vec<Rect> = (0..2)
            .map(|k| {
                let id = crate::float_nav::area_id(&h.state().float_nav, h.state().views[k].id);
                h.ctx.memory(|m| m.area_rect(id)).unwrap_or(Rect::NOTHING)
            })
            .collect();
        assert!(bars[0].max.x <= right.min.x && bars[1].min.x >= left.max.x, "bars {bars:?}");
        // Each half has its own zoom.
        h.state_mut().views[1].set_zoom(0.5);
        h.run_steps(4);
        assert_ne!(h.state().views[0].zoom, h.state().views[1].zoom);
        click(&mut h, right.center());
        assert_eq!(h.state().active, Some(1), "a click in the right half makes its tab active");
        click(&mut h, left.center());
        assert_eq!(h.state().active, Some(0));
        h.get_all_by_label("Close Split View").next().expect("a half's ×").click();
        h.run_steps(3);
        assert_eq!(h.state().split, None);
        // The split ends when one of its tabs closes, too.
        h.state_mut().split_with(1);
        h.state_mut().close_tab(1);
        h.run_steps(2);
        assert!(!h.state().split_showing());
    }

    /// The tab menu and View menu start a split with the active tab.
    #[test]
    fn the_tab_menu_starts_and_ends_a_split() {
        let mut h = shell(3, false);
        h.run_steps(4);
        let third = h.state().views[2].id;
        h.state_mut().tab_action(crate::tab_context::Action::SplitWith(third));
        assert_eq!(h.state().split.map(|s| (s.left, s.right)), Some((h.state().views[0].id, third)));
        h.state_mut().tab_action(crate::tab_context::Action::CloseSplit);
        assert_eq!(h.state().split, None);
        // On the active tab itself: the next one; on the last tab, the one before it.
        h.state_mut().active = Some(2);
        h.state_mut().tab_action(crate::tab_context::Action::SplitWith(third));
        assert_eq!(h.state().split.map(|s| (s.left, s.right)), Some((h.state().views[2].id, h.state().views[1].id)));
    }

    /// A tab dragged down out of the strip and let go asks to move to a new window; with unsaved
    /// work it stays, and says why (no process is started in this test).
    #[test]
    fn a_tab_torn_off_the_strip_asks_for_a_new_window() {
        let mut h = shell(2, true);
        assert!(run_until(&mut h, |app| app.views[0].page_screen_rect(0).is_some()));
        // Unsaved work keeps it here.
        let id = h.state().views[0].id;
        h.state_mut().session.apply(id, pdfcraft_engine::Edit::InsertBlankPage { at: 0, width: 300.0, height: 400.0 }).unwrap();
        assert!(h.state().session.get(id).is_some_and(|d| d.dirty));
        let tab = h.get_by_label_contains("doc0.pdf").rect().center();
        drag(&mut h, PointerButton::Primary, tab, tab + vec2(0.0, 300.0));
        assert_eq!(h.state().views.len(), 2, "the tab stays");
        let toast = h.state().toast.as_ref().map(|(t, _)| t.clone()).unwrap_or_default();
        assert!(toast.contains("Save the document"), "{toast:?}");
        // A short drag down only moves the tab: no notice.
        h.state_mut().toast = None;
        drag(&mut h, PointerButton::Primary, tab, tab + vec2(0.0, 20.0));
        assert_eq!(h.state().toast, None);
    }

    /// The floating bar flipped to vertical is a narrow column, not the old width grown tall,
    /// and back to horizontal a short row again (#: the bar grew into a large panel).
    #[test]
    fn the_floating_bar_keeps_its_shape_when_turned() {
        let mut h = shell(1, false);
        assert!(run_until(&mut h, |app| app.views[0].page_screen_rect(0).is_some()));
        let rect = |h: &Harness| {
            let id = crate::float_nav::area_id(&h.state().float_nav, h.state().views[0].id);
            h.ctx.memory(|m| m.area_rect(id)).unwrap_or(Rect::NOTHING)
        };
        h.run_steps(4);
        let row = rect(&h);
        assert!(row.width() > 300.0 && row.height() < 60.0, "horizontal: {row:?}");
        h.state_mut().float_nav.vertical = true;
        h.run_steps(4);
        let column = rect(&h);
        assert!(column.width() < 60.0 && column.height() > 300.0, "vertical: {column:?}");
        h.state_mut().float_nav.vertical = false;
        h.run_steps(4);
        let again = rect(&h);
        assert!(again.height() < 60.0, "horizontal again: {again:?}");
    }

    /// The bar's counter-clockwise button turns the view the other way from the clockwise one.
    #[test]
    fn the_floating_bar_rotates_both_ways() {
        let mut h = shell(1, false);
        assert!(run_until(&mut h, |app| app.views[0].page_screen_rect(0).is_some()));
        h.get_by_label_contains("Rotate view counterclockwise").click();
        h.run_steps(3);
        assert_eq!(h.state().views[0].rotation, 270);
        h.get_all_by_label_contains("Rotate view clockwise").next().expect("clockwise").click();
        h.run_steps(3);
        assert_eq!(h.state().views[0].rotation, 0);
    }

    /// Zoomed out until the page is smaller than the window, the Hand still moves it, and it
    /// stays in reach however far it is dragged. A new zoom mode puts it back.
    #[test]
    fn a_page_smaller_than_the_window_still_pans() {
        let mut h = shell(1, false);
        h.state_mut().views[0].set_zoom(0.3);
        assert!(run_until(&mut h, |app| app.views[0].page_screen_rect(0).is_some()));
        h.run_steps(4);
        h.state_mut().quick_tool = crate::QuickTool::Hand;
        let before = h.state().views[0].page_screen_rect(0).unwrap();
        let viewport = h.state().views[0].viewport_rect();
        assert!(before.width() < viewport.width() && before.height() < viewport.height(), "the page fits: {before:?} in {viewport:?}");
        drag(&mut h, PointerButton::Primary, before.center(), before.center() + vec2(200.0, 120.0));
        h.run_steps(2);
        let after = h.state().views[0].page_screen_rect(0).unwrap();
        let moved = after.min - before.min;
        assert!((moved.x - 200.0).abs() < 2.0 && (moved.y - 120.0).abs() < 2.0, "moved {moved:?}");
        // Far past the window's edge: some of the page is still in it.
        drag(&mut h, PointerButton::Primary, after.center(), after.center() + vec2(5000.0, 5000.0));
        h.run_steps(2);
        let far = h.state().views[0].page_screen_rect(0).unwrap();
        assert!(far.intersect(viewport).width() >= 40.0 && far.intersect(viewport).height() >= 40.0, "{far:?} in {viewport:?}");
        // Fit page: back to the layout's own place.
        h.state_mut().views[0].set_fit(crate::canvas::Fit::Page);
        h.run_steps(4);
        assert_eq!(h.state().views[0].pan, Vec2::ZERO);
    }
}

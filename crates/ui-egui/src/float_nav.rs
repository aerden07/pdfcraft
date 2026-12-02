//! The floating navigation bar: zoom, fit, page stepping, page display and rotation in a small bar over the active
//! document's page area, for when the view rail is out of reach (Read mode, full screen, a wide window).
//!
//! Its view buttons are the rail's commands (`view.zoom.in`, `view.next_page`, …), so their names, shortcuts, enabled
//! and checked states and what they do are the catalog's, the same as the rail's and the menus'. What is the bar's
//! own: it can be dragged anywhere in the page area (double-click the grip to put it back at the bottom centre), drawn
//! small, medium or large, laid out in a row or a column, and folded to a single button. All of that is a
//! preference, saved with the layout. It is off until View ▸ Show/Hide ▸ Floating navigation bar (`view.float_nav`)
//! turns it on.

use craft::behavior::IconId;
use craft::theme::TypeRole;
use craft::ui::buttons::{Button, IconButton};
use craft::ui::contract::{Gap, Pad, Props as _, Show as _, ShowContainer as _};
use craft::ui::display::Text;
use craft::ui::layout_components::Stack;
use craft::ui::style::SurfaceKind;
use egui::emath::TSTransform;
use egui::{Pos2, Rect, Vec2, pos2, vec2};
use serde::{Deserialize, Deserializer, Serialize};

use crate::PdfCraftApp;

/// Gap kept between the bar and the edges of the page area.
const MARGIN: f32 = 8.0;
/// Distance of the default (bottom-centre) place from the bottom of the page area.
const BOTTOM_GAP: f32 = 16.0;

/// How large the bar is drawn: a scale of its layer, so every control, its hit area included, grows with it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl BarSize {
    /// The scale the bar's layer is drawn at.
    pub fn scale(self) -> f32 {
        match self {
            Self::Small => 0.85,
            Self::Medium => 1.0,
            Self::Large => 1.3,
        }
    }

    pub fn larger(self) -> Self {
        match self {
            Self::Small => Self::Medium,
            Self::Medium | Self::Large => Self::Large,
        }
    }

    pub fn smaller(self) -> Self {
        match self {
            Self::Large => Self::Medium,
            Self::Medium | Self::Small => Self::Small,
        }
    }
}

/// Reads a field leniently: a value of the wrong kind or an unknown name is the default, so one bad field of a
/// hand-edited `config.toml` costs that field, not the bar's other settings or the layout section around them.
fn lenient<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    Ok(T::deserialize(d).unwrap_or_default())
}

/// The bar's preferences (the layout section's `float_nav`). This fork shows it by default, at the bottom centre,
/// medium, a row.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FloatNav {
    /// View ▸ Show/Hide ▸ Floating navigation bar; off by default.
    #[serde(deserialize_with = "lenient")]
    pub enabled: bool,
    /// Folded to a single button.
    #[serde(deserialize_with = "lenient")]
    pub collapsed: bool,
    #[serde(deserialize_with = "lenient")]
    pub size: BarSize,
    #[serde(deserialize_with = "lenient")]
    pub vertical: bool,
    /// The bar's top-left corner from the page area's top-left once it has been dragged; `None` keeps it at the
    /// bottom centre.
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub offset: Option<[f32; 2]>,
}

impl Default for FloatNav {
    fn default() -> Self {
        Self { enabled: true, collapsed: false, size: BarSize::default(), vertical: false, offset: None }
    }
}

impl FloatNav {
    /// The settings as read, with an offset that is not a pair of finite numbers dropped (it would place the bar
    /// nowhere).
    pub fn sanitized(mut self) -> Self {
        self.offset = self.offset.filter(|[x, y]| x.is_finite() && y.is_finite());
        self
    }
}

/// Where a bar of `size` goes in `area`: at `offset` from the area's top-left, or at the bottom centre, then kept
/// inside the area with a margin. A bar larger than the area sticks to its top-left corner. Total: non-finite numbers
/// fall back to the default place or the area's corner.
pub fn place(area: Rect, size: Vec2, offset: Option<[f32; 2]>) -> Pos2 {
    let size = if size.x.is_finite() && size.y.is_finite() { size.max(Vec2::ZERO) } else { Vec2::ZERO };
    let wanted = match offset.filter(|[x, y]| x.is_finite() && y.is_finite()) {
        Some([x, y]) => area.min + vec2(x, y),
        None => pos2(area.center().x - size.x / 2.0, area.max.y - BOTTOM_GAP - size.y),
    };
    let lo = area.min + Vec2::splat(MARGIN);
    let hi = area.max - size - Vec2::splat(MARGIN);
    let clamp = |v: f32, lo: f32, hi: f32| if !v.is_finite() || hi < lo { lo } else { v.clamp(lo, hi) };
    let p = pos2(clamp(wanted.x, lo.x, hi.x), clamp(wanted.y, lo.y, hi.y));
    if p.x.is_finite() && p.y.is_finite() { p } else { area.min }
}

/// The bar's egui area for the view `view_key`. Each look (orientation, size, folded) is an area of its own: egui keeps
/// an area's size from pass to pass, so one area turned from a row to a column kept the row's width and grew to the
/// column's height too, a large empty panel, until something made it shrink.
pub fn area_id(nav: &FloatNav, view_key: u64) -> egui::Id {
    egui::Id::unique(("float-nav", nav.vertical, nav.size, nav.collapsed, view_key))
}

/// What a press on one of the bar's own controls asks for, applied once the bar is drawn. The view buttons are
/// commands and run through the catalog.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    ActualSize,
    Size(BarSize),
    ToggleVertical,
    Collapse(bool),
    MoveTo(Option<[f32; 2]>),
}

/// Draws the bar over `area`, the page area of tab `index`, when that tab is the active one (its commands act on the
/// active tab), and applies what it was asked to do.
pub fn show(app: &mut PdfCraftApp, index: usize, area: Rect, ui: &mut egui::Ui) {
    if !app.float_nav.enabled || !area.is_positive() || app.active != Some(index) {
        return;
    }
    // Once a pass: a second show of the same area in one pass is a clash the framework refuses.
    let pass = ui.ctx().cumulative_pass_nr();
    let drawn = egui::Id::unique("float-nav-drawn");
    if ui.ctx().data(|d| d.get_temp::<u64>(drawn)) == Some(pass) {
        return;
    }
    ui.ctx().data_mut(|d| d.insert_temp(drawn, pass));
    let Some(view) = app.views.get(index) else { return };
    if view.organize {
        return;
    }
    let Some(doc) = app.session.get(view.id) else { return };
    let pages = doc.info.pages.len();
    let (current, zoom, key) = (view.current(), view.view.zoom, view.view_key());
    let nav = app.float_nav;
    let scale = nav.size.scale();
    let id = area_id(&nav, key);
    // The bar's size from the last pass places it in this one (its first pass guesses).
    let size_id = id.with("size");
    let last = ui.ctx().data(|d| d.get_temp::<Vec2>(size_id)).unwrap_or(Vec2::splat(40.0));
    let at = place(area, last * scale, nav.offset);
    let mut actions: Vec<Action> = Vec::new();

    let shown = egui::Area::new(id).order(egui::Order::Middle).fixed_pos(at).show(ui.ctx(), |ui| {
        if nav.collapsed {
            Stack::new().label(tl!("Floating navigation bar")).surface(SurfaceKind::Floating).pad(Pad::Tight).show(ui, |ui, _| {
                if IconButton::new(IconId::new("adjustments")).label(tl!("Show floating bar")).show(ui).clicked() {
                    actions.push(Action::Collapse(false));
                }
            });
            return;
        }
        let bar = Bar { nav: &nav, current, pages, zoom, at: at - area.min, scale };
        if nav.vertical {
            Stack::new().label(tl!("Floating navigation bar")).surface(SurfaceKind::Floating).pad(Pad::Tight).gap(Gap::Tight).show(ui, |ui, _| {
                ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| bar_contents(ui, &bar, &mut actions));
            });
        } else {
            // A Stack carries the floating surface; the row is laid out inside it.
            Stack::new().label(tl!("Floating navigation bar")).surface(SurfaceKind::Floating).pad(Pad::Tight).gap(Gap::Tight).show(ui, |ui, _| {
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| bar_contents(ui, &bar, &mut actions));
            });
        }
    });
    // The bar is laid out at its place and, small or large, drawn scaled about that corner, its hit areas with it. The
    // medium bar has no transform at all, so its controls' bounds are the plain ones assistive technology reads.
    let transform = if (scale - 1.0).abs() < f32::EPSILON { TSTransform::IDENTITY } else { TSTransform::new(at.to_vec2() * (1.0 - scale), scale) };
    ui.ctx().set_transform_layer(shown.response.layer_id, transform);
    let size = shown.response.rect.size();
    if size.x > 0.0 && size.y > 0.0 && size.is_finite() {
        ui.ctx().data_mut(|d| d.insert_temp(size_id, size));
    }
    for action in actions {
        match action {
            Action::ActualSize => {
                app.execute(ui.ctx(), "view.zoom.actual_size");
            }
            Action::Size(size) => app.float_nav.size = size,
            Action::ToggleVertical => app.float_nav.vertical = !app.float_nav.vertical,
            Action::Collapse(collapsed) => app.float_nav.collapsed = collapsed,
            Action::MoveTo(offset) => app.float_nav.offset = offset,
        }
    }
}

/// What the bar shows this pass.
struct Bar<'a> {
    nav: &'a FloatNav,
    /// The active page, 0-based, and the page count.
    current: usize,
    pages: usize,
    zoom: f64,
    /// The bar's place from the page area's top-left, on the screen.
    at: Vec2,
    /// The scale the bar's layer is drawn at.
    scale: f32,
}

/// The bar's controls in reading order: the grip, zoom and fit, the pages, page display and rotation, the bar's own
/// size, orientation and Hide.
fn bar_contents(ui: &mut egui::Ui, bar: &Bar<'_>, actions: &mut Vec<Action>) {
    let Bar { nav, current, pages, zoom, at, scale } = *bar;
    // The grip: drag to move the bar; double-click puts it back at the bottom centre.
    let grip = IconButton::new(IconId::new("grip")).label(tl!("Drag to move. Double-click to put it back.")).show(ui);
    let drag = ui.interact(grip.response.rect, grip.response.id.with("drag"), egui::Sense::click_and_drag());
    if drag.double_clicked() {
        actions.push(Action::MoveTo(None));
    } else if drag.dragged() {
        // The drag is measured in the bar's scaled layer; the bar moves by it on the screen.
        let to = at + drag.drag_delta() * scale;
        if to.is_finite() {
            actions.push(Action::MoveTo(Some([to.x, to.y])));
        }
    }

    IconButton::command(IconId::new("zoom_out"), "view.zoom.out").show(ui);
    // Zoom is finite and positive (the view keeps it so); the clamp keeps the cast in range regardless.
    let percent = (zoom * 100.0).round().clamp(0.0, 100_000.0) as u32;
    if Button::new(format!("{percent}%")).tooltip(tl!("Actual size")).show(ui).clicked() {
        actions.push(Action::ActualSize);
    }
    IconButton::command(IconId::new("zoom_in"), "view.zoom.in").show(ui);
    IconButton::command(IconId::new("maximize_2"), "view.fit_toggle").show(ui);

    IconButton::command(IconId::new("chevron_up"), "view.previous_page").show(ui);
    let page = if current < pages { current + 1 } else { pages };
    let position = if nav.vertical { format!("{page}\n{pages}") } else { format!("{page} / {pages}") };
    Text::new(position).role(TypeRole::Caption).show(ui);
    IconButton::command(IconId::new("chevron_down"), "view.next_page").show(ui);
    IconButton::command(IconId::new("swap_vertical"), "view.continuous").show(ui);
    IconButton::command(IconId::new("rotate_ccw"), "view.rotate.ccw").show(ui);
    IconButton::command(IconId::new("rotate_cw"), "view.rotate.cw").show(ui);

    if IconButton::new(IconId::new("minus")).label(tl!("Smaller floating bar")).enabled(nav.size != BarSize::Small).show(ui).clicked() {
        actions.push(Action::Size(nav.size.smaller()));
    }
    if IconButton::new(IconId::new("plus")).label(tl!("Larger floating bar")).enabled(nav.size != BarSize::Large).show(ui).clicked() {
        actions.push(Action::Size(nav.size.larger()));
    }
    let turn = if nav.vertical { "orientation_landscape" } else { "orientation_portrait" };
    if IconButton::new(IconId::new(turn)).label(tl!("Switch between horizontal and vertical")).show(ui).clicked() {
        actions.push(Action::ToggleVertical);
    }
    if IconButton::new(IconId::new("eye_off")).label(tl!("Hide floating bar")).show(ui).clicked() {
        actions.push(Action::Collapse(true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        Rect::from_min_size(pos2(100.0, 50.0), vec2(800.0, 600.0))
    }

    /// No offset: centred across the area, just above its bottom.
    #[test]
    fn the_default_place_is_the_bottom_centre() {
        let size = vec2(200.0, 40.0);
        let p = place(area(), size, None);
        let bar = Rect::from_min_size(p, size);
        assert!((bar.center().x - area().center().x).abs() < 0.5, "{bar:?}");
        assert!(bar.bottom() < area().bottom() && bar.bottom() > area().bottom() - 40.0, "{bar:?}");
    }

    /// A dragged bar stays where it was put, and however far it is dragged it stays inside the area.
    #[test]
    fn an_offset_is_kept_inside_the_area() {
        let size = vec2(200.0, 40.0);
        assert_eq!(place(area(), size, Some([30.0, 40.0])), area().min + vec2(30.0, 40.0));
        for offset in [[-500.0, -500.0], [5000.0, 5000.0], [5000.0, -5.0]] {
            let bar = Rect::from_min_size(place(area(), size, Some(offset)), size);
            assert!(area().contains_rect(bar), "{offset:?} → {bar:?}");
        }
        // A bar larger than the area sticks to its top-left instead of leaving it.
        let small = Rect::from_min_size(pos2(10.0, 10.0), vec2(50.0, 20.0));
        assert!(small.contains(place(small, size, None)));
    }

    /// Non-finite input never yields a non-finite place.
    #[test]
    fn nonsense_numbers_fall_back() {
        for offset in [Some([f32::NAN, 1.0]), Some([f32::INFINITY, f32::NEG_INFINITY]), None] {
            for size in [vec2(f32::NAN, 10.0), vec2(f32::INFINITY, 1.0), vec2(-5.0, -5.0)] {
                let p = place(area(), size, offset);
                assert!(p.x.is_finite() && p.y.is_finite() && area().expand(1.0).contains(p), "{offset:?} {size:?} → {p:?}");
            }
        }
    }

    /// Saved settings round-trip; a bad field costs only itself, and an offset that would
    /// place the bar nowhere is dropped.
    #[test]
    fn settings_read_leniently() {
        let nav = FloatNav { enabled: false, collapsed: true, size: BarSize::Large, vertical: true, offset: Some([12.0, 34.0]) };
        let text = serde_json::to_string(&nav).unwrap_or_default();
        assert_eq!(serde_json::from_str::<FloatNav>(&text).ok(), Some(nav));
        let bad: FloatNav = serde_json::from_str(r#"{"size": "huge", "vertical": true, "enabled": 3}"#).unwrap_or_default();
        assert_eq!((bad.size, bad.vertical, bad.enabled), (BarSize::Medium, true, false));
        let far = FloatNav { offset: Some([f32::INFINITY, 2.0]), ..FloatNav::default() }.sanitized();
        assert_eq!(far.offset, None);
    }

    /// The size steps stop at both ends and grow in order.
    #[test]
    fn sizes_step_and_stop() {
        assert_eq!(BarSize::Small.smaller(), BarSize::Small);
        assert_eq!(BarSize::Large.larger(), BarSize::Large);
        assert_eq!(BarSize::Small.larger().larger(), BarSize::Large);
        assert!(BarSize::Small.scale() < BarSize::Medium.scale() && BarSize::Medium.scale() < BarSize::Large.scale());
    }
}

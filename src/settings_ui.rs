//! (v0.8.153, DECISIONS 425) The settings lists' look — the module inspector under the canvas, the
//! receiver's settings (the right column's Receiver tab, every TV window's and the TV grid's) and
//! the right column's tabs — as the owner chose it from three rounds of mock-ups (round three's
//! #8, with round two #5's on / off):
//! * words in Inter (the top bar's and the module browser's);
//! * each group of settings in its own recessed well (the top bar's), its title in small capitals
//!   in the accent on a strip tinted with it across the well's top;
//! * compact rows, 24 points: (inspector) a pin; the name; a number's groove filled to the value
//!   in the accent with a white thumb and its value in plain words (a field under the pointer;
//!   drag it, or click it to type); a choice's drop-down a field a little raised in the well; an
//!   on / off "Off | On" in a small well, the side that is set raised;
//! * the tabs a switch in a well, the chosen tab filled with the accent; buttons together in a
//!   well (the top bar's).
//!
//! The accent: the selected module's category colour in the inspector; pale grey for the receiver
//! (`RX_ACCENT`: its settings are no module's, owner: "receiver accent color should be pale grey").

use crate::patch_ui::theme as th;
use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{self, Align, Color32, CornerRadius, FontFamily, FontId, Galley, Id, Layout, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, TextStyle, Ui, UiBuilder, Vec2};
use ntsc_core::stage::{Param, ParamKind};
use std::ops::RangeInclusive;
use std::sync::Arc;

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// The receiver's accent: pale grey.
pub const RX_ACCENT: Color32 = rgb(200, 202, 208);

/// A well (the top bar's recess): a group of settings, the tabs, a group of buttons.
const WELL: Color32 = rgb(10, 10, 12);
/// What sits in a well — a drop-down's field, a groove, the on / off's well, a value's field
/// under the pointer —: a little raised from it.
const IN_WELL: Color32 = rgb(26, 27, 31);
/// A value, a field's words, a button's (the top bar's labels).
const LABEL: Color32 = rgb(198, 200, 206);
/// A setting's name at rest (white under the pointer).
const NAME: Color32 = rgb(176, 178, 184);
/// An inline on / off's words at rest.
const WORDS: Color32 = rgb(170, 172, 178);
/// Under the pointer: a button, a tab.
const HOVER: Color32 = rgb(34, 35, 39);
/// A button pressed.
const PRESS: Color32 = rgb(44, 46, 51);
/// The side of an on / off that is set.
const RAISED: Color32 = rgb(48, 50, 56);
/// A field's edge under the pointer.
const EDGE_HOVER: Color32 = rgb(64, 66, 72);
/// A pin that is out.
const PIN_OFF: Color32 = rgb(96, 98, 104);

/// A row's height, and the space between two rows.
const ROW_H: f32 = 24.0;
const ROW_GAP: f32 = 1.0;
/// A field's height (a drop-down's, a value's, the on / off's well).
const FIELD_H: f32 = 22.0;
/// A value's field.
const VAL_W: f32 = 84.0;
/// The inspector's pin column.
const PIN_W: f32 = 28.0;
/// (v0.8.161) The ⓘ beside the pin.
const INFO_W: f32 = 22.0;
/// The inspector's third column: a modulated setting's depth, a colour trio's swatch.
const DEPTH_W: f32 = 96.0;
const TRIO_W: f32 = 40.0;
/// A group's well: its corners, its rows' inset, its title's strip.
const WELL_R: u8 = 10;
const INSET: f32 = 12.0;
const STRIP_H: f32 = 24.0;
/// Inter's capital height (ems): words are centred by their capitals.
const INTER_CAP: f32 = 0.7275;

// ---------------------------------------------------------------- words

/// Inter at `size`: SemiBold or Regular (the module titles' families).
fn inter(size: f32, bold: bool) -> FontId {
    FontId::new(size, FontFamily::Name(Arc::from(if bold { "title_name" } else { "title_desc" })))
}

/// `text` on one line `max_w` wide at most (cut with "…"), `sp` between its letters; its colour
/// comes from the painter.
fn lay(ui: &Ui, text: &str, font: &FontId, max_w: f32, sp: f32) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(text.to_string(), TextFormat { font_id: font.clone(), color: Color32::PLACEHOLDER, extra_letter_spacing: sp, ..Default::default() });
    job.wrap = TextWrapping { max_width: max_w.max(1.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    ui.painter().layout_job(job)
}

fn snap(ui: &Ui, p: Pos2) -> Pos2 {
    let k = ui.ctx().pixels_per_point();
    Pos2::new((p.x * k).round() / k, (p.y * k).round() / k)
}

/// `text` with the middle of its capitals on `at.y`, from / around / up to `at.x` (`h`), cut to
/// `max_w`: where it went, and whether it was cut.
#[allow(clippy::too_many_arguments)]
fn say(ui: &Ui, text: &str, font: &FontId, at: Pos2, h: Align, col: Color32, max_w: f32, sp: f32) -> (Rect, bool) {
    let g = lay(ui, text, font, max_w, sp);
    let cut = g.elided;
    let pos = snap(ui, th::mid_pos_cap(&g, at, h, font.size, INTER_CAP));
    let r = Rect::from_min_size(pos, g.size());
    ui.painter().galley(pos, g, col);
    (r, cut)
}

fn text_w(ui: &Ui, text: &str, font: &FontId) -> f32 {
    lay(ui, text, font, f32::INFINITY, 0.0).size().x
}

/// A setting's name colour: white under the pointer.
fn name_col(hov: bool) -> Color32 {
    if hov {
        th::TEXT
    } else {
        NAME
    }
}

/// Dark words or a dark thumb on a light accent, white on a dark one.
fn on_accent(a: Color32) -> Color32 {
    let l = (0.2126 * a.r() as f32 + 0.7152 * a.g() as f32 + 0.0722 * a.b() as f32) / 255.0;
    if l > 0.6 {
        th::HEAD_TEXT
    } else {
        Color32::WHITE
    }
}

// ---------------------------------------------------------------- marks

/// The drop-down's chevron (up while its list is open).
fn chev(p: &egui::Painter, c: Pos2, col: Color32, open: bool) {
    let d = if open { -1.0 } else { 1.0 };
    p.add(Shape::line(vec![c + Vec2::new(-3.5, -1.8 * d), c + Vec2::new(0.0, 1.8 * d), c + Vec2::new(3.5, -1.8 * d)], Stroke::new(1.4, col)));
}

/// A thumbtack (the pin), its head up and to the right: its head filled when the pin is in.
fn tack(p: &egui::Painter, c: Pos2, col: Color32, on: bool) {
    let a = Vec2::new(-0.7071, 0.7071);
    let b = Vec2::new(0.7071, 0.7071);
    let head = c - a * 3.2;
    if on {
        p.circle_filled(head, 3.0, col);
    } else {
        p.circle_stroke(head, 2.6, Stroke::new(1.3, col));
    }
    p.line_segment([c - b * 3.4, c + b * 3.4], Stroke::new(1.5, col));
    p.line_segment([c, c + a * 5.2], Stroke::new(1.3, col));
}

/// A switch `w` × `h` centred on `c`, its thumb at `t` (0 off … 1 on), filled with `on` when on.
fn switch(p: &egui::Painter, c: Pos2, w: f32, h: f32, t: f32, on: Color32) {
    let r = Rect::from_center_size(c, Vec2::new(w, h));
    p.rect_filled(r, h / 2.0, th::mix(th::TRACK, on, t));
    let x = r.left() + h / 2.0 + t * (w - h);
    p.circle_filled(Pos2::new(x, c.y), h / 2.0 - 2.0, th::mix(th::TEXT_DIM, on_accent(on), t));
}

// ---------------------------------------------------------------- numbers

/// A number's range and scale.
#[derive(Clone, Copy)]
pub struct Scale {
    pub lo: f64,
    pub hi: f64,
    pub log: bool,
    pub integral: bool,
}

impl Scale {
    /// Where `v` is along the track (0 … 1).
    fn t_of(&self, v: f64) -> f64 {
        if self.hi == self.lo {
            return 0.0;
        }
        if self.log && self.lo > 0.0 && self.hi > 0.0 {
            (v.max(self.lo.min(self.hi)) / self.lo).ln() / (self.hi / self.lo).ln()
        } else {
            (v - self.lo) / (self.hi - self.lo)
        }
    }

    /// The value at `t` along the track.
    fn at(&self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        let v = if self.log && self.lo > 0.0 && self.hi > 0.0 { self.lo * (self.hi / self.lo).powf(t) } else { self.lo + t * (self.hi - self.lo) };
        if self.integral {
            v.round()
        } else {
            v
        }
    }
}

/// A number setting.
pub struct Num<'a> {
    pub v: &'a mut f32,
    pub sc: Scale,
    pub unit: &'a str,
    /// fixed decimals (else as many as the drag's precision, as fit)
    pub decimals: Option<usize>,
    /// what a double-click sets
    pub default: f32,
    /// what the value shows in place of the number (a knob its module's other setting fixes)
    pub fixed: Option<String>,
}

/// `v` with as many of the decimals `dec` allows as leave it within `n` characters (the value
/// keeps one text size: a long one shows fewer decimals).
fn fit_number(v: f64, dec: RangeInclusive<usize>, n: usize) -> String {
    let (mut lo, mut hi) = (*dec.start(), *dec.end());
    loop {
        let s = egui::emath::format_with_decimals_in_range(v, lo..=hi);
        if s.chars().count() <= n || hi == 0 {
            return s;
        }
        hi -= 1;
        lo = lo.min(hi);
    }
}

/// egui's drag value for a number (drag it, or click to type), as fast as a track `px` wide,
/// written in `chars` characters at most.
fn drag_value<'a>(v: &'a mut f32, sc: Scale, decimals: Option<usize>, suffix: &str, fixed: Option<String>, px: f32, chars: usize) -> egui::DragValue<'a> {
    let cur = *v as f64;
    let (a, b) = (sc.lo, sc.hi);
    let speed = if sc.log && a > 0.0 && b > 0.0 { cur.abs().max(a.min(b)) * (b / a).ln().abs() / px.max(1.0) as f64 } else { (b - a).abs() / px.max(1.0) as f64 }.max(1e-12);
    let mut dv = egui::DragValue::new(v).range(a.min(b)..=a.max(b)).speed(speed).clip_text(true);
    if let Some(d) = decimals {
        dv = dv.fixed_decimals(d);
    } else if sc.integral {
        dv = dv.fixed_decimals(0);
    }
    match fixed {
        Some(t) => dv.custom_formatter(move |_, _| t.clone()),
        None => {
            if !suffix.is_empty() {
                dv = dv.suffix(suffix.to_string());
            }
            let n = chars.saturating_sub(suffix.chars().count()).max(1);
            dv.custom_formatter(move |x, dec| fit_number(x, dec, n))
        }
    }
}

/// A drag value in `r` (no frame of its own: what is under it is drawn here), its words in
/// `font` and `col`, at the right / centre / left (`h`); clipped to `r`.
fn put_value(ui: &mut Ui, r: Rect, dv: egui::DragValue, font: &FontId, col: Color32, h: Align) -> Response {
    let mut c = ui.new_child(UiBuilder::new().max_rect(r).layout(Layout::top_down(h)));
    {
        let s = c.style_mut();
        // (the value and its prefix / unit: egui lays the prefix and unit out in the default
        // styles, the value in the drag value's)
        for ts in [TextStyle::Body, TextStyle::Button, TextStyle::Monospace, TextStyle::Small] {
            s.text_styles.insert(ts, font.clone());
        }
        s.drag_value_text_style = TextStyle::Button;
        s.spacing.button_padding = Vec2::new(6.0, 0.0);
        s.spacing.interact_size.y = r.height();
        let v = &mut s.visuals;
        v.override_text_color = Some(col);
        v.button_frame = true;
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
            w.weak_bg_fill = Color32::TRANSPARENT;
            w.bg_fill = Color32::TRANSPARENT;
            w.bg_stroke = Stroke::NONE;
        }
    }
    c.set_clip_rect(r.expand(1.0).intersect(ui.clip_rect()));
    c.add(dv.min_size(r.size()))
}

/// The name column's width in a row `w` wide (the tracks and fields start at one place); a
/// narrow row keeps its track at least 40 points.
fn name_w(w: f32) -> f32 {
    (w * 0.42).clamp(90.0, 260.0).min((w - VAL_W - 20.0 - 40.0).max(60.0))
}

/// A number setting in `r`: its name, its track (press or drag: the value where the pointer is),
/// its value (plain words; a field under the pointer). A double-click resets it.
pub fn number(ui: &mut Ui, r: Rect, id: Id, label: &str, n: Num, a: Color32) -> Response {
    let Num { v, sc, unit, decimals, default, fixed } = n;
    let fval = inter(12.0, false);
    let mid = r.center().y;
    let nw = name_w(r.width());
    let name_r = Rect::from_min_max(r.min, Pos2::new(r.left() + nw, r.bottom()));
    let val = Rect::from_min_max(Pos2::new(r.right() - VAL_W, mid - FIELD_H / 2.0), Pos2::new(r.right(), mid + FIELD_H / 2.0));
    let track = Rect::from_min_max(Pos2::new(r.left() + nw + 8.0, r.top()), Pos2::new(val.left() - 12.0, r.bottom()));
    let mut changed = false;
    let tr = ui.interact(track.expand2(Vec2::new(8.0, 0.0)), id.with("track"), Sense::click_and_drag());
    if tr.is_pointer_button_down_on() {
        if let Some(pp) = tr.interact_pointer_pos() {
            let nv = sc.at(((pp.x - track.left()) / track.width().max(1.0)) as f64) as f32;
            if nv != *v {
                *v = nv;
                changed = true;
            }
        }
    }
    let row_hov = ui.rect_contains_pointer(r);
    let hov = tr.hovered() || tr.dragged();
    // the groove, filled to the value in the accent, its thumb
    let t = sc.t_of(*v as f64).clamp(0.0, 1.0) as f32;
    {
        let p = ui.painter();
        let y = track.center().y;
        let x = track.left() + t * track.width();
        let g = Rect::from_center_size(track.center(), Vec2::new(track.width(), 4.0));
        p.rect_filled(g, 2.0, IN_WELL);
        p.rect_filled(Rect::from_min_max(g.min, Pos2::new(x.max(g.left() + 4.0), g.bottom())), 2.0, a);
        let rad = if hov { 6.0 } else { 5.0 };
        p.circle_filled(Pos2::new(x, y), rad + 1.0, WELL);
        p.circle_filled(Pos2::new(x, y), rad, th::TEXT);
    }
    let cut = say(ui, label, &inter(12.5, false), Pos2::new(name_r.left(), name_r.center().y), Align::Min, name_col(row_hov), name_r.width(), 0.0).1;
    // the value: plain words, a field under the pointer
    if ui.rect_contains_pointer(val) {
        ui.painter().rect_filled(val, 6.0, IN_WELL);
    }
    let cw = ui.fonts_mut(|f| f.glyph_width(&fval, '0')).max(1.0);
    let chars = ((val.width() - 12.0) / cw).floor().max(1.0) as usize;
    let suffix = if unit.is_empty() { String::new() } else { format!(" {unit}") };
    let dv = drag_value(&mut *v, sc, decimals, &suffix, fixed, track.width(), chars);
    let vr = put_value(ui, val, dv, &fval, LABEL, Align::Max);
    if vr.changed() {
        changed = true;
    }
    if ui.memory(|m| m.has_focus(vr.id)) {
        ui.painter().rect_stroke(val, 5.0, Stroke::new(1.0, th::TEXT), StrokeKind::Inside);
    }
    let mut resp = tr.union(vr);
    if cut {
        resp = resp.on_hover_text(label);
    }
    if resp.double_clicked() {
        *v = default;
        changed = true;
    }
    if changed {
        resp.mark_changed();
    }
    resp
}

// ---------------------------------------------------------------- choices

/// A drop-down's field: a little raised, its edge under the pointer, the chosen option, the
/// chevron.
fn paint_dropdown(ui: &Ui, f: Rect, hov: bool, open: bool, text: &str) {
    let p = ui.painter();
    let hv = hov || open;
    p.rect_filled(f, 6.0, IN_WELL);
    if hv {
        p.rect_stroke(f, 6.0, Stroke::new(1.0, EDGE_HOVER), StrokeKind::Inside);
    }
    say(ui, text, &inter(12.0, false), Pos2::new(f.left() + 9.0, f.center().y), Align::Min, if hv { th::TEXT } else { LABEL }, f.width() - 34.0, 0.0);
    chev(p, Pos2::new(f.right() - 13.0, f.center().y), if hv { th::TEXT } else { th::TEXT_DIM }, open);
}

/// The list a drop-down's field opens (a click opens it, a click on the field again closes it):
/// whether another option was chosen.
fn choice_list(resp: &Response, w: f32, idx: &mut usize, opts: &[&str]) -> bool {
    let before = *idx;
    egui::Popup::menu(resp).width(w).show(|ui| {
        let s = ui.style_mut();
        s.wrap_mode = Some(egui::TextWrapMode::Extend);
        for ts in [TextStyle::Body, TextStyle::Button] {
            s.text_styles.insert(ts, inter(12.5, false));
        }
        for (k, o) in opts.iter().enumerate() {
            ui.selectable_value(idx, k, *o);
        }
    });
    *idx != before
}

/// A choice setting in `r`: its name, the chosen option in a drop-down where the tracks start.
pub fn choice(ui: &mut Ui, r: Rect, id: Id, label: &str, idx: &mut usize, opts: &[&str]) -> Response {
    let nw = name_w(r.width());
    let mid = r.center().y;
    let name_r = Rect::from_min_max(r.min, Pos2::new(r.left() + nw, r.bottom()));
    let field = Rect::from_min_max(Pos2::new(r.left() + nw + 8.0, mid - FIELD_H / 2.0), Pos2::new(r.right(), mid + FIELD_H / 2.0));
    let mut resp = ui.interact(field, id, Sense::click());
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    let cut = say(ui, label, &inter(12.5, false), Pos2::new(name_r.left(), mid), Align::Min, name_col(ui.rect_contains_pointer(r) || open), name_r.width(), 0.0).1;
    paint_dropdown(ui, field, resp.hovered(), open, opts.get(*idx).copied().unwrap_or("?"));
    if choice_list(&resp, field.width(), idx, opts) {
        resp.mark_changed();
    }
    if cut {
        resp = resp.on_hover_text(label);
    }
    resp
}

/// A drop-down without a name, `w` wide (the inspector's sync).
pub fn dropdown(ui: &mut Ui, id: Id, w: f32, idx: &mut usize, opts: &[&str]) -> Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::hover());
    let field = Rect::from_center_size(rect.center(), Vec2::new(w, FIELD_H));
    let mut resp = ui.interact(field, id, Sense::click());
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    paint_dropdown(ui, field, resp.hovered(), open, opts.get(*idx).copied().unwrap_or("?"));
    if choice_list(&resp, field.width(), idx, opts) {
        resp.mark_changed();
    }
    resp
}

// ---------------------------------------------------------------- on / off

/// An on / off setting in `r`: its name, then "Off | On" in a small well where the tracks start,
/// the side that is set raised. A click on a side sets it; elsewhere on the row toggles.
pub fn boolean(ui: &mut Ui, r: Rect, id: Id, label: &str, on: &mut bool) -> Response {
    let nw = name_w(r.width());
    let mid = r.center().y;
    let well = Rect::from_min_size(Pos2::new(r.left() + nw + 8.0, mid - FIELD_H / 2.0), Vec2::new(2.0 * 40.0 + 6.0, FIELD_H));
    let seg = |k: usize| Rect::from_min_size(Pos2::new(well.left() + 3.0 + k as f32 * 40.0, well.top() + 3.0), Vec2::new(40.0, FIELD_H - 6.0));
    let mut resp = ui.interact(r, id, Sense::click());
    if resp.clicked() {
        let at = resp.interact_pointer_pos();
        *on = match at {
            Some(p) if seg(0).expand(2.0).contains(p) => false,
            Some(p) if seg(1).expand(2.0).contains(p) => true,
            _ => !*on,
        };
        resp.mark_changed();
    }
    let p = ui.painter();
    p.rect_filled(well, 8.0, IN_WELL);
    for (k, word) in ["Off", "On"].into_iter().enumerate() {
        let s = seg(k);
        let set = (k == 1) == *on;
        if set {
            p.rect_filled(s, 5.5, RAISED);
        }
        say(ui, word, &inter(11.5, true), s.center(), Align::Center, if set { th::TEXT } else { th::TEXT_DIM }, 40.0, 0.0);
    }
    let cut = say(ui, label, &inter(12.5, false), Pos2::new(r.left(), mid), Align::Min, name_col(resp.hovered()), nw, 0.0).1;
    if cut {
        resp = resp.on_hover_text(label);
    }
    resp
}

// ---------------------------------------------------------------- pins, depths

/// A setting's pin in `r` (the inspector's first column: the setting on the module face): a
/// thumbtack, in the accent when in.
fn pin(ui: &mut Ui, r: Rect, id: Id, on: &mut bool, a: Color32) -> Response {
    let c = Pos2::new(r.left() + 12.0, r.center().y);
    let mut resp = ui.interact(Rect::from_center_size(c, Vec2::new(24.0, 22.0)), id, Sense::click()).on_hover_text("Show on the module face (with its modulation jack when the module supports modulation)");
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let hov = resp.hovered();
    let p = ui.painter();
    if hov {
        p.rect_filled(Rect::from_center_size(c, Vec2::splat(22.0)), 5.0, HOVER);
    }
    tack(p, c, if *on { a } else if hov { LABEL } else { PIN_OFF }, *on);
    resp
}

/// (v0.8.161) A setting's help button (an ⓘ, beside its pin) centred on `c`: opens the Help tab
/// at the setting's entry.
fn info(ui: &mut Ui, c: Pos2, id: Id) -> Response {
    info_with(ui, c, id, "Help: what this setting does and what it is")
}

/// `info` with its own words under the pointer (a `section`'s rows: not settings).
fn info_with(ui: &mut Ui, c: Pos2, id: Id, hover: &str) -> Response {
    let resp = ui.interact(Rect::from_center_size(c, Vec2::new(22.0, 22.0)), id, Sense::click()).on_hover_text(hover);
    let hov = resp.hovered();
    let p = ui.painter();
    if hov {
        p.rect_filled(Rect::from_center_size(c, Vec2::splat(22.0)), 5.0, HOVER);
    }
    let col = if hov { LABEL } else { PIN_OFF };
    p.circle_stroke(c, 6.6, Stroke::new(1.2, col));
    p.circle_filled(Pos2::new(c.x, c.y - 3.3), 1.05, col);
    p.line_segment([Pos2::new(c.x, c.y - 1.1), Pos2::new(c.x, c.y + 3.7)], Stroke::new(1.5, col));
    resp
}

/// A modulated setting's depth ("depth 0.30", the modulation's pink) in `r`: plain words, a
/// field under the pointer.
fn depth_field(ui: &mut Ui, r: Rect, d: &mut f32) -> Response {
    let mid = r.center().y;
    let f = Rect::from_min_max(Pos2::new(r.left(), mid - FIELD_H / 2.0), Pos2::new(r.right(), mid + FIELD_H / 2.0));
    if ui.rect_contains_pointer(f) {
        ui.painter().rect_filled(f, 6.0, IN_WELL);
    }
    let dv = egui::DragValue::new(d).range(-1.0..=1.0).speed(0.005).fixed_decimals(2).prefix("depth ");
    put_value(ui, f, dv, &inter(12.0, false), th::MOD, Align::Max)
        .on_hover_text("Modulation depth: how far the cable's signal moves this setting (-1 … 1; 0 = not at all). Drag it, or click to type.")
}

// ---------------------------------------------------------------- the lists

/// The inspector's own columns for a settings list: the pins, the modulation depths, the colour
/// trios' swatches, the words a knob shows where its module's other setting fixes it. Indexed
/// by the setting's index in its module.
pub struct Extra<'a> {
    pub pinned: &'a mut [bool],
    pub depth: &'a mut [f32],
    /// the settings a cable modulates
    pub mods: &'a [u16],
    /// where an R, G, B trio starts
    pub trio: &'a [bool],
    pub fixed: &'a [Option<String>],
    /// the index of the list's first setting in its module
    pub base: usize,
    /// (v0.8.161) each row's ⓘ: the key of the setting whose ⓘ was clicked (None: no ⓘ)
    pub help: Option<&'a mut Option<&'static str>>,
}

/// A group's title: small capitals in the accent on a strip tinted with it, across the top of
/// its well (`w` wide).
fn heading(ui: &mut Ui, w: f32, text: &str, a: Color32) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, STRIP_H), Sense::hover());
    let rr = CornerRadius { nw: WELL_R, ne: WELL_R, sw: 0, se: 0 };
    ui.painter().rect_filled(r, rr, a.gamma_multiply(0.16));
    say(ui, &text.to_uppercase(), &inter(10.5, true), Pos2::new(r.left() + INSET, r.center().y), Align::Min, a, r.width() - 2.0 * INSET, 0.9);
}

/// A group starts: its well (drawn when it ends: its height is known then), its title.
fn open_well(ui: &mut Ui, g: &str, first: bool, well: &mut Option<(egui::layers::ShapeIdx, f32)>, w: f32, a: Color32) {
    if !first {
        ui.add_space(10.0);
    }
    let idx = ui.painter().add(Shape::Noop);
    *well = Some((idx, ui.cursor().top()));
    if g.is_empty() {
        ui.add_space(10.0);
    } else {
        heading(ui, w, g, a);
        ui.add_space(6.0);
    }
}

/// A group ends: its well, under its rows.
fn close_well(ui: &mut Ui, well: &mut Option<(egui::layers::ShapeIdx, f32)>, left: f32, w: f32) {
    if let Some((idx, top)) = well.take() {
        ui.add_space(8.0);
        let r = Rect::from_min_max(Pos2::new(left, top), Pos2::new(left + w, ui.cursor().top()));
        ui.painter().set(idx, egui::epaint::RectShape::new(r, WELL_R as f32, WELL, Stroke::NONE, StrokeKind::Inside));
    }
}

/// (v0.8.159) Leave the settings lists' and the module browser's rows that are out of view
/// unbuilt (`rows_idle`, `skip_row`; `PatchUi::browser_row`). OFF: the pixels were not the same —
/// a row not built does not lay its words out, so letters it alone uses go into egui's font
/// atlas later, in another order, and a few edge pixels of other letters (sampled between two
/// atlas texels) came out one level apart (A/B screenshots, v0.8.159). On again only with that
/// accepted, or with the rows' words still laid out.
pub(crate) const SKIP_OUT_OF_VIEW: bool = false;

/// (v0.8.159) Whether a list may leave its rows that are out of view unbuilt this pass: nothing
/// dragged, focused or open as a popup, no key pressed or released (Tab / arrows move the focus
/// through every widget that wants it, built or not), no screen reader (accesskit lists every
/// widget). Otherwise every row is built, as until v0.8.158.
fn rows_idle(ui: &Ui) -> bool {
    #[cfg(test)]
    if let Some(f) = tests::FORCE_IDLE.with(|c| c.get()) {
        return f;
    }
    if !SKIP_OUT_OF_VIEW {
        return false;
    }
    let ctx = ui.ctx();
    ctx.dragged_id().is_none()
        && ui.memory(|m| m.focused().is_none())
        && !egui::Popup::is_any_open(ctx)
        && !ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { .. })))
        && !ctx.has_accesskit_node(ui.unique_id())
}

/// (v0.8.159) egui's `DragValue` keeps its value in its range every frame
/// (`clamp_existing_to_range`, egui 0.37 `drag_value.rs` 508-520 and 679): the same done here for
/// a row that is not built — `v` set to the clamped value when it differs, and "changed" when the
/// value read back differs from the old (as the drag value's response is marked).
fn clamp_like_drag_value(v: &mut f32, lo: f64, hi: f64) -> bool {
    use std::cmp::Ordering;
    let old = *v as f64;
    // (egui's `clamp_value_to_range`, copied: total order, negative zero and NaN as egui has
    // them)
    let (mut min, mut max) = (lo, hi);
    if min.total_cmp(&max) == Ordering::Greater {
        (min, max) = (max, min);
    }
    let value = match old.total_cmp(&min) {
        Ordering::Less | Ordering::Equal => min,
        Ordering::Greater => match old.total_cmp(&max) {
            Ordering::Greater | Ordering::Equal => max,
            Ordering::Less => old,
        },
    };
    if old != value {
        *v = value as f32;
    }
    *v as f64 != old
}

/// (v0.8.159) A row of `rows` that is out of view and not built (`rows_idle`): what building it
/// would have done to its values (a number's drag value and a depth's clamp their value to their
/// range; an on / off is written back 0 or 1, a choice its index), and the automatic ids its
/// widgets would have taken skipped (one per child `Ui`: a number's value field, a depth's field,
/// a colour trio's swatch — `put_value` and the trio's `new_child`; nothing else in a row takes
/// one). Whether a setting changed (the clamp, as the row reports it).
fn skip_row(ui: &mut Ui, ps: &mut [Param], i: usize, gi: usize, third: f32, extra: Option<&mut Extra>) -> bool {
    let n = ps.len();
    let mut ids = 0;
    let mut changed = false;
    let p = &mut ps[i];
    match p.kind {
        ParamKind::Float { min, max, .. } => {
            let (a, b) = (min as f64, max as f64);
            ids += 1;
            changed |= clamp_like_drag_value(&mut p.value, a.min(b), a.max(b));
        }
        ParamKind::Int { min, max } => {
            let (a, b) = (min as f64, max as f64);
            ids += 1;
            changed |= clamp_like_drag_value(&mut p.value, a.min(b), a.max(b));
        }
        ParamKind::Bool => p.value = if p.value >= 0.5 { 1.0 } else { 0.0 },
        ParamKind::Choice(_) => p.value = (p.value.round().max(0.0) as usize) as f32,
    }
    if third > 0.0 {
        if let Some(e) = extra {
            if e.mods.contains(&(gi as u16)) {
                if let Some(d) = e.depth.get_mut(gi) {
                    // (the depth's change is not the row's: `depth_field`'s response unused)
                    ids += 1;
                    clamp_like_drag_value(d, -1.0, 1.0);
                }
            } else if e.trio.get(gi).copied().unwrap_or(false) && i + 2 < n {
                ids += 1;
            }
        }
    }
    ui.skip_ahead_auto_ids(ids);
    changed
}

/// A settings list: each group in its well, a row per setting (`extra`: the inspector's pins and
/// third column), the accent `a`; whether a setting changed. A double-click resets a setting.
pub fn rows(ui: &mut Ui, ps: &mut [Param], salt: &str, mut extra: Option<Extra>, a: Color32) -> bool {
    ui.spacing_mut().item_spacing.y = 0.0;
    let w_all = crate::ui_kit::row_width(ui).min(crate::ui_kit::LIST_MAX);
    let n = ps.len();
    // ((v0.8.161) the pin, and the ⓘ beside it)
    let pw = match &extra {
        Some(e) => PIN_W + if e.help.is_some() { INFO_W } else { 0.0 },
        None => 0.0,
    };
    let third = match &extra {
        Some(e) => (0..n)
            .map(|i| {
                let g = e.base + i;
                if e.mods.contains(&(g as u16)) {
                    DEPTH_W + 8.0
                } else if e.trio.get(g).copied().unwrap_or(false) {
                    TRIO_W + 8.0
                } else {
                    0.0
                }
            })
            .fold(0.0, f32::max),
        None => 0.0,
    };
    let left = ui.cursor().left();
    let groups: Vec<&'static str> = ps.iter().map(|p| p.group).collect();
    let mut changed = false;
    let mut well = None;
    let idle = rows_idle(ui);
    for i in 0..n {
        if i == 0 || groups[i] != groups[i - 1] {
            close_well(ui, &mut well, left, w_all);
            open_well(ui, groups[i], i == 0, &mut well, w_all, a);
        }
        let (row, _) = ui.allocate_exact_size(Vec2::new(w_all, ROW_H), Sense::hover());
        // (v0.8.159; off for now, `SKIP_OUT_OF_VIEW`) a row scrolled out of view (a row's
        // height and more from the visible part) is not built while nothing is in progress
        // (`rows_idle`): its space is
        // allocated as before (the list's height, the scroll range and every other row's place
        // the same), its value normalised as its widgets would (`skip_row`) and the automatic
        // ids its widgets would take skipped, so the rows that are built keep their ids. It
        // would be all clipped: the same pixels. The first and the last row are always built:
        // egui's Tab order with nothing focused starts at the first widget that wants focus
        // (a focus handed on past the last widget of the previous pass) and Shift+Tab goes to
        // the last one of the previous pass — the same widgets either way.
        if idle && i > 0 && i + 1 < n && !ui.is_rect_visible(row.expand(ROW_H)) {
            let gi = extra.as_ref().map_or(i, |e| e.base + i);
            changed |= skip_row(ui, ps, i, gi, third, extra.as_mut());
            ui.add_space(ROW_GAP);
            continue;
        }
        let inner = row.shrink2(Vec2::new(INSET, 0.0));
        let gi = extra.as_ref().map_or(i, |e| e.base + i);
        let id = ui.scope_id().with((salt, ps[i].key));
        let mut x = inner.left();
        if let Some(e) = extra.as_mut() {
            if let Some(b) = e.pinned.get_mut(gi) {
                pin(ui, Rect::from_min_max(Pos2::new(x, inner.top()), Pos2::new(x + PIN_W, inner.bottom())), id.with("pin"), b, a);
            }
            if let Some(h) = e.help.as_deref_mut() {
                if info(ui, Pos2::new(x + PIN_W + 8.0, inner.center().y), id.with("info")).clicked() {
                    *h = Some(ps[i].key);
                }
            }
            x += pw;
        }
        let ctl = Rect::from_min_max(Pos2::new(x, inner.top()), Pos2::new(inner.right() - third, inner.bottom()));
        let fixed = extra.as_ref().and_then(|e| e.fixed.get(gi).cloned().flatten());
        let p = &mut ps[i];
        let label = p.label;
        let r = match &p.kind {
            ParamKind::Float { min, max, log, unit } => number(
                ui,
                ctl,
                id,
                label,
                Num { v: &mut p.value, sc: Scale { lo: *min as f64, hi: *max as f64, log: *log, integral: false }, unit, decimals: None, default: p.default, fixed },
                a,
            ),
            ParamKind::Int { min, max } => number(
                ui,
                ctl,
                id,
                label,
                Num { v: &mut p.value, sc: Scale { lo: *min as f64, hi: *max as f64, log: false, integral: true }, unit: "", decimals: Some(0), default: p.default, fixed: None },
                a,
            ),
            ParamKind::Bool => {
                let mut b = p.value >= 0.5;
                let r = boolean(ui, ctl, id, label, &mut b);
                p.value = if b { 1.0 } else { 0.0 };
                r
            }
            ParamKind::Choice(opts) => {
                let mut idx = p.value.round().max(0.0) as usize;
                let r = choice(ui, ctl, id, label, &mut idx, opts);
                p.value = idx as f32;
                r
            }
        };
        // (a number resets itself: its track and value are two widgets)
        if r.double_clicked() && !matches!(p.kind, ParamKind::Float { .. } | ParamKind::Int { .. }) {
            p.value = p.default;
        }
        changed |= r.changed();
        // the third column: the modulation depth, or a colour trio's swatch
        if third > 0.0 {
            if let Some(e) = extra.as_mut() {
                let tr = Rect::from_min_max(Pos2::new(ctl.right() + 8.0, inner.top()), inner.max);
                if e.mods.contains(&(gi as u16)) {
                    if let Some(d) = e.depth.get_mut(gi) {
                        depth_field(ui, tr, d);
                    }
                } else if e.trio.get(gi).copied().unwrap_or(false) && i + 2 < n {
                    let mut c = [ps[i].value.clamp(0.0, 1.0), ps[i + 1].value.clamp(0.0, 1.0), ps[i + 2].value.clamp(0.0, 1.0)];
                    let mut cu = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(tr.min, Vec2::new(TRIO_W, tr.height()))).layout(Layout::left_to_right(Align::Center)));
                    if cu.color_edit_button_rgb(&mut c).changed() {
                        for (k, v) in c.into_iter().enumerate() {
                            ps[i + k].value = v;
                        }
                        changed = true;
                    }
                }
            }
        }
        if i + 1 < n {
            ui.add_space(ROW_GAP);
        }
    }
    close_well(ui, &mut well, left, w_all);
    changed
}

/// A settings list in columns side by side (as many of about `col_w` points as the width
/// allows), split at group starts into runs of about equal length (the TV windows, the grid).
pub fn rows_cols(ui: &mut Ui, ps: &mut [Param], salt: &str, col_w: f32, a: Color32) -> bool {
    let n = ps.len();
    let ncols = ((ui.available_width() / col_w).floor() as usize).clamp(1, 4).min(n.max(1));
    if ncols == 1 {
        return rows(ui, ps, salt, None, a);
    }
    // each column ends at the group start nearest its share
    let starts: Vec<usize> = (0..n).filter(|&i| i == 0 || ps[i].group != ps[i - 1].group).chain([n]).collect();
    let mut lens = Vec::new();
    let mut at = 0;
    for c in 1..ncols {
        let target = n * c / ncols;
        let cut = starts.iter().copied().filter(|&s| s > at).min_by_key(|&s| s.abs_diff(target)).unwrap_or(n);
        lens.push(cut - at);
        at = cut;
    }
    lens.push(n - at);
    let mut changed = false;
    ui.columns(ncols, |cols| {
        let mut rest = &mut ps[..];
        for (ui, &len) in cols.iter_mut().zip(&lens) {
            let (x, y) = rest.split_at_mut(len.min(rest.len()));
            rest = y;
            changed |= rows(ui, x, salt, None, a);
        }
    });
    changed
}

// ---------------------------------------------------------------- a section of other controls

/// A group's well, as `rows` draws one, for controls that are not the module's settings (the
/// Source's live video: its "Live inputs" section): its title, then the rows `add` draws (`add`
/// gets the rows' width; `section_row` lays each one out). `first`: the list's first well (no
/// space above it).
pub fn section(ui: &mut Ui, title: &str, a: Color32, first: bool, add: impl FnOnce(&mut Ui, f32)) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let w = crate::ui_kit::row_width(ui).min(crate::ui_kit::LIST_MAX);
    let left = ui.cursor().left();
    let mut well = None;
    open_well(ui, title, first, &mut well, w, a);
    add(ui, w);
    close_well(ui, &mut well, left, w);
}

/// A row of a `section`, `w` wide, laid out as a setting's row in the inspector: the pin's place
/// left empty (nothing to pin: not a setting), the ⓘ (`hover`: its words under the pointer), then
/// the rectangle the name and the field go in (`choice`, `action`), as a setting's. That
/// rectangle, and whether the ⓘ was clicked. `gap`: a row above it in the well.
pub fn section_row(ui: &mut Ui, w: f32, id: Id, gap: bool, hover: &str) -> (Rect, bool) {
    if gap {
        ui.add_space(ROW_GAP);
    }
    let (row, _) = ui.allocate_exact_size(Vec2::new(w, ROW_H), Sense::hover());
    let inner = row.shrink2(Vec2::new(INSET, 0.0));
    let x = inner.left();
    let clicked = info_with(ui, Pos2::new(x + PIN_W + 8.0, inner.center().y), id.with("info"), hover).clicked();
    (Rect::from_min_max(Pos2::new(x + PIN_W + INFO_W, inner.top()), inner.max), clicked)
}

/// A button in `r` (a `section`'s row): its name as a setting's, the button where the fields
/// start (a field a little raised in the well, as a drop-down's; its edge under the pointer),
/// `status` dim after it. The button's response.
pub fn action(ui: &mut Ui, r: Rect, id: Id, label: &str, button: &str, status: &str) -> Response {
    let nw = name_w(r.width());
    let mid = r.center().y;
    let fb = inter(12.5, true);
    let bw = text_w(ui, button, &fb) + 24.0;
    let br = Rect::from_min_size(Pos2::new(r.left() + nw + 8.0, mid - FIELD_H / 2.0), Vec2::new(bw, FIELD_H));
    let mut resp = ui.interact(br, id, Sense::click());
    let hov = resp.hovered();
    {
        let p = ui.painter();
        p.rect_filled(br, 6.0, if resp.is_pointer_button_down_on() { PRESS } else { IN_WELL });
        if hov {
            p.rect_stroke(br, 6.0, Stroke::new(1.0, EDGE_HOVER), StrokeKind::Inside);
        }
    }
    say(ui, button, &fb, br.center(), Align::Center, if hov { th::TEXT } else { LABEL }, bw, 0.0);
    if !status.is_empty() {
        let sx = br.right() + 10.0;
        say(ui, status, &inter(12.0, false), Pos2::new(sx, mid), Align::Min, th::TEXT_DIM, (r.right() - sx).max(1.0), 0.0);
    }
    let cut = say(ui, label, &inter(12.5, false), Pos2::new(r.left(), mid), Align::Min, name_col(ui.rect_contains_pointer(r)), nw, 0.0).1;
    if cut {
        resp = resp.on_hover_text(label);
    }
    resp
}

// ---------------------------------------------------------------- tabs, buttons, words

/// Tabs: a switch in a well, the chosen tab filled with the accent (`items`: each tab's value
/// and words). Each tab's response (for its hover text).
pub fn tabs<T: PartialEq + Clone>(ui: &mut Ui, sel: &mut T, items: &[(T, &str)], a: Color32) -> Vec<Response> {
    let f = inter(12.5, true);
    let ws: Vec<f32> = items.iter().map(|(_, l)| text_w(ui, l, &f) + 24.0).collect();
    let h = 28.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ws.iter().sum::<f32>() + 6.0, h), Sense::hover());
    ui.painter().rect_filled(rect, 9.0, WELL);
    let mut x = rect.left() + 3.0;
    let mut out = Vec::with_capacity(items.len());
    for (i, (v, l)) in items.iter().enumerate() {
        let r = Rect::from_min_size(Pos2::new(x, rect.top() + 3.0), Vec2::new(ws[i], h - 6.0));
        let resp = ui.interact(r, ui.scope_id().with(("tab", i)), Sense::click());
        let on = *sel == *v;
        if on {
            ui.painter().rect_filled(r, 6.5, a);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, 6.5, HOVER);
        }
        // (dark words on the accent, as on a module's header)
        let col = if on {
            th::HEAD_TEXT
        } else if resp.hovered() {
            th::TEXT
        } else {
            LABEL
        };
        say(ui, l, &f, r.center(), Align::Center, col, ws[i], 0.0);
        if resp.clicked() {
            *sel = v.clone();
        }
        x += ws[i];
        out.push(resp);
    }
    out
}

/// The right column's tabs (the receiver's accent), and the space under them.
pub fn tab_row<T: PartialEq + Clone>(ui: &mut Ui, sel: &mut T, items: &[(T, &str)]) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        tabs(ui, sel, items, RX_ACCENT);
    });
    ui.add_space(8.0);
}

/// A button's width.
fn button_w(ui: &Ui, label: &str) -> f32 {
    text_w(ui, label, &inter(12.5, true)) + 16.0
}

/// Buttons together in a well (the top bar's): each one's response.
pub fn buttons(ui: &mut Ui, labels: &[&str]) -> Vec<Response> {
    let ws: Vec<f32> = labels.iter().map(|l| button_w(ui, l)).collect();
    let inner = ws.iter().sum::<f32>() + 2.0 * (labels.len().max(1) - 1) as f32;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(inner + 6.0, 28.0), Sense::hover());
    ui.painter().rect_filled(rect, 9.0, WELL);
    let mut x = rect.left() + 3.0;
    let mut out = Vec::with_capacity(labels.len());
    for (i, l) in labels.iter().enumerate() {
        let r = Rect::from_min_size(Pos2::new(x, rect.top() + 3.0), Vec2::new(ws[i], 22.0));
        let resp = ui.interact(r, ui.scope_id().with(("button", *l)), Sense::click());
        let p = ui.painter();
        if resp.is_pointer_button_down_on() {
            p.rect_filled(r, 4.5, PRESS);
        } else if resp.hovered() {
            p.rect_filled(r, 4.5, HOVER);
        }
        say(ui, l, &inter(12.5, true), r.center(), Align::Center, if resp.hovered() { th::TEXT } else { LABEL }, ws[i], 0.0);
        x += ws[i] + 2.0;
        out.push(resp);
    }
    out
}

/// The width `buttons` takes.
fn buttons_w(ui: &Ui, labels: &[&str]) -> f32 {
    labels.iter().map(|l| button_w(ui, l)).sum::<f32>() + 2.0 * (labels.len().max(1) - 1) as f32 + 6.0
}

/// An on / off inline (Bypass, the closed captions): a switch filled with the accent when on,
/// then its words.
pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str, a: Color32) -> Response {
    let f = inter(12.5, false);
    let tw = text_w(ui, label, &f);
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(22.0 + 8.0 + tw, 24.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.12);
    switch(ui.painter(), Pos2::new(rect.left() + 11.0, rect.center().y), 22.0, 12.0, t, a);
    say(ui, label, &f, Pos2::new(rect.left() + 30.0, rect.center().y), Align::Min, if resp.hovered() || *on { th::TEXT } else { WORDS }, tw + 2.0, 0.0);
    resp
}

/// Words about a panel (dim, wrapped).
pub fn note(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(egui::RichText::new(text).font(inter(12.0, false)).color(th::TEXT_DIM)).wrap());
}

/// A module's own buttons (in a well) and what they hold (dim, one line, cut short): each
/// button's response.
pub fn action_row(ui: &mut Ui, labels: &[&str], what: &str) -> Vec<Response> {
    let mut out = Vec::new();
    ui.horizontal_wrapped(|ui| {
        ui.set_row_height(28.0);
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
        out = buttons(ui, labels);
        if !what.is_empty() {
            ui.add_space(4.0);
            ui.add(egui::Label::new(egui::RichText::new(what).font(inter(12.0, false)).color(th::TEXT_DIM)).truncate());
        }
    });
    ui.add_space(4.0);
    out
}

// ---------------------------------------------------------------- the inspector's header

/// What the inspector's buttons asked for.
#[derive(Default)]
pub struct Acts {
    pub reset: bool,
    pub dup: bool,
    pub del: bool,
}

const SYNC_HELP: &str = "What this module does to the sync of its main input: affect everything (break the sync on purpose), keep the sync pulses (detected on the signal), or keep sync and the blanking intervals.";

/// The module's title (at most `max_w` wide): its name in the accent, then what its
/// parenthesis says, dim; its help under the pointer.
fn title(ui: &mut Ui, text: &str, a: Color32, help: &str, max_w: f32) {
    let (name, desc) = th::split_title(text);
    let (fname, fdesc) = (inter(14.0, true), inter(12.5, false));
    let nw = text_w(ui, &name, &fname).min(max_w);
    let dw = desc.as_ref().map_or(0.0, |d| (text_w(ui, d, &fdesc) + 7.0).min((max_w - nw).max(0.0)));
    let (r, resp) = ui.allocate_exact_size(Vec2::new(nw + dw, 26.0), Sense::hover());
    let y = r.center().y;
    let (nr, _) = say(ui, &name, &fname, Pos2::new(r.left(), y), Align::Min, a, nw + 1.0, 0.0);
    if let Some(d) = desc {
        if dw > 20.0 {
            say(ui, &d, &fdesc, Pos2::new(nr.right() + 7.0, y), Align::Min, th::TEXT_DIM, dw - 7.0, 0.0);
        }
    }
    resp.on_hover_text(help);
}

/// The inspector's header: the Settings / Help tabs, the module's title, Bypass, its sync (a
/// module with a main input: `sync`), Reset / Duplicate / Delete at the right end (on a line of
/// their own when the panel is too narrow). The accent `a`: the module's category colour.
#[allow(clippy::too_many_arguments)]
pub fn inspector_head(ui: &mut Ui, info: &mut bool, name: &str, help: &str, a: Color32, bypass: &mut bool, sync: Option<&mut usize>, sync_opts: &[&str], id: Id) -> Acts {
    let mut acts = Acts::default();
    let labels = ["Reset", "Duplicate", "Delete"];
    let take = |r: Vec<Response>, acts: &mut Acts| {
        acts.reset |= r[0].clicked();
        acts.dup |= r[1].clicked();
        acts.del |= r[2].clicked();
    };
    let mut later = false;
    // (wrapped: in a narrow panel what does not fit goes on to the next line, nothing is cut off;
    // every item centred on a 28-point line, the tabs' height)
    ui.horizontal_wrapped(|ui| {
        ui.set_row_height(28.0);
        ui.spacing_mut().item_spacing = Vec2::new(0.0, 4.0);
        // ((v0.8.161) "Module" → "Help": the module's help page, its title)
        let t = tabs(ui, info, &[(false, "Settings"), (true, "Help")], a);
        t[1].clone().on_hover_text("What this module does and what each of its settings is; its title");
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.add_space(8.0);
        let max_w = (ui.max_rect().width() * 0.4).max(80.0);
        title(ui, name, a, help, max_w);
        ui.add_space(4.0);
        toggle(ui, bypass, "Bypass", a);
        if let Some(s) = sync {
            dropdown(ui, id.with("sync"), 180.0, s, sync_opts).on_hover_text(SYNC_HELP);
        }
        // (what is left of this line: in a wrapped row egui's available width is the whole line's)
        let bw = buttons_w(ui, &labels);
        let room = ui.max_rect().right() - ui.cursor().left() - bw;
        if room >= 0.0 {
            ui.add_space(room);
            take(buttons(ui, &labels), &mut acts);
        } else {
            later = true;
        }
    });
    if later {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let room = ui.available_width() - buttons_w(ui, &labels);
            if room > 0.0 {
                ui.add_space(room);
            }
            take(buttons(ui, &labels), &mut acts);
        });
    }
    ui.add_space(8.0);
    acts
}

// ---------------------------------------------------------------- the receiver

/// The damage row: how far the random sliders stray.
fn damage_row(ui: &mut Ui, damage: &mut f32) {
    let w = crate::ui_kit::row_width(ui).min(crate::ui_kit::LIST_MAX);
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, ROW_H), Sense::hover());
    let id = ui.scope_id().with("damage");
    number(
        ui,
        r,
        id,
        "Damage (how far the random sliders stray)",
        Num { v: damage, sc: Scale { lo: 0.0, hi: 1.0, log: false, integral: false }, unit: "", decimals: Some(2), default: 0.3, fixed: None },
        RX_ACCENT,
    );
}

const RANDOM_HELP: &str = "Random receiver settings: toggles and lists anything, sliders by the damage below (input selector kept)";

/// The Receiver tab's own controls: Reset receiver and Random settings, the closed captions, the
/// damage. (reset, random) asked.
pub fn receiver_head(ui: &mut Ui, cc: &mut bool, damage: &mut f32) -> (bool, bool) {
    let mut acts = (false, false);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let b = buttons(ui, &["Reset receiver", "Random settings"]);
        let random = b[1].clone().on_hover_text(RANDOM_HELP).clicked();
        acts = (b[0].clicked(), random);
        ui.add_space(8.0);
        toggle(ui, cc, "Show decoded closed captions", RX_ACCENT);
    });
    ui.add_space(6.0);
    damage_row(ui, damage);
    ui.add_space(4.0);
    acts
}

/// A TV window's randomiser: Random settings, the damage under it. Whether it was clicked.
pub fn random_row(ui: &mut Ui, damage: &mut f32) -> bool {
    let go = buttons(ui, &["Random settings"]).remove(0).on_hover_text(RANDOM_HELP).clicked();
    ui.add_space(4.0);
    damage_row(ui, damage);
    ui.add_space(4.0);
    go
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::Cell;

    thread_local! {
        /// (v0.8.159) forces `rows_idle` (the test: every row built or none left out)
        pub(crate) static FORCE_IDLE: Cell<Option<bool>> = const { Cell::new(None) };
    }

    /// (v0.8.159) A list whose rows are all out of view, built with and without leaving them
    /// out: the same values afterwards (out-of-range numbers and depths clamped, on / offs and
    /// choices normalised), the same "changed", the same next automatic id and the same height.
    #[test]
    fn rows_out_of_view_left_out_as_built() {
        let opts: &'static [&'static str] = &["a", "b", "c"];
        let mk = || {
            let mut v = vec![
                Param::float("f0", "F0", 0.0, 1.0, 0.5, ""),
                Param::float("f1", "F1", -2.0, 3.0, 0.5, "V"),
                Param::int("i0", "I0", 0, 10, 3).in_group("Group"),
                Param::toggle("b0", "B0", false).in_group("Group"),
                Param::choice("c0", "C0", opts, 1).in_group("Group"),
                Param::log("f2", "F2", 0.1, 100.0, 1.0, "Hz"),
                Param::float("r", "R", 0.0, 1.0, 0.5, ""),
                Param::float("g", "G", 0.0, 1.0, 0.5, ""),
                Param::float("bb", "B", 0.0, 1.0, 0.5, ""),
                Param::float("f3", "F3", 0.0, 1.0, 0.5, "").in_group("Other"),
                Param::float("f4", "F4", 0.0, 1.0, 0.5, ""),
            ];
            // out of range, odd values
            let odd = [7.0, -5.0, 12.4, 0.7, 1.6, 0.05, 2.0, f32::NAN, -0.0, 1.0, 0.1];
            for (p, x) in v.iter_mut().zip(odd) {
                p.value = x;
            }
            v
        };
        let run = |idle: bool| {
            let ctx = egui::Context::default();
            crate::patch_ui::theme::install_fonts(&ctx, 0);
            let mut ps = mk();
            let mut pinned = vec![false; ps.len()];
            let mut depth = vec![0.0f32; ps.len()];
            depth[1] = 3.0;
            depth[5] = -7.5;
            let mods = [1u16, 5];
            let mut trio = vec![false; ps.len()];
            trio[6] = true;
            let fixed = vec![None; ps.len()];
            let mut out = (false, Id::NULL, Rect::NOTHING);
            let input = || egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))), ..Default::default() };
            for pass in 0..3 {
                FORCE_IDLE.with(|c| c.set(Some(idle && pass == 2)));
                ctx.run_ui(input(), |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        // nothing of the list in view
                        ui.set_clip_rect(Rect::from_min_size(Pos2::new(0.0, 5000.0), Vec2::splat(10.0)));
                        let e = Extra { pinned: &mut pinned, depth: &mut depth, mods: &mods, trio: &trio, fixed: &fixed, base: 0, help: None };
                        let ch = rows(ui, &mut ps, "t", Some(e), Color32::GRAY);
                        out = (ch, ui.next_auto_id(), ui.min_rect());
                    });
                })
                .drop_without_applying_deltas();
                if pass < 2 {
                    // (the first passes: fonts in, the values normalised; the last pass starts
                    // from the odd values again)
                    ps = mk();
                    depth[1] = 3.0;
                    depth[5] = -7.5;
                }
            }
            FORCE_IDLE.with(|c| c.set(None));
            (out, ps.iter().map(|p| p.value.to_bits()).collect::<Vec<_>>(), depth.iter().map(|d| d.to_bits()).collect::<Vec<_>>())
        };
        let (a, av, ad) = run(false);
        let (b, bv, bd) = run(true);
        assert_eq!(a, b);
        assert_eq!(av, bv);
        assert_eq!(ad, bd);
        // (the clamp did something: the test means something)
        assert!(a.0);
    }
}

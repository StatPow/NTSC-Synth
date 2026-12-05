//! Patch bay editor: a zoomable canvas of modules, knobs and jacks, with
//! cables dragged between jacks.
//!
//! Mouse:
//! * drag a module's title bar to move it; click to select (inspector below);
//! * drag from an output jack (right edge) to an input jack (left edge) or a
//!   knob's modulation jack (small circle at its top-left) to patch;
//!   start from an input jack to patch backwards; drag a patched input to
//!   re-patch (drop on empty space = unplug);
//! * knobs: drag up/down (Shift = fine), double-click = default;
//!   Alt+drag or right-drag = modulation depth of that knob's jack;
//! * right-click a cable: cable settings (physical coax model) / unplug;
//! * right-click the background: add a module there; or drag a module from
//!   the browser on the left onto the canvas;
//! * pan: drag the background (any button); zoom: mouse wheel.
//! Keys: Delete removes the selected module, Ctrl+D duplicates it.

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use ntsc_core::patch::{modules, Category, Desc, Jack, Node, Patch, PortKind, Viz, SYNC_MODES};
use ntsc_core::stage::{ParamKind, ParamSet};
use ntsc_core::standard::Standard;
use std::collections::HashMap;

#[path = "patch_faces.rs"]
mod faces;
/// (v0.8.152) the module browser (the left strip)
#[path = "patch_browser.rs"]
pub(crate) mod browser;
/// (v0.8.144) the patch bay's look: colours, fonts, jacks, knobs, fields, metro cables
#[path = "patch_theme.rs"]
pub(crate) mod theme;
/// (P6) the RF field's face: the scene editor
#[path = "rf_face.rs"]
mod rf_face;
/// (v0.8.114) the Cable TV plant's face: its settings along the chain, its figures and graphs
#[path = "catv_face.rs"]
mod catv_face;
#[path = "vcr_face.rs"]
mod vcr_face;
/// (v0.8.127) the LaserDisc player's face
#[path = "ld_face.rs"]
mod ld_face;
/// (v0.8.130) the satellite FM link's face
#[path = "sat_face.rs"]
mod sat_face;
/// (v0.8.131) the time-base corrector's face
#[path = "tbc_face.rs"]
mod tbc_face;
/// (v0.8.133) the vision mixer's face
#[path = "mixer_face.rs"]
mod mixer_face;
/// (v0.8.135) the coax cable's face
#[path = "coax_face.rs"]
mod coax_face;
/// (v0.8.136) the RF link's face
#[path = "rflink_face.rs"]
mod rflink_face;

/// (v0.8.116) Modules with a face of their own (every setting on it): the cable plant's, the
/// VCR's, the LaserDisc's, (v0.8.130) the satellite link's, (v0.8.131) the TBC's, (v0.8.133)
/// the vision mixer's, (v0.8.135) the coax cable's. Their captions and words for some values (the vision mixer's knob words
/// read its live values: `mixer_face::value_text` at the knob); (v0.8.132) the proc amp's, on the
/// plain face.
/// (v0.8.159) A knob's caption from its setting's words `src`: in capitals, ten characters at
/// most, "…" included (v0.8.144) — made once per caption and kept (every knob made it every
/// frame until v0.8.158), handed to `f`. Keyed by where the words are: they are static.
fn knob_caption(src: &'static str, f: impl FnOnce(&str)) {
    thread_local! {
        static CAPS: std::cell::RefCell<HashMap<(usize, usize), String>> = std::cell::RefCell::new(HashMap::new());
    }
    CAPS.with(|m| {
        let mut m = m.borrow_mut();
        let lbl = m.entry((src.as_ptr() as usize, src.len())).or_insert_with(|| {
            let mut lbl = src.to_uppercase();
            if lbl.chars().count() > 10 {
                lbl = lbl.chars().take(9).collect::<String>().trim_end().to_string() + "…";
            }
            lbl
        });
        f(lbl)
    })
}

/// (v0.8.159) `resp.on_hover_text(text())` with the words made only when they are needed: the
/// tooltip shown (egui's `on_hover_text` is this same `on_hover_ui`: the width set, a label),
/// or a screen reader on (then `on_hover_text` itself: it also names the widget for it).
pub(crate) fn hover_with(resp: egui::Response, text: impl FnOnce() -> String) -> egui::Response {
    if resp.ctx.has_accesskit_node(resp.id) {
        return resp.on_hover_text(text());
    }
    resp.on_hover_ui(|ui| {
        ui.set_max_width(ui.spacing().tooltip_width);
        ui.add(egui::Label::new(text()));
    })
}

fn face_label(id: &str, key: &str) -> Option<&'static str> {
    match id {
        "catv" => catv_face::short_label(key),
        "vcr" => vcr_face::short_label(key),
        "laserdisc" => ld_face::short_label(key),
        "satellite" => sat_face::short_label(key),
        "tbc" => tbc_face::short_label(key),
        "switcher" => mixer_face::short_label(key),
        "coax" => coax_face::short_label(key),
        "rf" => rflink_face::short_label(key),
        // (v0.8.136) the SDR's Band knobs: captions that fit their cells (the setting's own
        // name on hover)
        "sdr" => Some(match key {
            "noise" => "Noise floor",
            "imp_rate" => "Impulses",
            "imp_db" => "Imp. level",
            "spurs" => "Spurs",
            "spur_db" => "Spur level",
            "dc_db" => "DC spike",
            "iq_db" => "I/Q image",
            "mp_us" => "Echo delay",
            "mp_db" => "Echo level",
            "mp_dop" => "Doppler",
            "mp_flut" => "Flutter",
            "mp_flut_hz" => "Flut. rate",
            "fade" => "Fading",
            "fade_hz" => "Fade rate",
            "rf_gain" => "RF gain",
            "adc_bits" => "ADC bits",
            _ => return None,
        }),
        // (v0.8.132) the proc amp's knobs on the plain face: captions that fit their cells
        "procamp" => Some(match key {
            "gain" => "Video",
            "black" => "Black",
            "chroma" => "Chroma",
            "hue" => "Hue",
            "sync" => "Sync",
            "burst" => "Burst",
            "white_clip" => "White clip",
            "black_clip" => "Black clip",
            "regen" => "Regenerate",
            _ => return None,
        }),
        _ => None,
    }
}
fn face_value(id: &str, key: &str, v: f32) -> Option<String> {
    match id {
        "catv" => catv_face::value_text(key, v),
        "vcr" => vcr_face::value_text(key, v),
        "laserdisc" => ld_face::value_text(key, v),
        "satellite" => sat_face::value_text(key, v),
        "tbc" => tbc_face::value_text(key, v),
        "coax" => coax_face::value_text(key, v),
        "rf" => rflink_face::value_text(key, v),
        // (the clips at their ends are off: 150 / −50 IRE)
        "procamp" if (key == "white_clip" && v >= 149.9) || (key == "black_clip" && v <= -49.9) => Some("off".into()),
        // (v0.8.136) the SDR's Band knobs at the settings where the band has none of it (the
        // DC spike and the I/Q image at their −140 floor, as the receiver switches them off)
        "sdr" => match key {
            "imp_rate" | "mp_us" | "mp_flut" | "fade" if v <= 0.0 => Some("off".into()),
            "spurs" if v < 0.5 => Some("none".into()),
            "dc_db" if v <= -139.9 => Some("off".into()),
            "iq_db" if v <= -139.0 => Some("off".into()),
            "adc_bits" => Some(format!("{} bit", v.round() as i32)),
            _ => None,
        },
        _ => None,
    }
}

const W: f32 = 236.0;
const HEAD: f32 = 22.0;
const ROW: f32 = 17.0;
const CELL_W: f32 = (W - 8.0) / 4.0;
const CELL_H: f32 = 64.0;
const LINE_H: f32 = 22.0;
const JACK_R: f32 = 5.5;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum JackId {
    Out(u16),
    In(u16),
    Param(u16),
}

/// A cable being dragged: from an output (towards an input), or from an
/// input / parameter jack (towards an output).
#[derive(Clone, Copy, Debug)]
enum Drag {
    FromOut(u32, u16),
    FromIn(u32, Jack),
}

pub struct PatchUi {
    pub scene: Rect,
    pub sel: Option<u32>,
    drag: Option<Drag>,
    /// Module descriptions by kind (shared: cheap to hand out per frame).
    descs: HashMap<String, std::sync::Arc<Desc>>,
    /// Debug load per node: share (%) of the whole frame's processing time
    /// (patch + receiver) and whether it is a loop member (loop time shared).
    pub perf: HashMap<u32, (f32, bool)>,
    /// Sources loading a file into RAM: (fraction done, seconds left).
    pub src_loading: HashMap<u32, (f32, Option<f64>)>,
    /// Share (%) per physical cable (cable index).
    pub cable_perf: HashMap<usize, f32>,
    /// Per node: its standard (only filled when the patch uses several).
    pub node_sys: HashMap<u32, ntsc_core::standard::System>,
    /// Visualiser displays per node.
    viz: HashMap<u32, VizState>,
    /// Graphical EQs: selected band per node; their graph areas on screen
    /// (last frame: the mouse wheel over them sets a band's width instead of
    /// moving the canvas) and the wheel taken for them this frame.
    eq_sel: HashMap<u32, usize>,
    eq_curves: HashMap<u32, EqCurves>,
    eq_rects: Vec<Rect>,
    eq_scroll: f32,
    /// (P6) RF field faces: the editor per node (tool, selection, view, undo); the pointer is
    /// over one this frame (its keys: Delete / Backspace edit the scene, not the patch)
    rf_ed: HashMap<u32, rf_face::RfEd>,
    rf_hover: bool,
    jacks: HashMap<(u32, JackId), Pos2>,
    /// (v0.8.144) Jacks drawn this frame, painted after the cables (a cable ends in its jack's
    /// ring): (module, position, patched, hovered, kind); modulation jacks: (module, position,
    /// patched, hovered).
    jack_vis: Vec<(u32, Pos2, bool, bool, PortKind)>,
    pjack_vis: Vec<(u32, Pos2, bool, bool)>,
    /// Module rectangles of the last drawn frame (cable routing obstacles).
    node_rects: Vec<Rect>,
    /// Routed signal cables by cable index.
    routes: HashMap<usize, Route>,
    /// Background right-click: (scene pos, screen pos).
    add_at: Option<(Pos2, Pos2)>,
    /// set on the frame the add menu opens (so its own click does not close it)
    add_new: bool,
    /// Module being moved: (node, unsnapped position) — Shift snaps the
    /// shown position to a cable alignment while this keeps the raw drag.
    move_raw: Option<(u32, [f32; 2])>,
    /// Cable settings window: the cable's ends (an index would go stale
    /// when cables are removed or re-patched).
    cable_win: Option<((u32, u16), (u32, Jack))>,
    /// A cable took this frame's right click (the canvas then opens no menu).
    cable_clicked: bool,
    pub show_browser: bool,
    /// Modules snap to a grid while moved.
    pub grid: bool,
    /// Node positions at the end of the last canvas frame.
    placed: HashMap<u32, [f32; 2]>,
    /// Grid step (canvas units; default = the jack spacing, so ports of
    /// snapped modules line up).
    pub grid_size: f32,
    /// Signal cables run around modules (off: straight over them).
    pub cable_route: bool,
    /// Knob drag: screen pixels for a full sweep, and how much finer Shift is.
    pub knob_px: f32,
    pub knob_fine: f32,
    /// Knob glide time constant (ms): the value follows the hand with this
    /// lag (0 = straight to the mouse).
    pub knob_smooth: f32,
    /// (v0.8.145) The patch bay's font (an index into `font_names`), glyph hinting and sub-pixel
    /// glyph positions (Patch settings); `text_set`: what is in effect.
    pub font: usize,
    pub font_hint: bool,
    pub font_subpx: bool,
    text_set: (usize, bool, bool),
    /// Knobs gliding towards where the mouse put them: (node, parameter,
    /// 0 = value / 1 = modulation depth) → animation.
    knob_anim: HashMap<(u32, usize, u8), KnobAnim>,
    /// SDR: frequencies / widths gliding to where the hand put them (as
    /// the knobs glide), per (node, parameter key).
    sdr_glide: HashMap<(u32, &'static str), Glide>,
    /// Inspector tab: false = Settings, true = Module (title, description, caption).
    insp_info: bool,
    /// (v0.8.161) The Help tab's place, its flash, its pictures.
    help: crate::help::HelpUi,
    /// (v0.8.126) A module's file dialog (a Source's file or folder, an audio file) runs on a
    /// thread of its own, as the recorder's: its answer (node, path) waits here for
    /// `apply_picks`; one open at a time. A dialog held on the UI thread stopped the window for
    /// as long as it was open (the owner's hiccup logs: 5.5 s and 7.6 s, the programme's fields
    /// dropped meanwhile).
    picked: std::sync::Arc<std::sync::Mutex<Option<(u32, String)>>>,
    picking: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Live video source discovery (Syphon stays on this UI thread).
    pub external_inputs: ntsc_core::external_io::InputCatalog,
    /// A TV (not the first) whose window is to be shown / that is to take
    /// the main receiver's settings (the app does it).
    pub tv_show: Option<u32>,
    pub tv_copy_main: Option<u32>,
    /// The standard the faces draw for (the patch's, kept in step by the app: v0.8.115, it
    /// stayed the one the app started in).
    pub std: Standard,
    /// A drag just started on an input: pick up its cable if it has one.
    pick: bool,
    /// Open face drop-down: node, parameter, the field's rect on screen.
    choice_pop: Option<(u32, usize, Rect)>,
    choice_new: bool,
    /// Open colour picker of a hue knob: node, parameter, the knob cell's
    /// rect on screen (see `hue_popup`).
    hue_pop: Option<(u32, usize, Rect)>,
    hue_new: bool,
    /// Preset choice last seen per node (3×3 convolution, cosine palettes):
    /// a change loads the preset's coefficients into the knobs.
    preset_seen: HashMap<u32, usize>,
    /// SDR: receiver mode last seen per (node, receiver): a change sets the
    /// mode's usual filter width; the receiver a click on the band tunes.
    sdr_mode_seen: HashMap<(u32, usize), usize>,
    sdr_sel: HashMap<u32, usize>,
    /// 3×3 convolution coefficient being typed: (node, cell, text).
    conv_edit: Option<(u32, usize, String)>,
    /// Font list filter (inspector).
    font_filter: String,
    /// Font list open on a text module: (node, the font chosen before the
    /// hover preview started).
    font_preview: Option<(u32, String)>,
    /// Cables moved together (Ctrl while starting a drag: R, G, B = 3).
    group: u16,
    /// Group drag from outputs: the source of each cable, aligned with the
    /// inputs they will land on (None = no cable in that slot).
    drag_srcs: Vec<Option<(u32, u16)>>,
    /// Group drag from inputs: the R, G, B inputs (in that order).
    drag_dsts: Vec<u16>,
    /// A Ctrl drag just started: find its R, G, B ports (needs the patch).
    group_resolve: bool,
    /// (v0.8.138) The module browser's tab: false Digital, true Analog
    /// (`modules::domains`).
    browser_analog: bool,
    /// (v0.8.159) The browser's list of modules for its tab (`browser_analog`), kept from frame
    /// to frame (not kept while a module's description could not be made: built every frame).
    browser_mine: Option<(bool, Vec<(&'static str, &'static str, Category)>)>,
}

/// A cached cable route: keys of its ends (+ margin), of the module
/// rectangles near it and of all module rectangles when last checked; its
/// corners ((v0.8.144) bundled and given their metro corners as they are drawn).
struct Route {
    ends: u64,
    win: u64,
    all: u64,
    pts: std::sync::Arc<[Pos2]>,
}

/// Hash of the module rectangles (those meeting `win`, or all).
fn rects_hash(rects: &[Rect], win: Option<Rect>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for r in rects.iter().filter(|r| win.is_none_or(|w| r.intersects(w))) {
        for v in [r.min.x, r.min.y, r.max.x, r.max.y] {
            v.to_bits().hash(&mut h);
        }
    }
    h.finish()
}

fn cat_color(c: Category) -> Color32 {
    // ((v0.8.144) the theme's vivid hues; the browser's headings take them too)
    theme::cat(c)
}

/// Band cables (radio bands, `PortKind::Band`): violet and thicker than
/// signal cables; red when they join two standards (they carry nothing).
const BAND_COL: Color32 = Color32::from_rgb(170, 120, 255);
const BAND_BAD: Color32 = Color32::from_rgb(235, 70, 70);

/// What a band cable from node `a` (output) to node `b` does to the band,
/// for its label: None when the reader takes it as it is. Both ends' band
/// is read from their "start" (MHz) / "rate" (×2 / ×3 / ×4) settings and
/// standards (`fs`: their video rates; None = another standard).
fn band_link_text(a: &Node, b: &Node, fs: Option<(f64, f64)>) -> Option<String> {
    let Some((fa, fb)) = fs else { return Some("different standards: no band".into()) };
    if (fa - fb).abs() > 1e-6 * fa {
        return Some("different standards: no band".into());
    }
    let band = |n: &Node| -> Option<(usize, f64)> {
        let r = [2usize, 3, 4][n.params.idx("rate").min(2)];
        let st = n.params.0.iter().find(|p| p.key == "start")?.value as f64;
        Some((r, ntsc_core::patch::band::centre_of(st, fa, r)))
    };
    let ((ra, ca), (rb, cb)) = (band(a)?, band(b)?);
    let mut parts = Vec::new();
    if ra != rb {
        parts.push(format!("×{ra} → ×{rb}"));
    }
    if (ca - cb).abs() > 1e3 {
        parts.push(format!("{:+.2} MHz", (ca - cb) / 1e6));
    }
    let real = b.params.0.iter().any(|p| p.key == "aa" && p.value >= 0.5);
    if parts.is_empty() && !real {
        return None;
    }
    if real {
        parts.push("real anti-alias".into());
    }
    Some(format!("{} · {:.0} µs", parts.join(", "), ntsc_core::patch::band::delay_s(if fa > 15e6 { 1136 } else { 910 }, fa) * 1e6))
}

fn cable_color(id: u32, port: u16) -> Color32 {
    // ((v0.8.144) the theme's metro-line colours; red, green and blue are the R, G, B and Y, Pb,
    // Pr trios' (`trio_color`) alone: a green cable is a G or a Y, not a sound lead beside them)
    // (a mixing hash (splitmix64's finaliser): `id·7 + port·3` over five colours gave the
    // demo patch's three sound and picture leads the same grey)
    const FREE: [usize; 5] = [0, 4, 5, 6, 7];
    let mut h = ((id as u64) << 16) | port as u64;
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    theme::CABLES[FREE[(h % FREE.len() as u64) as usize]]
}

/// (v0.8.144) The cable colour of an output that is one of an R, G, B or a Y, Pb, Pr trio: its
/// channel's, as component leads are coloured (R red, G green, B blue; Y green, Pb blue, Pr
/// red) — a hashed colour gave the G output a red cable. A trio as `rgb_ports` finds one (keys
/// with a shared prefix ending in r / g / b, or labels ending in "(R)" / "(G)" / "(B)"), or the
/// component keys "y_comp", "pb", "pr". None: not one of a trio.
fn trio_color(outs: &[ntsc_core::patch::Port], port: u16) -> Option<Color32> {
    let me = outs.get(port as usize)?;
    let has = |k: &str| outs.iter().any(|q| q.key == k);
    let (red, green, blue) = (theme::CABLES[2], theme::CABLES[3], theme::CABLES[1]);
    let comp = has("y_comp") && has("pb") && has("pr");
    match me.key {
        "y_comp" if comp => return Some(green),
        "pb" if comp => return Some(blue),
        "pr" if comp => return Some(red),
        _ => {}
    }
    if let Some(pre) = me.key.strip_suffix(['r', 'g', 'b']) {
        if ['r', 'g', 'b'].iter().all(|c| has(&format!("{pre}{c}"))) {
            return Some(match me.key.chars().last() {
                Some('r') => red,
                Some('g') => green,
                _ => blue,
            });
        }
    }
    let lab = |c: &str| outs.iter().any(|q| q.label.ends_with(&format!("({c})")));
    if lab("R") && lab("G") && lab("B") {
        for (c, col) in [("R", red), ("G", green), ("B", blue)] {
            if me.label.ends_with(&format!("({c})")) {
                return Some(col);
            }
        }
    }
    None
}

/// (v0.8.144) The room (canvas units) each port's label has on its row: an input's label runs
/// right from its jack, an output's left, up to the module's edge, the next jack in its way, or
/// — where an input's and an output's labels face each other — their share of the gap between
/// them (the shorter keeps all it needs, the longer the rest; half each when both are long).
/// `menus`: controls on the module's port rows (the SDR's modulation menus) — the inputs'
/// labels end at the first x, the outputs' at the second.
fn port_rooms(p: &egui::Painter, lay: &Lay, ins: &[String], outs: &[String], menus: Option<(f32, f32)>) -> (Vec<f32>, Vec<f32>) {
    const OFF: f32 = 10.0;
    const GAP: f32 = 8.0;
    let w = |t: &str| theme::width(p, t, theme::mono(10.0));
    // every jack on the module: (x, y, input)
    let jacks: Vec<(f32, f32, bool)> = lay.ins.iter().map(|q| (q.x, q.y, true)).chain(lay.outs.iter().map(|q| (q.x, q.y, false))).collect();
    let same_row = |y: f32, oy: f32| (y - oy).abs() < 1.0;
    let mut r_in: Vec<f32> = Vec::with_capacity(ins.len());
    for (i, q) in lay.ins.iter().enumerate() {
        let start = q.x + OFF;
        let mut end = menus.map_or(lay.rect.max.x - 6.0, |m| m.0);
        for (k, &(ox, oy, o_in)) in jacks.iter().enumerate() {
            if !same_row(q.y, oy) || ox <= q.x + 1.0 {
                continue;
            }
            if o_in {
                end = end.min(ox - GAP);
            } else {
                // an output's label coming this way
                let o = k - lay.ins.len();
                let g = (ox - OFF) - start - GAP;
                let (a, b) = (w(&ins[i]), w(outs.get(o).map_or("", |s| s.as_str())));
                let mine = if a + b <= g || a <= 0.5 * g { a.min(g) } else if b <= 0.5 * g { g - b } else { 0.5 * g };
                end = end.min(start + mine.max(0.0));
            }
        }
        r_in.push((end - start).max(0.0));
    }
    let mut r_out: Vec<f32> = Vec::with_capacity(outs.len());
    for (o, q) in lay.outs.iter().enumerate() {
        let start = q.x - OFF;
        let mut end = menus.map_or(lay.rect.min.x + 6.0, |m| m.1);
        for (k, &(ox, oy, o_in)) in jacks.iter().enumerate() {
            if !same_row(q.y, oy) || ox >= q.x - 1.0 {
                continue;
            }
            if !o_in {
                end = end.max(ox + GAP);
            } else {
                let g = start - (ox + OFF) - GAP;
                let (a, b) = (w(&outs[o]), w(ins.get(k).map_or("", |s| s.as_str())));
                let mine = if a + b <= g || a <= 0.5 * g { a.min(g) } else if b <= 0.5 * g { g - b } else { 0.5 * g };
                end = end.max(start - mine.max(0.0));
            }
        }
        r_out.push((start - end).max(0.0));
    }
    (r_in, r_out)
}

/// (v0.8.145) The words under a face's knob: a face's own (Cable TV, VCR, vision mixer…), the
/// words its module's other settings fix (`fixed`), an integer setting's number, a stepped knob's
/// step as a whole number ("96 kbps": its steps are whole numbers), else the number in its unit
/// (`fmt_val_p`; `extra`: more decimals while fine-adjusting). `sw`: the vision mixer's mode and
/// live values.
fn knob_value_text(kind: &str, p: &ntsc_core::stage::Param, fixed: Option<String>, stepped: bool, sw: (usize, Option<&[f32]>), extra: usize) -> String {
    let unit = match p.kind {
        ParamKind::Float { unit, .. } => unit,
        _ => "",
    };
    if kind == "switcher" {
        if let Some(t) = mixer_face::value_text(p.key, p.value, sw.0, sw.1) {
            return t;
        }
    } else if let Some(t) = fixed.or_else(|| face_value(kind, p.key, p.value)) {
        return t;
    }
    if matches!(p.kind, ParamKind::Int { .. }) || (stepped && extra == 0) {
        let n = format!("{}", p.value.round() as i64);
        return if unit.is_empty() { n } else { format!("{n} {unit}") };
    }
    // (fine-adjusting: every decimal, on a backing where it runs past the cell)
    if extra > 0 {
        return fmt_val_p(p.value, unit, extra);
    }
    fmt_val_fit(p.value, unit, 10)
}

/// Knob value text; `extra` = more decimals (fine adjustment).
fn fmt_val_p(v: f32, unit: &str, extra: usize) -> String {
    let (x, u) = scale_unit(v, unit);
    if u.is_empty() && x != 0.0 && x.abs() < 1e-3 {
        return format!("{x:.p$e}", p = 1 + extra);
    }
    let s = format!("{x:.d$}", d = decimals(x) + extra);
    if u.is_empty() { s } else { format!("{s} {u}") }
}

/// The decimals a number shows: three significant digits.
fn decimals(x: f32) -> usize {
    let ax = x.abs();
    if ax >= 100.0 {
        0
    } else if ax >= 10.0 {
        1
    } else {
        2
    }
}

/// (v0.8.145) A knob's value in at most `max` characters (a knob's cell holds ten in the value
/// font): as `fmt_val_p`; too long, with one decimal fewer (two significant digits kept); still
/// too long, the number alone — its unit is in the knob's hover text.
fn fmt_val_fit(v: f32, unit: &str, max: usize) -> String {
    let s = fmt_val_p(v, unit, 0);
    if s.chars().count() <= max {
        return s;
    }
    let (x, u) = scale_unit(v, unit);
    let ax = x.abs();
    let d0 = decimals(x);
    let d1 = if ax >= 10.0 { 0 } else if ax >= 1.0 { 1 } else { 2 };
    if d1 < d0 && !u.is_empty() {
        let t = format!("{x:.d1$} {u}");
        if t.chars().count() <= max {
            return t;
        }
    }
    format!("{x:.d0$}")
}

/// A value in the unit it reads best in: frequencies in kHz / MHz, short times in ms / µs / ns,
/// small voltages in mV.
fn scale_unit(v: f32, unit: &str) -> (f32, &str) {
    let a = v.abs();
    // (v0.8.139) short times and small voltages in their own units, tiny plain numbers in
    // powers of ten: they all read "0.00" before; (v0.8.145) Hz/V as Hz ("2000000 Hz/V" did not
    // fit its knob)
    if unit == "Hz" && a >= 1e6 {
        (v / 1e6, "MHz")
    } else if unit == "Hz" && a >= 1e3 {
        (v / 1e3, "kHz")
    } else if unit == "Hz/V" && a >= 1e6 {
        (v / 1e6, "MHz/V")
    } else if unit == "Hz/V" && a >= 1e3 {
        (v / 1e3, "kHz/V")
    } else if unit == "s" && a > 0.0 && a < 1e-6 {
        (v * 1e9, "ns")
    } else if unit == "s" && a > 0.0 && a < 1e-3 {
        (v * 1e6, "µs")
    } else if unit == "s" && a > 0.0 && a < 0.01 {
        (v * 1e3, "ms")
    } else if unit == "V" && a > 0.0 && a < 0.01 {
        (v * 1e3, "mV")
    } else {
        (v, unit)
    }
}

/// Element positions of one module on the canvas.
struct Lay {
    rect: Rect,
    head: Rect,
    ins: Vec<Pos2>,
    outs: Vec<Pos2>,
    port_rows: usize,
    /// (param index, cell rect, jack position, knob? (else a line))
    params: Vec<(usize, Rect, Pos2, bool)>,
    /// Visualisers: the display area.
    viz: Option<Rect>,
}

/// (v0.8.114) The Cable TV plant: its face holds every setting, along its signal chain
/// (`catv_face`), under the ports.
fn face_layout(n: &Node, d: &Desc, (fw, fh): (f32, f32), place: fn(Rect, &ParamSet) -> Vec<(usize, Rect, Pos2, bool)>) -> Lay {
    let o = Pos2::new(n.pos[0], n.pos[1]);
    let w = fw + 8.0;
    let rows = d.ins.len().max(d.outs.len());
    let y = o.y + HEAD + 4.0;
    // (the video jacks on top, the sound's under them, as on every module; v0.8.115 had the
    // video last, over the face's flow lines)
    let mut ins: Vec<Pos2> = (0..d.ins.len()).map(|i| Pos2::new(o.x, y + ROW * (i as f32 + 0.5))).collect();
    let mut outs: Vec<Pos2> = (0..d.outs.len()).map(|i| Pos2::new(o.x + w, y + ROW * (i as f32 + 0.5))).collect();
    // (v0.8.122) the VCR: video, old recording and audio jacks down the edges, the S-Video /
    // component / RGB jacks in a second column each side (in at 30 %, out at 70 % of the
    // width), in the same order both ways
    let rows = if d.id == "vcr" {
        const IF_KEYS: [&str; 8] = ["y", "c", "y_comp", "pb", "pr", "r", "g", "b"];
        let place = |ports: &[ntsc_core::patch::Port], pos: &mut Vec<Pos2>, edge: f32, col: f32| {
            let (mut a, mut b) = (0usize, 0usize);
            for (k, p) in ports.iter().enumerate() {
                let r = if IF_KEYS.contains(&p.key) {
                    b += 1;
                    pos[k].x = o.x + (w * col).round();
                    b - 1
                } else {
                    a += 1;
                    pos[k].x = o.x + edge;
                    a - 1
                };
                pos[k].y = y + ROW * (r as f32 + 0.5);
            }
            a.max(b)
        };
        let ri = place(&d.ins, &mut ins, 0.0, 0.30);
        let ro = place(&d.outs, &mut outs, w, 0.70);
        ri.max(ro)
    } else {
        rows
    };
    let face = Rect::from_min_size(Pos2::new(o.x + 4.0, y + rows as f32 * ROW + 4.0), Vec2::new(fw, fh));
    let params = place(face, &n.params);
    Lay { rect: Rect::from_min_max(o, Pos2::new(o.x + w, face.max.y + 6.0)), head: Rect::from_min_size(o, Vec2::new(w, HEAD)), ins, outs, port_rows: rows, params, viz: Some(face) }
}

fn layout(n: &Node, d: &Desc) -> Lay {
    if d.id == "catv" {
        return face_layout(n, d, (catv_face::FACE_W, catv_face::FACE_H), catv_face::layout);
    }
    if d.id == "vcr" {
        return face_layout(n, d, (vcr_face::FACE_W, vcr_face::FACE_H), vcr_face::layout);
    }
    if d.id == "laserdisc" {
        return face_layout(n, d, (ld_face::FACE_W, ld_face::FACE_H), ld_face::layout);
    }
    if d.id == "satellite" {
        return face_layout(n, d, (sat_face::FACE_W, sat_face::FACE_H), sat_face::layout);
    }
    if d.id == "tbc" {
        return face_layout(n, d, (tbc_face::FACE_W, tbc_face::FACE_H), tbc_face::layout);
    }
    if d.id == "switcher" {
        return face_layout(n, d, (mixer_face::FACE_W, mixer_face::FACE_H), mixer_face::layout);
    }
    if d.id == "coax" {
        return face_layout(n, d, (coax_face::FACE_W, coax_face::FACE_H), coax_face::layout);
    }
    if d.id == "rf" {
        return face_layout(n, d, (rflink_face::FACE_W, rflink_face::FACE_H), rflink_face::layout);
    }
    let o = Pos2::new(n.pos[0], n.pos[1]);
    let rows = d.ins.len().max(d.outs.len());
    // visualisers are as wide as their display
    let vsz = if d.viz { Some(modules::viz::viz_size(&n.params)) } else { picker_size(d.id, &n.params) };
    let w = vsz.map_or(W, |s| (s[0] + 8.0).max(W));
    let mut y = o.y + HEAD + 4.0;
    // the SDR: video inputs down the left edge, audio inputs in a second
    // column from the middle (each with its modulation drop-down beside it)
    let sdr = d.id == "sdr";
    // (Band in, after the transmitter inputs: the left column, under Video 8)
    let (nv, na) = (modules::sdr::NV, modules::sdr::NA);
    let rows = if sdr { (nv + d.ins.len().saturating_sub(nv + na)).max(na).max(d.outs.len()) } else { rows };
    let ins: Vec<Pos2> = (0..d.ins.len())
        .map(|i| {
            if sdr && (nv..nv + na).contains(&i) {
                Pos2::new(o.x + (w * 0.5).round(), y + ROW * ((i - nv) as f32 + 0.5))
            } else if sdr && i >= nv + na {
                Pos2::new(o.x, y + ROW * ((i - na) as f32 + 0.5))
            } else {
                Pos2::new(o.x, y + ROW * (i as f32 + 0.5))
            }
        })
        .collect();
    let outs: Vec<Pos2> = (0..d.outs.len()).map(|i| Pos2::new(o.x + w, y + ROW * (i as f32 + 0.5))).collect();
    y += rows as f32 * ROW + 4.0;
    let mut params = Vec::new();
    // pinned, or (the SDR) one of the settings always on its face
    let pinned = |i: usize, key: &str| n.pinned.get(i).copied().unwrap_or(false) || (sdr && ntsc_core::patch::SDR_FACE_KEYS.contains(&key));
    // knobs first (grid of 4), then choice / toggle lines
    let mut col = 0;
    let mut knob_ix: Vec<usize> = n
        .params
        .0
        .iter()
        .enumerate()
        .filter(|(i, p)| pinned(*i, p.key) && matches!(p.kind, ParamKind::Float { .. } | ParamKind::Int { .. }))
        .map(|(i, _)| i)
        .collect();
    // (v0.8.136) the SDR: its face's knobs in `SDR_FACE_KEYS` order (band start, the two
    // offsets, then the sixteen Band settings), knobs pinned by hand after them; as many to a
    // row as its width holds (10 at the Medium display, 7 Small, 14 Large)
    let per_row_knobs = if sdr {
        let at = |i: &usize| ntsc_core::patch::SDR_FACE_KEYS.iter().position(|k| *k == n.params.0[*i].key).unwrap_or(usize::MAX);
        knob_ix.sort_by_key(|i| (at(i), *i));
        (((w - 8.0) / CELL_W).floor() as usize).max(4)
    } else {
        4
    };
    for i in knob_ix {
        let r = Rect::from_min_size(Pos2::new(o.x + 4.0 + col as f32 * CELL_W, y), Vec2::new(CELL_W, CELL_H));
        params.push((i, r, r.min + Vec2::new(7.0, 7.0), true));
        col += 1;
        if col == per_row_knobs {
            col = 0;
            y += CELL_H;
        }
    }
    if col > 0 {
        y += CELL_H;
    }
    // (the SDR, being wide: two lines side by side)
    let per_row = if sdr { 2 } else { 1 };
    let lw = (w - 8.0) / per_row as f32;
    let mut k = 0;
    for (i, p) in n.params.0.iter().enumerate() {
        if pinned(i, p.key) && matches!(p.kind, ParamKind::Choice(_) | ParamKind::Bool) {
            let r = Rect::from_min_size(Pos2::new(o.x + 4.0 + (k % per_row) as f32 * lw, y), Vec2::new(lw, LINE_H));
            params.push((i, r, Pos2::new(r.min.x + 7.0, r.center().y), false));
            k += 1;
            if k % per_row == 0 {
                y += LINE_H;
            }
        }
    }
    if k % per_row != 0 {
        y += LINE_H;
    }
    let viz = vsz.map(|s| {
        let r = Rect::from_min_size(Pos2::new(o.x + 4.0, y + 2.0), Vec2::new(s[0], s[1]));
        y += s[1] + 4.0;
        r
    });
    let rect = Rect::from_min_max(o, Pos2::new(o.x + w, y + 6.0));
    Lay { rect, head: Rect::from_min_size(o, Vec2::new(w, HEAD)), ins, outs, port_rows: rows, params, viz }
}

/// A knob on its way: where the hand put it (`target`, normalised 0…1 for
/// values, −1…1 for depths), where it is (`pos`, same scale, with its
/// velocity) and the value last written to the parameter (an outside
/// change, e.g. the inspector, ends the glide).
struct KnobAnim {
    target: f32,
    pos: f32,
    vel: f32,
    written: f32,
}

impl KnobAnim {
    /// One step of a critically damped spring towards the target (time
    /// constant `tau` s): no overshoot, eases in and out, so the knob has
    /// a little weight instead of jumping with every mouse report.
    /// Returns true while still moving.
    fn step(&mut self, dt: f32, tau: f32) -> bool {
        if tau <= 1e-4 {
            self.pos = self.target;
            self.vel = 0.0;
            return false;
        }
        let w = 1.0 / tau;
        // exact solution over dt (stable for any frame time)
        let x = self.pos - self.target;
        let e = (-w * dt).exp();
        let c = self.vel + w * x;
        self.pos = self.target + (x + c * dt) * e;
        self.vel = (c - w * (x + c * dt)) * e;
        let moving = (self.pos - self.target).abs() > 1e-5 || self.vel.abs() > 1e-4;
        if !moving {
            self.pos = self.target;
            self.vel = 0.0;
        }
        moving
    }
}

/// A value on the SDR's band display gliding after the hand: the same
/// critically damped spring as `KnobAnim`, in f64 (a target built from
/// sub-hertz steps must not be lost to f32 rounding near 70 MHz), within
/// [lo, hi]; `written` = the value last written (a change made elsewhere
/// ends the glide).
struct Glide {
    target: f64,
    pos: f64,
    vel: f64,
    written: f32,
    lo: f64,
    hi: f64,
    /// Its own time constant (s): a channel change's tuning glide; None =
    /// the knobs' `knob_smooth`.
    tau: Option<f64>,
}

impl Glide {
    fn step(&mut self, dt: f64, tau: f64) -> bool {
        if tau <= 1e-4 {
            self.pos = self.target;
            self.vel = 0.0;
            return false;
        }
        let w = 1.0 / tau;
        let x = self.pos - self.target;
        let e = (-w * dt).exp();
        let c = self.vel + w * x;
        self.pos = self.target + (x + c * dt) * e;
        self.vel = (c - w * (x + c * dt)) * e;
        // settled: within 1e-7 (0.1 Hz for a frequency in MHz) and slow
        let moving = (self.pos - self.target).abs() > 1e-7 || self.vel.abs() > 1e-6;
        if !moving {
            self.pos = self.target;
            self.vel = 0.0;
        }
        moving
    }
}

/// Size of a module face drawn in the module (colour pickers, palette and
/// kernel editors, the SDR's band display, the faces of `faces`).
fn picker_size(id: &str, p: &ParamSet) -> Option<[f32; 2]> {
    match id {
        "sdr" => Some([[420.0, 600.0, 820.0][p.idx("size").min(2)], [240.0, 330.0, 450.0][p.idx("size").min(2)]]),
        "colorizer" | "rgb_colorizer" | "colorgen" => Some([W - 8.0, 84.0]),
        "cospal" => Some([W - 8.0, 46.0]),
        "conv3" => Some([W - 8.0, 98.0]),
        "envf" => Some([W - 8.0, faces::ENVF_H]),
        "spectrum" | "pitch" => Some([W - 8.0, faces::SPECTRUM_H]),
        "tv" => Some([W - 8.0, faces::TV_H]),
        "cornerpin" => Some([W - 8.0, faces::cornerpin_h(W - 8.0)]),
        "quadfade" => Some([W - 8.0, faces::QUAD_H]),
        "rf_field" => Some(ntsc_core::rf::module::face_size_of(p)),
        _ => None,
    }
}

/// A cosine palette (12 coefficients a, b, c, d × R, G, B) drawn over
/// t ∈ [phase, phase + 1) across `r`.
fn cos_strip(p: &egui::Painter, r: Rect, k: &[f32], phase: f32) {
    let n = 64;
    let mut mesh = egui::Mesh::default();
    for i in 0..=n {
        let f = i as f32 / n as f32;
        let (cr, cg, cb) = modules::color::cos_palette(k, phase + f);
        let c = Color32::from_rgb((cr.clamp(0.0, 1.0) * 255.0) as u8, (cg.clamp(0.0, 1.0) * 255.0) as u8, (cb.clamp(0.0, 1.0) * 255.0) as u8);
        let x = r.min.x + f * r.width();
        mesh.colored_vertex(Pos2::new(x, r.min.y), c);
        mesh.colored_vertex(Pos2::new(x, r.max.y), c);
    }
    for i in 0..n as u32 {
        let a = 2 * i;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    p.add(Shape::mesh(mesh));
    p.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_gray(70)), egui::StrokeKind::Outside);
}

/// Two small arrow buttons (← →) at `r`: −1, +1 or 0.
fn arrow_buttons(ui: &mut egui::Ui, p: &egui::Painter, id: u32, tag: &str, r: Rect) -> i32 {
    let mut step = 0;
    for (k, d) in [-1, 1].into_iter().enumerate() {
        let br = Rect::from_min_size(r.min + Vec2::new(k as f32 * (r.height() + 4.0), 0.0), Vec2::splat(r.height()));
        let resp = ui.interact(br, ui.make_persistent_id((tag, id, k)), Sense::click());
        p.circle(br.center(), r.height() * 0.5, if resp.hovered() { Color32::from_gray(80) } else { Color32::from_gray(55) }, Stroke::new(1.0, Color32::from_gray(150)));
        // a drawn arrow (the UI font has no arrow glyphs)
        let (c, h) = (br.center(), r.height() * 0.22);
        let dir = d as f32;
        let tip = c + Vec2::new(dir * h * 1.3, 0.0);
        let st = Stroke::new(1.6, Color32::WHITE);
        p.line_segment([c - Vec2::new(dir * h * 1.3, 0.0), tip], st);
        p.line_segment([tip, tip - Vec2::new(dir * h, h)], st);
        p.line_segment([tip, tip - Vec2::new(dir * h, -h)], st);
        if resp.clicked() {
            step = d;
        }
    }
    step
}

/// Step a choice parameter by ±1 (wrapping).
fn step_choice(node: &mut Node, key: &str, d: i32) {
    if let Some(p) = node.params.0.iter_mut().find(|p| p.key == key) {
        if let ParamKind::Choice(o) = p.kind {
            let n = o.len() as i32;
            p.value = ((p.value.round() as i32 + d).rem_euclid(n)) as f32;
        }
    }
}

/// Cosine palettes face: the palette strip (click: the palette list) and
/// ← / → through the palettes. Returns a palette list to open.
fn cospal_face(ui: &mut egui::Ui, painter: &egui::Painter, id: u32, node: &mut Node, r: Rect) -> Option<(u32, usize, Rect)> {
    let k: Vec<f32> = modules::color::COS_KEYS.iter().map(|k| node.params.get(k)).collect();
    let strip = Rect::from_min_size(r.min, Vec2::new(r.width(), 22.0));
    cos_strip(painter, strip, &k, node.params.get("phase"));
    let mut open = None;
    let resp = ui.interact(strip, ui.make_persistent_id(("cospal_strip", id)), Sense::click());
    if resp.clicked() {
        if let Some(pi) = node.params.0.iter().position(|p| p.key == "preset") {
            let screen = ui.ctx().layer_transform_to_global(ui.layer_id()).map_or(strip, |t| t * strip);
            open = Some((id, pi, screen));
        }
    }
    let d = arrow_buttons(ui, painter, id, "cospal_arrow", Rect::from_min_size(Pos2::new(r.min.x, strip.max.y + 4.0), Vec2::new(60.0, 18.0)));
    if d != 0 {
        step_choice(node, "preset", d);
    }
    let pv = node.params.idx("preset");
    painter.text(Pos2::new(r.min.x + 50.0, strip.max.y + 13.0), Align2::LEFT_CENTER, format!("Palette {}", pv + 1), theme::face(11.0), Color32::from_gray(220));
    open
}

/// Picked colour ↔ the field's vertical position: top white (saturation
/// 0), middle the full colour, bottom black (brightness 0).
fn pick_y(sat: f32, bright: f32) -> f32 {
    if bright >= 0.999 { 0.5 * sat.clamp(0.0, 1.0) } else { 1.0 - 0.5 * bright.clamp(0.0, 1.0) }
}
fn pick_sv(y: f32) -> (f32, f32) {
    if y < 0.5 { (2.0 * y, 1.0) } else { (1.0, 2.0 - 2.0 * y) }
}

/// The colorizers' colour field (as Vsynth's colorizer): hue across,
/// white … colour … black down; click / drag sets Hue, Saturation and
/// Brightness. (`deg`: the hue knob is in degrees.)
fn picker_face(ui: &mut egui::Ui, painter: &egui::Painter, id: u32, node: &mut Node, r: Rect, deg: bool) {
    use modules::color::hsv;
    let (nx, ny) = (36usize, 8usize);
    let mut mesh = egui::Mesh::default();
    for j in 0..=ny {
        let fy = j as f32 / ny as f32;
        let (s, v) = pick_sv(fy);
        for i in 0..=nx {
            let fx = i as f32 / nx as f32;
            let (cr, cg, cb) = hsv(fx, s, v);
            let c = Color32::from_rgb((cr * 255.0) as u8, (cg * 255.0) as u8, (cb * 255.0) as u8);
            mesh.colored_vertex(Pos2::new(r.min.x + fx * r.width(), r.min.y + fy * r.height()), c);
        }
    }
    let w = (nx + 1) as u32;
    for j in 0..ny as u32 {
        for i in 0..nx as u32 {
            let a = j * w + i;
            mesh.add_triangle(a, a + 1, a + w);
            mesh.add_triangle(a + 1, a + w + 1, a + w);
        }
    }
    painter.add(Shape::mesh(mesh));
    painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_gray(70)), egui::StrokeKind::Outside);
    let hk = if deg { 360.0 } else { 1.0 };
    let resp = ui.interact(r, ui.make_persistent_id(("picker", id)), Sense::click_and_drag());
    if resp.clicked() || resp.dragged() {
        if let Some(p) = resp.interact_pointer_pos() {
            let fx = ((p.x - r.min.x) / r.width()).clamp(0.0, 1.0);
            let fy = ((p.y - r.min.y) / r.height()).clamp(0.0, 1.0);
            let (s, v) = pick_sv(fy);
            node.params.set("hue", fx * hk);
            node.params.set("sat", s);
            node.params.set("bright", v);
        }
    }
    let h = node.params.get("hue") / hk;
    let m = Pos2::new(r.min.x + (h - h.floor()) * r.width(), r.min.y + pick_y(node.params.get("sat"), node.params.get("bright")) * r.height());
    painter.circle_stroke(m, 6.0, Stroke::new(2.5, Color32::BLACK));
    painter.circle_stroke(m, 6.0, Stroke::new(1.0, Color32::WHITE));
}

/// (v0.8.138) The Colour generator's field: hue across, white → colour → black down (the
/// Colorizers' field, `modules::colorgen::field_rgb`); click / drag sets its X and Y knobs, the
/// ring shows where they are.
fn colorgen_face(ui: &mut egui::Ui, painter: &egui::Painter, id: u32, node: &mut Node, r: Rect) {
    let (nx, ny) = (36usize, 8usize);
    let mut mesh = egui::Mesh::default();
    for j in 0..=ny {
        let fy = j as f32 / ny as f32;
        for i in 0..=nx {
            let fx = i as f32 / nx as f32;
            let (cr, cg, cb) = modules::colorgen::field_rgb(fx, fy);
            let c = Color32::from_rgb((cr * 255.0) as u8, (cg * 255.0) as u8, (cb * 255.0) as u8);
            mesh.colored_vertex(Pos2::new(r.min.x + fx * r.width(), r.min.y + fy * r.height()), c);
        }
    }
    let w = (nx + 1) as u32;
    for j in 0..ny as u32 {
        for i in 0..nx as u32 {
            let a = j * w + i;
            mesh.add_triangle(a, a + 1, a + w);
            mesh.add_triangle(a + 1, a + w + 1, a + w);
        }
    }
    painter.add(Shape::mesh(mesh));
    painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_gray(70)), egui::StrokeKind::Outside);
    let resp = ui.interact(r, ui.make_persistent_id(("colorgen_field", id)), Sense::click_and_drag());
    if resp.clicked() || resp.dragged() {
        if let Some(p) = resp.interact_pointer_pos() {
            node.params.set("x", ((p.x - r.min.x) / r.width()).clamp(0.0, 1.0));
            node.params.set("y", ((p.y - r.min.y) / r.height()).clamp(0.0, 1.0));
        }
    }
    let (x, y) = (node.params.get("x"), node.params.get("y"));
    let m = Pos2::new(r.min.x + x.clamp(0.0, 1.0) * r.width(), r.min.y + y.clamp(0.0, 1.0) * r.height());
    painter.circle_stroke(m, 6.0, Stroke::new(2.5, Color32::BLACK));
    painter.circle_stroke(m, 6.0, Stroke::new(1.0, Color32::WHITE));
}

/// A colour's hue knob: degrees 0…360 with "hue" in its label (not hue
/// shifts, spans or cycles).
fn is_hue_knob(p: &ntsc_core::stage::Param) -> bool {
    matches!(p.kind, ParamKind::Float { min, max, unit, .. } if min == 0.0 && max == 360.0 && unit == "°") && p.label.to_lowercase().contains("hue")
}

/// The saturation and lightness parameters that go with a hue knob (by key:
/// h1 → s1 / l1, bh → bs / bl, hue → sat), each only if it exists as a
/// 0…1 setting.
fn hue_siblings(ps: &ParamSet, key: &str) -> (Option<usize>, Option<usize>) {
    let unit01 = |k: &str| ps.0.iter().position(|p| p.key == k && matches!(p.kind, ParamKind::Float { min, max, .. } if min == 0.0 && max == 1.0));
    let (s, l) = if key == "hue" {
        ("sat".to_string(), String::new())
    } else if let Some(rest) = key.strip_prefix('h') {
        (format!("s{rest}"), format!("l{rest}"))
    } else if let Some(pre) = key.strip_suffix('h') {
        (format!("{pre}s"), format!("{pre}l"))
    } else {
        (String::new(), String::new())
    };
    let sat = unit01(&s).or_else(|| unit01("sat"));
    (sat, if l.is_empty() { None } else { unit01(&l) })
}



/// Cable route, Max-style "segmented" patch cord: straight runs at right
/// angles with rounded corners. Leaves the output to the right, enters the
/// input from the left; a backwards cable loops around between the rows.
fn cable_path(a: Pos2, b: Pos2) -> Vec<Pos2> {
    theme::metro_corners(&plain_route(a, b), METRO_C, METRO_E)
}

/// The plain route's corners (out to the right, one vertical run, in from the left; a
/// backwards cable loops round between the rows or under both).
fn plain_route(a: Pos2, b: Pos2) -> Vec<Pos2> {
    const STUB: f32 = 14.0;
    let dy = b.y - a.y;
    if b.x - a.x >= 2.0 * STUB {
        if dy.abs() < 0.5 {
            vec![a, b]
        } else {
            let mx = 0.5 * (a.x + b.x);
            vec![a, Pos2::new(mx, a.y), Pos2::new(mx, b.y), b]
        }
    } else {
        let (x1, x2) = (a.x + STUB, b.x - STUB);
        // between the two rows, or under both when they are level
        let my = if dy.abs() > 60.0 { 0.5 * (a.y + b.y) } else { a.y.max(b.y) + 50.0 };
        vec![a, Pos2::new(x1, a.y), Pos2::new(x1, my), Pos2::new(x2, my), Pos2::new(x2, b.y), b]
    }
}

/// (v0.8.144) Spacing of the lines of a metro bundle (a line's width, its casing, a hair).
const PITCH: f32 = 6.0;

/// (v0.8.144) Metro corners: the chamfer (45°) and its easing, canvas units.
const METRO_C: f32 = 9.0;
const METRO_E: f32 = 3.0;

/// Rounds every inner corner of an orthogonal polyline (v0.8.143's cables; the metro corners
/// replaced it).
#[allow(dead_code)]
fn round_corners(corners: &[Pos2]) -> Vec<Pos2> {
    const R: f32 = 12.0;
    // (radius limited by the adjacent runs)
    let mut out = vec![corners[0]];
    for i in 1..corners.len() - 1 {
        let (p, q, n) = (corners[i - 1], corners[i], corners[i + 1]);
        let (l1, l2) = ((q - p).length(), (n - q).length());
        let r = R.min(0.5 * l1).min(0.5 * l2);
        if r < 0.5 {
            out.push(q);
            continue;
        }
        let p1 = q + (p - q) / l1 * r;
        let p2 = q + (n - q) / l2 * r;
        for k in 0..=6 {
            let t = k as f32 / 6.0;
            let u = 1.0 - t;
            out.push(Pos2::new(u * u * p1.x + 2.0 * u * t * q.x + t * t * p2.x, u * u * p1.y + 2.0 * u * t * q.y + t * t * p2.y));
        }
    }
    out.push(*corners.last().unwrap());
    out
}

/// Does the axis-aligned segment p–q pass through the open interior of r?
fn seg_hits(p: Pos2, q: Pos2, r: &Rect) -> bool {
    let (x0, x1) = (p.x.min(q.x), p.x.max(q.x));
    let (y0, y1) = (p.y.min(q.y), p.y.max(q.y));
    // (a degenerate extent reduces to min < x0 < max, i.e. strictly inside)
    x1 > r.min.x && x0 < r.max.x && y1 > r.min.y && y0 < r.max.y
}

/// Signal cable route that runs around modules instead of over them.
///
/// `obst` are the module rectangles. The route keeps `margin` px clear of
/// every module (`margin` + 10 at the jack sides): an orthogonal visibility grid is built from the module edges
/// (expanded by the margin) plus the two jack stubs, and A* finds the path
/// with the least length + bend penalty. Only modules near the two jacks are
/// considered (performance). If the plain Max-style route is already clear it
/// is kept; if no clear route exists the plain route is used (it then goes
/// over modules). Returns the corner points (not yet rounded).
fn route_cable(a: Pos2, b: Pos2, obst: &[Rect], margin: f32) -> Vec<Pos2> {
    const BEND: f32 = 30.0;
    const WIN: f32 = 260.0;
    const MAX_OBST: usize = 80;
    // modules are kept clear by the margin, plus room for the jack stubs at
    // their sides (a route never runs over another module's jacks)
    let clr = Vec2::new(margin + 10.0, margin);
    let stub = margin + 14.0;
    let plain = |a: Pos2, b: Pos2| -> Vec<Pos2> {
        let dy = b.y - a.y;
        if b.x - a.x >= 28.0 {
            if dy.abs() < 0.5 {
                vec![a, b]
            } else {
                let mx = 0.5 * (a.x + b.x);
                vec![a, Pos2::new(mx, a.y), Pos2::new(mx, b.y), b]
            }
        } else {
            let (x1, x2) = (a.x + 14.0, b.x - 14.0);
            let my = if dy.abs() > 60.0 { 0.5 * (a.y + b.y) } else { a.y.max(b.y) + 50.0 };
            vec![a, Pos2::new(x1, a.y), Pos2::new(x1, my), Pos2::new(x2, my), Pos2::new(x2, b.y), b]
        }
    };
    let s = Pos2::new(a.x + stub, a.y);
    let e = Pos2::new(b.x - stub, b.y);
    let win = Rect::from_two_pos(a, b).expand(WIN);
    // nearby modules, expanded by the clearance; a module that swallows a
    // stub (modules packed tighter than the clearance) is not avoided
    let mut ob: Vec<Rect> = obst
        .iter()
        .map(|r| r.expand2(clr))
        .filter(|r| {
            let inside = |p: Pos2| r.min.x < p.x && p.x < r.max.x && r.min.y < p.y && p.y < r.max.y;
            r.intersects(win) && !inside(s) && !inside(e)
        })
        .collect();
    let p0 = plain(a, b);
    // the plain route is kept when it clears every module by the margin; the
    // two modules it connects are tested as they are (the jacks sit on their edge)
    let clear = p0.windows(2).all(|w| {
        obst.iter().filter(|r| r.intersects(win)).all(|r| {
            let own = r.expand(1.0).contains(a) || r.expand(1.0).contains(b);
            !seg_hits(w[0], w[1], &if own { r.shrink(0.5) } else { r.expand2(clr - Vec2::splat(2.0)) })
        })
    });
    if clear {
        return p0;
    }
    if ob.len() > MAX_OBST {
        ob.sort_by(|r1, r2| {
            let d = |r: &Rect| r.distance_sq_to_pos(a).min(r.distance_sq_to_pos(b));
            d(r1).total_cmp(&d(r2))
        });
        ob.truncate(MAX_OBST);
    }
    // grid lines
    let mut xs = vec![s.x, e.x, 0.5 * (s.x + e.x)];
    let mut ys = vec![s.y, e.y, 0.5 * (s.y + e.y)];
    for r in &ob {
        xs.extend([r.min.x, r.max.x]);
        ys.extend([r.min.y, r.max.y]);
    }
    let prep = |v: &mut Vec<f32>| {
        v.sort_by(|p, q| p.total_cmp(q));
        v.dedup_by(|p, q| (*p - *q).abs() < 0.25);
    };
    prep(&mut xs);
    prep(&mut ys);
    let (nx, ny) = (xs.len(), ys.len());
    let idx = |v: &[f32], x: f32| v.iter().enumerate().min_by(|p, q| (p.1 - x).abs().total_cmp(&(q.1 - x).abs())).map_or(0, |p| p.0);
    let (sx, sy, ex, ey) = (idx(&xs, s.x), idx(&ys, s.y), idx(&xs, e.x), idx(&ys, e.y));
    // blocked nodes / edges, rasterised per obstacle (open interiors)
    let mut nb = vec![false; nx * ny];
    let mut hb = vec![false; nx * ny]; // edge (ix → ix+1) at row iy
    let mut vb = vec![false; nx * ny]; // edge (iy → iy+1) at column ix
    for r in &ob {
        let xi0 = xs.partition_point(|&x| x <= r.min.x);
        let xi1 = xs.partition_point(|&x| x < r.max.x); // xs[xi0..xi1] strictly inside
        let yi0 = ys.partition_point(|&y| y <= r.min.y);
        let yi1 = ys.partition_point(|&y| y < r.max.y);
        let xe0 = xs.partition_point(|&x| x < r.min.x - 0.25); // first line on/after the edge
        let ye0 = ys.partition_point(|&y| y < r.min.y - 0.25);
        for iy in yi0..yi1 {
            for ix in xi0..xi1 {
                nb[iy * nx + ix] = true;
            }
            // horizontal edges inside: from the left edge line up to the right edge
            for ix in xe0..xi1 {
                hb[iy * nx + ix] = true;
            }
        }
        for ix in xi0..xi1 {
            for iy in ye0..yi1 {
                vb[iy * nx + ix] = true;
            }
        }
    }
    // A*: state = node × arrival direction (0 +x, 1 −x, 2 +y, 3 −y)
    use std::cmp::Reverse;
    use std::collections::BinaryHeap;
    let n = nx * ny;
    let mut g = vec![f32::INFINITY; n * 4];
    let mut from = vec![u32::MAX; n * 4];
    let mut heap = BinaryHeap::new();
    let h = |ix: usize, iy: usize| (xs[ix] - xs[ex]).abs() + (ys[iy] - ys[ey]).abs();
    let st = (sy * nx + sx) * 4;
    g[st] = 0.0;
    heap.push(Reverse((h(sx, sy).to_bits(), st as u32)));
    let mut goal = None;
    let mut pops = 0usize;
    while let Some(Reverse((fb, k))) = heap.pop() {
        let k = k as usize;
        let (node, dir) = (k / 4, k % 4);
        let (ix, iy) = (node % nx, node / nx);
        if f32::from_bits(fb) > g[k] + h(ix, iy) + 0.01 {
            continue;
        }
        pops += 1;
        if pops > 200_000 {
            break;
        }
        if ix == ex && iy == ey {
            goal = Some(k);
            break;
        }
        for nd in 0..4usize {
            if nd ^ 1 == dir {
                continue; // no U-turns
            }
            let (jx, jy, blocked) = match nd {
                0 if ix + 1 < nx => (ix + 1, iy, hb[iy * nx + ix]),
                1 if ix > 0 => (ix - 1, iy, hb[iy * nx + ix - 1]),
                2 if iy + 1 < ny => (ix, iy + 1, vb[iy * nx + ix]),
                3 if iy > 0 => (ix, iy - 1, vb[(iy - 1) * nx + ix]),
                _ => continue,
            };
            let jn = jy * nx + jx;
            if blocked || nb[jn] {
                continue;
            }
            let mut c = g[k] + (xs[jx] - xs[ix]).abs() + (ys[jy] - ys[iy]).abs();
            if nd != dir {
                c += BEND;
            }
            // arriving at the end stub: it continues to the right into the jack
            if jx == ex && jy == ey {
                if nd == 1 {
                    continue;
                }
                if nd != 0 {
                    c += BEND;
                }
            }
            let jk = jn * 4 + nd;
            if c < g[jk] {
                g[jk] = c;
                from[jk] = k as u32;
                heap.push(Reverse(((c + h(jx, jy)).to_bits(), jk as u32)));
            }
        }
    }
    let Some(mut k) = goal else { return p0 };
    let mut path = vec![b, e];
    loop {
        let node = k / 4;
        path.push(Pos2::new(xs[node % nx], ys[node / nx]));
        if k == st {
            break;
        }
        k = from[k] as usize;
    }
    path.push(a);
    path.reverse();
    // exact stub/jack coordinates, then drop duplicates and collinear points
    let m = path.len();
    path[1] = s;
    path[m - 2] = e;
    path.dedup_by(|p, q| p.distance(*q) < 0.01);
    let mut out: Vec<Pos2> = vec![path[0]];
    for i in 1..path.len() - 1 {
        let (p, q, r) = (*out.last().unwrap(), path[i], path[i + 1]);
        let col = ((p.x - q.x).abs() < 0.01 && (q.x - r.x).abs() < 0.01) || ((p.y - q.y).abs() < 0.01 && (q.y - r.y).abs() < 0.01);
        if !col {
            out.push(q);
        }
    }
    out.push(*path.last().unwrap());
    out
}

/// Fills the area between a polyline (increasing x) and the height `base`.
fn fill_under(p: &egui::Painter, pts: &[Pos2], base: f32, col: Color32) {
    if pts.len() < 2 {
        return;
    }
    let mut m = egui::Mesh::default();
    for (i, q) in pts.iter().enumerate() {
        m.colored_vertex(*q, col);
        m.colored_vertex(Pos2::new(q.x, base), col);
        if i > 0 {
            let k = (2 * i) as u32;
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k + 1, k);
        }
    }
    p.add(Shape::mesh(m));
}

/// Distance from p to a polyline.
fn path_dist(pts: &[Pos2], p: Pos2) -> f32 {
    pts.windows(2)
        .map(|w| {
            let (a, b) = (w[0], w[1]);
            let ab = b - a;
            let l2 = ab.length_sq();
            let t = if l2 > 0.0 { ((p - a).dot(ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
            (a + ab * t).distance(p)
        })
        .fold(f32::INFINITY, f32::min)
}

/// Point halfway along a polyline.
fn path_mid(pts: &[Pos2]) -> Pos2 {
    let total: f32 = pts.windows(2).map(|w| (w[1] - w[0]).length()).sum();
    let mut left = 0.5 * total;
    for w in pts.windows(2) {
        let l = (w[1] - w[0]).length();
        if l >= left && l > 0.0 {
            return w[0] + (w[1] - w[0]) * (left / l);
        }
        left -= l;
    }
    pts[0]
}

/// (v0.8.145) The fonts the patch bay can be drawn in, for Patch settings → Font.
pub fn font_names() -> Vec<&'static str> {
    theme::FONTS.iter().map(|f| f.name).collect()
}

/// (v0.8.145) The patch bay's font family, made before the first frame (egui stops on a family it
/// does not know): the session's font as `PatchUi::new` reads it.
pub fn init_fonts(ctx: &egui::Context) {
    let f = std::env::var("PATCH_FONT").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(theme::DEFAULT_FONT);
    theme::install_fonts(ctx, f);
    let (h, s) = text_env();
    theme::text_options(ctx, h, s);
}

/// Glyph hinting and sub-pixel positions to start with (PATCH_TEXT=hint,subpx as 0 / 1; egui's
/// defaults: both on).
fn text_env() -> (bool, bool) {
    let v: Vec<bool> = std::env::var("PATCH_TEXT").ok().map(|v| v.split(',').map(|x| x.trim() != "0").collect()).unwrap_or_default();
    (v.first().copied().unwrap_or(true), v.get(1).copied().unwrap_or(true))
}

impl PatchUi {
    pub fn new(std: &Standard) -> Self {
        PatchUi {
            // (PATCH_VIEW=x0,y0,x1,y1, dev: the canvas's first view, for screenshots of a big
            // module)
            scene: std::env::var("PATCH_VIEW")
                .ok()
                .and_then(|v| {
                    let f: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                    (f.len() == 4).then(|| Rect::from_min_max(Pos2::new(f[0], f[1]), Pos2::new(f[2], f[3])))
                })
                .unwrap_or(Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(1100.0, 700.0))),
            sel: None,
            drag: None,
            descs: HashMap::new(),
            perf: HashMap::new(),
            cable_perf: HashMap::new(),
            src_loading: HashMap::new(),
            node_sys: HashMap::new(),
            viz: HashMap::new(),
            jacks: HashMap::new(),
            jack_vis: Vec::new(),
            pjack_vis: Vec::new(),
            node_rects: Vec::new(),
            eq_sel: HashMap::new(),
            eq_curves: HashMap::new(),
            eq_rects: Vec::new(),
            eq_scroll: 0.0,
            rf_ed: HashMap::new(),
            rf_hover: false,
            routes: HashMap::new(),
            add_at: None,
            add_new: false,
            move_raw: None,
            cable_win: None,
            cable_clicked: false,
            show_browser: true,
            grid: true,
            placed: HashMap::new(),
            grid_size: ROW,
            cable_route: true,
            knob_px: 400.0,
            knob_fine: 20.0,
            knob_smooth: 70.0,
            // (PATCH_FONT=n / PATCH_TEXT=hint,subpx, dev: the font and glyph options to start
            // with, for side-by-side screenshots)
            font: std::env::var("PATCH_FONT").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(theme::DEFAULT_FONT),
            font_hint: text_env().0,
            font_subpx: text_env().1,
            text_set: (usize::MAX, true, true),
            knob_anim: HashMap::new(),
            sdr_glide: HashMap::new(),
            insp_info: false,
            help: Default::default(),
            picked: Default::default(),
            picking: Default::default(),
            external_inputs: Default::default(),
            tv_show: None,
            tv_copy_main: None,
            std: std.clone(),
            pick: false,
            choice_pop: None,
            choice_new: false,
            hue_pop: None,
            hue_new: false,
            preset_seen: HashMap::new(),
            sdr_mode_seen: HashMap::new(),
            sdr_sel: HashMap::new(),
            conv_edit: None,
            font_filter: String::new(),
            font_preview: None,
            group: 1,
            drag_srcs: Vec::new(),
            drag_dsts: Vec::new(),
            group_resolve: false,
            browser_analog: true,
            browser_mine: None,
        }
    }

    pub fn desc(&mut self, kind: &str) -> Option<&Desc> {
        // (returns the shared description)
        if !self.descs.contains_key(kind) {
            let m = modules::make(kind, &self.std)?;
            self.descs.insert(kind.to_string(), std::sync::Arc::new(m.desc().clone()));
        }
        self.descs.get(kind).map(|d| &**d)
    }

    /// Centre of the visible canvas (scene coords).
    pub fn view_center(&self) -> Pos2 {
        self.scene.center()
    }

    /// The canvas.
    pub fn canvas(&mut self, ui: &mut egui::Ui, patch: &mut Patch) {
        // ((v0.8.145) a font or glyph setting changed: in effect from the next frame)
        if self.text_set != (self.font, self.font_hint, self.font_subpx) {
            if self.text_set.0 != self.font {
                theme::install_fonts(ui.ctx(), self.font);
                // ((v0.8.146) the program's text sizes follow the font's x-height)
                crate::ui_kit::style(ui.ctx());
            }
            if (self.text_set.1, self.text_set.2) != (self.font_hint, self.font_subpx) {
                theme::text_options(ui.ctx(), self.font_hint, self.font_subpx);
            }
            self.text_set = (self.font, self.font_hint, self.font_subpx);
        }
        // modules placed from outside the canvas (startup / default patch,
        // New patch, loaded presets, added from the browser, duplicated)
        // land on the grid; positions set here (drags, Shift alignment)
        // are left as they are
        if self.grid && self.grid_size >= 2.0 {
            let g = self.grid_size;
            for n in patch.nodes.iter_mut() {
                if self.placed.get(&n.id) != Some(&n.pos) {
                    n.pos = [(n.pos[0] / g).round() * g, (n.pos[1] / g).round() * g];
                }
            }
        }
        self.canvas_inner(ui, patch);
        self.placed = patch.nodes.iter().map(|n| (n.id, n.pos)).collect();
        // display state only for nodes still in the patch (a removed
        // waterfall frees its texture)
        self.viz.retain(|id, _| self.placed.contains_key(id));
        self.eq_sel.retain(|id, _| self.placed.contains_key(id));
        self.eq_curves.retain(|id, _| self.placed.contains_key(id));
    }

    /// The patch was replaced (New patch, preset loaded): node ids start
    /// again, so per-node state of the old patch must not carry over.
    pub fn patch_replaced(&mut self) {
        self.viz.clear();
        self.rf_ed.clear();
        self.eq_sel.clear();
        self.eq_curves.clear();
        self.routes.clear();
        self.cable_win = None;
        self.choice_pop = None;
        self.hue_pop = None;
        self.font_preview = None;
        self.preset_seen.clear();
    }

    /// 3×3 convolution face: the nine coefficients as number fields (drag
    /// sideways to change, double-click to type), the kernel name and ← / →
    /// through the presets.
    fn conv3_face(&mut self, ui: &mut egui::Ui, painter: &egui::Painter, id: u32, node: &mut Node, r: Rect) {
        use modules::digital::{CONV3_KEYS, CONV3_PRESETS};
        let (cw, ch) = ((r.width() - 8.0) / 3.0, 22.0);
        for (i, key) in CONV3_KEYS.iter().enumerate() {
            let cell = Rect::from_min_size(r.min + Vec2::new((i % 3) as f32 * (cw + 4.0), (i / 3) as f32 * (ch + 3.0)), Vec2::new(cw, ch));
            let v = node.params.get(key);
            if let Some((eid, ei, buf)) = &mut self.conv_edit {
                if *eid == id && *ei == i {
                    // typing a value
                    let te = ui.put(cell, egui::TextEdit::singleline(buf).align(egui::Align2::CENTER_CENTER));
                    if !te.has_focus() && !te.gained_focus() {
                        te.request_focus();
                    }
                    let enter = ui.ctx().input(|k| k.key_pressed(egui::Key::Enter));
                    let esc = ui.ctx().input(|k| k.key_pressed(egui::Key::Escape));
                    if enter || te.lost_focus() || esc || te.clicked_elsewhere() {
                        if !esc {
                            if let Ok(x) = buf.trim().replace(',', ".").parse::<f32>() {
                                node.params.set(key, x.clamp(-16.0, 16.0));
                            }
                        }
                        self.conv_edit = None;
                    }
                    continue;
                }
            }
            let resp = ui.interact(cell, ui.make_persistent_id(("conv3_cell", id, i)), Sense::click_and_drag());
            painter.rect(cell, 2.0, if resp.hovered() { Color32::from_gray(58) } else { Color32::from_gray(44) }, Stroke::new(1.0, Color32::from_gray(80)), egui::StrokeKind::Inside);
            painter.text(cell.center(), Align2::CENTER_CENTER, format!("{v:.4}"), theme::face(12.0), Color32::from_gray(235));
            if resp.dragged() {
                let fine = ui.ctx().input(|k| k.modifiers.shift);
                let dx = resp.drag_delta().x * if fine { 0.001 } else { 0.01 };
                node.params.set(key, (v + dx).clamp(-16.0, 16.0));
            }
            if resp.double_clicked() {
                self.conv_edit = Some((id, i, format!("{v:.4}")));
            }
        }
        let row = Rect::from_min_size(Pos2::new(r.min.x, r.min.y + 3.0 * (ch + 3.0) + 2.0), Vec2::new(60.0, 18.0));
        let d = arrow_buttons(ui, painter, id, "conv3_arrow", row);
        if d != 0 {
            step_choice(node, "preset", d);
        }
        let pv = node.params.idx("preset").min(CONV3_PRESETS.len() - 1);
        painter.text(Pos2::new(r.min.x + 50.0, row.center().y), Align2::LEFT_CENTER, CONV3_PRESETS[pv].0, theme::face(11.0), Color32::from_gray(220));
    }

    /// A preset choice that changed (knob, face arrows, list) loads its
    /// coefficients; nodes seen the first time keep theirs (loaded patches
    /// with edited coefficients).
    fn sync_presets(&mut self, patch: &mut Patch) {
        self.preset_seen.retain(|id, _| patch.nodes.iter().any(|n| n.id == *id));
        self.sdr_mode_seen.retain(|(id, _), _| patch.nodes.iter().any(|n| n.id == *id));
        self.knob_anim.retain(|(id, _, _), _| patch.nodes.iter().any(|n| n.id == *id));
        // SDR receivers: a new mode gets its usual filter width (SDR++
        // defaults); TV modes use their own cutoff controls
        for n in patch.nodes.iter_mut().filter(|n| n.kind == "sdr") {
            for r in 1..=3 {
                let m = n.params.idx(modules::sdr::key("rx", r, "mode"));
                let old = self.sdr_mode_seen.insert((n.id, r), m);
                if old.is_some() && old != Some(m) {
                    let bw = modules::sdr::rx_default_bw(m);
                    if bw > 0.0 {
                        n.params.set(modules::sdr::key("rx", r, "bw"), bw);
                    }
                }
            }
            // RX 2 paired with RX 1: its frequency follows (the inspector
            // and the band display show where it really is)
            if n.params.get("rx_pair") >= 0.5 {
                let f1 = n.params.get(modules::sdr::key("rx", 1, "f"));
                n.params.set(modules::sdr::key("rx", 2, "f"), (f1 + n.params.get("rx_pair_off")).clamp(0.0, 72.0));
            }
            if n.params.get("rx3_pair") >= 0.5 {
                let f2 = n.params.get(modules::sdr::key("rx", 2, "f"));
                n.params.set(modules::sdr::key("rx", 3, "f"), (f2 + n.params.get("rx3_pair_off")).clamp(0.0, 72.0));
            }
        }
        for n in patch.nodes.iter_mut() {
            if !matches!(n.kind.as_str(), "conv3" | "cospal") {
                continue;
            }
            let pv = n.params.idx("preset");
            let old = self.preset_seen.insert(n.id, pv);
            if old.is_none() || old == Some(pv) {
                continue;
            }
            if n.kind == "conv3" {
                if let Some((_, k)) = modules::digital::CONV3_PRESETS.get(pv) {
                    for (key, v) in modules::digital::CONV3_KEYS.iter().zip(k) {
                        n.params.set(key, *v);
                    }
                }
            } else if let Some(k) = modules::color::COS_PRESETS.get(pv) {
                for (key, v) in modules::color::COS_KEYS.iter().zip(k.iter().flatten()) {
                    n.params.set(key, *v);
                }
            }
        }
    }

    fn canvas_inner(&mut self, ui: &mut egui::Ui, patch: &mut Patch) {
        self.sync_presets(patch);
        // SDR frequencies / widths in motion glide on (every SDR, drawn or
        // not: a channel change finishes off screen too)
        let gliding: Vec<u32> = self.sdr_glide.keys().map(|k| k.0).collect();
        for n in patch.nodes.iter_mut().filter(|n| n.kind == "sdr" && gliding.contains(&n.id)) {
            let id = n.id;
            self.glide_step(ui, id, n);
        }
        self.sdr_glide.retain(|(id, _), _| patch.nodes.iter().any(|n| n.id == *id));
        // descs for all nodes
        for n in 0..patch.nodes.len() {
            if !self.descs.contains_key(&patch.nodes[n].kind) {
                let k = patch.nodes[n].kind.clone();
                let _ = self.desc(&k);
            }
        }
        // mouse wheel over a graphical EQ's graph: the band's width, not the canvas
        self.eq_scroll = 0.0;
        if let Some(pp) = ui.ctx().pointer_hover_pos() {
            if self.eq_rects.iter().any(|r| r.contains(pp)) {
                self.eq_scroll = ui.ctx().input_mut(|i| {
                    let d = i.smooth_scroll_delta.y + i.smooth_scroll_delta.x;
                    i.smooth_scroll_delta = Vec2::ZERO;
                    d
                });
            }
        }
        self.eq_rects.clear();
        self.rf_hover = false;
        self.rf_ed.retain(|id, _| patch.nodes.iter().any(|n| n.id == *id));
        let mut scene_rect = self.scene;
        let bg_rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(bg_rect, 0.0, theme::CANVAS);
        let resp = egui::Scene::new()
            .zoom_range(0.2..=2.5)
            .drag_pan_buttons(egui::DragPanButtons::PRIMARY | egui::DragPanButtons::MIDDLE | egui::DragPanButtons::SECONDARY)
            .show(ui, &mut scene_rect, |ui| {
                // ((v0.8.145) the canvas's text laid out again at the zoom: sharp, not stretched)
                let from = ui.ctx().graphics_mut(|g| g.entry(ui.layer_id()).next_idx());
                self.contents(ui, patch);
                let z = ui.ctx().layer_transform_to_global(ui.layer_id()).map_or(1.0, |t| t.scaling);
                theme::sharpen_text(ui.ctx(), ui.layer_id(), from, z);
            });
        self.scene = scene_rect;
        let r = resp.response;
        // drop from the browser
        if let Some(k) = r.dnd_release_payload::<String>() {
            if let Some(p) = ui.ctx().pointer_latest_pos() {
                let sp = self.to_scene(ui, &r, p);
                if let Some(id) = patch.add(&k, [sp.x - 20.0, sp.y - 10.0], &self.std) {
                    self.sel = Some(id);
                }
            }
        }
        // background right-click -> add menu (not when a cable took the click:
        // the canvas sees the same click after the cables)
        let cable_took = std::mem::take(&mut self.cable_clicked);
        if r.clicked_by(egui::PointerButton::Secondary) && !cable_took {
            if let Some(p) = r.interact_pointer_pos() {
                self.add_at = Some((p, ui.ctx().pointer_latest_pos().unwrap_or(p)));
                self.add_new = true;
            }
        }
        if r.clicked_by(egui::PointerButton::Primary) {
            self.sel = None;
        }
        self.add_menu(ui, patch);
        self.choice_popup(ui, patch);
        self.hue_popup(ui, patch);
        self.cable_window(ui, patch);
        // keys
        let (del, dup) = ui.ctx().input(|i| {
            (
                i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace),
                i.modifiers.command && i.key_pressed(egui::Key::D),
            )
        });
        // only a focused text field keeps the keys (buttons / knobs also take
        // focus when clicked, which must not block Delete)
        // (P6) over an RF field's face the keys are its editor's
        if !ui.ctx().text_edit_focused() && !self.rf_hover {
            if let Some(s) = self.sel {
                if del {
                    patch.remove(s);
                    self.sel = None;
                } else if dup {
                    self.sel = patch.duplicate(s);
                }
            }
        }
    }

    fn to_scene(&self, ui: &egui::Ui, r: &egui::Response, p: Pos2) -> Pos2 {
        match ui.ctx().layer_transform_from_global(r.layer_id) {
            Some(t) => t * p,
            None => p,
        }
    }

    /// The drop-down list of a module-face choice.
    /// (v0.8.145) A choice field clicked: its drop-down list opens — or, when it is already open,
    /// closes (owner: "clicking it again should close it instead of forcing us to go click
    /// elsewhere on the UI for it to close"). `screen`: the field on the screen.
    fn open_choice(&mut self, id: u32, pi: usize, screen: Rect) {
        if self.choice_pop.is_some_and(|c| c.0 == id && c.1 == pi) {
            self.choice_pop = None;
        } else {
            self.choice_pop = Some((id, pi, screen));
            self.choice_new = true;
        }
    }

    fn choice_popup(&mut self, ui: &mut egui::Ui, patch: &mut Patch) {
        let Some((nid, pi, field)) = self.choice_pop else { return };
        let Some(node) = patch.node_mut(nid) else {
            self.choice_pop = None;
            return;
        };
        // the cosine palettes' list shows each palette
        let swatches = node.kind == "cospal" && node.params.0.get(pi).is_some_and(|p| p.key == "preset");
        let Some(p) = node.params.0.get_mut(pi) else {
            self.choice_pop = None;
            return;
        };
        let ParamKind::Choice(opts) = p.kind else {
            self.choice_pop = None;
            return;
        };
        let mut close = false;
        let cur = p.value.round().max(0.0) as usize;
        // A list hanging from the field: same left edge and at least its
        // width, every option shown (a scroll bar only when the screen is
        // too short), opening upwards when there is more room above.
        let ctx = ui.ctx().clone();
        let font = theme::face(13.0);
        let row_h = 20.0;
        let pad = 3.0;
        let text_w = opts.iter().map(|o| ctx.fonts_mut(|f| f.layout_no_wrap(o.to_string(), font.clone(), Color32::WHITE).size().x)).fold(0.0f32, f32::max) + if swatches { 56.0 } else { 0.0 };
        let w = field.width().max(text_w + 24.0);
        let screen = ctx.content_rect();
        let full_h = opts.len() as f32 * row_h + 2.0 * pad;
        let below = screen.bottom() - field.bottom() - 4.0;
        let above = field.top() - screen.top() - 4.0;
        let up = full_h > below && above > below;
        let h = full_h.min(if up { above } else { below }).max(row_h + 2.0 * pad);
        let pos = if up { Pos2::new(field.left(), field.top() - h) } else { field.left_bottom() };
        // ((v0.8.146) the program's look: a dark field, the chosen option a light pill)
        let accent = crate::ui_kit::PILL;
        let area = egui::Area::new(ui.make_persistent_id("face_choice")).fixed_pos(pos).order(egui::Order::Foreground).show(&ctx, |ui| {
            let r = Rect::from_min_size(pos, Vec2::new(w, h));
            let painter = ui.painter();
            painter.rect_filled(r, 6.0, theme::FIELD);
            painter.rect_stroke(r, 6.0, Stroke::new(1.0, theme::FIELD_EDGE), egui::StrokeKind::Inside);
            ui.set_min_size(r.size());
            let mut list = |ui: &mut egui::Ui| {
                ui.add_space(pad);
                ui.spacing_mut().item_spacing.y = 0.0;
                for (k, o) in opts.iter().enumerate() {
                    let (rr, resp) = ui.allocate_exact_size(Vec2::new(w - 2.0, row_h), Sense::click());
                    let bg = if k == cur {
                        Some(accent)
                    } else if resp.hovered() {
                        Some(Color32::from_rgb(40, 42, 47))
                    } else {
                        None
                    };
                    if let Some(c) = bg {
                        ui.painter().rect_filled(rr.shrink2(Vec2::new(3.0, 1.0)), 4.0, c);
                    }
                    let mut tx = 8.0;
                    if swatches {
                        if let Some(k) = modules::color::COS_PRESETS.get(k) {
                            let co: Vec<f32> = k.iter().flatten().copied().collect();
                            let sr = Rect::from_min_size(rr.left_center() + Vec2::new(8.0, -6.0), Vec2::new(48.0, 12.0));
                            cos_strip(ui.painter(), sr, &co, 0.0);
                            tx = 64.0;
                        }
                    }
                    theme::text_mid(ui.painter(), rr.left_center() + Vec2::new(tx, 0.0), egui::Align::Min, *o, font.clone(), if k == cur { theme::HEAD_TEXT } else { theme::TEXT });
                    if k == cur && self.choice_new {
                        resp.scroll_to_me(Some(egui::Align::Center));
                    }
                    if resp.clicked() {
                        p.value = k as f32;
                        close = true;
                    }
                }
            };
            ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink2(Vec2::new(1.0, 0.0))), |ui| {
                if full_h > h {
                    egui::ScrollArea::vertical().max_height(h).show(ui, list);
                } else {
                    list(ui);
                }
            });
        });
        let opening = std::mem::take(&mut self.choice_new);
        let esc = ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));
        if close || esc || (!opening && area.response.clicked_elsewhere()) {
            self.choice_pop = None;
        }
    }

    /// The colour picker of a hue knob, hanging under its knob's cell: hue across;
    /// down: lightness (top white, bottom black) when the module has a
    /// lightness for that colour, else saturation; a saturation strip under
    /// it when it has both. Click / drag sets them; Esc or a click elsewhere
    /// closes it.
    fn hue_popup(&mut self, ui: &mut egui::Ui, patch: &mut Patch) {
        let Some((nid, pi, at)) = self.hue_pop else { return };
        let Some(node) = patch.node_mut(nid) else {
            self.hue_pop = None;
            return;
        };
        let Some(key) = node.params.0.get(pi).map(|p| p.key) else {
            self.hue_pop = None;
            return;
        };
        let (si, li) = hue_siblings(&node.params, key);
        let ctx = ui.ctx().clone();
        let (pw, ph) = (220.0, if si.is_some() || li.is_some() { 110.0 } else { 26.0 });
        let strip = if si.is_some() && li.is_some() { 18.0 } else { 0.0 };
        let pad = 6.0;
        let size = Vec2::new(pw + 2.0 * pad, ph + strip + 2.0 * pad + if strip > 0.0 { 4.0 } else { 0.0 });
        let screen = ctx.content_rect();
        let mut pos = Pos2::new(at.left(), at.bottom() + 2.0);
        pos.x = pos.x.clamp(screen.left(), (screen.right() - size.x).max(screen.left()));
        if pos.y + size.y > screen.bottom() {
            pos.y = at.top() - size.y - 2.0;
        }
        let get = |node: &Node, i: Option<usize>, d: f32| i.and_then(|i| node.params.0.get(i)).map_or(d, |p| p.value);
        let col32 = |c: [f32; 3]| Color32::from_rgb((c[0].clamp(0.0, 1.0) * 255.0) as u8, (c[1].clamp(0.0, 1.0) * 255.0) as u8, (c[2].clamp(0.0, 1.0) * 255.0) as u8);
        let hsl = modules::lumafx::hsl;
        let area = egui::Area::new(ui.make_persistent_id("hue_pick")).fixed_pos(pos).order(egui::Order::Foreground).show(&ctx, |ui| {
            let r = Rect::from_min_size(pos, size);
            ui.set_min_size(size);
            let painter = ui.painter().clone();
            painter.rect_filled(r, 6.0, theme::FIELD);
            painter.rect_stroke(r, 6.0, Stroke::new(1.0, theme::FIELD_EDGE), egui::StrokeKind::Inside);
            let h = node.params.0[pi].value / 360.0;
            let (sv, lv) = (get(node, si, 1.0), get(node, li, 0.5));
            // the main field
            let fr = Rect::from_min_size(pos + Vec2::splat(pad), Vec2::new(pw, ph));
            let (nx, ny) = (36usize, if ph > 30.0 { 10usize } else { 1 });
            // what the vertical axis is: lightness (1 → 0), saturation (1 → 0), or nothing
            let ycol = |fy: f32, fx: f32| -> [f32; 3] {
                if li.is_some() {
                    hsl(fx, sv, 1.0 - fy)
                } else if si.is_some() {
                    hsl(fx, 1.0 - fy, 0.5)
                } else {
                    hsl(fx, 1.0, 0.5)
                }
            };
            let mut mesh = egui::Mesh::default();
            for j in 0..=ny {
                let fy = j as f32 / ny as f32;
                for i in 0..=nx {
                    let fx = i as f32 / nx as f32;
                    mesh.colored_vertex(Pos2::new(fr.min.x + fx * fr.width(), fr.min.y + fy * fr.height()), col32(ycol(fy, fx)));
                }
            }
            let wv = (nx + 1) as u32;
            for j in 0..ny as u32 {
                for i in 0..nx as u32 {
                    let a = j * wv + i;
                    mesh.add_triangle(a, a + 1, a + wv);
                    mesh.add_triangle(a + 1, a + wv + 1, a + wv);
                }
            }
            painter.add(Shape::mesh(mesh));
            painter.rect_stroke(fr, 0.0, Stroke::new(1.0, Color32::from_gray(70)), egui::StrokeKind::Outside);
            let resp = ui.interact(fr, ui.make_persistent_id(("hue_field", nid, pi)), Sense::click_and_drag());
            if resp.clicked() || resp.dragged() {
                if let Some(p) = resp.interact_pointer_pos() {
                    let fx = ((p.x - fr.min.x) / fr.width()).clamp(0.0, 1.0);
                    let fy = ((p.y - fr.min.y) / fr.height()).clamp(0.0, 1.0);
                    node.params.0[pi].value = (fx * 360.0).min(360.0);
                    if let Some(l) = li {
                        node.params.0[l].value = 1.0 - fy;
                    } else if let Some(s) = si {
                        node.params.0[s].value = 1.0 - fy;
                    }
                }
            }
            let my = if li.is_some() {
                1.0 - lv
            } else if si.is_some() {
                1.0 - sv
            } else {
                0.5
            };
            let m = Pos2::new(fr.min.x + (h - h.floor()) * fr.width(), fr.min.y + my.clamp(0.0, 1.0) * fr.height());
            painter.circle_stroke(m, 5.0, Stroke::new(2.5, Color32::BLACK));
            painter.circle_stroke(m, 5.0, Stroke::new(1.0, Color32::WHITE));
            // the saturation strip (grey → full colour at this hue / lightness)
            if let (Some(s), true) = (si, strip > 0.0) {
                let sr = Rect::from_min_size(Pos2::new(fr.min.x, fr.max.y + 4.0), Vec2::new(pw, strip));
                let mut mesh = egui::Mesh::default();
                for i in 0..=24 {
                    let fx = i as f32 / 24.0;
                    let c = col32(hsl(h, fx, lv));
                    mesh.colored_vertex(Pos2::new(sr.min.x + fx * sr.width(), sr.min.y), c);
                    mesh.colored_vertex(Pos2::new(sr.min.x + fx * sr.width(), sr.max.y), c);
                }
                for i in 0..24u32 {
                    let a = 2 * i;
                    mesh.add_triangle(a, a + 1, a + 2);
                    mesh.add_triangle(a + 1, a + 3, a + 2);
                }
                painter.add(Shape::mesh(mesh));
                painter.rect_stroke(sr, 0.0, Stroke::new(1.0, Color32::from_gray(70)), egui::StrokeKind::Outside);
                let rs = ui.interact(sr, ui.make_persistent_id(("hue_sat", nid, pi)), Sense::click_and_drag());
                if rs.clicked() || rs.dragged() {
                    if let Some(p) = rs.interact_pointer_pos() {
                        node.params.0[s].value = ((p.x - sr.min.x) / sr.width()).clamp(0.0, 1.0);
                    }
                }
                let sv = get(node, si, 1.0);
                let mx = sr.min.x + sv.clamp(0.0, 1.0) * sr.width();
                painter.line_segment([Pos2::new(mx, sr.min.y - 2.0), Pos2::new(mx, sr.max.y + 2.0)], Stroke::new(3.0, Color32::BLACK));
                painter.line_segment([Pos2::new(mx, sr.min.y - 2.0), Pos2::new(mx, sr.max.y + 2.0)], Stroke::new(1.0, Color32::WHITE));
            }
        });
        let opening = std::mem::take(&mut self.hue_new);
        let esc = ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));
        if esc || (!opening && area.response.clicked_elsewhere()) {
            self.hue_pop = None;
        }
    }

    fn add_menu(&mut self, ui: &mut egui::Ui, patch: &mut Patch) {
        let Some((sp, gp)) = self.add_at else { return };
        let mut close = false;
        let all = modules::menu_list();
        let area = egui::Area::new(ui.make_persistent_id("patch_add_menu")).fixed_pos(gp).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                // ((v0.8.146) as the program's menus: a small capital heading, the sections as
                // rows the menu's width without frames, lit under the pointer)
                ui.visuals_mut().button_frame = false;
                ui.set_width(220.0);
                // (marked as a menu: its sections open to the side, as a menu's sub-menus, not
                // over the sections below)
                let menu = egui::UiBuilder::new().ui_stack_info(egui::UiStackInfo::new(egui::UiKind::Menu)).layout(egui::Layout::top_down_justified(egui::Align::Min));
                ui.scope_builder(menu, |ui| {
                    crate::ui_kit::group_heading(ui, "Add module");
                    for cat in Category::ALL {
                        // (v0.8.140) a section without modules is left out (as in the browser):
                        // "New, unclassified" empties when the owner places its modules
                        if !all.iter().any(|m| m.2 == cat) {
                            continue;
                        }
                        ui.menu_button(egui::RichText::new(cat.label()).color(cat_color(cat)), |ui| {
                            // ((v0.8.156) no mastered dot before the names, nor its room)
                            for (id, name, _) in all.iter().filter(|m| m.2 == cat) {
                                let b = ui.button(*name);
                                if b.clicked() {
                                    if let Some(nid) = patch.add(id, [sp.x, sp.y], &self.std) {
                                        self.sel = Some(nid);
                                    }
                                    close = true;
                                }
                            }
                        });
                    }
                    ui.separator();
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        });
        // the right-click that opened the menu is itself a click "elsewhere":
        // ignore it on the opening frame
        let opening = std::mem::take(&mut self.add_new);
        if close || (!opening && area.response.clicked_elsewhere() && !ui.ctx().any_popup_open()) {
            self.add_at = None;
        }
    }

    fn cable_window(&mut self, ui: &mut egui::Ui, patch: &mut Patch) {
        let Some(key) = self.cable_win else { return };
        // the cable is looked up by its ends every frame (closes when it is gone)
        let Some(ci) = patch.cables.iter().position(|c| (c.from, c.to) == key) else {
            self.cable_win = None;
            return;
        };
        let mut open = true;
        let mut remove = false;
        let band = self.jack_kind(patch, key.0 .0, JackId::Out(key.0 .1)) == Some(PortKind::Band);
        egui::Window::new("Patch cable").open(&mut open).resizable(false).collapsible(false).show(ui.ctx(), |ui| {
            if band {
                ui.label("Band cable: a whole radio band (complex baseband at the band rate, absolute power in dBm), as an antenna lead carries it.");
                ui.weak("No coax model: its loss and delay belong to the radio path (an attenuator: the receiver's antenna input gain).");
                if ui.button("Unplug").clicked() {
                    remove = true;
                }
                return;
            }
            let c = &mut patch.cables[ci];
            let mut phys = c.phys.is_some();
            crate::ui_kit::toggle(ui, &mut phys, "Physical cable (coax model)").on_hover_text(
                "Off: an ideal wire. On: the signal goes through the coax module's model of this cable — its type's loss (the manufacturer's sheet, through the line equations), a 50 Ω cable's echoes, and the travel time along it (4.0–5.1 ns a metre); from a studio output into a 75 Ω input. Physical cables on one output share it as through a T-piece.",
            );
            if phys && c.phys.is_none() {
                c.phys = Some(ntsc_core::patch::CablePhys { kind: 0, length: 2.0 });
            } else if !phys {
                c.phys = None;
            }
            if let Some(ph) = c.phys.as_mut() {
                // ((v0.8.135) the coax module's types, its sheets' data)
                let types = ntsc_core::stages::cable::COAX_TYPES;
                egui::ComboBox::from_label("Type").icon(crate::ui_kit::chevron).selected_text(types[(ph.kind as usize).min(types.len() - 1)]).show_ui(ui, |ui| {
                    for (i, t) in types.iter().enumerate() {
                        ui.selectable_value(&mut ph.kind, i as u8, *t);
                    }
                });
                ui.add(crate::ui_kit::Slider::new(&mut ph.length, 0.1..=1000.0).logarithmic(true).suffix(" m").text("Length"));
                ui.weak("Inside a feedback loop it runs sample by sample: its travel time is the loop's delay when longer than the loop's one sample.");
            }
            // ((v0.8.135) a T-piece: the physical cables on this output share it)
            let from = patch.cables[ci].from;
            let n = patch.cables.iter().filter(|k| k.from == from && k.phys.is_some()).count();
            if n > 1 && patch.cables[ci].phys.is_some() {
                let lv = ntsc_core::stages::cable::tee_level(n);
                ui.label(format!("{n} physical cables on this output, as through a T-piece: each gets {:.0} % of the level ({:+.1} dB) — a distribution amplifier gives each cable its own output.", 100.0 * lv, 20.0 * lv.log10()));
            }
            if ui.button("Unplug").clicked() {
                remove = true;
            }
        });
        if remove {
            patch.cables.remove(ci);
            self.cable_win = None;
        } else if !open {
            self.cable_win = None;
        }
    }

    fn contents(&mut self, ui: &mut egui::Ui, patch: &mut Patch) {
        let painter = ui.painter().clone();
        let pointer = ui.ctx().pointer_latest_pos().map(|p| match ui.ctx().layer_transform_from_global(ui.layer_id()) {
            Some(t) => t * p,
            None => p,
        });
        let released = ui.ctx().input(|i| i.pointer.any_released());
        let alt = ui.ctx().input(|i| i.modifiers.alt);
        let shift = ui.ctx().input(|i| i.modifiers.shift);
        self.jacks.clear();
        let mut remove: Option<u32> = None;
        let mut to_front: Option<u32> = None;
        let connected_in: std::collections::HashSet<(u32, Jack)> = patch.cables.iter().map(|c| c.to).collect();
        // ((v0.8.131) and the outputs with a cable: the TBC's face dims what an unpatched jack makes
        // idle)
        let connected_out: std::collections::HashSet<(u32, u16)> = patch.cables.iter().map(|c| c.from).collect();
        // visible part of the canvas (scene coordinates): modules outside it
        // only report their jack positions (for cables), nothing is drawn
        let vis = ui.clip_rect().expand(24.0);
        self.jack_vis.clear();
        self.pjack_vis.clear();
        // ((v0.8.145) no grid drawn — owner: "I want this background grid to be gone, visually";
        // the modules still snap to it, see `grid` / `grid_size`)
        let mut rects: Vec<Rect> = Vec::with_capacity(patch.nodes.len());
        // ((v0.8.144) every module's body in drawing order: a jack under a later module is not
        // painted over it)
        let mut bodies: Vec<(u32, Rect)> = Vec::with_capacity(patch.nodes.len());
        for n in 0..patch.nodes.len() {
            let id = patch.nodes[n].id;
            let Some(d) = self.descs.get(&patch.nodes[n].kind).cloned() else { continue };
            let lay = layout(&patch.nodes[n], &d);
            // the load readout sits above the header: keep cables off it too
            rects.push(Rect::from_min_max(lay.rect.min - Vec2::new(0.0, 12.0), lay.rect.max));
            bodies.push((id, lay.rect));
            if !vis.intersects(lay.rect.expand(16.0)) && self.move_raw.is_none_or(|(m, _)| m != id) {
                for (i, p) in lay.ins.iter().enumerate() {
                    self.jacks.insert((id, JackId::In(i as u16)), *p);
                }
                for (i, p) in lay.outs.iter().enumerate() {
                    self.jacks.insert((id, JackId::Out(i as u16)), *p);
                }
                {
                    // (every module: whole-frame ones take the modulation
                    // once per frame)
                    for &(pi, _, jp, _) in &lay.params {
                        self.jacks.insert((id, JackId::Param(pi as u16)), jp);
                    }
                }
                continue;
            }
            let node = &mut patch.nodes[n];
            let selected = self.sel == Some(id);
            // body ((v0.8.144) near black on a margin of the canvas's colour (a module over
            // another stands apart from it), a thin outline; selected: the outline bright — a
            // ring round the module was cut by every jack on its edge)
            painter.rect_filled(lay.rect.expand(5.0), theme::RADIUS + 5, theme::CANVAS);
            painter.rect_filled(lay.rect, theme::RADIUS, theme::BODY);
            painter.rect_stroke(lay.rect, theme::RADIUS, if selected { Stroke::new(1.5, theme::TEXT) } else { Stroke::new(1.0, theme::EDGE) }, egui::StrokeKind::Inside);
            // ((v0.8.144) bypassed: the category's colour, darkened — still colour-coded; the
            // knobs' arcs and switches grey. The New category's grey: its arcs light)
            let hc = if node.bypass { theme::mix(theme::BODY, cat_color(d.cat), 0.35) } else { cat_color(d.cat) };
            let arc_col = if node.bypass {
                theme::TEXT_DIM
            } else if d.cat == Category::New {
                theme::TEXT
            } else {
                cat_color(d.cat)
            };
            let rr = theme::RADIUS;
            painter.rect_filled(lay.head, egui::CornerRadius { nw: rr, ne: rr, sw: 0, se: 0 }, hc);
            let title = if node.title.is_empty() { d.name.to_string() } else { node.title.clone() };
            let head_txt = if node.bypass { theme::TEXT } else { theme::HEAD_TEXT };
            // (short of the header's buttons — and the sync badge — a long title ends in "…")
            let sync_badge = node.sync > 0 && d.main_in.is_some();
            let room = lay.head.width() - 52.0 - if sync_badge { 16.0 } else { 0.0 };
            // ((v0.8.145) placed by its capitals' middle: centred in the bar; (v0.8.147) in Inter,
            // the name semibold, the words in its brackets after it, quieter — owner: "Let's go
            // with 14")
            theme::title(&painter, lay.head.left() + 8.0, lay.head.center().y, room, &title, head_txt, theme::mix(hc, head_txt, 0.55));
            // header buttons: bypass, close
            let close_r = Rect::from_center_size(lay.head.right_center() - Vec2::new(11.0, 0.0), Vec2::splat(16.0));
            let byp_r = Rect::from_center_size(lay.head.right_center() - Vec2::new(30.0, 0.0), Vec2::splat(16.0));
            // header drag / select (registered first: buttons on top)
            let hr = ui.interact(lay.head, ui.make_persistent_id(("node_head", id)), Sense::click_and_drag());
            if hr.drag_started() {
                self.move_raw = Some((id, node.pos));
            }
            if hr.dragged() {
                let dd = hr.drag_delta();
                let base = match self.move_raw {
                    Some((m, p)) if m == id => p,
                    _ => node.pos,
                };
                let raw = [base[0] + dd.x, base[1] + dd.y];
                self.move_raw = Some((id, raw));
                node.pos = raw;
                if self.grid && self.grid_size >= 2.0 {
                    let g = self.grid_size;
                    node.pos = [(raw[0] / g).round() * g, (raw[1] / g).round() * g];
                }
                if shift {
                    // Shift: stick to the nearest height where one of this
                    // module's cables runs dead straight
                    let o = lay.head.min;
                    let own_off = |j: JackId| -> Option<f32> {
                        match j {
                            JackId::In(i) => lay.ins.get(i as usize).map(|p| p.y - o.y),
                            JackId::Out(i) => lay.outs.get(i as usize).map(|p| p.y - o.y),
                            JackId::Param(i) => lay.params.iter().find(|q| q.0 == i as usize).map(|q| q.2.y - o.y),
                        }
                    };
                    let jid = |j: Jack| match j {
                        Jack::In(i) => JackId::In(i),
                        Jack::Param(i) => JackId::Param(i),
                    };
                    let mut best: Option<f32> = None;
                    for c in &patch.cables {
                        let (own, other) = if c.to.0 == id && c.from.0 != id {
                            (own_off(jid(c.to.1)), self.jacks.get(&(c.from.0, JackId::Out(c.from.1))))
                        } else if c.from.0 == id && c.to.0 != id {
                            (own_off(JackId::Out(c.from.1)), self.jacks.get(&(c.to.0, jid(c.to.1))))
                        } else {
                            continue;
                        };
                        if let (Some(off), Some(p)) = (own, other) {
                            let y = p.y - off;
                            if best.is_none_or(|b| (y - raw[1]).abs() < (b - raw[1]).abs()) {
                                best = Some(y);
                            }
                        }
                    }
                    if let Some(y) = best {
                        node.pos[1] = y;
                    }
                }
            }
            if hr.drag_stopped() {
                self.move_raw = None;
            }
            if hr.clicked() || hr.drag_started() {
                self.sel = Some(id);
                to_front = Some(id);
            }
            let br = ui.interact(lay.rect.shrink2(Vec2::new(0.0, HEAD * 0.5)).translate(Vec2::new(0.0, HEAD * 0.5)), ui.make_persistent_id(("node_body", id)), Sense::click());
            if br.clicked() {
                self.sel = Some(id);
            }
            let cr = ui.interact(close_r, ui.make_persistent_id(("node_close", id)), Sense::click());
            theme::cross(&painter, close_r.center(), 7.0, if cr.hovered() { Color32::WHITE } else { head_txt });
            if cr.clicked() {
                remove = Some(id);
            }
            let bpr = ui.interact(byp_r, ui.make_persistent_id(("node_byp", id)), Sense::click()).on_hover_text("Bypass (outputs = inputs)");
            theme::text_mid(&painter, byp_r.center(), egui::Align::Center, "B", theme::mono(11.5), if node.bypass { Color32::from_rgb(255, 214, 64) } else if bpr.hovered() { Color32::WHITE } else { head_txt });
            if bpr.clicked() {
                node.bypass = !node.bypass;
            }
            // debug load above the module
            if let Some(&(pct, in_loop)) = self.perf.get(&id) {
                let col = if pct >= 30.0 {
                    Color32::from_rgb(255, 92, 80)
                } else if pct >= 10.0 {
                    Color32::from_rgb(255, 186, 60)
                } else {
                    theme::TEXT_DIM
                };
                let txt = if in_loop { format!("≈{pct:.1} % (loop)") } else { format!("{pct:.1} %") };
                painter.text(lay.head.left_top() + Vec2::new(8.0, -3.0), Align2::LEFT_BOTTOM, txt, theme::mono(10.0), col);
            }
            // a Source loading its file into RAM: a progress bar and the
            // time left, above the module (right of the load figure)
            if let Some(&(p, eta)) = self.src_loading.get(&id) {
                let bw = 70.0;
                let br = Rect::from_min_size(lay.head.left_top() + Vec2::new(52.0, -11.0), Vec2::new(bw, 7.0));
                painter.rect_filled(br, 2.0, Color32::from_gray(45));
                painter.rect_filled(Rect::from_min_size(br.min, Vec2::new(bw * p.clamp(0.0, 1.0), br.height())), 2.0, Color32::from_rgb(90, 170, 240));
                let txt = format!("RAM {:.0} %{}", p * 100.0, eta.map(|s| format!(" · {} left", ntsc_core::feeder::fmt_eta(s))).unwrap_or_default());
                painter.text(br.right_center() + Vec2::new(5.0, 0.0), Align2::LEFT_CENTER, txt, theme::mono(10.0), Color32::from_rgb(150, 200, 250));
            }
            // the standard it runs in (patches with several standards)
            if let Some(sys) = self.node_sys.get(&id) {
                use ntsc_core::standard::System as S;
                let col = match sys {
                    S::NtscM | S::NtscJ | S::Ntsc443 => Color32::from_rgb(120, 190, 255),
                    S::PalBG | S::PalI | S::PalM | S::PalN => Color32::from_rgb(140, 230, 140),
                    _ => Color32::from_rgb(240, 160, 220),
                };
                painter.text(lay.head.right_top() + Vec2::new(-2.0, -3.0), Align2::RIGHT_BOTTOM, sys.label(), theme::mono(10.0), col);
            }
            if sync_badge {
                // ((v0.8.144) in the header's text colour: light blue on the yellow Text header
                // could not be read)
                theme::text_mid(&painter, byp_r.center() - Vec2::new(18.0, 0.0), egui::Align::Center, "S", theme::mono(11.5), head_txt);
            }
            // ports
            // ((v0.8.144) labels in capitals: bright when patched, dim when not; each fitted
            // to its row — smaller, then cut with "…" — where it meets the next jack or the
            // label coming the other way: "VIDEO (COMPOSITE) IN" and "… OUT" ran into each
            // other on the narrow modules)
            let in_l: Vec<String> = d.ins.iter().map(|q| q.label.to_uppercase()).collect();
            let out_l: Vec<String> = d.outs.iter().map(|q| q.label.to_uppercase()).collect();
            // (the SDR: its modulation menus beside the inputs' labels, in front of the outputs')
            let menus = (d.id == "sdr").then(|| (lay.ins.first().map_or(lay.rect.min.x, |q| q.x) + 56.0 - 4.0, lay.rect.max.x - 104.0 + 6.0));
            let rooms = port_rooms(&painter, &lay, &in_l, &out_l, menus);
            for (i, p) in lay.ins.iter().enumerate() {
                let on = connected_in.contains(&(id, Jack::In(i as u16)));
                self.jack(ui, &painter, *p, (id, JackId::In(i as u16)), on, d.ins[i].kind);
                // ((v0.8.145) one size — cut with "…", never smaller)
                let f = theme::mono(10.0);
                let t = theme::fit(&painter, &in_l[i], f.clone(), rooms.0[i]);
                let cut = t != in_l[i];
                let lr = theme::text_mid(&painter, *p + Vec2::new(10.0, 0.0), egui::Align::Min, t, f, if on { theme::TEXT } else { theme::TEXT_DIM });
                if cut {
                    // (a cut name: whole on hover)
                    ui.interact(lr, ui.make_persistent_id(("in_lbl", id, i)), Sense::hover()).on_hover_text(d.ins[i].label);
                }
            }
            for (i, p) in lay.outs.iter().enumerate() {
                let on = connected_out.contains(&(id, i as u16));
                self.jack(ui, &painter, *p, (id, JackId::Out(i as u16)), on, d.outs[i].kind);
                let f = theme::mono(10.0);
                let t = theme::fit(&painter, &out_l[i], f.clone(), rooms.1[i]);
                let cut = t != out_l[i];
                let lr = theme::text_mid(&painter, *p - Vec2::new(10.0, 0.0), egui::Align::Max, t, f, if on { theme::TEXT } else { theme::TEXT_DIM });
                if cut {
                    ui.interact(lr, ui.make_persistent_id(("out_lbl", id, i)), Sense::hover()).on_hover_text(d.outs[i].label);
                }
            }
            if d.id == "sdr" {
                self.sdr_mod_menus(ui, &painter, id, node, &lay);
            }
            if lay.port_rows == 0 && d.ins.is_empty() && d.outs.is_empty() {
                painter.text(lay.head.left_bottom() + Vec2::new(8.0, 10.0), Align2::LEFT_CENTER, "(NO SIGNAL PORTS)", theme::mono(10.0), theme::TEXT_DIM);
            }
            if let Some(vr) = lay.viz {
                if d.id == "eq" {
                    self.eq_face(ui, &painter, id, node, vr, shift, alt);
                } else if matches!(d.id, "colorizer" | "rgb_colorizer") {
                    picker_face(ui, &painter, id, node, vr, d.id == "rgb_colorizer");
                } else if d.id == "colorgen" {
                    colorgen_face(ui, &painter, id, node, vr);
                } else if d.id == "cospal" {
                    if let Some(pop) = cospal_face(ui, &painter, id, node, vr) {
                        self.open_choice(pop.0, pop.1, pop.2);
                    }
                } else if d.id == "conv3" {
                    self.conv3_face(ui, &painter, id, node, vr);
                } else if d.id == "tv" {
                    faces::tv_face(ui, &painter, id, node, vr);
                } else if d.id == "rf_field" {
                    self.rf_face(ui, &painter, id, node, vr);
                } else if matches!(d.id, "envf" | "cornerpin" | "quadfade" | "spectrum" | "pitch") {
                    let vals = match self.viz.get(&id) {
                        Some(VizState::Values(v)) => Some(&v[..]),
                        _ => None,
                    };
                    match d.id {
                        "envf" => faces::envf_face(ui, &painter, id, node, vr, vals),
                        "cornerpin" => faces::cornerpin_face(ui, &painter, id, node, vr, vals),
                        "spectrum" => faces::spectrum_face(&painter, vr, vals),
                        "pitch" => faces::pitch_face(&painter, vr, vals),
                        _ => faces::quadfade_face(ui, &painter, id, node, vr, vals),
                    }
                } else if d.id == "sdr" {
                    let on: Vec<bool> = (0..d.ins.len()).map(|i| connected_in.contains(&(id, Jack::In(i as u16)))).collect();
                    self.sdr_face(ui, &painter, id, node, vr, &on, shift);
                } else if d.id == "catv" {
                    let st = self.node_sys.get(&id).map_or_else(|| self.std.clone(), |s| Standard::new(*s));
                    catv_face::draw(ui, &painter, id, node, vr, &st);
                } else if d.id == "vcr" {
                    let st = self.node_sys.get(&id).map_or_else(|| self.std.clone(), |s| Standard::new(*s));
                    let vals = match self.viz.get(&id) {
                        Some(VizState::Values(v)) => Some(&v[..]),
                        _ => None,
                    };
                    vcr_face::draw(ui, &painter, id, node, vr, &st, vals);
                } else if d.id == "laserdisc" {
                    let st = self.node_sys.get(&id).map_or_else(|| self.std.clone(), |s| Standard::new(*s));
                    let vals = match self.viz.get(&id) {
                        Some(VizState::Values(v)) => Some(&v[..]),
                        _ => None,
                    };
                    ld_face::draw(ui, &painter, id, node, vr, &st, vals);
                } else if d.id == "satellite" {
                    sat_face::draw(&painter, vr);
                } else if d.id == "tbc" {
                    tbc_face::draw(&painter, vr);
                } else if d.id == "switcher" {
                    mixer_face::draw(&painter, vr);
                } else if d.id == "coax" {
                    coax_face::draw(&painter, vr);
                } else if d.id == "rf" {
                    rflink_face::draw(&painter, vr);
                } else {
                    self.draw_viz(&painter, id, vr);
                }
            }
            // parameters
            // (v0.8.120) choice fields a face words itself (the VCR's speeds by the format's names)
            let face_txt: Vec<Option<String>> = if d.id == "vcr" {
                // ((v0.8.122) with the live values: Auto's input names the jacks it records from)
                let vals: Option<Vec<f32>> = match self.viz.get(&id) {
                    Some(VizState::Values(v)) => Some(v.clone()),
                    _ => None,
                };
                node.params.0.iter().map(|q| vcr_face::choice_text(q.key, node.params.idx(q.key), &node.params, vals.as_deref())).collect()
            } else if d.id == "laserdisc" {
                node.params.0.iter().map(|q| ld_face::choice_text(q.key, node.params.idx(q.key))).collect()
            } else if d.id == "satellite" {
                node.params.0.iter().map(|q| sat_face::choice_text(q.key, node.params.idx(q.key))).collect()
            } else if d.id == "tbc" {
                // (with the live values: Auto's input names the jacks it takes)
                let vals: Option<Vec<f32>> = match self.viz.get(&id) {
                    Some(VizState::Values(v)) => Some(v.clone()),
                    _ => None,
                };
                node.params.0.iter().map(|q| tbc_face::choice_text(q.key, node.params.idx(q.key), vals.as_deref())).collect()
            } else if d.id == "switcher" {
                node.params.0.iter().map(|q| mixer_face::choice_text(q.key, node.params.idx(q.key))).collect()
            } else if d.id == "coax" {
                // ((v0.8.135) with the live values: Auto's mains names the frequency it takes)
                let vals: Option<Vec<f32>> = match self.viz.get(&id) {
                    Some(VizState::Values(v)) => Some(v.clone()),
                    _ => None,
                };
                let st = self.node_sys.get(&id).map_or_else(|| self.std.clone(), |s| Standard::new(*s));
                node.params.0.iter().map(|q| coax_face::choice_text(q.key, node.params.idx(q.key), vals.as_deref(), &st)).collect()
            } else if d.id == "rf" {
                // ((v0.8.136) Auto's sound system names the one the standard takes)
                let st = self.node_sys.get(&id).map_or_else(|| self.std.clone(), |s| Standard::new(*s));
                node.params.0.iter().map(|q| rflink_face::choice_text(q.key, node.params.idx(q.key), &st)).collect()
            } else {
                Vec::new()
            };
            // ((v0.8.133) the vision mixer's knob words read its live values and its effect)
            let sw_vals: Option<Vec<f32>> = (d.id == "switcher")
                .then(|| match self.viz.get(&id) {
                    Some(VizState::Values(v)) => Some(v.clone()),
                    _ => None,
                })
                .flatten();
            // ((v0.8.134) the vision mixer's alone: `idx` of a key a module lacks panics — every
            // other module crashed the canvas at startup in v0.8.133)
            let sw_mode = if d.id == "switcher" { node.params.idx("mode") } else { 0 };
            for &(pi, cell, jp, knob) in &lay.params {
                let on = connected_in.contains(&(id, Jack::Param(pi as u16)));
                // (every knob has a jack; whole-frame modules take the
                // modulation once per frame, its mean over the frame)
                self.jack_small(ui, &painter, jp, (id, JackId::Param(pi as u16)), on);
                let depth = node.depth.get(pi).copied().unwrap_or(0.0);
                // ((v0.8.143) a knob that stops at set values — the audio codec's bitrates — and
                // the words it shows where its module's other setting fixes it)
                let steps = modules::knob_steps(d.id, &node.params, node.params.0[pi].key);
                let fixed_txt = modules::knob_text(d.id, &node.params, node.params.0[pi].key);
                let p = &mut node.params.0[pi];
                if knob {
                    let (min, max, log) = match p.kind {
                        ParamKind::Float { min, max, log, .. } => (min, max, log),
                        ParamKind::Int { min, max } => (min as f32, max as f32, false),
                        _ => (0.0, 1.0, false),
                    };
                    let to_n = |v: f32| if log { (v.max(min).ln() - min.ln()) / (max.ln() - min.ln()) } else { (v - min) / (max - min) };
                    let from_n = |t: f32| {
                        let t = t.clamp(0.0, 1.0);
                        if log { (min.ln() + t * (max.ln() - min.ln())).exp() } else { min + t * (max - min) }
                    };
                    let c = Pos2::new(cell.center().x, cell.min.y + 26.0);
                    let rad = 15.0;
                    let kr = ui.interact(Rect::from_center_size(c, Vec2::splat(2.0 * rad + 6.0)), ui.make_persistent_id(("knob", id, pi)), Sense::click_and_drag());
                    let unit = match p.kind {
                        ParamKind::Float { unit, .. } => unit,
                        _ => "",
                    };
                    // the hand moves a target; the knob glides after it
                    // (`knob_smooth`); a change made elsewhere ends a glide
                    let tau = self.knob_smooth.max(0.0) / 1000.0;
                    let dt = ui.ctx().input(|i| i.stable_dt).clamp(0.0, 0.1);
                    let is_int = matches!(p.kind, ParamKind::Int { .. });
                    let kv = (id, pi, 0u8);
                    let kd = (id, pi, 1u8);
                    if self.knob_anim.get(&kv).is_some_and(|a| a.written != p.value) {
                        self.knob_anim.remove(&kv);
                    }
                    if self.knob_anim.get(&kd).is_some_and(|a| a.written != depth) {
                        self.knob_anim.remove(&kd);
                    }
                    if kr.dragged() {
                        // screen-space movement (independent of the canvas
                        // zoom): knob_px pixels per full sweep, Shift finer
                        let pd = ui.ctx().input(|i| i.pointer.delta());
                        let dy = -pd.y / self.knob_px.max(20.0) / if shift { self.knob_fine.max(1.0) } else { 1.0 };
                        if alt || kr.dragged_by(egui::PointerButton::Secondary) {
                            let a = self.knob_anim.entry(kd).or_insert(KnobAnim { target: depth, pos: depth, vel: 0.0, written: depth });
                            a.target = (a.target + dy * 2.0).clamp(-1.0, 1.0);
                        } else {
                            let t0 = to_n(p.value);
                            let a = self.knob_anim.entry(kv).or_insert(KnobAnim { target: t0, pos: t0, vel: 0.0, written: p.value });
                            a.target = (a.target + dy).clamp(0.0, 1.0);
                        }
                    }
                    if kr.double_clicked() {
                        let t0 = to_n(p.value);
                        let a = self.knob_anim.entry(kv).or_insert(KnobAnim { target: t0, pos: t0, vel: 0.0, written: p.value });
                        a.target = to_n(p.default).clamp(0.0, 1.0);
                    }
                    let mut moving = false;
                    if let Some(a) = self.knob_anim.get_mut(&kv) {
                        let m = a.step(dt, tau);
                        moving |= m;
                        let settle = !m && !kr.dragged();
                        // (settled: exactly where the hand left it)
                        let tpos = if settle { a.target } else { a.pos };
                        let mut v = from_n(tpos);
                        if is_int {
                            v = v.round().clamp(min, max);
                        }
                        if let Some(st) = steps {
                            v = modules::snap_to(st, v);
                        }
                        a.written = v;
                        p.value = v;
                        if settle {
                            self.knob_anim.remove(&kv);
                        }
                    }
                    if let Some(a) = self.knob_anim.get_mut(&kd) {
                        let m = a.step(dt, tau);
                        moving |= m;
                        let settle = !m && !kr.dragged();
                        if let Some(dd) = node.depth.get_mut(pi) {
                            *dd = if settle { a.target } else { a.pos };
                            a.written = *dd;
                        }
                        if settle {
                            self.knob_anim.remove(&kd);
                        }
                    }
                    if moving {
                        ui.ctx().request_repaint();
                    }
                    let depth = node.depth.get(pi).copied().unwrap_or(0.0);
                    let p = &mut node.params.0[pi];
                    let t = to_n(p.value);
                    // ((v0.8.144) the track, the value's arc in the category's colour, a white
                    // pointer across it; the modulation depth outside)
                    // (a two-sided range — offsets, phases, tilts — fills from its zero)
                    let t0 = if !log && min < 0.0 && max > 0.0 { to_n(0.0) } else { 0.0 };
                    theme::knob(&painter, c, rad - 2.5, t0, t, arc_col, Some((depth, on)));
                    // more decimals while fine-adjusting
                    let extra = if kr.dragged() && shift { 2 } else { 0 };
                    // (the faces of the Cable TV plant and the VCR: their own captions and words
                    // for some values)
                    // ((v0.8.133) the vision mixer's T-bar: the position in effect, its live value)
                    let vt = knob_value_text(d.id, p, fixed_txt.clone(), steps.is_some(), (sw_mode, sw_vals.as_deref()), extra);
                    // ((v0.8.145) one size for every value — owner: "the number changes size on the
                    // UI in the codec module depending on the number, this is bad"; the words are
                    // made to fit instead, `knob_value_text`)
                    let vg = painter.layout_no_wrap(vt, theme::mono(theme::value_size()), theme::TEXT);
                    let vr = Align2::CENTER_CENTER.anchor_size(Pos2::new(cell.center().x, cell.min.y + 47.0), vg.size());
                    if vr.width() > 54.0 {
                        // (fine-adjusting: the long value over its neighbours, readable)
                        painter.rect_filled(vr.expand2(Vec2::new(3.0, 1.0)), 3.0, theme::BODY);
                    }
                    painter.galley(vr.min, vg, theme::TEXT);
                    // ((v0.8.144) ten characters at most, "…" included: the neighbours' captions
                    // stay apart)
                    // ((v0.8.159) made once per caption and kept, `knob_caption`)
                    knob_caption(face_label(d.id, p.key).unwrap_or(p.label), |lbl| {
                        painter.text(Pos2::new(cell.center().x, cell.min.y + 58.0), Align2::CENTER_CENTER, lbl, theme::mono(8.0), theme::CAPTION);
                    });
                    // a colour's hue knob: a small arrow (top right) opens a
                    // colour picker for the hue (and its saturation /
                    // lightness when the module has them)
                    if is_hue_knob(p) {
                        let ar = Rect::from_center_size(Pos2::new(cell.max.x - 6.0, cell.min.y + 8.0), Vec2::splat(11.0));
                        let resp = ui.interact(ar, ui.make_persistent_id(("huepick", id, pi)), Sense::click());
                        let col = if resp.hovered() || self.hue_pop.is_some_and(|h| h.0 == id && h.1 == pi) { Color32::WHITE } else { Color32::from_gray(150) };
                        let c0 = ar.center();
                        painter.add(Shape::convex_polygon(vec![c0 + Vec2::new(-4.0, -2.0), c0 + Vec2::new(4.0, -2.0), c0 + Vec2::new(0.0, 3.0)], col, Stroke::NONE));
                        if resp.clicked() {
                            // (the picker hangs under the knob's cell: the
                            // row's knobs stay in view)
                            let screen = ui.ctx().layer_transform_to_global(ui.layer_id()).map_or(cell, |t| t * cell);
                            if self.hue_pop.is_some_and(|h| h.0 == id && h.1 == pi) {
                                self.hue_pop = None;
                            } else {
                                self.hue_pop = Some((id, pi, screen));
                                self.hue_new = true;
                            }
                        }
                        resp.on_hover_text("Colour picker");
                    }
                    // ((v0.8.159) the words made only when shown, `hover_with`)
                    hover_with(kr, || {
                        format!(
                            "{}: {}\nDrag: change (Shift = fine) · double-click: default\nAlt / right-drag: modulation depth ({:+.0} %)\nSmall circle: modulation jack{}",
                            p.label,
                            fmt_val_p(p.value, unit, 2),
                            depth * 100.0,
                            if d.modulatable { "" } else { " (this module takes it once per frame: the modulator's mean over the frame)" }
                        )
                    });
                } else {
                    // choice / toggle line ((v0.8.144) an outlined rounded field)
                    let tr = Rect::from_min_max(Pos2::new(cell.min.x + 16.0, cell.min.y + 2.0), cell.max - Vec2::new(0.0, 2.0));
                    let fhov = pointer.is_some_and(|pp| tr.contains(pp));
                    theme::field(&painter, tr, fhov);
                    match p.kind {
                        ParamKind::Bool => {
                            let on_v = p.value >= 0.5;
                            let r = ui.interact(tr, ui.make_persistent_id(("tog", id, pi)), Sense::click());
                            if r.clicked() {
                                p.value = if on_v { 0.0 } else { 1.0 };
                            }
                            // ((v0.8.145) the setting's name where a choice's is, a switch at the
                            // field's right end where a choice's chevron is — its thumb sliding,
                            // the category's colour when on — both on the field's middle)
                            let t = ui.ctx().animate_bool_with_time(ui.make_persistent_id(("tog_a", id, pi)), on_v, 0.12);
                            // (the header's colour: the New category's light arcs made a white pill)
                            theme::switch(&painter, Pos2::new(tr.max.x - 17.0, tr.center().y), t, if node.bypass { theme::TEXT_DIM } else { cat_color(d.cat) });
                            let lbl = face_label(d.id, p.key).unwrap_or(p.label);
                            let f = theme::mono(10.0);
                            theme::text_mid(&painter, Pos2::new(tr.min.x + 8.0, tr.center().y), egui::Align::Min, theme::fit(&painter, lbl, f.clone(), tr.width() - 8.0 - 36.0), f, if on_v { theme::TEXT } else { theme::TEXT_DIM });
                            // ((v0.8.131) a face's short caption: the setting's own name on hover)
                            r.on_hover_text(p.label);
                        }
                        ParamKind::Choice(opts) => {
                            let idx = p.value.round().max(0.0) as usize;
                            let r = ui.interact(tr, ui.make_persistent_id(("choice", id, pi)), Sense::click());
                            if r.clicked() {
                                // drop-down list (drawn outside the canvas, see
                                // choice_popup) under the field, in screen space
                                let screen = ui.ctx().layer_transform_to_global(ui.layer_id()).map_or(tr, |t| t * tr);
                                self.open_choice(id, pi, screen);
                            }
                            let lbl = face_label(d.id, p.key).unwrap_or(p.label);
                            let val = face_txt.get(pi).cloned().flatten().unwrap_or_else(|| opts.get(idx).copied().unwrap_or("?").to_string());
                            // ((v0.8.144) a long choice ends in "…" short of the chevron)
                            let mut job = egui::text::LayoutJob::default();
                            job.append(&format!("{lbl}: "), 0.0, egui::TextFormat::simple(theme::mono(10.0), theme::TEXT_DIM));
                            job.append(&val, 0.0, egui::TextFormat::simple(theme::mono(10.0), theme::TEXT));
                            job.wrap = egui::text::TextWrapping::truncate_at_width(tr.width() - 26.0);
                            let gal = painter.layout_job(job);
                            // ((v0.8.145) by its capitals' middle, as the switches' names)
                            let at = theme::mid_pos(&gal, Pos2::new(tr.min.x + 8.0, tr.center().y), egui::Align::Min, theme::mono(10.0).size);
                            painter.galley(at, gal, theme::TEXT);
                            theme::chevron(&painter, tr.right_center() - Vec2::new(10.0, 0.0), if fhov { theme::TEXT } else { theme::TEXT_DIM });
                            // ((v0.8.159) the words made only when shown, `hover_with`)
                            hover_with(r, || format!("{}\nClick: choose from the list", p.label));
                        }
                        _ => {}
                    }
                }
            }
            // ((v0.8.143) stepped knobs on their steps — after a choice changed what they stop
            // at: another codec's bitrates)
            modules::snap_params(d.id, &mut node.params);
            // (v0.8.120) the VCR face dims the settings its current state does not use
            if d.id == "vcr" {
                if let Some(vr) = lay.viz {
                    let st = self.node_sys.get(&id).map_or_else(|| self.std.clone(), |s| Standard::new(*s));
                    let vals = match self.viz.get(&id) {
                        Some(VizState::Values(v)) => Some(&v[..]),
                        _ => None,
                    };
                    vcr_face::dim(&painter, vr, &node.params, &st, vals, &lay.params);
                }
            }
            if d.id == "laserdisc" {
                if let Some(vr) = lay.viz {
                    let st = self.node_sys.get(&id).map_or_else(|| self.std.clone(), |s| Standard::new(*s));
                    let vals = match self.viz.get(&id) {
                        Some(VizState::Values(v)) => Some(&v[..]),
                        _ => None,
                    };
                    ld_face::dim(&painter, vr, &node.params, &st, vals, &lay.params);
                }
            }
            if (d.id == "satellite" || d.id == "tbc" || d.id == "switcher" || d.id == "coax" || d.id == "rf") && lay.viz.is_some() {
                // (a partner knob a cable modulates is not "off": its dependents stay lit)
                let modded: Vec<&str> = node
                    .params
                    .0
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| node.depth.get(*i).is_some_and(|d| *d != 0.0) && connected_in.contains(&(id, Jack::Param(*i as u16))))
                    .map(|(_, q)| q.key)
                    .collect();
                if d.id == "tbc" {
                    let st = self.node_sys.get(&id).map_or_else(|| self.std.clone(), |s| Standard::new(*s));
                    let jin = |key: &str| d.ins.iter().position(|q| q.key == key).is_some_and(|i| connected_in.contains(&(id, Jack::In(i as u16))));
                    let jout = |key: &str| d.outs.iter().position(|q| q.key == key).is_some_and(|i| connected_out.contains(&(id, i as u16)));
                    tbc_face::dim(&painter, &node.params, &st, &modded, &lay.params, jin("dropout"), jout("adv_sync"));
                } else if d.id == "switcher" {
                    let st = self.node_sys.get(&id).map_or_else(|| self.std.clone(), |s| Standard::new(*s));
                    let b_in = d.ins.iter().position(|q| q.key == "b_video").is_some_and(|i| connected_in.contains(&(id, Jack::In(i as u16))));
                    mixer_face::dim(&painter, &node.params, &st, &modded, &lay.params, b_in);
                } else if d.id == "coax" {
                    coax_face::dim(&painter, &node.params, &modded, &lay.params);
                } else if d.id == "rf" {
                    let st = self.node_sys.get(&id).map_or_else(|| self.std.clone(), |s| Standard::new(*s));
                    rflink_face::dim(&painter, &node.params, &st, &modded, &lay.params);
                } else {
                    sat_face::dim(&painter, &node.params, &modded, &lay.params);
                }
            }
        }
        if let Some(r) = remove {
            patch.remove(r);
            if self.sel == Some(r) {
                self.sel = None;
            }
        }
        if let Some(f) = to_front {
            if let Some(i) = patch.nodes.iter().position(|n| n.id == f) {
                let n = patch.nodes.remove(i);
                patch.nodes.push(n);
            }
        }
        self.node_rects = rects;
        // all module rectangles, hashed once per frame: a route checked
        // against the same set is still valid without looking at its window
        let all_rects = rects_hash(&self.node_rects, None);
        // ---- cables: signal cables run around modules, modulation cables
        // (to knobs) go straight over them
        let mut hovered_cable: Option<usize> = None;
        // SDR audio inputs sit in the middle of the module: their cables
        // come in over its top edge and down the gap between the two input
        // columns (not across the video column)
        let sdr_tops: HashMap<u32, f32> = patch
            .nodes
            .iter()
            .filter(|n| n.kind == "sdr")
            .filter_map(|n| self.descs.get(&n.kind).map(|d| (n.id, layout(n, d).rect.min.y)))
            .collect();
        // band cables: (carries a band: same standard at both ends, the
        // label of what the reader does to it)
        let mut band_cables: HashMap<usize, (bool, Option<String>)> = HashMap::new();
        for (ci, c) in patch.cables.iter().enumerate() {
            if !matches!(c.to.1, Jack::In(_)) || self.jack_kind(patch, c.from.0, JackId::Out(c.from.1)) != Some(PortKind::Band) {
                continue;
            }
            let fs_of = |id: u32| self.node_sys.get(&id).map_or(self.std.fs, |s| Standard::new(*s).fs);
            let (sa, sb) = (self.node_sys.get(&c.from.0), self.node_sys.get(&c.to.0));
            let same = sa == sb;
            let txt = match (patch.node(c.from.0), patch.node(c.to.0)) {
                (Some(a), Some(b)) => band_link_text(a, b, same.then(|| (fs_of(c.from.0), fs_of(c.to.0)))),
                _ => None,
            };
            band_cables.insert(ci, (same, txt));
        }
        let n_cables = patch.cables.len();
        self.routes.retain(|k, _| *k < n_cables);
        // ((v0.8.144) two passes: every visible cable's corners first — routed, or the plain
        // route — then the metro bundles across all of them, then the drawing)
        // (cable index, corners, an SDR audio input's jack and the point over its module)
        let mut lines: Vec<(usize, Vec<Pos2>, Option<(Pos2, Pos2)>)> = Vec::new();
        for (ci, c) in patch.cables.iter().enumerate() {
            let (Some(&a), Some(&b)) = (
                self.jacks.get(&(c.from.0, JackId::Out(c.from.1))),
                self.jacks.get(&(
                    c.to.0,
                    match c.to.1 {
                        Jack::In(i) => JackId::In(i),
                        Jack::Param(i) => JackId::Param(i),
                    },
                )),
            ) else {
                continue;
            };
            // off-screen cables (a route stays within the router window)
            if !vis.intersects(Rect::from_two_pos(a, b).expand(if self.cable_route { 280.0 } else { 70.0 })) {
                continue;
            }
            // (an SDR audio input: routed to a point over the module's top
            // edge, then straight down the gap and into the jack)
            let mid_in = match c.to.1 {
                // (34 px up: clear of the load readout and of the router's clearance
                // round the module, so the route goes round the SDR, not over it)
                Jack::In(i) if (modules::sdr::NV..modules::sdr::NV + modules::sdr::NA).contains(&(i as usize)) => sdr_tops.get(&c.to.0).map(|&top| (b, Pos2::new(b.x - 8.5, top - 34.0))),
                _ => None,
            };
            let b = mid_in.map_or(b, |(_, e)| e);
            let corners: Vec<Pos2> = if self.cable_route && matches!(c.to.1, Jack::In(_)) {
                // ((v0.8.144) one clearance for every cable: cables through the same gap share
                // its corridor, and are laid side by side there as a bundle; v0.8.143 gave each
                // of three cables its own clearance, so that they lay apart)
                let margin = 12.0;
                let ends = {
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    for v in [a.x, a.y, b.x, b.y, margin] {
                        v.to_bits().hash(&mut h);
                    }
                    h.finish()
                };
                // (covers every module the router can see: its window, 260,
                // plus the obstacles' clearance, margin + 10 at the sides; + 2
                // against rounding at the edge)
                let win = Rect::from_two_pos(a, b).expand(260.0 + margin + 12.0);
                match self.routes.get_mut(&ci) {
                    // nothing has moved since the route was last checked
                    Some(r) if r.ends == ends && r.all == all_rects => r.pts.to_vec(),
                    r => {
                        let wk = rects_hash(&self.node_rects, Some(win));
                        match r {
                            // modules moved, but none near this cable
                            Some(r) if r.ends == ends && r.win == wk => {
                                r.all = all_rects;
                                r.pts.to_vec()
                            }
                            _ => {
                                let p: std::sync::Arc<[Pos2]> = route_cable(a, b, &self.node_rects, margin).into();
                                self.routes.insert(ci, Route { ends, win: wk, all: all_rects, pts: p.clone() });
                                p.to_vec()
                            }
                        }
                    }
                }
            } else {
                plain_route(a, b)
            };
            lines.push((ci, corners, mid_in));
        }
        {
            let mut paths: Vec<Vec<Pos2>> = lines.iter_mut().map(|l| std::mem::take(&mut l.1)).collect();
            theme::bundle(&mut paths, PITCH);
            for (l, p) in lines.iter_mut().zip(paths) {
                l.1 = p;
            }
        }
        // (source jack, points, width, colour, hovered); labels: (point, text, colour)
        let mut draw: Vec<((u32, u16), Vec<Pos2>, f32, Color32, bool)> = Vec::with_capacity(lines.len());
        let mut labels: Vec<(Pos2, String, Color32)> = Vec::new();
        for (ci, corners, mid_in) in &lines {
            let (ci, c) = (*ci, &patch.cables[*ci]);
            let mut pts = theme::metro_corners(corners, METRO_C, METRO_E);
            if let Some((jack, e)) = mid_in {
                pts.extend([Pos2::new(e.x, jack.y - 4.0), Pos2::new(e.x + 4.0, jack.y), *jack]);
            }
            let mut hov = false;
            if let Some(pp) = pointer {
                if self.drag.is_none() {
                    hov = path_dist(&pts, pp) < 5.0;
                }
            }
            if hov {
                hovered_cable = Some(ci);
            }
            let band = band_cables.get(&ci);
            let col = match band {
                Some((false, _)) => BAND_BAD,
                Some(_) => BAND_COL,
                None => self.src_color(patch, c.from.0, c.from.1),
            };
            // ((v0.8.144) metro lines: solid, a dark casing; physical and band cables wider,
            // modulation cables thinner)
            let width = if c.phys.is_some() || band.is_some() {
                5.5
            } else if matches!(c.to.1, Jack::Param(_)) {
                2.5
            } else {
                4.0
            };
            if let Some(ph) = c.phys {
                let pct = self.cable_perf.get(&ci).map(|p| format!(" · {p:.1} %")).unwrap_or_default();
                labels.push((path_mid(&pts), format!("{:.1} m{pct}", ph.length), Color32::WHITE));
            }
            // a band cable whose reader resamples / shifts the band (or
            // gets nothing: another standard): say so on the cable
            if let Some((_, Some(txt))) = band {
                labels.push((path_mid(&pts), txt.clone(), Color32::from_rgb(215, 195, 255)));
            }
            draw.push((c.from, pts, width, col, hov));
        }
        // ((v0.8.144) the cables from one output jack: all their casings, then all their lines —
        // one cable's casing cut a sliver out of its neighbour where they part)
        draw.sort_by_key(|d| d.0);
        for grp in draw.chunk_by(|a, b| a.0 == b.0) {
            for (_, pts, w, _, hov) in grp {
                theme::cable_casing(&painter, pts, *w, *hov);
            }
            for (_, pts, w, col, hov) in grp {
                theme::cable_line(&painter, pts, *w, *col, *hov);
            }
        }
        // (the cables' words over every cable, on a patch of the canvas's colour)
        for (m, txt, col) in labels {
            let gal = painter.layout_no_wrap(txt, theme::mono(10.0), col);
            let r = Align2::CENTER_BOTTOM.anchor_size(m + Vec2::new(0.0, -8.0), gal.size());
            painter.rect_filled(r.expand(2.0), 3.0, theme::CANVAS);
            painter.galley(r.min, gal, col);
        }
        // ((v0.8.144) the jacks over the cables' ends — but not over a module drawn later,
        // on top of theirs)
        let order: HashMap<u32, usize> = bodies.iter().enumerate().map(|(k, b)| (b.0, k)).collect();
        let covered = |nid: u32, p: Pos2| order.get(&nid).is_some_and(|&k| bodies[k + 1..].iter().any(|b| b.1.contains(p)));
        for &(nid, p, on, hov, kind) in &self.jack_vis {
            if covered(nid, p) {
                continue;
            }
            if kind == PortKind::Band {
                let rr = JACK_R + 1.0;
                let hex: Vec<Pos2> = (0..6).map(|k| p + Vec2::angled(std::f32::consts::FRAC_PI_3 * k as f32) * rr).collect();
                painter.add(Shape::convex_polygon(hex, theme::CANVAS, Stroke::new(if hov { 2.0 } else { 1.5 }, if on { BAND_COL } else { BAND_COL.gamma_multiply(0.55) })));
                if on {
                    painter.circle_filled(p, 0.5 * JACK_R, BAND_COL);
                }
            } else {
                theme::jack(&painter, p, JACK_R, on, hov, Color32::WHITE, theme::PORT_RING);
            }
        }
        // (modulation jacks: a faint thin ring — rows of them read as bullets — pink patched)
        for &(nid, p, on, hov) in &self.pjack_vis {
            if covered(nid, p) {
                continue;
            }
            theme::jack(&painter, p, 3.8, on, hov, theme::MOD, (theme::MOD_RING, 1.0));
        }
        if let Some(ci) = hovered_cable {
            let right = ui.ctx().input(|i| i.pointer.button_clicked(egui::PointerButton::Secondary));
            if right {
                let c = &patch.cables[ci];
                self.cable_win = Some((c.from, c.to));
                self.add_at = None;
                self.cable_clicked = true;
            }
        }
        // Ctrl drag: the R, G, B ports the grabbed jack belongs to
        if std::mem::take(&mut self.group_resolve) {
            match self.drag {
                Some(Drag::FromOut(n, p)) => match self.rgb_ports(patch, n, false, p) {
                    Some(t) => self.drag_srcs = t.iter().map(|&o| Some((n, o))).collect(),
                    None => self.group = 1,
                },
                Some(Drag::FromIn(n, Jack::In(i))) => match self.rgb_ports(patch, n, true, i) {
                    Some(t) => self.drag_dsts = t.to_vec(),
                    None => self.group = 1,
                },
                _ => self.group = 1,
            }
        }
        // picking up a patched input's cable: re-patch it from its source
        if self.pick {
            self.pick = false;
            if let Some(Drag::FromIn(tid, j)) = self.drag {
                // inputs being picked up: the one pressed (with Ctrl: the
                // R, G, B inputs it belongs to); their cables come along
                let slots: Vec<Jack> = if self.group > 1 { self.drag_dsts.iter().map(|&i| Jack::In(i)).collect() } else { vec![j] };
                let srcs: Vec<Option<(u32, u16)>> = slots
                    .iter()
                    .map(|&sj| patch.cables.iter().position(|c| c.to == (tid, sj)).map(|ci| patch.cables.remove(ci).from))
                    .collect();
                if let Some(Some(lead)) = srcs.iter().find(|x| x.is_some()).copied() {
                    self.drag = Some(Drag::FromOut(lead.0, lead.1));
                    self.drag_srcs = srcs;
                }
            }
        }
        // ---- cable being dragged
        if let (Some(dr), Some(pp)) = (self.drag, pointer) {
            let a = match dr {
                Drag::FromOut(nid, port) => self.jacks.get(&(nid, JackId::Out(port))).copied(),
                Drag::FromIn(nid, j) => self.jacks.get(&(
                    nid,
                    match j {
                        Jack::In(i) => JackId::In(i),
                        Jack::Param(i) => JackId::Param(i),
                    },
                ))
                .copied(),
            };
            // ((v0.8.144) a cable as it will be drawn: its source's colour — white while the
            // source is not known yet — bright)
            let lead = |pts: Vec<Pos2>, col: Color32| theme::cable(&painter, &pts, 4.0, col, true);
            match dr {
                Drag::FromOut(..) if self.drag_srcs.len() > 1 => {
                    // a bundle: one lead per source, ends one jack apart
                    for (k, src) in self.drag_srcs.iter().enumerate() {
                        if let Some(((n, o), sp)) = src.and_then(|(n, o)| self.jacks.get(&(n, JackId::Out(o))).map(|p| ((n, o), *p))) {
                            lead(cable_path(sp, pp + Vec2::new(0.0, k as f32 * ROW)), self.src_color(patch, n, o));
                        }
                    }
                }
                Drag::FromIn(nid, Jack::In(_)) if self.group > 1 => {
                    for (k, &ji) in self.drag_dsts.iter().enumerate() {
                        if let Some(dp) = self.jacks.get(&(nid, JackId::In(ji))).copied() {
                            lead(cable_path(pp + Vec2::new(0.0, k as f32 * ROW), dp), theme::TEXT);
                        }
                    }
                }
                _ => {
                    if let Some(a) = a {
                        let (s, e, col) = match dr {
                            Drag::FromOut(n, o) => (a, pp, self.src_color(patch, n, o)),
                            Drag::FromIn(..) => (pp, a, theme::TEXT),
                        };
                        lead(cable_path(s, e), col);
                    }
                }
            }
            if released {
                // drop on the nearest compatible jack (a band cable only on
                // a band jack, a signal cable only on a signal / modulation
                // jack)
                let from_kind = match dr {
                    Drag::FromOut(nid, port) => self.jack_kind(patch, nid, JackId::Out(port)),
                    Drag::FromIn(nid, Jack::In(i)) => self.jack_kind(patch, nid, JackId::In(i)),
                    Drag::FromIn(_, Jack::Param(_)) => Some(PortKind::Signal),
                };
                let near: Vec<((u32, JackId), f32)> = self.jacks.iter().filter(|(_, p)| p.distance(pp) < 16.0).map(|(k, p)| (*k, p.distance(pp))).collect();
                let target = near
                    .into_iter()
                    .filter(|(k, _)| from_kind.is_none() || self.jack_kind(patch, k.0, k.1) == from_kind)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(k, _)| k);
                match (dr, target) {
                    (Drag::FromOut(_, _), Some((tid, JackId::In(i)))) if self.drag_srcs.len() > 1 => {
                        // bundle R, G, B -> the R, G, B inputs of the target
                        // (or the input dropped on and the two below it)
                        let dst: Vec<u16> = self.rgb_ports(patch, tid, true, i).map(|t| t.to_vec()).unwrap_or_else(|| (i..i + 3).collect());
                        for (src, ji) in self.drag_srcs.iter().zip(dst) {
                            if let Some(src) = src {
                                if self.jacks.contains_key(&(tid, JackId::In(ji))) && self.jacks.contains_key(&(src.0, JackId::Out(src.1))) {
                                    patch.connect(*src, (tid, Jack::In(ji)));
                                }
                            }
                        }
                    }
                    (Drag::FromIn(tid, Jack::In(_)), Some((nid, JackId::Out(port)))) if self.group > 1 => {
                        let src: Vec<u16> = self.rgb_ports(patch, nid, false, port).map(|t| t.to_vec()).unwrap_or_else(|| (port..port + 3).collect());
                        for (&ji, op) in self.drag_dsts.iter().zip(src) {
                            if self.jacks.contains_key(&(tid, JackId::In(ji))) && self.jacks.contains_key(&(nid, JackId::Out(op))) {
                                patch.connect((nid, op), (tid, Jack::In(ji)));
                            }
                        }
                    }
                    (Drag::FromOut(nid, port), Some((tid, JackId::In(i)))) => {
                        patch.connect((nid, port), (tid, Jack::In(i)));
                    }
                    (Drag::FromOut(nid, port), Some((tid, JackId::Param(i)))) => {
                        patch.connect((nid, port), (tid, Jack::Param(i)));
                        // a fresh modulation patch gets an audible depth
                        if let Some(n) = patch.node_mut(tid) {
                            if let Some(d) = n.depth.get_mut(i as usize) {
                                if *d == 0.0 {
                                    *d = 0.25;
                                }
                            }
                        }
                    }
                    (Drag::FromIn(tid, j), Some((nid, JackId::Out(port)))) => {
                        patch.connect((nid, port), (tid, j));
                        if let Jack::Param(i) = j {
                            if let Some(n) = patch.node_mut(tid) {
                                if let Some(d) = n.depth.get_mut(i as usize) {
                                    if *d == 0.0 {
                                        *d = 0.25;
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
                self.drag = None;
                self.drag_srcs.clear();
                self.group = 1;
            }
        } else if released {
            self.drag = None;
            self.drag_srcs.clear();
            self.group = 1;
        }
    }

    /// A signal jack: press to start / pick up a cable. A band jack is a
    /// hexagon with a violet rim (it takes band cables only).
    fn jack(&mut self, ui: &egui::Ui, painter: &egui::Painter, p: Pos2, key: (u32, JackId), on: bool, kind: PortKind) {
        self.jacks.insert(key, p);
        let r = ui.interact(Rect::from_center_size(p, Vec2::splat(2.0 * JACK_R + 4.0)), ui.make_persistent_id(("jack", key.0, key.1)), Sense::drag());
        let hov = r.hovered();
        // ((v0.8.144) painted after the cables: `paint_jacks`)
        let _ = painter;
        self.jack_vis.push((key.0, p, on, hov, kind));
        if r.drag_started() {
            self.start_drag(ui, key);
        }
    }

    /// (v0.8.144) The colour of the cables from output `o` of node `n`: an R, G, B or Y, Pb, Pr
    /// output its channel's (`trio_color`), any other the hashed metro colour.
    fn src_color(&self, patch: &Patch, n: u32, o: u16) -> Color32 {
        patch.node(n).and_then(|nd| self.descs.get(&nd.kind)).and_then(|d| trio_color(&d.outs, o)).unwrap_or_else(|| cable_color(n, o))
    }

    /// The kind of a jack on the canvas (None: a node or port not known).
    fn jack_kind(&mut self, patch: &Patch, id: u32, j: JackId) -> Option<PortKind> {
        // ((v0.8.159) the kind borrowed from the patch — not the PatchUi's: no copy needed; until
        // v0.8.158 a String copied per call, for every cable every frame)
        let kind = &patch.node(id)?.kind;
        let d = self.desc(kind)?;
        match j {
            JackId::In(i) => d.ins.get(i as usize).map(|p| p.kind),
            JackId::Out(i) => d.outs.get(i as usize).map(|p| p.kind),
            JackId::Param(_) => Some(PortKind::Signal),
        }
    }

    fn jack_small(&mut self, ui: &egui::Ui, painter: &egui::Painter, p: Pos2, key: (u32, JackId), on: bool) {
        self.jacks.insert(key, p);
        let r = ui.interact(Rect::from_center_size(p, Vec2::splat(12.0)), ui.make_persistent_id(("pjack", key.0, key.1)), Sense::drag()).on_hover_text("Modulation jack");
        let _ = painter;
        self.pjack_vis.push((key.0, p, on, r.hovered()));
        if r.drag_started() {
            self.start_drag(ui, key);
        }
    }

    /// The R, G, B ports (input or output side) of node `nid` that port
    /// `idx` belongs to, in R, G, B order. Ports are a trio when their keys
    /// share a prefix and end in r / g / b ("r g b", "fr fg fb"), or their
    /// labels end in "(R)" / "(G)" / "(B)".
    fn rgb_ports(&mut self, patch: &Patch, nid: u32, inputs: bool, idx: u16) -> Option<[u16; 3]> {
        let kind = patch.node(nid)?.kind.clone();
        let d = self.desc(&kind)?;
        let ports = if inputs { &d.ins } else { &d.outs };
        let me = ports.get(idx as usize)?;
        let find = |pred: &dyn Fn(&ntsc_core::patch::Port) -> bool| ports.iter().position(pred).map(|i| i as u16);
        if let Some(pre) = me.key.strip_suffix(['r', 'g', 'b']) {
            let k = |c: char| format!("{pre}{c}");
            let (r, g, b) = (find(&|q| q.key == k('r')), find(&|q| q.key == k('g')), find(&|q| q.key == k('b')));
            if let (Some(r), Some(g), Some(b)) = (r, g, b) {
                if [r, g, b].contains(&idx) {
                    return Some([r, g, b]);
                }
            }
        }
        let lab = |c: &str| find(&|q| q.label.ends_with(&format!("({c})")));
        match (lab("R"), lab("G"), lab("B")) {
            (Some(r), Some(g), Some(b)) if [r, g, b].contains(&idx) => Some([r, g, b]),
            _ => None,
        }
    }

    fn start_drag(&mut self, ui: &egui::Ui, key: (u32, JackId)) {
        // Ctrl: carry three neighbouring cables at once (R, G, B)
        self.group = if ui.ctx().input(|i| i.modifiers.command) && !matches!(key.1, JackId::Param(_)) { 3 } else { 1 };
        self.drag_srcs = match key.1 {
            JackId::Out(p) => vec![Some((key.0, p))],
            _ => Vec::new(),
        };
        self.drag_dsts.clear();
        self.group_resolve = self.group > 1;
        self.drag = Some(match key.1 {
            JackId::Out(p) => Drag::FromOut(key.0, p),
            JackId::In(i) => Drag::FromIn(key.0, Jack::In(i)),
            JackId::Param(i) => Drag::FromIn(key.0, Jack::Param(i)),
        });
        // a patched input picks its cable up (resolved with the patch in `contents`)
        self.pick = true;
    }
}

impl PatchUi {
    /// Inspector for the selected module: every parameter ("pin" = show on
    /// the module face), modulation depths, sync protection, bypass, settings.
    /// (v0.8.126) Opens a file dialog on a thread of its own (one at a time); its path goes to
    /// node `id` when it is answered (`apply_picks`).
    fn pick_for(&self, id: u32, dialog: impl FnOnce() -> Option<std::path::PathBuf> + Send + 'static) {
        if self.picking.swap(true, std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let (slot, busy) = (self.picked.clone(), self.picking.clone());
        std::thread::spawn(move || {
            if let Some(p) = dialog() {
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((id, p.display().to_string()));
            }
            busy.store(false, std::sync::atomic::Ordering::Relaxed);
        });
    }

    /// (v0.8.126) A module's file dialog answered: the path into its node (the app calls this
    /// every frame).
    pub fn apply_picks(&mut self, patch: &mut Patch) {
        let got = self.picked.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some((id, path)) = got {
            if let Some(n) = patch.node_mut(id) {
                n.data = path;
            }
        }
    }

    pub fn inspector(&mut self, ui: &mut egui::Ui, patch: &mut Patch) {
        let Some(id) = self.sel else {
            crate::settings_ui::note(ui, "Select a module to see all its settings. Right-click the canvas or drag from the browser to add modules.");
            return;
        };
        let Some(kind) = patch.node(id).map(|n| n.kind.clone()) else {
            self.sel = None;
            return;
        };
        let Some(d) = self.desc(&kind).cloned() else { return };
        let mods: Vec<u16> = patch.cables.iter().filter_map(|c| if c.to.0 == id { if let Jack::Param(i) = c.to.1 { Some(i) } else { None } } else { None }).collect();
        let mut dup = false;
        let mut del = false;
        let first_tv = patch.tv_ids().first() == Some(&id);
        let Some(node) = patch.node_mut(id) else { return };
        // ((v0.8.153, DECISIONS 425) the settings lists' look, the module's category colour its
        // accent) one row: the tabs, which module, Bypass, its sync, its actions at the right end
        let accent = cat_color(d.cat);
        {
            let name = if node.title.is_empty() { d.name.to_string() } else { format!("{} ({})", node.title, d.name) };
            let mut s = node.sync as usize;
            let acts = crate::settings_ui::inspector_head(
                ui,
                &mut self.insp_info,
                &name,
                d.help,
                accent,
                &mut node.bypass,
                d.main_in.is_some().then_some(&mut s),
                &SYNC_MODES,
                egui::Id::unique(("insp_head", id)),
            );
            node.sync = s as u8;
            if acts.reset {
                node.params.reset();
            }
            dup |= acts.dup;
            del |= acts.del;
        }
        if self.insp_info {
            // Help tab ((v0.8.161) "Module" before): its title, its text, its help page
            ui.horizontal(|ui| {
                ui.label("Title");
                ui.add(egui::TextEdit::singleline(&mut node.title).desired_width(220.0).hint_text(d.name));
                ui.weak(format!("(module: {})", d.name));
            });
            if kind == "encoder" {
                ui.horizontal(|ui| {
                    ui.label("Caption text");
                    ui.add(egui::TextEdit::singleline(&mut node.data).hint_text("NTSC SYNTH - REAL TIME COMPOSITE VIDEO"));
                });
            }
            ui.separator();
            // ((v0.8.129) the LaserDisc's figures, off its face: owner, "Leave that to the settings
            // or module TAB")
            // ((v0.8.130) and the satellite link's)
            // ((v0.8.131) and the TBC's, (v0.8.133) the vision mixer's, (v0.8.135) the coax cable's,
            // (v0.8.136) the RF link's)
            let figs = (kind == "laserdisc" || kind == "satellite" || kind == "tbc" || kind == "switcher" || kind == "coax" || kind == "rf").then(|| {
                let st = self.node_sys.get(&id).map_or_else(|| self.std.clone(), |s| Standard::new(*s));
                let vals = match self.viz.get(&id) {
                    Some(VizState::Values(v)) => Some(&v[..]),
                    _ => None,
                };
                if kind == "laserdisc" {
                    ld_face::figures_text(&node.params, &st, vals)
                } else if kind == "tbc" {
                    tbc_face::figures_text(&node.params, &st, vals)
                } else if kind == "switcher" {
                    mixer_face::figures_text(&node.params, &st, vals)
                } else if kind == "coax" {
                    coax_face::figures_text(&node.params, &st, vals)
                } else if kind == "rf" {
                    rflink_face::figures_text(&node.params, &st, vals)
                } else {
                    sat_face::figures_text(&node.params, &st, vals)
                }
            });
            // ((v0.8.161) the module's help page: what it does, every setting, figures; the live
            // figures of the modules that have them on top)
            crate::help::show(ui, &mut self.help, &kind, &d, &node.params, accent, figs);
            if dup {
                self.sel = patch.duplicate(id);
            }
            if del {
                patch.remove(id);
                self.sel = None;
            }
            return;
        }
        match kind.as_str() {
            "source" => {
                // (a live input: its name as the Live inputs menu has it, not how the patch stores it)
                let live = ntsc_core::external_io::SourceSpec::parse(&node.data).map(|s| s.label());
                let what = if node.data.is_empty() { "test pattern (choose it below)".to_string() } else { live.unwrap_or_else(|| node.data.clone()) };
                let b = crate::settings_ui::action_row(ui, &["Open video / image…", "Open folder (playlist)…", "Test pattern"], &what);
                if b[0].clicked() {
                    // (a still image is held; a GIF plays like a clip) ((v0.8.126) the dialog
                    // on its own thread: the window goes on)
                    self.pick_for(id, || {
                        let all: Vec<&str> = ntsc_core::source::VIDEO_EXTS.iter().chain(ntsc_core::source::IMAGE_EXTS).copied().collect();
                        rfd::FileDialog::new()
                            .add_filter("Video and images", &all)
                            .add_filter("Video", ntsc_core::source::VIDEO_EXTS)
                            .add_filter("Images (still, GIF)", ntsc_core::source::IMAGE_EXTS)
                            .add_filter("All files", &["*"])
                            .pick_file()
                    });
                }
                // a folder: its videos one after the other (the order:
                // Folder: order below; Loop repeats the list)
                if b[1].clicked() {
                    self.pick_for(id, || rfd::FileDialog::new().pick_folder());
                }
                if b[2].clicked() {
                    node.data.clear();
                }
                // (its live video: the Live inputs section, among the settings below)
            }
            "fx_reverb" => {
                // (v0.8.160) the convolution's own impulse response: a WAV file (other sound files
                // through ffmpeg); while one is set it replaces the built-in rooms
                let what = if node.data.is_empty() { "built-in rooms (Impulse response)".to_string() } else { node.data.clone() };
                let b = crate::settings_ui::action_row(ui, &["Open impulse response…", "Built-in rooms"], &what);
                if b[0].clicked() {
                    self.pick_for(id, || {
                        rfd::FileDialog::new()
                            .add_filter("Impulse response (WAV)", &["wav"])
                            .add_filter("Other sound files (ffmpeg)", &["flac", "aif", "aiff", "ogg", "mp3", "m4a"])
                            .add_filter("All files", &["*"])
                            .pick_file()
                    });
                }
                if b[1].clicked() {
                    node.data.clear();
                }
                if let Some(e) = Some(&node.data).filter(|d| !d.is_empty()).and_then(|d| ntsc_core::patch::modules::reverb::ir_error(d)) {
                    crate::settings_ui::note(ui, &format!("This impulse response cannot be used: {e}"));
                }
                crate::settings_ui::note(ui, "Used when Type is Convolution. Hall, Room, Chamber, Cathedral, Plate and Spring are built from their models.");
            }
            "audio_src" => {
                let what = if node.data.is_empty() { "no file".to_string() } else { node.data.clone() };
                if crate::settings_ui::action_row(ui, &["Open audio…"], &what)[0].clicked() {
                    self.pick_for(id, || {
                        rfd::FileDialog::new()
                            .add_filter("Audio", &["wav", "mp3", "flac", "ogg", "opus", "m4a", "aac", "wma", "aif", "aiff"])
                            .add_filter("Video (its sound)", ntsc_core::source::VIDEO_EXTS)
                            .add_filter("All files", &["*"])
                            .pick_file()
                    });
                }
                crate::settings_ui::note(ui, "Source: Desktop audio captures what the computer plays (Windows). Avoid sending it back to the speakers (feedback).");
            }
            "text" | "ascii" => {
                let mut td = ntsc_core::patch::modules::text::TextData::parse(&node.data);
                let before = td.clone();
                if kind == "text" {
                    ui.horizontal(|ui| {
                        ui.label("Text");
                        ui.add(egui::TextEdit::multiline(&mut td.text).desired_rows(2).desired_width(320.0));
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.label("Custom characters");
                        ui.add(egui::TextEdit::singleline(&mut td.custom).desired_width(260.0).hint_text(" .:-=+*#%@"))
                            .on_hover_text("Used when Characters = Custom; their order doesn't matter (they are sorted by ink)");
                    });
                }
                ui.horizontal(|ui| {
                    ui.label("Font");
                    let shown = if td.font.is_empty() {
                        if kind == "ascii" { ntsc_core::fonts::BUILTIN_MONO } else { ntsc_core::fonts::BUILTIN_SANS }.to_string()
                    } else {
                        td.font.clone()
                    };
                    // Live preview: hovering a family shows it in the module's
                    // output; clicking keeps it, closing the list goes back.
                    let committed = self.font_preview.as_ref().filter(|(n, _)| *n == id).map(|(_, f)| f.clone()).unwrap_or_else(|| td.font.clone());
                    let mut hovered: Option<String> = None;
                    let mut picked: Option<String> = None;
                    let open = egui::ComboBox::from_id_salt(("font", id)).icon(crate::ui_kit::chevron)
                        .width(260.0)
                        .selected_text(shown)
                        .show_ui(ui, |ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.font_filter).hint_text("search…").desired_width(240.0));
                            let f = self.font_filter.to_lowercase();
                            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                                for fam in ntsc_core::fonts::families().into_iter().filter(|n| f.is_empty() || n.to_lowercase().contains(&f)) {
                                    let r = ui.selectable_label(committed == fam, &fam);
                                    if r.clicked() {
                                        picked = Some(fam.clone());
                                    } else if r.hovered() {
                                        hovered = Some(fam);
                                    }
                                }
                            });
                        })
                        .inner
                        .is_some();
                    if let Some(f) = picked {
                        td.font = f;
                        self.font_preview = None;
                    } else if open {
                        if self.font_preview.as_ref().is_none_or(|(n, _)| *n != id) {
                            self.font_preview = Some((id, committed.clone()));
                        }
                        td.font = hovered.unwrap_or(committed);
                    } else if let Some((n, orig)) = self.font_preview.take() {
                        if n == id {
                            td.font = orig;
                        } else {
                            self.font_preview = Some((n, orig));
                        }
                    }
                    if kind == "ascii" {
                        ui.weak("monospaced fonts look most like a terminal");
                    }
                });
                if td != before {
                    node.data = td.to_json();
                }
            }
            "sdr" => {
                // channels: the list, their names, select (applies), delete
                use modules::sdr::Channels;
                let mut chs = Channels::parse(&node.data);
                let before = chs.clone();
                let mut go = None;
                egui::CollapsingHeader::new(format!("Channels ({})", chs.ch.len())).id_salt(("sdr_chs", id)).default_open(false).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if ui.button(if chs.ch.is_empty() { "Save as channel 1" } else { "Save as current channel" }).clicked() {
                            match chs.ch.get_mut(chs.cur) {
                                Some(c) => c.vals = Channels::capture(&node.params, String::new()).vals,
                                None => chs.ch.push(Channels::capture(&node.params, String::new())),
                            }
                        }
                        if ui.button("New channel").on_hover_text("From the receivers' settings now").clicked() {
                            chs.ch.push(Channels::capture(&node.params, String::new()));
                            chs.cur = chs.ch.len() - 1;
                        }
                        ui.weak("< > on the module step through them");
                    });
                    let mut del = None;
                    let mut swap = None;
                    let n = chs.ch.len();
                    for k in 0..n {
                        ui.horizontal(|ui| {
                            if ui.selectable_label(chs.cur == k, format!("CH {}", k + 1)).clicked() && chs.cur != k {
                                go = Some(k);
                            }
                            ui.add(egui::TextEdit::singleline(&mut chs.ch[k].name).desired_width(140.0).hint_text("name"));
                            if ui.add_enabled(k > 0, egui::Button::new("Up").small()).on_hover_text("Move up").clicked() {
                                swap = Some(k - 1);
                            }
                            if ui.add_enabled(k + 1 < n, egui::Button::new("Down").small()).on_hover_text("Move down").clicked() {
                                swap = Some(k);
                            }
                            if ui.small_button("Delete").clicked() {
                                del = Some(k);
                            }
                            ui.weak(Channels::summary(&chs.ch[k], node.params.get("start")));
                        });
                    }
                    if let Some(k) = swap {
                        chs.ch.swap(k, k + 1);
                        if chs.cur == k {
                            chs.cur = k + 1;
                        } else if chs.cur == k + 1 {
                            chs.cur = k;
                        }
                    }
                    if let Some(k) = del {
                        chs.ch.remove(k);
                        if chs.cur > k || chs.cur >= chs.ch.len() {
                            chs.cur = chs.cur.saturating_sub(1);
                        }
                    }
                });
                if let Some(k) = go {
                    chs.cur = k;
                    let c = chs.ch[k].clone();
                    self.sdr_apply_channel(id, node, &c);
                }
                if chs != before {
                    node.data = chs.to_json();
                }
            }
            "rf_field" => {
                // example scenes and the scene as JSON (P3); the map editor is the face (P6)
                use ntsc_core::rf::scene_json::{examples, Data};
                let (data, err) = Data::parse(&node.data);
                ui.horizontal_wrapped(|ui| {
                    ui.label("Example scenes:");
                    for (name, sc) in examples() {
                        if ui.small_button(name).clicked() {
                            let mut d = data.clone();
                            d.v = 1;
                            d.scene = sc;
                            node.data = d.to_json();
                        }
                    }
                });
                if node.data.is_empty() {
                    ui.weak(format!("Default scene: {}", examples()[0].0));
                }
                if let Some(e) = &err {
                    ui.colored_label(Color32::from_rgb(240, 120, 100), e);
                }
                let mut w = Vec::new();
                let _ = data.scene.geometry(&mut w);
                for a in &data.scene.ants {
                    if a.is_tx() && a.feed_index().is_none() {
                        w.push(format!("TX {}: unknown feed \"{}\"", a.id, a.feed));
                    }
                    if let Err(e) = a.antenna(80e6) {
                        w.push(format!("antenna {}: {e}", a.id));
                    }
                }
                for m in &w {
                    ui.colored_label(Color32::from_rgb(240, 190, 90), m);
                }
                // GPU diagnostics, closed by default (v0.8.104: they took most of the
                // inspector): the tracer's GPU (P4: adapter, self-tests, recent
                // fallbacks), the budget (P7: measured CPU share, GPU duty, the GPU
                // kernels' times) and the newest RF job events (P8; the whole log:
                // logs/rf_log.txt beside the program)
                egui::CollapsingHeader::new("GPU diagnostics").id_salt(("rf_gpu_diag", id)).default_open(false).show(ui, |ui| {
                    for l in ntsc_core::rf::gpu::status_text().lines() {
                        ui.weak(l);
                    }
                    for l in ntsc_core::rf::budget::gov().report().lines() {
                        ui.weak(l);
                    }
                    if let Some(p) = ntsc_core::rf::diag::log_file() {
                        ui.weak(format!("RF job log: {p}"));
                    }
                    for l in ntsc_core::rf::diag::tail(5) {
                        ui.weak(l);
                    }
                });
                egui::CollapsingHeader::new("Scene (JSON)").id_salt(("rf_json", id)).default_open(false).show(ui, |ui| {
                    ui.weak("Metres, x east, y north; azimuth ° CCW from east. TX: feed v1–v4 / a1–a4 / b1–b4, dbm (power at the antenna), ph (°); probes: role \"rx\", out 1–4, gain (dB). Types: isotropic, dipole, yagi, lpda, corner, array, horn, custom; f0 MHz (0 = auto). Walls: a, b, mat, t (m); blocks: poly, mat; regions: poly, db_m.");
                    // (the text being edited; taken afresh from the node whenever its data changes)
                    let tid = ui.make_persistent_id(("rf_json_text", id));
                    let eid = ui.make_persistent_id(("rf_json_err", id));
                    let dh = {
                        use std::hash::{Hash, Hasher};
                        let mut hs = std::collections::hash_map::DefaultHasher::new();
                        node.data.hash(&mut hs);
                        hs.finish()
                    };
                    let mut text: String = match ui.data(|d| d.get_temp::<(u64, String)>(tid)) {
                        Some((h, t)) if h == dh => t,
                        _ => serde_json::to_string_pretty(&data).unwrap_or_default(),
                    };
                    ui.add(egui::TextEdit::multiline(&mut text).code_editor().desired_rows(14).desired_width(f32::INFINITY));
                    ui.horizontal(|ui| {
                        if ui.button("Apply").clicked() {
                            match serde_json::from_str::<Data>(&text) {
                                Ok(d) => {
                                    node.data = d.to_json();
                                    ui.data_mut(|dd| { dd.remove::<String>(eid); });
                                }
                                Err(e) => ui.data_mut(|dd| { dd.insert_temp(eid, e.to_string()); }),
                            }
                        }
                        if ui.button("Reload").clicked() {
                            text = serde_json::to_string_pretty(&data).unwrap_or_default();
                        }
                    });
                    if let Some(e) = ui.data(|d| d.get_temp::<String>(eid)) {
                        ui.colored_label(Color32::from_rgb(240, 120, 100), e);
                    }
                    let dh2 = {
                        use std::hash::{Hash, Hasher};
                        let mut hs = std::collections::hash_map::DefaultHasher::new();
                        node.data.hash(&mut hs);
                        hs.finish()
                    };
                    ui.data_mut(|d| d.insert_temp(tid, (dh2, text)));
                });
            }
            "tv" if first_tv => {
                crate::settings_ui::note(ui, "This TV is the main screen. Its receiver settings are its own (here, and the same ones in the Receiver tab); every other TV has its own in its window.");
            }
            "tv" => {
                let b = crate::settings_ui::action_row(ui, &["Show window", "Copy the main receiver's settings"], "");
                if b[0].clone().on_hover_text("Open this TV's window (closing it only hides it)").clicked() {
                    self.tv_show = Some(id);
                }
                if b[1].clone().on_hover_text("Set this receiver like the main TV's").clicked() {
                    self.tv_copy_main = Some(id);
                }
                crate::settings_ui::note(ui, "This TV's own receiver (also under the picture in its window).");
            }
            _ => {}
        }
        ui.add_space(6.0);
        // the settings in columns side by side as the panel's width allows
        // (~450 px each), split into runs of about equal length, at a group
        // start when one is near
        let ncols = ((ui.available_width() / 450.0).floor() as usize).clamp(1, 3);
        let np = node.params.0.len();
        let mut starts = vec![0usize];
        if ncols > 1 && np > 6 {
            // rows: one per parameter, one per group heading
            let mut rows_before = Vec::with_capacity(np + 1);
            let mut acc = 0usize;
            let mut g = "";
            for k in 0..np {
                rows_before.push(acc);
                if node.params.0[k].group != g {
                    g = node.params.0[k].group;
                    acc += !g.is_empty() as usize;
                }
                acc += 1;
            }
            rows_before.push(acc);
            for c in 1..ncols {
                let target = acc * c / ncols;
                let near = (target as isize - 4).max(0) as usize..=target + 4;
                let k0 = rows_before.iter().position(|&r| r >= target).unwrap_or(np).min(np - 1);
                let at_group = (1..np).filter(|&k| node.params.0[k].group != node.params.0[k - 1].group && near.contains(&rows_before[k])).min_by_key(|&k| (rows_before[k] as isize - target as isize).abs());
                let k = at_group.unwrap_or(k0).max(starts.last().copied().unwrap_or(0) + 1).min(np);
                starts.push(k);
            }
        }
        starts.push(np);
        // ((v0.8.153) the settings lists' look: each group in its well, the pins, the modulation
        // depths and colour trios' swatches in their columns; (v0.8.143) the words a knob shows
        // where its module's other setting fixes it)
        let fixed: Vec<Option<String>> = (0..np).map(|i| modules::knob_text(&node.kind, &node.params, node.params.0[i].key)).collect();
        let trio: Vec<bool> = (0..np).map(|i| trio_at(&node.params.0, i)).collect();
        let salt = format!("insp{id}");
        // (the Source's live video: its own well, "Live inputs", after its first group of settings —
        // in the first column, under what it plays — at the index of the first setting after it)
        let live_at = (kind == "source").then(|| node.params.0.iter().position(|p| !p.group.is_empty()).unwrap_or(np));
        let live_opts = if live_at.is_some() { self.external_inputs.options() } else { Vec::new() };
        let live_found = if self.external_inputs.searching() {
            "searching…".to_string()
        } else if !self.external_inputs.searched() && live_opts.is_empty() {
            "not searched yet".to_string()
        } else if live_opts.is_empty() {
            "none found".to_string()
        } else {
            format!("{} found", live_opts.len())
        };
        let (mut live_refresh, mut live_help) = (false, false);
        let n = &mut *node;
        // ((v0.8.161) a setting's ⓘ: the Help tab at its entry)
        let mut help_click: Option<&'static str> = None;
        let hc = &mut help_click;
        egui::ScrollArea::vertical().id_salt(("insp", id)).show(ui, |ui| {
            let mut col = |ui: &mut egui::Ui, range: std::ops::Range<usize>| {
                let split = live_at.filter(|&k| range.start < k && k <= range.end);
                let end = split.unwrap_or(range.end);
                let ex = crate::settings_ui::Extra { pinned: &mut n.pinned[..], depth: &mut n.depth[..], mods: &mods, trio: &trio, fixed: &fixed, base: range.start, help: Some(&mut *hc) };
                crate::settings_ui::rows(ui, &mut n.params.0[range.start..end], &salt, Some(ex), accent);
                if let Some(k) = split {
                    let (r, h) = live_inputs(ui, egui::Id::unique(("live_inputs", id)), &mut n.data, &live_opts, &live_found, accent);
                    live_refresh |= r;
                    live_help |= h;
                    if k < range.end {
                        // (the space `rows` leaves between two wells)
                        ui.add_space(10.0);
                        let ex = crate::settings_ui::Extra { pinned: &mut n.pinned[..], depth: &mut n.depth[..], mods: &mods, trio: &trio, fixed: &fixed, base: k, help: Some(&mut *hc) };
                        crate::settings_ui::rows(ui, &mut n.params.0[k..range.end], &salt, Some(ex), accent);
                    }
                }
            };
            if starts.len() <= 2 {
                col(ui, 0..np);
            } else {
                ui.columns(starts.len() - 1, |cols| {
                    for (c, cu) in cols.iter_mut().enumerate() {
                        col(cu, starts[c]..starts[c + 1]);
                    }
                });
            }
        });
        if let Some(k) = help_click {
            self.insp_info = true;
            self.help.open_setting(k, ui.input(|i| i.time));
            ui.ctx().request_repaint();
        }
        if live_refresh {
            self.external_inputs.refresh();
        }
        if live_help {
            self.insp_info = true;
            self.help.open_setting(LIVE_INPUTS_HELP, ui.input(|i| i.time));
            ui.ctx().request_repaint();
        }
        // ((v0.8.143) stepped knobs on their steps: the slider dragged between two, or another
        // codec chosen)
        modules::snap_params(&node.kind, &mut node.params);
        if dup {
            self.sel = patch.duplicate(id);
        }
        if del {
            patch.remove(id);
            self.sel = None;
        }
    }
}

/// The Source's help page section on its live video (`help::source`): its ⓘ opens the Help tab there.
const LIVE_INPUTS_HELP: &str = "live_inputs";

/// The Source's "Live inputs" section (`settings_ui::section`): the live video it plays in place of
/// a file — `data`, the module's data, as `external_io::SourceSpec` writes it — chosen from the
/// sources found (`opts`: each one's data and words; `found`: how many, beside Refresh). The one
/// playing stays in the list when the last search did not find it (a preset's). (Refresh clicked,
/// an ⓘ clicked.)
fn live_inputs(ui: &mut egui::Ui, id: egui::Id, data: &mut String, opts: &[(String, String)], found: &str, accent: Color32) -> (bool, bool) {
    use ntsc_core::external_io::SourceSpec;
    // the choices: none (the file or the test pattern), the sources found, the one playing
    let mut values: Vec<Option<String>> = vec![None];
    let mut words: Vec<String> = vec!["None (file or test pattern)".into()];
    for (v, w) in opts {
        values.push(Some(v.clone()));
        words.push(w.clone());
    }
    let now = SourceSpec::parse(data).map(|s| (s.encode(), s.label()));
    let mut idx = 0;
    if let Some((v, w)) = now {
        idx = match values.iter().position(|x| x.as_deref() == Some(v.as_str())) {
            Some(k) => k,
            None => {
                values.push(Some(v));
                words.push(w);
                values.len() - 1
            }
        };
    }
    let hover = "Help: live video in the Source";
    let (mut refresh, mut help) = (false, false);
    crate::settings_ui::section(ui, "Live inputs", accent, false, |ui, w| {
        let (r, h) = crate::settings_ui::section_row(ui, w, id.with("live"), false, hover);
        help |= h;
        let names: Vec<&str> = words.iter().map(String::as_str).collect();
        if crate::settings_ui::choice(ui, r, id.with("live"), "Live input", &mut idx, &names).changed() {
            match &values[idx] {
                Some(v) => data.clone_from(v),
                None => data.clear(),
            }
        }
        let (r, h) = crate::settings_ui::section_row(ui, w, id.with("find"), true, hover);
        help |= h;
        refresh = crate::settings_ui::action(ui, r, id.with("find"), "Sources", "Refresh", found)
            .on_hover_text("Look for live sources: NDI on the network, Spout senders, cameras, capture devices")
            .clicked();
    });
    (refresh, help)
}

/// Does an R, G, B parameter trio start at `i` (keys `x_r`, `x_g`, `x_b`): the inspector gives it
/// a colour picker.
fn trio_at(ps: &[ntsc_core::stage::Param], i: usize) -> bool {
    ps.get(i).and_then(|p| p.key.strip_suffix("_r")).is_some_and(|b| {
        ps.get(i + 1).is_some_and(|q| q.key.strip_suffix("_g") == Some(b)) && ps.get(i + 2).is_some_and(|q| q.key.strip_suffix("_b") == Some(b))
    })
}

// ---------------------------------------------------------------------------
// Visualiser displays (Oscilloscope, Waterfall modules)
// ---------------------------------------------------------------------------

/// Rows of waterfall history kept on the GPU (the display's time span is
/// HIST_ROWS / rate).
const HIST_ROWS: usize = 512;

enum VizState {
    Scope(Viz),
    Wf(Box<Wf>),
    /// SDR band display: waterfall history, newest spectrum row (and the
    /// part of the band it covers), band (start, span MHz), the receivers'
    /// channel power (dBFS) and stereo-pilot flags (bit per receiver).
    Sdr { wf: Box<Wf>, spec: Vec<u8>, spec_cov: [f32; 2], band: [f32; 2], rx_db: [f32; 3], rx_st: u8 },
    /// A module face's live values (`Viz::Values`).
    Values(Vec<f32>),
    /// The RF field's face (`Viz::Rf`): live values, the newest heatmap and its texture (the
    /// image version it holds; Wave view: the last frame's time).
    /// (P6) `ov`: the newest channel set's overlays (paths, |H(f)|, power-delay profile).
    Rf { vals: Vec<f32>, map: Option<std::sync::Arc<ntsc_core::rf::heatmap::RfImage>>, tex: Option<egui::TextureHandle>, tex_ver: u64, wave_t: f64, ov: Option<std::sync::Arc<ntsc_core::rf::worker::Overlay>> },
    /// Graphical EQ analyzer: smoothed spectra (dB), log-spaced from f_lo to f_hi.
    Eq {
        inp: Vec<f32>,
        out: Vec<f32>,
        f_lo: f32,
        f_hi: f32,
    },
}

/// A graphical EQ face's response curves (dB per point) and the snapshot
/// they were computed for (parameters, fs, graph place / width, band shown).
#[derive(Default)]
struct EqCurves {
    key: Vec<u64>,
    sel_db: Vec<f32>,
    main_db: Vec<f32>,
}

/// Colours of the graphical EQ's five bands.
const EQ_COL: [Color32; 5] = [
    Color32::from_rgb(200, 90, 230),
    Color32::from_rgb(240, 90, 170),
    Color32::from_rgb(245, 120, 70),
    Color32::from_rgb(235, 210, 70),
    Color32::from_rgb(90, 220, 150),
];

/// A waterfall display: the levels of the last HIST_ROWS rows (ring), their
/// texture (only new rows are uploaded), rows waiting to scroll in.
struct Wf {
    tex: Option<egui::TextureHandle>,
    w: usize,
    levels: Vec<u8>,
    /// Next row to write (ring).
    head: usize,
    fifo: std::collections::VecDeque<Vec<u8>>,
    /// Fraction of the next row already scrolled in.
    acc: f64,
    last: Option<std::time::Instant>,
    rate: f32,
    grad: u8,
    dir: u8,
    f: [f32; 2],
    db: [f32; 2],
    /// Colour table of the gradient it was built for.
    lut: Option<(u8, Vec<Color32>)>,
    /// Per texture row: the part of the band it covers (fractions; the SDR's
    /// zoomed FFT rows cover the visible span only), and those of the rows
    /// waiting in `fifo` (empty: whole band).
    cov: Vec<[f32; 2]>,
    fifo_cov: std::collections::VecDeque<[f32; 2]>,
}

/// Colour of level `l` (0…255) in gradient `g`.
fn grad_color(g: u8, l: u8) -> Color32 {
    let [r, gg, b] = ntsc_core::patch::modules::viz::grad_rgb(g, l);
    Color32::from_rgb(r, gg, b)
}

/// Upload waterfall rows `px` (whole rows of width `w`) into the texture
/// from ring row `at` on; empties `px`.
fn upload_rows(tex: &mut Option<egui::TextureHandle>, px: &mut Vec<Color32>, at: usize, w: usize) {
    if px.is_empty() {
        return;
    }
    if let Some(t) = tex.as_mut() {
        let opt = egui::TextureOptions { wrap_mode: egui::TextureWrapMode::Repeat, ..egui::TextureOptions::LINEAR };
        t.set_partial([0, at], egui::ColorImage::new([w, px.len() / w], std::mem::take(px)), opt);
    }
    px.clear();
}

impl Wf {
    fn new() -> Self {
        Wf { tex: None, w: 0, levels: Vec::new(), head: 0, fifo: Default::default(), acc: 0.0, last: None, rate: 120.0, grad: 0, dir: 0, f: [0.0, 1.0], db: [-100.0, 0.0], lut: None, cov: vec![[0.0, 1.0]; HIST_ROWS], fifo_cov: Default::default() }
    }

    /// The colour table (built once per gradient).
    fn lut(&mut self) -> &[Color32] {
        let g = self.grad;
        if self.lut.as_ref().is_none_or(|(lg, _)| *lg != g) {
            self.lut = Some((g, (0..=255u8).map(|l| grad_color(g, l)).collect()));
        }
        &self.lut.as_ref().unwrap().1
    }

    /// Recreate the texture from the stored levels (size / gradient change).
    fn rebuild(&mut self, ctx: &egui::Context, id: u32) {
        self.lut();
        let lut = &self.lut.as_ref().unwrap().1;
        let px: Vec<Color32> = self.levels.iter().map(|&l| lut[l as usize]).collect();
        let img = egui::ColorImage::new([self.w, HIST_ROWS], px);
        let opt = egui::TextureOptions { wrap_mode: egui::TextureWrapMode::Repeat, ..egui::TextureOptions::LINEAR };
        self.tex = Some(ctx.load_texture(format!("waterfall{id}"), img, opt));
    }

    /// Scroll in rows at the row rate (fraction kept for smooth motion).
    fn advance(&mut self, now: std::time::Instant) {
        let dt = self.last.map_or(0.0, |t| (now - t).as_secs_f64()).min(0.25);
        self.last = Some(now);
        // a backlog (production ahead of the display) is caught up gently
        let behind = self.fifo.len() as f64 / self.rate.max(1.0) as f64;
        let speed = if behind > 0.25 { 1.0 + (behind - 0.25) * 4.0 } else { 1.0 };
        self.acc += dt * self.rate as f64 * speed;
        self.lut();
        let w = self.w;
        // adjacent new rows go up in one upload (a run ends where the ring
        // wraps or a row is skipped)
        let mut run: Vec<Color32> = Vec::new();
        let mut run_at = self.head;
        while self.acc >= 1.0 {
            let Some(row) = self.fifo.pop_front() else {
                self.acc = self.acc.min(0.999); // wait for the next row
                break;
            };
            let cv = self.fifo_cov.pop_front().unwrap_or([0.0, 1.0]);
            self.acc -= 1.0;
            if row.len() == w {
                self.cov[self.head] = cv;
                self.levels[self.head * w..(self.head + 1) * w].copy_from_slice(&row);
                if run.is_empty() {
                    run_at = self.head;
                }
                let lut = &self.lut.as_ref().unwrap().1;
                run.extend(row.iter().map(|&l| lut[l as usize]));
            } else {
                upload_rows(&mut self.tex, &mut run, run_at, w);
            }
            self.head = (self.head + 1) % HIST_ROWS;
            if self.head == 0 {
                upload_rows(&mut self.tex, &mut run, run_at, w);
            }
        }
        upload_rows(&mut self.tex, &mut run, run_at, w);
        if self.fifo.is_empty() {
            self.acc = self.acc.min(0.999);
        }
    }
}

impl PatchUi {
    /// The RF field's heatmap texture (P5): uploaded when a new image arrives; the Wave view
    /// recoloured from the image's stored phases at ~30 frames per second (no re-trace). None
    /// while the heatmap is off or not ready.
    fn rf_heat_tex(&mut self, ui: &egui::Ui, id: u32) -> Option<(egui::TextureId, std::sync::Arc<ntsc_core::rf::heatmap::RfImage>)> {
        use ntsc_core::rf::module::vals as vk;
        let Some(VizState::Rf { vals, map, tex, tex_ver, wave_t, .. }) = self.viz.get_mut(&id) else { return None };
        if vals.len() < vk::LEN || vals[vk::HM] < 0.5 {
            *tex = None;
            *map = None;
            *tex_ver = 0;
            return None;
        }
        let m = map.clone()?;
        let opt = egui::TextureOptions::LINEAR;
        let wave = m.set.q == 3 && !m.wave.is_empty();
        let now = ui.input(|i| i.time);
        let conv = |px: &[[u8; 4]]| egui::ColorImage::new([m.w, m.h], px.iter().map(|c| Color32::from_rgb(c[0], c[1], c[2])).collect());
        let img = if wave {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
            if *tex_ver == m.version && tex.is_some() && now - *wave_t < 0.030 {
                None
            } else {
                *wave_t = now;
                let mut px = Vec::with_capacity(m.wave.len());
                m.wave_frame(now, &ntsc_core::rf::heatmap::grad_lut(m.set.grad), &mut px);
                Some(conv(&px))
            }
        } else if *tex_ver != m.version || tex.is_none() {
            // ((v0.8.159) straight from the map's pixels: until v0.8.158 copied first)
            Some(conv(&m.rgba))
        } else {
            None
        };
        if let Some(ci) = img {
            match tex {
                // ((v0.8.159) the same size: written into the texture there is — as the video's,
                // `screen::Screen::upload`: the same texels, format and sampler, no new GPU
                // texture and bind group per update)
                Some(t) if t.size() == [m.w, m.h] => t.set_partial([0, 0], ci, opt),
                _ => *tex = Some(ui.ctx().load_texture(format!("rf_heat_{id}"), ci, opt)),
            }
            *tex_ver = m.version;
        }
        tex.as_ref().map(|t| (t.id(), m))
    }

    /// New visualiser output (taken from the pipeline every UI frame).
    pub fn feed_viz(&mut self, ctx: &egui::Context, viz: HashMap<u32, Viz>) {
        let now = std::time::Instant::now();
        for (id, z) in viz {
            match z {
                Viz::Scope { .. } => {
                    self.viz.insert(id, VizState::Scope(z));
                }
                Viz::Values(v) => {
                    self.viz.insert(id, VizState::Values(v));
                }
                Viz::Rf { vals, map, ov } => {
                    let st = self.viz.entry(id).or_insert_with(|| VizState::Rf { vals: Vec::new(), map: None, tex: None, tex_ver: 0, wave_t: -1.0, ov: None });
                    if !matches!(st, VizState::Rf { .. }) {
                        *st = VizState::Rf { vals: Vec::new(), map: None, tex: None, tex_ver: 0, wave_t: -1.0, ov: None };
                    }
                    if let VizState::Rf { vals: v, map: m, ov: o, .. } = st {
                        *v = vals;
                        if map.is_some() {
                            *m = map;
                        }
                        if ov.is_some() {
                            *o = ov;
                        }
                    }
                }
                Viz::Eq {
                    inp,
                    out,
                    f_lo,
                    f_hi,
                } => {
                    // a gentle average over frames (analyzer ballistics); a
                    // non-finite step (−inf − −inf = NaN) takes the new value,
                    // so a NaN can never stick
                    let smooth = |old: Option<&Vec<f32>>, new: Vec<f32>| match old {
                        Some(o) if o.len() == new.len() => o
                            .iter()
                            .zip(&new)
                            .map(|(a, b)| {
                                let v = a + 0.35 * (b - a);
                                if v.is_finite() { v } else { *b }
                            })
                            .collect(),
                        _ => new,
                    };
                    let (oi, oo) = match self.viz.get(&id) {
                        Some(VizState::Eq {
                            inp: a,
                            out: b,
                            f_lo: l,
                            f_hi: h,
                        }) if *l == f_lo && *h == f_hi => (Some(a), Some(b)),
                        _ => (None, None),
                    };
                    let st = VizState::Eq {
                        inp: smooth(oi, inp),
                        out: smooth(oo, out),
                        f_lo,
                        f_hi,
                    };
                    self.viz.insert(id, st);
                }
                Viz::Sdr { rows, covs, rate, span_mhz, start_mhz, db, grad, spec, spec_cov, rx_db, rx_st } => {
                    let st = self.viz.entry(id).or_insert_with(|| VizState::Sdr { wf: Box::new(Wf::new()), spec: Vec::new(), spec_cov: [0.0, 1.0], band: [0.0, 1.0], rx_db: [-200.0; 3], rx_st: 0 });
                    if !matches!(st, VizState::Sdr { .. }) {
                        *st = VizState::Sdr { wf: Box::new(Wf::new()), spec: Vec::new(), spec_cov: [0.0, 1.0], band: [0.0, 1.0], rx_db: [-200.0; 3], rx_st: 0 };
                    }
                    let VizState::Sdr { wf, spec: sp, spec_cov: spc, band, rx_db: rdb, rx_st: rst } = st else { continue };
                    *rst = rx_st;
                    let w = rows.first().map_or(wf.w, |r| r.len());
                    if w != wf.w || wf.tex.is_none() {
                        wf.w = w.max(1);
                        wf.levels = vec![0; wf.w * HIST_ROWS];
                        wf.head = 0;
                        wf.fifo.clear();
                        wf.fifo_cov.clear();
                        wf.cov = vec![[0.0, 1.0]; HIST_ROWS];
                        wf.grad = grad;
                        wf.rebuild(ctx, id);
                    } else if grad != wf.grad {
                        wf.grad = grad;
                        wf.rebuild(ctx, id);
                    }
                    wf.rate = rate;
                    wf.dir = 0;
                    wf.f = [start_mhz, start_mhz + span_mhz];
                    wf.db = db;
                    // (each row with its coverage; rows queued without
                    // one: whole band)
                    wf.fifo_cov.resize(wf.fifo.len(), [0.0, 1.0]);
                    let mut covs = covs;
                    covs.resize(rows.len(), [0.0, 1.0]);
                    wf.fifo.extend(rows);
                    wf.fifo_cov.extend(covs);
                    let cap = (rate as usize).max(32);
                    while wf.fifo.len() > cap {
                        wf.fifo.pop_front();
                        wf.fifo_cov.pop_front();
                    }
                    if !spec.is_empty() {
                        *sp = spec;
                        *spc = spec_cov;
                    }
                    *band = [start_mhz, span_mhz];
                    // channel power: a gentle meter average
                    for k in 0..3 {
                        let v = rx_db[k];
                        rdb[k] = if rdb[k] < -190.0 || !rdb[k].is_finite() { v } else { rdb[k] + 0.3 * (v - rdb[k]) };
                    }
                }
                Viz::Waterfall { rows, rate, f_lo, f_hi, db, grad, dir } => {
                    let st = self.viz.entry(id).or_insert_with(|| VizState::Wf(Box::new(Wf::new())));
                    if !matches!(st, VizState::Wf(_)) {
                        *st = VizState::Wf(Box::new(Wf::new()));
                    }
                    let VizState::Wf(wf) = st else { continue };
                    let w = rows.first().map_or(wf.w, |r| r.len());
                    if w != wf.w || wf.tex.is_none() {
                        wf.w = w.max(1);
                        wf.levels = vec![0; wf.w * HIST_ROWS];
                        wf.head = 0;
                        wf.fifo.clear();
                        wf.fifo_cov.clear();
                        wf.cov = vec![[0.0, 1.0]; HIST_ROWS];
                        wf.grad = grad;
                        wf.rebuild(ctx, id);
                    } else if grad != wf.grad {
                        wf.grad = grad;
                        wf.rebuild(ctx, id);
                    }
                    wf.rate = rate;
                    wf.dir = dir;
                    wf.f = [f_lo, f_hi];
                    wf.db = db;
                    wf.fifo.extend(rows);
                    // never more than a second behind
                    let cap = (rate as usize).max(32);
                    while wf.fifo.len() > cap {
                        wf.fifo.pop_front();
                    }
                }
            }
        }
        // waterfalls scroll every UI frame (also without new rows)
        for st in self.viz.values_mut() {
            match st {
                VizState::Wf(wf) | VizState::Sdr { wf, .. } => wf.advance(now),
                _ => {}
            }
        }
    }

    /// SDR: move parameter `key` of node `id` by `delta` (its target, so
    /// quick drags add up), within [lo, hi]; it glides there.
    fn glide_by(&mut self, id: u32, node: &Node, key: &'static str, delta: f64, lo: f64, hi: f64) {
        let v = node.params.get(key);
        let g = self.sdr_glide.entry((id, key)).or_insert(Glide { target: v as f64, pos: v as f64, vel: 0.0, written: v, lo, hi, tau: None });
        g.target = (g.target + delta).clamp(lo, hi);
    }

    /// SDR: send parameter `key` of node `id` gliding to `to`.
    fn glide_to(&mut self, id: u32, node: &Node, key: &'static str, to: f64, lo: f64, hi: f64) {
        let v = node.params.get(key);
        let g = self.sdr_glide.entry((id, key)).or_insert(Glide { target: v as f64, pos: v as f64, vel: 0.0, written: v, lo, hi, tau: None });
        g.target = to.clamp(lo, hi);
    }

    /// SDR: one step of every glide of node `id` (time constant: the
    /// knobs' `knob_smooth`), written into its parameters.
    fn glide_step(&mut self, ui: &egui::Ui, id: u32, node: &mut Node) {
        let tau = self.knob_smooth.max(0.0) as f64 / 1000.0;
        let dt = ui.ctx().input(|i| i.stable_dt).clamp(0.0, 0.1) as f64;
        let mut moving = false;
        self.sdr_glide.retain(|&(nid, key), g| {
            if nid != id {
                return true;
            }
            if node.params.get(key) != g.written {
                return false;
            }
            let m = g.step(dt, g.tau.unwrap_or(tau));
            let v = g.pos.clamp(g.lo, g.hi) as f32;
            node.params.set(key, v);
            g.written = node.params.get(key);
            moving |= m;
            m
        });
        if moving {
            ui.ctx().request_repaint();
        }
    }

    /// The SDR's per-input modulation drop-downs, right of each input's
    /// label (video column: up to the middle; audio column: up to the
    /// output labels). Click: the list (all names); the field shows a short one.
    fn sdr_mod_menus(&mut self, ui: &mut egui::Ui, painter: &egui::Painter, id: u32, node: &Node, lay: &Lay) {
        use modules::sdr::{key, NA, NV, TX_V_SHORT};
        let w = lay.rect.width();
        let x0 = lay.rect.min.x;
        let screen = ui.ctx().layer_transform_to_global(ui.layer_id());
        for (i, p) in lay.ins.iter().enumerate().take(NV + NA) {
            let video = i < NV;
            let k = if video { key("v", i + 1, "mod") } else { key("a", i - NV + 1, "mod") };
            let Some(pi) = node.params.0.iter().position(|q| q.key == k) else { continue };
            // label "Video 8" / "Audio 8" ≈ 44 px after the jack
            let l = p.x + 56.0;
            let r = if video { x0 + (w * 0.5).round() - 12.0 } else { x0 + w - 104.0 };
            if r - l < 24.0 {
                continue;
            }
            let fr = Rect::from_min_max(Pos2::new(l, p.y - ROW * 0.5 + 1.5), Pos2::new(r, p.y + ROW * 0.5 - 1.5));
            let idx = node.params.0[pi].value.round().max(0.0) as usize;
            let txt = match &node.params.0[pi].kind {
                ParamKind::Choice(opts) if video => TX_V_SHORT.get(idx).or(opts.get(idx)).copied().unwrap_or("?").to_string(),
                ParamKind::Choice(opts) => opts.get(idx).copied().unwrap_or("?").to_string(),
                _ => "?".to_string(),
            };
            // the stereo transmitter's two inputs
            let txt = match (video, modules::sdr::stereo_pair(node.params.idx("st_l"), node.params.idx("st_r"))) {
                (false, Some((l, _))) if l == i - NV => {
                    if idx == 0 { "WFM stereo".to_string() } else { format!("{txt} (L+R)") }
                }
                (false, Some((l, r))) if r == i - NV => format!("R of A{}", l + 1),
                _ => txt,
            };
            let resp = ui.interact(fr, ui.make_persistent_id(("sdr_modsel", id, i)), Sense::click());
            // ((v0.8.144) the patch bay's field: outlined, "…" short of its chevron)
            theme::field(painter, fr, resp.hovered());
            painter.text(fr.left_center() + Vec2::new(5.0, 0.5), Align2::LEFT_CENTER, theme::fit(painter, &txt, theme::face(10.0), fr.width() - 20.0), theme::face(10.0), theme::TEXT);
            theme::chevron(painter, fr.right_center() - Vec2::new(8.0, 0.0), if resp.hovered() { theme::TEXT } else { theme::TEXT_DIM });
            if resp.clicked() {
                self.open_choice(id, pi, screen.map_or(fr, |t| t * fr));
            }
            resp.on_hover_text(format!("{}: {}", node.params.0[pi].label, txt));
        }
    }

    /// The SDR's channel strip: < > step through the channels (each one a
    /// set of receiver settings, applied at once), the name / number of the
    /// current one (* = the receivers differ from it), Save (the receivers
    /// into the current channel; the first Save makes channel 1), + (a new
    /// channel from the receivers now), × (double-click: delete the current
    /// channel). Names and the list: inspector.
    fn sdr_channels(&mut self, ui: &mut egui::Ui, painter: &egui::Painter, id: u32, node: &mut Node, r: Rect) {
        use modules::sdr::Channels;
        let mut chs = Channels::parse(&node.data);
        let font = theme::face(10.0);
        let btn = |ui: &mut egui::Ui, rr: Rect, salt: &str, text: &str, on: bool| -> egui::Response {
            let resp = ui.interact(rr, ui.make_persistent_id(("sdr_ch", id, salt)), if on { Sense::click() } else { Sense::hover() });
            let bg = if !on {
                Color32::from_gray(26)
            } else if resp.hovered() {
                Color32::from_gray(70)
            } else {
                Color32::from_gray(45)
            };
            painter.rect_filled(rr, 2.0, bg);
            painter.text(rr.center(), Align2::CENTER_CENTER, text, theme::face(10.0), if on { Color32::from_gray(230) } else { Color32::from_gray(90) });
            resp
        };
        let h = r.height();
        let n = chs.ch.len();
        let prev = btn(ui, Rect::from_min_size(r.min, Vec2::new(18.0, h)), "prev", "<", n > 1);
        let next = btn(ui, Rect::from_min_size(Pos2::new(r.min.x + 20.0, r.min.y), Vec2::new(18.0, h)), "next", ">", n > 1);
        let bw = 34.0;
        let del_r = Rect::from_min_size(Pos2::new(r.max.x - 18.0, r.min.y), Vec2::new(18.0, h));
        let add_r = Rect::from_min_size(Pos2::new(del_r.min.x - 20.0, r.min.y), Vec2::new(18.0, h));
        let save_r = Rect::from_min_size(Pos2::new(add_r.min.x - bw - 2.0, r.min.y), Vec2::new(bw, h));
        let save = btn(ui, save_r, "save", "Save", true).on_hover_text(if n == 0 {
            "Save the receivers' settings as channel 1".to_string()
        } else {
            format!("Save the receivers' settings into channel {}", chs.cur + 1)
        });
        let add = btn(ui, add_r, "add", "+", true).on_hover_text("New channel: the receivers' settings now");
        let del = btn(ui, del_r, "del", "×", n > 0).on_hover_text("Delete this channel (double-click)");
        let lab = Rect::from_min_max(Pos2::new(r.min.x + 42.0, r.min.y), Pos2::new(save_r.min.x - 4.0, r.max.y));
        let (txt, col) = match chs.ch.get(chs.cur) {
            Some(c) => {
                let name = if c.name.is_empty() { String::new() } else { format!("  {}", c.name) };
                let dirty = Channels::differs(c, &node.params);

                (format!("CH {}/{}{}{}", chs.cur + 1, n, name, if dirty { "  *" } else { "" }), if dirty { Color32::from_rgb(255, 200, 120) } else { Color32::from_rgb(170, 220, 255) })
            }
            None => ("No channels: Save makes CH 1".to_string(), Color32::from_gray(140)),
        };
        painter.with_clip_rect(lab.intersect(painter.clip_rect())).text(lab.left_center(), Align2::LEFT_CENTER, txt, font, col);
        let lr = ui.interact(lab, ui.make_persistent_id(("sdr_ch", id, "lab")), Sense::hover());
        if let Some(c) = chs.ch.get(chs.cur) {
            lr.on_hover_text(format!("{}\n(* = the receivers differ from it: Save keeps them in it)", Channels::summary(c, node.params.get("start"))));
        }
        let before = chs.clone();
        let mut go: Option<usize> = None;
        if n > 1 && prev.clicked() {
            go = Some((chs.cur + n - 1) % n);
        }
        if n > 1 && next.clicked() {
            go = Some((chs.cur + 1) % n);
        }
        if save.clicked() {
            match chs.ch.get_mut(chs.cur) {
                Some(c) => c.vals = Channels::capture(&node.params, String::new()).vals,
                None => {
                    chs.ch.push(Channels::capture(&node.params, String::new()));
                    chs.cur = 0;
                }
            }
        }
        if add.clicked() {
            chs.ch.push(Channels::capture(&node.params, String::new()));
            chs.cur = chs.ch.len() - 1;
        }
        if n > 0 && del.double_clicked() && chs.cur < chs.ch.len() {
            chs.ch.remove(chs.cur);
            chs.cur = chs.cur.min(chs.ch.len().saturating_sub(1));
        }
        if let Some(k) = go {
            chs.cur = k;
            self.sdr_apply_channel(id, node, &chs.ch[k]);
        }
        if chs != before {
            node.data = chs.to_json();
        }
    }

    /// Switch an SDR's receivers to a channel. As a TV set retunes: the
    /// frequencies, filter widths, TV cutoffs and pairing offsets glide to
    /// the channel's (the SDR's "Channel change glide" time constant; 0 =
    /// at once); modes, switches and the rest change at once. Glides and
    /// knob animations left running on them stop, and the mode changes are
    /// not taken for hand-made ones (which would reset the filter width to
    /// the mode's usual one).
    fn sdr_apply_channel(&mut self, id: u32, node: &mut Node, c: &modules::sdr::Channel) {
        use modules::sdr::key;
        self.sdr_glide.retain(|(nid, _), _| *nid != id);
        self.knob_anim.retain(|(nid, _, _), _| *nid != id);
        let tau = node.params.get("ch_glide").max(0.0) as f64 / 1000.0;
        // (the continuous settings that move a receiver in the band)
        let moving: Vec<&'static str> = (1..=3).flat_map(|r| ["f", "bw", "tv_opp", "tv_in"].map(|n| key("rx", r, n))).chain(["rx_pair_off", "rx3_pair_off"]).collect();
        for (k, v) in &c.vals {
            let Some(pi) = node.params.0.iter().position(|p| p.key == k.as_str()) else { continue };
            let glide = tau > 0.0 && moving.iter().any(|m| *m == k.as_str());
            if glide {
                let p = &node.params.0[pi];
                let (lo, hi, _) = ntsc_core::patch::param_range(p);
                let (key, cur) = (p.key, p.value);
                let g = self.sdr_glide.entry((id, key)).or_insert(Glide { target: cur as f64, pos: cur as f64, vel: 0.0, written: cur, lo: lo as f64, hi: hi as f64, tau: Some(tau) });
                g.target = (*v as f64).clamp(lo as f64, hi as f64);
            } else {
                node.params.0[pi].value = *v;
            }
        }
        for r in 1..=3 {
            self.sdr_mode_seen.insert((id, r), node.params.idx(key("rx", r, "mode")));
        }
    }

    /// The SDR's face, laid out like SDR software (SDR++ / SDRangel): the
    /// channel strip and the receiver chips on top (click: select the
    /// receiver a click on the band tunes; the mode text opens the mode
    /// list; channel power in dBFS, "SQL" while the squelch is closed), the
    /// spectrum line, the waterfall (newest row at the top) under it, the
    /// MHz axis between.
    ///
    /// On the band: TX markers (V1–V8 orange, A1–A8 cyan; patched inputs
    /// only) drag along the band; each receiver's passband is shaded —
    /// drag its body to tune, its edges to set the filter width (TV AM:
    /// left edge = opposite-band (Nyquist slope) cutoff, right edge =
    /// in-band cutoff; USB / LSB: the outer edge); a click elsewhere tunes
    /// the selected receiver there. Wheel = zoom around the mouse,
    /// right-drag = pan, Shift = fine.
    #[allow(clippy::too_many_arguments)]
    fn sdr_face(&mut self, ui: &mut egui::Ui, painter: &egui::Painter, id: u32, node: &mut Node, vr: Rect, ins_on: &[bool], shift: bool) {
        use modules::sdr::{key, RX_MODES};
        painter.rect_filled(vr, 2.0, Color32::from_rgb(8, 10, 14));
        let to_screen = ui.ctx().layer_transform_to_global(ui.layer_id());
        let scale = to_screen.map_or(1.0, |t| t.scaling);
        let font = theme::face(10.0);
        let sel = *self.sdr_sel.get(&id).unwrap_or(&2);
        let (spec, spec_cov, band, rx_db) = match self.viz.get(&id) {
            Some(VizState::Sdr { spec, spec_cov, band, rx_db, .. }) => (spec.clone(), *spec_cov, *band, *rx_db),
            _ => (Vec::new(), [0.0, 1.0], [node.params.get("start"), 43.0], [-200.0; 3]),
        };
        let rx_st = match self.viz.get(&id) {
            Some(VizState::Sdr { rx_st, .. }) => *rx_st,
            _ => 0,
        };
        // receiver colours; RX 2 / RX 3 paired: (offset key, the receiver followed)
        let rx_col = |r: usize| match r {
            1 => Color32::from_rgb(120, 200, 255),
            2 => Color32::from_rgb(255, 200, 90),
            _ => Color32::from_rgb(150, 235, 120),
        };
        let pairing = |node: &Node, r: usize| -> Option<(&'static str, usize)> {
            match r {
                2 if node.params.get("rx_pair") >= 0.5 => Some(("rx_pair_off", 1)),
                3 if node.params.get("rx3_pair") >= 0.5 => Some(("rx3_pair_off", 2)),
                _ => None,
            }
        };
        let span = band[1].max(1e-3);
        // ---- channel strip (receiver presets) above the chips
        let ch_h = 15.0;
        self.sdr_channels(ui, painter, id, node, Rect::from_min_size(Pos2::new(vr.min.x + 4.0, vr.min.y + 2.0), Vec2::new(vr.width() - 8.0, ch_h)));
        let vtop = vr.min.y + ch_h + 2.0;
        // ---- receiver chips
        let chip_h = 18.0;
        let mut new_sel = sel;
        for r in 1..=3usize {
            let cw = (vr.width() - 16.0) / 3.0;
            let cr = Rect::from_min_size(Pos2::new(vr.min.x + 4.0 + (r - 1) as f32 * (cw + 4.0), vtop + 3.0), Vec2::new(cw, chip_h));
            let mode = node.params.idx(key("rx", r, "mode")).min(RX_MODES.len() - 1);
            let col = rx_col(r);
            painter.rect_filled(cr, 3.0, if sel == r { col.gamma_multiply(0.35) } else { Color32::from_gray(28) });
            painter.rect_stroke(cr, 3.0, Stroke::new(1.0, col.gamma_multiply(if sel == r { 1.0 } else { 0.5 })), egui::StrokeKind::Inside);
            let f = node.params.get(key("rx", r, "f"));
            let sql = node.params.get(key("rx", r, "sql_on")) >= 0.5 && rx_db[r - 1] < node.params.get(key("rx", r, "sql"));
            // "RX 1 · V" (video out), "RX 2 · L" (Audio L), "RX 3 · R" (Audio R, two streams)
            let name_r = Rect::from_min_size(cr.min, Vec2::new(40.0, chip_h));
            let mode_w = (cw * 0.40).min(150.0);
            let mode_r = Rect::from_min_size(Pos2::new(name_r.max.x, cr.min.y), Vec2::new(mode_w, chip_h));
            painter.text(name_r.center(), Align2::CENTER_CENTER, ["RX 1 · V", "RX 2 · L", "RX 3 · R"][r - 1], font.clone(), col);
            painter.rect_filled(mode_r.shrink(2.0), 2.0, Color32::from_gray(45));
            let mclip = mode_r.shrink(2.0).intersect(painter.clip_rect());
            painter.with_clip_rect(mclip).text(mode_r.left_center() + Vec2::new(5.0, 0.0), Align2::LEFT_CENTER, RX_MODES[mode], font.clone(), Color32::from_gray(230));
            let db = rx_db[r - 1];
            let st = rx_st & (1 << (r - 1)) != 0;
            let info = format!(
                "{}{:.*}{} {}{}",
                if st { "ST " } else { "" },
                if shift { 6 } else { 3 },
                band[0] + f,
                pairing(node, r).map(|(k, o)| format!(" (RX{o}{:+.3})", node.params.get(k))).unwrap_or_default(),
                if db > -190.0 { format!("{db:.0} dB") } else { "—".into() },
                if sql { " SQL" } else { "" }
            );
            let iclip = Rect::from_min_max(Pos2::new(mode_r.max.x, cr.min.y), cr.max - Vec2::new(2.0, 0.0)).intersect(painter.clip_rect());
            painter.with_clip_rect(iclip).text(Pos2::new(mode_r.max.x + 4.0, cr.center().y), Align2::LEFT_CENTER, &info, font.clone(), if st { Color32::from_rgb(140, 255, 160) } else { Color32::from_gray(200) });
            let rn = ui.interact(cr, ui.make_persistent_id(("sdr_chip", id, r)), Sense::click());
            if rn.clicked() {
                new_sel = r;
            }
            let rm = ui.interact(mode_r, ui.make_persistent_id(("sdr_mode", id, r)), Sense::click());
            if rm.clicked() {
                new_sel = r;
                if let Some(pi) = node.params.0.iter().position(|p| p.key == key("rx", r, "mode")) {
                    self.open_choice(id, pi, to_screen.map_or(mode_r, |t| t * mode_r));
                }
            }
            rm.on_hover_text(format!("RX {r} mode (click: list)"));
            rn.on_hover_text(format!("RX {r}: {info}\n(ST: stereo pilot found)"));
        }
        // ---- areas: spectrum, axis, waterfall
        let top = vtop + chip_h + 6.0;
        let g = Rect::from_min_max(Pos2::new(vr.min.x + 2.0, top), Pos2::new(vr.max.x - 2.0, vr.max.y - 2.0));
        let sp_h = (g.height() * 0.34).round();
        let axis_h = 13.0;
        let sp = Rect::from_min_size(g.min, Vec2::new(g.width(), sp_h));
        let ax = Rect::from_min_size(Pos2::new(g.min.x, sp.max.y), Vec2::new(g.width(), axis_h));
        let wfr = Rect::from_min_max(Pos2::new(g.min.x, ax.max.y), g.max);
        self.eq_rects.push(to_screen.map_or(g, |t| t * g));
        // visible part of the band (fractions 0…1): zoom × around the centre
        let zoom = node.params.get("zoom").clamp(1.0, 256.0);
        let half = 0.5 / zoom;
        let centre = node.params.get("view").clamp(half, 1.0 - half);
        let (u0, u1) = (centre - half, centre + half);
        let x_of = |m: f32| g.min.x + ((m / span) - u0) / (u1 - u0) * g.width();
        let m_of = |x: f32| ((x - g.min.x) / g.width() * (u1 - u0) + u0) * span;
        let clip = painter.with_clip_rect(g.intersect(painter.clip_rect()));
        // spectrum: dB grid (10 dB), the newest row (per pixel column its
        // highest bin), filled under
        let (dlo, dhi) = (node.params.get("db_lo"), node.params.get("db_hi").max(node.params.get("db_lo") + 1.0));
        let y_of_l = |l: f32| sp.max.y - l / 255.0 * sp.height();
        let mut d = (dlo / 10.0).ceil() * 10.0;
        while d < dhi {
            let y = sp.max.y - (d - dlo) / (dhi - dlo) * sp.height();
            clip.line_segment([Pos2::new(sp.min.x, y), Pos2::new(sp.max.x, y)], Stroke::new(1.0, Color32::from_gray(30)));
            clip.text(Pos2::new(sp.min.x + 2.0, y), Align2::LEFT_BOTTOM, format!("{d:.0}"), theme::face(8.0), Color32::from_gray(90));
            d += 10.0;
        }
        if !spec.is_empty() {
            let nb = spec.len() as f32;
            let cols = (g.width() * scale).max(16.0) as usize;
            let mut pts = Vec::with_capacity(cols + 2);
            // (the spectrum covers spec_cov of the band: the whole band, or
            // a zoomed FFT's span; columns outside it are left out)
            let (ca, cb) = (spec_cov[0], spec_cov[1].max(spec_cov[0] + 1e-9));
            let at = |u: f32| (u - ca) / (cb - ca) * nb;
            for c in 0..cols {
                let ua = u0 + (u1 - u0) * c as f32 / cols as f32;
                let ub = u0 + (u1 - u0) * (c + 1) as f32 / cols as f32;
                if ub <= ca || ua >= cb {
                    continue;
                }
                let (a, b) = (at(ua).max(0.0), at(ub).min(nb));
                let (i0, i1) = (a.floor() as usize, (b.ceil() as usize).max(a.floor() as usize + 1).min(spec.len()));
                let l = spec[i0.min(spec.len() - 1)..i1.max(i0.min(spec.len() - 1) + 1).min(spec.len())].iter().copied().max().unwrap_or(0) as f32;
                pts.push(Pos2::new(g.min.x + g.width() * (c as f32 + 0.5) / cols as f32, y_of_l(l)));
            }
            let mut fill = egui::Mesh::default();
            let fc = Color32::from_rgba_unmultiplied(80, 150, 255, 40);
            for p in &pts {
                fill.colored_vertex(*p, fc);
                fill.colored_vertex(Pos2::new(p.x, sp.max.y), fc);
            }
            for i in 0..pts.len().saturating_sub(1) as u32 {
                fill.add_triangle(2 * i, 2 * i + 1, 2 * i + 2);
                fill.add_triangle(2 * i + 1, 2 * i + 3, 2 * i + 2);
            }
            clip.add(Shape::mesh(fill));
            clip.add(Shape::line(pts, Stroke::new(1.0, Color32::from_rgb(170, 210, 255))));
        } else {
            painter.text(sp.center(), Align2::CENTER_CENTER, "(no signal yet)", theme::face(11.0), Color32::GRAY);
        }
        // waterfall (the visible part of the texture)
        if let Some(VizState::Sdr { wf, .. }) = self.viz.get(&id) {
            if let Some(tex) = wf.tex.as_ref() {
                let h = HIST_ROWS as f32;
                let v_new = (wf.head as f32 - 1.0 + wf.acc as f32) / h;
                let v_old = v_new - (wfr.height() * scale / h).min(1.0);
                let mut m = egui::Mesh::with_texture(tex.id());
                let c = Color32::WHITE;
                let vx = |pos: Pos2, u: f32, v: f32| egui::epaint::Vertex { pos, uv: Pos2::new(u, v), color: c };
                // the texture rows on screen (newest at the top)
                let first = (v_old * h).floor() as i64;
                let last = (v_new * h).ceil() as i64;
                let row_cov = |t: i64| wf.cov.get(t.rem_euclid(HIST_ROWS as i64) as usize).copied().unwrap_or([0.0, 1.0]);
                if (first..=last).all(|t| row_cov(t) == [0.0, 1.0]) {
                    // all whole-band rows: one quad
                    m.vertices.extend([vx(wfr.left_top(), u0, v_new), vx(wfr.right_top(), u1, v_new), vx(wfr.right_bottom(), u1, v_old), vx(wfr.left_bottom(), u0, v_old)]);
                    m.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
                } else {
                    // one quad per row, each mapped from the part of the
                    // band it covers to the view (a zoomed FFT's rows keep
                    // their own span when the view moves; outside: black)
                    let y_of_v = |v: f32| wfr.min.y + (v_new - v) / (v_new - v_old).max(1e-9) * wfr.height();
                    let x_of_u = |u: f32| wfr.min.x + (u - u0) / (u1 - u0) * wfr.width();
                    for t in first..=last {
                        let [a, b] = row_cov(t);
                        let (lo, hi) = (u0.max(a), u1.min(b));
                        if hi <= lo || b <= a {
                            continue;
                        }
                        let (va, vb) = (t as f32 / h, (t + 1) as f32 / h);
                        let (y0, y1) = (y_of_v(vb.min(v_new)).max(wfr.min.y), y_of_v(va.max(v_old)).min(wfr.max.y));
                        if y1 <= y0 {
                            continue;
                        }
                        let (x0, x1) = (x_of_u(lo), x_of_u(hi));
                        let (ta, tb) = ((lo - a) / (b - a), (hi - a) / (b - a));
                        let vm = (t as f32 + 0.5) / h;
                        let k = m.vertices.len() as u32;
                        m.vertices.extend([vx(Pos2::new(x0, y0), ta, vm), vx(Pos2::new(x1, y0), tb, vm), vx(Pos2::new(x1, y1), tb, vm), vx(Pos2::new(x0, y1), ta, vm)]);
                        m.indices.extend_from_slice(&[k, k + 1, k + 2, k, k + 2, k + 3]);
                    }
                }
                clip.add(Shape::mesh(m));
            }
        }
        // MHz axis
        painter.rect_filled(ax, 0.0, Color32::from_gray(18));
        let vis = (u1 - u0) * span;
        let step = [0.001f32, 0.002, 0.005, 0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0].into_iter().find(|s| vis / s <= g.width() / 70.0).unwrap_or(10.0);
        let dec = if step >= 1.0 { 0 } else if step >= 0.1 { 1 } else if step >= 0.01 { 2 } else { 3 };
        let mut f = ((band[0] + u0 * span) / step).ceil() * step;
        while f <= band[0] + u1 * span + 1e-6 {
            let x = x_of(f - band[0]);
            painter.line_segment([Pos2::new(x, ax.min.y), Pos2::new(x, ax.min.y + 3.0)], Stroke::new(1.0, Color32::from_gray(160)));
            painter.text(Pos2::new(x, ax.center().y + 1.0), Align2::CENTER_CENTER, format!("{f:.dec$}"), theme::face(9.0), Color32::from_gray(190));
            f += step;
        }
        // ---- interaction: background first (TX markers / passbands on top)
        let bg = ui.interact(g, ui.make_persistent_id(("sdr_bg", id)), Sense::click_and_drag());
        let pdelta = ui.ctx().input(|i| i.pointer.delta()) / scale;
        // Shift: 1/100 of the normal speed, Ctrl + Shift: 1/1000 (at full
        // zoom-in, steps of a few hertz: DSB / SSB need them)
        let ctrl = ui.ctx().input(|i| i.modifiers.ctrl || i.modifiers.command);
        let fine = if shift && ctrl { 0.001 } else if shift { 0.01 } else { 1.0 };
        let mhz_per_px = (u1 - u0) * span / g.width();
        let dmhz = (pdelta.x * mhz_per_px) as f64 * fine;
        if bg.dragged_by(egui::PointerButton::Secondary) || bg.dragged_by(egui::PointerButton::Middle) {
            let c = (centre - pdelta.x / g.width() * (u1 - u0)).clamp(half, 1.0 - half);
            node.params.set("view", c);
        }
        if bg.clicked() {
            if let Some(pp) = bg.interact_pointer_pos() {
                // (to the kHz; with Shift to the Hz)
                let q = if shift { 1e6 } else { 1e3 };
                let m = (m_of(pp.x) as f64 * q).round() / q;
                if let Some((ok, o)) = pairing(node, sel) {
                    // paired: the offset from the receiver it follows
                    self.glide_to(id, node, ok, m - node.params.get(key("rx", o, "f")) as f64, -10.0, 10.0);
                } else {
                    self.glide_to(id, node, key("rx", sel, "f"), m, 0.0, span as f64);
                }
            }
        }
        // wheel: zoom around the mouse
        let hover = ui.ctx().pointer_hover_pos().map(|p| to_screen.map_or(p, |t| t.inverse() * p));
        if self.eq_scroll != 0.0 {
            if let Some(hp) = hover.filter(|p| g.contains(*p)) {
                let um = m_of(hp.x) / span;
                let z = (zoom * (self.eq_scroll * 0.004).exp()).clamp(1.0, 256.0);
                let frac = (hp.x - g.min.x) / g.width();
                let h2 = 0.5 / z;
                node.params.set("zoom", z);
                node.params.set("view", (um - (frac - 0.5) / z).clamp(h2, 1.0 - h2));
            }
        }
        if let Some(hp) = hover.filter(|p| g.contains(*p)) {
            painter.text(Pos2::new(sp.max.x - 3.0, sp.min.y + 2.0), Align2::RIGHT_TOP, format!("{:.4} MHz", band[0] + m_of(hp.x)), font.clone(), Color32::from_gray(220));
        }
        // ---- receiver passbands (the unselected ones first: the selected on top)
        for r in (1..=3).filter(|&r| r != sel).chain([sel]) {
            let mode = node.params.idx(key("rx", r, "mode")).min(RX_MODES.len() - 1);
            let f = node.params.get(key("rx", r, "f")).clamp(0.0, span);
            let bw = node.params.get(key("rx", r, "bw")) / 1000.0;
            let opp = node.params.get(key("rx", r, "tv_opp"));
            let inb = node.params.get(key("rx", r, "tv_in"));
            let dev = node.params.get(key("rx", r, "tv_dev"));
            // passband edges re the tuned frequency (MHz)
            let (lo, hi) = match mode {
                0 | 1 => (-opp, inb),
                2 => (-(inb + dev), inb + dev),
                11 => (-inb, opp),
                12 | 13 => (-inb, inb),
                7 => (0.0001, bw),
                8 => (-bw, -0.0001),
                _ => (-bw * 0.5, bw * 0.5),
            };
            let col = rx_col(r);
            let (xl, xc, xh) = (x_of(f + lo), x_of(f), x_of(f + hi));
            let (xl, xh) = if xh - xl < 3.0 { (xc - 1.5, xc + 1.5) } else { (xl, xh) };
            let a = if r == sel { 1.0 } else { 0.55 };
            clip.rect_filled(Rect::from_min_max(Pos2::new(xl, sp.min.y), Pos2::new(xh, sp.max.y)), 0.0, col.gamma_multiply(0.22 * a));
            clip.rect_filled(Rect::from_min_max(Pos2::new(xl, wfr.min.y), Pos2::new(xh, wfr.max.y)), 0.0, col.gamma_multiply(0.10 * a));
            for x in [xl, xh] {
                clip.line_segment([Pos2::new(x, sp.min.y), Pos2::new(x, wfr.max.y)], Stroke::new(1.0, col.gamma_multiply(0.6 * a)));
            }
            clip.line_segment([Pos2::new(xc, sp.min.y), Pos2::new(xc, wfr.max.y)], Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 60, 60, (220.0 * a) as u8)));
            clip.text(Pos2::new(xc + 3.0, sp.min.y + 22.0), Align2::LEFT_TOP, format!("RX{r}"), theme::face(9.0), col);
            // body: drag = tune
            let body = Rect::from_min_max(Pos2::new(xl.min(xc - 4.0) + 3.0, sp.min.y), Pos2::new(xh.max(xc + 4.0) - 3.0, wfr.max.y));
            let rb = ui.interact(body, ui.make_persistent_id(("sdr_pb", id, r)), Sense::click_and_drag());
            if rb.clicked() || rb.drag_started() {
                new_sel = r;
            }
            if rb.dragged_by(egui::PointerButton::Primary) {
                if let Some((ok, _)) = pairing(node, r) {
                    // paired: dragging moves the offset from the receiver it follows
                    self.glide_by(id, node, ok, dmhz, -10.0, 10.0);
                } else {
                    self.glide_by(id, node, key("rx", r, "f"), dmhz, 0.0, span as f64);
                }
            } else if rb.dragged_by(egui::PointerButton::Secondary) || rb.dragged_by(egui::PointerButton::Middle) {
                let c = (centre - pdelta.x / g.width() * (u1 - u0)).clamp(half, 1.0 - half);
                node.params.set("view", c);
            }
            rb.on_hover_text(format!(
                "RX {r} · {} · {:.6} MHz\nDrag: tune · edges: filter width · Shift: 1/100, Ctrl + Shift: 1/1000 · Shift-click: to the Hz",
                RX_MODES[mode],
                band[0] + f
            ));
            // edges: filter width. A narrow passband (SSB / CW at a wide
            // view: a few pixels) gets its handles just outside it, so
            // they can be grabbed without hitting the body (tuning)
            let wide = xh - xl >= 10.0;
            {
                for (side, x) in [(0usize, xl), (1usize, xh)] {
                    let usable = match mode {
                        7 => side == 1,
                        8 => side == 0,
                        _ => true,
                    };
                    if !usable {
                        continue;
                    }
                    let (e0, e1) = match (wide, side) {
                        (true, _) => (x - 4.0, x + 4.0),
                        (false, 0) => (x - 9.0, x - 1.0),
                        (false, _) => (x + 1.0, x + 9.0),
                    };
                    let er = Rect::from_min_max(Pos2::new(e0, sp.min.y), Pos2::new(e1, wfr.max.y));
                    if !wide && r == sel {
                        // (a small grip shows where to grab)
                        let gx = 0.5 * (e0 + e1);
                        clip.line_segment([Pos2::new(gx, sp.min.y + 4.0), Pos2::new(gx, sp.min.y + 16.0)], Stroke::new(2.0, col.gamma_multiply(0.8)));
                    }
                    let re = ui.interact(er, ui.make_persistent_id(("sdr_edge", id, r, side)), Sense::drag());
                    if re.hovered() || re.dragged() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    }
                    if re.drag_started() {
                        new_sel = r;
                    }
                    if re.dragged() {
                        let dm = dmhz;
                        let (tvo, tvi, kbw) = (key("rx", r, "tv_opp"), key("rx", r, "tv_in"), key("rx", r, "bw"));
                        match mode {
                            0 | 1 => {
                                if side == 0 {
                                    self.glide_by(id, node, tvo, -dm, 0.1, 3.0);
                                } else {
                                    self.glide_by(id, node, tvi, dm, 1.0, 8.0);
                                }
                            }
                            // inverted VSB: in-band cutoff on the left, the Nyquist slope on the right
                            11 => {
                                if side == 0 {
                                    self.glide_by(id, node, tvi, -dm, 1.0, 8.0);
                                } else {
                                    self.glide_by(id, node, tvo, dm, 0.1, 3.0);
                                }
                            }
                            2 | 12 | 13 => {
                                let s = if side == 0 { -1.0 } else { 1.0 };
                                self.glide_by(id, node, tvi, s * dm, 1.0, 8.0);
                            }
                            7 => self.glide_by(id, node, kbw, dm * 1000.0, 0.05, 400.0),
                            8 => self.glide_by(id, node, kbw, -dm * 1000.0, 0.05, 400.0),
                            _ => {
                                let s = if side == 0 { -2.0 } else { 2.0 };
                                self.glide_by(id, node, kbw, s * dm * 1000.0, 0.05, 400.0);
                            }
                        }
                    }
                }
            }
        }
        // ---- TX markers (patched inputs only; after the passbands: on top,
        // they win a drag that starts on them)
        let tv_std = self.node_sys.get(&id).map(|s| Standard::new(*s)).unwrap_or_else(|| self.std.clone());
        for (i, on) in ins_on.iter().enumerate().take(modules::sdr::NV + modules::sdr::NA) {
            if !on {
                continue;
            }
            let stp = modules::sdr::stereo_pair(node.params.idx("st_l"), node.params.idx("st_r")).filter(|&(l, r)| ins_on.get(modules::sdr::NV + l) == Some(&true) && ins_on.get(modules::sdr::NV + r) == Some(&true));
            let (k, name, col) = if i < modules::sdr::NV {
                (key("v", i + 1, "f"), format!("V{}", i + 1), Color32::from_rgb(255, 150, 60))
            } else {
                let j = i - modules::sdr::NV + 1;
                // the stereo pair's R input is carried by the L input's transmitter
                if stp.is_some_and(|(_, r)| r + 1 == j) {
                    continue;
                }
                let st = stp.is_some_and(|(l, _)| l + 1 == j);
                (key("a", j, "f"), if st { format!("A{j}S") } else { format!("A{j}") }, Color32::from_rgb(90, 230, 230))
            };
            let m = node.params.get(k).clamp(0.0, span);
            let x = x_of(m);
            if x < g.min.x - 20.0 || x > g.max.x + 20.0 {
                continue;
            }
            // video: the channel it occupies (vestige … sound carrier)
            if let Some((shape, _)) = (i < modules::sdr::NV).then(|| modules::sdr::tx_tv(node.params.idx(key("v", i + 1, "mod")))).flatten() {
                use modules::sdr::TvShape;
                let (vest, vid, snd) = ((tv_std.vsb_lower as f32 / 1e6).max(0.5), tv_std.rf_video_bw as f32 / 1e6, tv_std.sound_offset as f32 / 1e6 + 0.1);
                let (lo, hi) = match shape {
                    TvShape::Vsb => (m - vest, m + snd),
                    TvShape::VsbInv => (m - snd, m + vest),
                    TvShape::Dsb => (m - vid, m + snd),
                };
                let (lo, hi) = (x_of(lo), x_of(hi));
                clip.rect_filled(Rect::from_min_max(Pos2::new(lo, sp.min.y), Pos2::new(hi, sp.min.y + 3.0)), 0.0, col.gamma_multiply(0.6));
            }
            let mut y = sp.min.y + 4.0;
            while y < sp.max.y {
                clip.line_segment([Pos2::new(x, y), Pos2::new(x, (y + 3.0).min(sp.max.y))], Stroke::new(1.0, col.gamma_multiply(0.8)));
                y += 6.0;
            }
            let tab = Rect::from_center_size(Pos2::new(x, sp.min.y + 12.0), Vec2::new(20.0, 13.0));
            clip.rect_filled(tab, 2.0, col.gamma_multiply(0.85));
            clip.text(tab.center(), Align2::CENTER_CENTER, &name, theme::face(9.0), Color32::BLACK);
            let rt = ui.interact(tab, ui.make_persistent_id(("sdr_tx", id, i)), Sense::click_and_drag());
            if rt.dragged() {
                self.glide_by(id, node, k, dmhz, 0.0, span as f64);
            }
            // double-click: the selected receiver exactly onto this carrier
            // (the same value: 0 Hz apart, as DSB / SSB need)
            if rt.double_clicked() {
                let rk = key("rx", new_sel, "f");
                self.sdr_glide.remove(&(id, rk));
                if pairing(node, new_sel).is_none() {
                    node.params.set(rk, node.params.get(k));
                }
            }
            rt.on_hover_text(format!(
                "{name}: {:.6} MHz\nDrag along the band (Shift: 1/100, Ctrl + Shift: 1/1000)\nDouble-click: the selected receiver onto it (exactly)",
                band[0] + m
            ));
        }
        self.sdr_sel.insert(id, new_sel);
    }

    /// The graphical EQ's face: frequency response curve over a log
    /// frequency axis (optionally the analyzer behind it), one draggable
    /// point per band, and a strip to pick a band and its type / slope.
    ///
    /// Point: drag = frequency (x) and gain (y; the width for types without
    /// gain), Alt / right-drag or the mouse wheel = width (Q), Shift = finer,
    /// double-click = flat (0 dB) / default width, Ctrl-click = on / off.
    #[allow(clippy::too_many_arguments)]
    fn eq_face(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        id: u32,
        node: &mut Node,
        vr: Rect,
        shift: bool,
        alt: bool,
    ) {
        use modules::eq::{self as eqm, BK};
        let st = self.node_sys.get(&id).map(|s| Standard::new(*s));
        let (fs, fh, fsc) = match &st {
            Some(s) => (s.fs, s.fh, s.fsc),
            None => (self.std.fs, self.std.fh, self.std.fsc),
        };
        let strip_h = 22.0;
        let g = Rect::from_min_max(vr.min, Pos2::new(vr.max.x, vr.max.y - strip_h - 3.0));
        let strip = Rect::from_min_max(Pos2::new(vr.min.x, vr.max.y - strip_h), vr.max);
        let to_screen = ui.ctx().layer_transform_to_global(ui.layer_id());
        self.eq_rects.push(to_screen.map_or(g, |t| t * g));
        let scale = to_screen.map_or(1.0, |t| t.scaling);
        let f_lo = (node.params.get("view_lo") as f64).clamp(1.0, fs * 0.25);
        let f_hi = fs * 0.5;
        let range = eqm::RANGES[node.params.idx("range").min(3)];
        let lr = (f_hi / f_lo).ln();
        let x_of = |f: f64| g.min.x + ((f.max(f_lo) / f_lo).ln() / lr) as f32 * g.width();
        let f_of = |x: f32| f_lo * (((x - g.min.x) / g.width()) as f64 * lr).exp();
        let y_of = |db: f32| g.center().y - db / range * g.height() * 0.5;
        painter.rect_filled(vr, 2.0, Color32::from_rgb(16, 18, 26));
        // grid: 1-2-5 per decade, dB lines
        let font = theme::face(9.0);
        let tcol = Color32::from_gray(120);
        let mut dec = 1.0f64;
        while dec <= f_hi {
            for m in [1.0, 2.0, 5.0] {
                let f = dec * m;
                if f < f_lo || f > f_hi {
                    continue;
                }
                let x = x_of(f);
                let major = m == 1.0;
                painter.line_segment(
                    [Pos2::new(x, g.min.y), Pos2::new(x, g.max.y)],
                    Stroke::new(1.0, Color32::from_gray(if major { 48 } else { 32 })),
                );
                if major || g.width() > 500.0 {
                    let t = if f >= 1e6 {
                        format!("{}M", f / 1e6)
                    } else if f >= 1e3 {
                        format!("{}k", f / 1e3)
                    } else {
                        format!("{f}")
                    };
                    painter.text(
                        Pos2::new(x + 2.0, g.max.y - 2.0),
                        Align2::LEFT_BOTTOM,
                        t,
                        font.clone(),
                        tcol,
                    );
                }
            }
            dec *= 10.0;
        }
        for k in -2..=2 {
            let db = range * k as f32 / 2.0;
            let y = y_of(db);
            painter.line_segment(
                [Pos2::new(g.min.x, y), Pos2::new(g.max.x, y)],
                Stroke::new(1.0, Color32::from_gray(if k == 0 { 60 } else { 34 })),
            );
            if k != -2 {
                painter.text(
                    Pos2::new(g.min.x + 2.0, y + 1.0),
                    Align2::LEFT_TOP,
                    if db == 0.0 { "0 dB".to_string() } else { format!("{db:+}") },
                    font.clone(),
                    tcol,
                );
            }
        }
        // line rate and colour subcarrier
        for (f, t) in [(fh, "fH"), (fsc, "fsc")] {
            if f > f_lo && f < f_hi {
                let x = x_of(f);
                let c = Color32::from_rgb(70, 110, 150);
                let mut y = g.min.y;
                while y < g.max.y {
                    painter.line_segment(
                        [Pos2::new(x, y), Pos2::new(x, (y + 4.0).min(g.max.y))],
                        Stroke::new(1.0, c),
                    );
                    y += 8.0;
                }
                painter.text(
                    Pos2::new(x + 2.0, g.min.y + 2.0),
                    Align2::LEFT_TOP,
                    t,
                    font.clone(),
                    c,
                );
            }
        }
        let clip = painter.with_clip_rect(g.intersect(painter.clip_rect()));
        // analyzer (−100…0 dB re a 1 V sine over the graph height)
        if let Some(VizState::Eq {
            inp,
            out,
            f_lo: a_lo,
            f_hi: a_hi,
        }) = self.viz.get(&id)
        {
            let al = (*a_hi as f64 / *a_lo as f64).ln();
            let to_pts = |v: &Vec<f32>| -> Vec<Pos2> {
                v.iter()
                    .enumerate()
                    .map(|(j, &d)| {
                        let f = *a_lo as f64 * (al * (j as f64 + 0.5) / v.len() as f64).exp();
                        Pos2::new(
                            x_of(f),
                            g.max.y - ((d + 100.0) / 100.0).clamp(0.0, 1.0) * g.height(),
                        )
                    })
                    .collect()
            };
            if !inp.is_empty() {
                let p = to_pts(inp);
                fill_under(
                    &clip,
                    &p,
                    g.max.y,
                    Color32::from_rgba_unmultiplied(150, 150, 170, 40),
                );
                clip.add(Shape::line(
                    p,
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(170, 170, 190, 110)),
                ));
            }
            if !out.is_empty() {
                let p = to_pts(out);
                clip.add(Shape::line(
                    p,
                    Stroke::new(1.2, Color32::from_rgba_unmultiplied(90, 210, 230, 170)),
                ));
            }
        }
        // response
        let bands = eqm::bands_of(&node.params);
        let npts = ((g.width() / 2.0) as usize).max(16);
        let sel = self.eq_sel.get(&id).copied().unwrap_or(0).min(4);
        // the curves (dB per point) are only recomputed when a setting, the
        // band shown or the graph's place / width changes
        let key: Vec<u64> = node
            .params
            .0
            .iter()
            .map(|p| p.value.to_bits() as u64)
            .chain([fs.to_bits(), g.min.x.to_bits() as u64, g.width().to_bits() as u64, sel as u64])
            .collect();
        let cur = self.eq_curves.entry(id).or_default();
        if cur.key != key {
            let secs: Vec<Vec<eqm::Biquad>> = bands.iter().map(|b| eqm::design(b, fs)).collect();
            let all: Vec<eqm::Biquad> = secs.concat();
            let mix = node.params.get("mix") as f64 * 0.01;
            let out_db = node.params.get("out") as f64;
            let curve = |secs: &[eqm::Biquad], mix: f64, od: f64| -> Vec<f32> {
                (0..=npts)
                    .map(|k| {
                        let x = g.min.x + g.width() * k as f32 / npts as f32;
                        eqm::total_db(secs, f_of(x), fs, mix, od) as f32
                    })
                    .collect()
            };
            cur.sel_db = if bands[sel].on && !secs[sel].is_empty() { curve(&secs[sel], 1.0, 0.0) } else { Vec::new() };
            cur.main_db = curve(&all, mix, out_db);
            cur.key = key;
        }
        let curve = |db: &[f32]| -> Vec<Pos2> {
            db.iter()
                .enumerate()
                .map(|(k, &d)| {
                    let x = g.min.x + g.width() * k as f32 / npts as f32;
                    Pos2::new(x, y_of(d.clamp(-2.0 * range, 2.0 * range)))
                })
                .collect()
        };
        if !cur.sel_db.is_empty() {
            let c = EQ_COL[sel];
            let p = curve(&cur.sel_db);
            fill_under(
                &clip,
                &p,
                y_of(0.0),
                Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 35),
            );
            clip.add(Shape::line(p, Stroke::new(1.0, c.gamma_multiply(0.7))));
        }
        let main = curve(&cur.main_db);
        fill_under(
            &clip,
            &main,
            g.max.y,
            Color32::from_rgba_unmultiplied(255, 255, 255, 18),
        );
        clip.add(Shape::line(main, Stroke::new(2.0, Color32::from_gray(235))));
        // the graph absorbs drags (no canvas pan while working on the curve)
        let bg = ui.interact(
            g,
            ui.make_persistent_id(("eqbg", id)),
            Sense::click_and_drag(),
        );
        let ctrl = ui.ctx().input(|i| i.modifiers.command);
        let pdelta = ui.ctx().input(|i| i.pointer.delta()) / scale * if shift { 0.1 } else { 1.0 };
        let mut hover_band: Option<usize> = None;
        let mut new_sel = sel;
        // the selected band is drawn (and picked) last: on top
        let order: Vec<usize> = (0..5)
            .filter(|&b| b != sel)
            .chain(std::iter::once(sel))
            .collect();
        for &b in &order {
            let bd = bands[b];
            let k = &BK[b];
            let y = if eqm::has_gain(bd.kind) {
                y_of(bd.g.clamp(-range, range))
            } else {
                y_of(0.0)
            };
            let c = Pos2::new(x_of(bd.f as f64).clamp(g.min.x, g.max.x), y);
            let r = ui.interact(
                Rect::from_center_size(c, Vec2::splat(16.0)),
                ui.make_persistent_id(("eqpt", id, b)),
                Sense::click_and_drag(),
            );
            if r.hovered() || r.dragged() {
                hover_band = Some(b);
            }
            if r.clicked() || r.drag_started() {
                new_sel = b;
            }
            if r.clicked() && ctrl {
                node.params.set(k[0], if bd.on { 0.0 } else { 1.0 });
            }
            if r.double_clicked() {
                node.params.set(k[3], 0.0);
                let qd = node
                    .params
                    .0
                    .iter()
                    .find(|p| p.key == k[4])
                    .map_or(1.0, |p| p.default);
                if !eqm::has_gain(bd.kind) {
                    node.params.set(k[4], qd);
                }
            }
            if r.dragged() {
                let width = alt || r.dragged_by(egui::PointerButton::Secondary);
                if width {
                    let q = (bd.q * (-pdelta.y * 0.012).exp()).clamp(eqm::Q_MIN, eqm::Q_MAX);
                    node.params.set(k[4], q);
                } else {
                    let f = (bd.f as f64 * (pdelta.x as f64 / g.width() as f64 * lr).exp())
                        .clamp(eqm::F_MIN as f64, (eqm::F_MAX as f64).min(f_hi))
                        as f32;
                    node.params.set(k[2], f);
                    if eqm::has_gain(bd.kind) {
                        let gn = (bd.g - pdelta.y / (g.height() * 0.5) * range)
                            .clamp(-eqm::G_MAX, eqm::G_MAX);
                        node.params.set(k[3], gn);
                    } else {
                        let q = (bd.q * (-pdelta.y * 0.012).exp()).clamp(eqm::Q_MIN, eqm::Q_MAX);
                        node.params.set(k[4], q);
                    }
                }
            }
            let col = EQ_COL[b];
            let rad = if b == sel { 8.0 } else { 7.0 };
            if bd.on {
                painter.circle(
                    c,
                    rad,
                    col.gamma_multiply(0.45),
                    Stroke::new(if b == sel { 2.0 } else { 1.5 }, col),
                );
            } else {
                painter.circle(
                    c,
                    rad,
                    Color32::from_rgba_unmultiplied(0, 0, 0, 120),
                    Stroke::new(1.2, Color32::from_gray(110)),
                );
            }
            painter.text(
                c,
                Align2::CENTER_CENTER,
                format!("{}", b + 1),
                theme::face(10.0),
                Color32::WHITE,
            );
            r.on_hover_text(format!(
                "Band {} · {}{}\n{} · {:+.1} dB · Q {:.2}\nDrag: frequency / gain (width for types without gain) · Shift: finer\nAlt / right-drag or wheel: width · double-click: flat · Ctrl-click: on / off",
                b + 1,
                eqm::TYPE_SHORT[bd.kind.min(7)],
                if bd.on { "" } else { " (off)" },
                fmt_val_p(bd.f, "Hz", 0),
                bd.g,
                bd.q
            ));
        }
        // wheel: width of the band under the mouse (else the selected one)
        if self.eq_scroll != 0.0 && (bg.hovered() || hover_band.is_some()) {
            let b = hover_band.unwrap_or(sel);
            let q = (bands[b].q * (self.eq_scroll * 0.004).exp()).clamp(eqm::Q_MIN, eqm::Q_MAX);
            node.params.set(BK[b][4], q);
            self.eq_scroll = 0.0;
        }
        // ---- strip: band chips, type, slope, values
        let mut x = strip.min.x + 2.0;
        let cy = strip.center().y;
        for b in 0..5 {
            let r = Rect::from_center_size(Pos2::new(x + 10.0, cy), Vec2::new(20.0, 18.0));
            let on = bands[b].on;
            let resp = ui.interact(r, ui.make_persistent_id(("eqchip", id, b)), Sense::click());
            if resp.clicked() {
                new_sel = b;
                if ctrl {
                    node.params.set(BK[b][0], if on { 0.0 } else { 1.0 });
                }
            }
            if resp.secondary_clicked() || resp.double_clicked() {
                node.params.set(BK[b][0], if on { 0.0 } else { 1.0 });
            }
            painter.rect(
                r,
                3.0,
                if on {
                    EQ_COL[b].gamma_multiply(0.55)
                } else {
                    Color32::from_rgb(34, 36, 42)
                },
                Stroke::new(
                    if b == sel { 2.0 } else { 1.0 },
                    if b == sel { Color32::WHITE } else { EQ_COL[b] },
                ),
                egui::StrokeKind::Inside,
            );
            painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                format!("{}", b + 1),
                theme::face(11.0),
                Color32::WHITE,
            );
            resp.on_hover_text(format!(
                "Band {}: click = select · double / right-click = {}",
                b + 1,
                if on { "turn off" } else { "turn on" }
            ));
            x += 23.0;
        }
        x += 4.0;
        let bd = bands[new_sel];
        // ((v0.8.144) the patch bay's field: outlined, a long word cut short with "…", a chevron)
        let field = |painter: &egui::Painter, r: Rect, t: &str| {
            theme::field(painter, r, false);
            painter.text(
                r.left_center() + Vec2::new(6.0, 0.5),
                Align2::LEFT_CENTER,
                theme::fit(painter, t, theme::mono(10.0), r.width() - 22.0),
                theme::mono(10.0),
                theme::TEXT,
            );
            theme::chevron(painter, r.right_center() - Vec2::new(9.0, 0.0), theme::TEXT_DIM);
        };
        let mut pick = |ui: &mut egui::Ui, r: Rect, key: &str, tag: &str| {
            let resp = ui.interact(r, ui.make_persistent_id((tag, id)), Sense::click());
            if resp.clicked() {
                if let Some(pi) = node.params.0.iter().position(|p| p.key == key) {
                    let screen = to_screen.map_or(r, |t| t * r);
                    self.open_choice(id, pi, screen);
                }
            }
        };
        let tr = Rect::from_min_size(Pos2::new(x, cy - 9.0), Vec2::new(92.0, 18.0));
        field(painter, tr, eqm::TYPE_SHORT[bd.kind.min(7)]);
        pick(ui, tr, BK[new_sel][1], "eqtype");
        x += 96.0;
        if eqm::has_slope(bd.kind) {
            let sr = Rect::from_min_size(Pos2::new(x, cy - 9.0), Vec2::new(78.0, 18.0));
            field(painter, sr, eqm::SLOPES[bd.slope.min(3)]);
            pick(ui, sr, BK[new_sel][5], "eqslope");
            x += 82.0;
        }
        let info = if eqm::has_gain(bd.kind) {
            format!(
                "{}  {:+.1} dB  Q {:.2}",
                fmt_val_p(bd.f, "Hz", 0),
                bd.g,
                bd.q
            )
        } else {
            format!("{}  Q {:.2}", fmt_val_p(bd.f, "Hz", 0), bd.q)
        };
        if x < strip.max.x - 40.0 {
            painter
                .with_clip_rect(
                    Rect::from_min_max(Pos2::new(x, strip.min.y), strip.max)
                        .intersect(painter.clip_rect()),
                )
                .text(
                    Pos2::new(x + 2.0, cy),
                    Align2::LEFT_CENTER,
                    info,
                    theme::face(11.0),
                    if bd.on {
                        EQ_COL[new_sel]
                    } else {
                        Color32::GRAY
                    },
                );
        }
        self.eq_sel.insert(id, new_sel);
    }

    fn draw_viz(&self, p: &egui::Painter, id: u32, r: Rect) {
        p.rect_filled(r, 2.0, Color32::from_rgb(6, 10, 8));
        let tcol = Color32::from_rgb(110, 160, 120);
        let font = FontId::monospace(9.0);
        match self.viz.get(&id) {
            None | Some(VizState::Eq { .. }) | Some(VizState::Sdr { .. }) | Some(VizState::Values(_)) | Some(VizState::Rf { .. }) => {
                p.text(r.center(), Align2::CENTER_CENTER, "(no signal yet)", theme::face(11.0), Color32::GRAY);
            }
            Some(VizState::Scope(Viz::Scope { data, spl, first, total, lo, hi, s525, composite })) => {
                let (lo, hi) = (*lo, (*hi).max(*lo + 1e-3));
                let ymap = |v: f32| r.bottom() - (v - lo) / (hi - lo) * r.height();
                let gcol = Color32::from_rgb(28, 55, 36);
                let grid: Vec<(f32, String)> = if *composite {
                    if *s525 {
                        [-40.0f32, 0.0, 7.5, 20.0, 50.0, 100.0].iter().map(|&i| (i / 140.0, format!("{i} IRE"))).collect()
                    } else {
                        [-0.3f32, 0.0, 0.35, 0.7].iter().map(|&v| (v, format!("{:.0} mV", v * 1000.0))).collect()
                    }
                } else {
                    let step = if hi - lo > 1.5 { 0.5 } else { 0.25 };
                    let mut v = (lo / step).ceil() * step;
                    let mut g = Vec::new();
                    while v <= hi {
                        g.push((v, format!("{v:.2} V")));
                        v += step;
                    }
                    g
                };
                // ((v0.8.144) a label within 10 units of the last one drawn is left out: "7.5 IRE"
                // sat on "0 IRE")
                let mut last_y = f32::INFINITY;
                for (v, label) in grid {
                    let y = ymap(v);
                    p.line_segment([Pos2::new(r.left(), y), Pos2::new(r.right(), y)], Stroke::new(0.6, gcol));
                    if (last_y - y).abs() >= 10.0 {
                        p.text(Pos2::new(r.left() + 3.0, y - 1.0), Align2::LEFT_BOTTOM, label, font.clone(), tcol);
                        last_y = y;
                    }
                }
                let n = data.len();
                if n < 2 || *spl == 0 {
                    return;
                }
                let nl = n / spl;
                for i in 0..nl {
                    let x = r.left() + r.width() * i as f32 / nl as f32;
                    if i > 0 {
                        p.line_segment([Pos2::new(x, r.top()), Pos2::new(x, r.bottom())], Stroke::new(0.6, gcol));
                    }
                    let l = (first - 1 + i) % total + 1;
                    p.text(Pos2::new(x + 3.0, r.top() + 2.0), Align2::LEFT_TOP, format!("L{l}"), font.clone(), tcol);
                }
                // The trace: one continuous polyline. With up to two samples
                // per screen pixel every sample is a point; more are
                // decimated to one column per physical pixel, each column
                // giving its lowest and its highest sample in their time
                // order (a vertical stroke min → max, joined to the next
                // column), so peaks and steep edges stay and there are no
                // gaps. (v0.8.137, owner: "Oscilloscope when on small or
                // medium mode shows dots instead of lines". Before, with more
                // samples than 1.5 per point of width — one 910-sample line on
                // Small (300) or Medium (420), not on Large — each column was
                // its own 0.8-wide stroke spanning only its min…max: on flat
                // parts a half-point stub, so the trace broke into dots.)
                let ppp = p.ctx().pixels_per_point();
                let cols = ((r.width() * ppp).round() as usize).max(2);
                let col = Color32::from_rgb(120, 255, 140);
                let yc = |v: f32| ymap(v).clamp(r.top(), r.bottom());
                let pts: Vec<Pos2> = if n <= 2 * cols {
                    data.iter().enumerate().map(|(i, &v)| Pos2::new(r.left() + r.width() * i as f32 / (n - 1) as f32, yc(v))).collect()
                } else {
                    let mut pts = Vec::with_capacity(2 * cols);
                    for c in 0..cols {
                        let a = c * n / cols;
                        let b = ((c + 1) * n / cols).max(a + 1).min(n);
                        let (mut lo_i, mut hi_i) = (a, a);
                        for (i, &v) in data[a..b].iter().enumerate() {
                            if v < data[lo_i] {
                                lo_i = a + i;
                            }
                            if v > data[hi_i] {
                                hi_i = a + i;
                            }
                        }
                        let x = r.left() + r.width() * (c as f32 + 0.5) / cols as f32;
                        let (i0, i1) = if lo_i <= hi_i { (lo_i, hi_i) } else { (hi_i, lo_i) };
                        pts.push(Pos2::new(x, yc(data[i0])));
                        if i1 != i0 {
                            pts.push(Pos2::new(x, yc(data[i1])));
                        }
                    }
                    pts
                };
                p.add(Shape::line(pts, Stroke::new(1.0, col)));
            }
            Some(VizState::Wf(wf)) => {
                let Some(tex) = wf.tex.as_ref() else { return };
                // newest row (head − 1) scrolls in by `acc`; the whole history
                // fills the display (texture rows wrap: repeat mode)
                let h = HIST_ROWS as f32;
                let v_new = (wf.head as f32 - 1.0 + wf.acc as f32) / h;
                let v_old = v_new - 1.0;
                let mut m = egui::Mesh::with_texture(tex.id());
                let c = Color32::WHITE;
                let (tl, tr, bl, br) = (r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom());
                if wf.dir == 0 {
                    // top to bottom: frequency across, newest at the top
                    m.vertices.push(egui::epaint::Vertex { pos: tl, uv: Pos2::new(0.0, v_new), color: c });
                    m.vertices.push(egui::epaint::Vertex { pos: tr, uv: Pos2::new(1.0, v_new), color: c });
                    m.vertices.push(egui::epaint::Vertex { pos: br, uv: Pos2::new(1.0, v_old), color: c });
                    m.vertices.push(egui::epaint::Vertex { pos: bl, uv: Pos2::new(0.0, v_old), color: c });
                } else {
                    // right to left: frequency upwards, newest at the right
                    m.vertices.push(egui::epaint::Vertex { pos: tl, uv: Pos2::new(1.0, v_old), color: c });
                    m.vertices.push(egui::epaint::Vertex { pos: tr, uv: Pos2::new(1.0, v_new), color: c });
                    m.vertices.push(egui::epaint::Vertex { pos: br, uv: Pos2::new(0.0, v_new), color: c });
                    m.vertices.push(egui::epaint::Vertex { pos: bl, uv: Pos2::new(0.0, v_old), color: c });
                }
                m.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
                p.add(Shape::mesh(m));
                // frequency axis labels
                let (f0, f1) = (wf.f[0], wf.f[1].max(wf.f[0] + 1e-3));
                let span = f1 - f0;
                let step = [0.1f32, 0.2, 0.5, 1.0, 2.0].into_iter().find(|s| span / s <= 9.0).unwrap_or(2.0);
                let mut f = (f0 / step).ceil() * step;
                let lcol = Color32::from_rgba_unmultiplied(230, 230, 230, 200);
                while f <= f1 + 1e-4 {
                    let t = (f - f0) / span;
                    if wf.dir == 0 {
                        let x = r.left() + t * r.width();
                        p.line_segment([Pos2::new(x, r.bottom() - 4.0), Pos2::new(x, r.bottom())], Stroke::new(1.0, lcol));
                        p.text(Pos2::new(x + 2.0, r.bottom() - 2.0), Align2::LEFT_BOTTOM, format!("{f:.1}"), font.clone(), lcol);
                    } else {
                        let y = r.bottom() - t * r.height();
                        p.line_segment([Pos2::new(r.left(), y), Pos2::new(r.left() + 4.0, y)], Stroke::new(1.0, lcol));
                        p.text(Pos2::new(r.left() + 6.0, y), Align2::LEFT_CENTER, format!("{f:.1}"), font.clone(), lcol);
                    }
                    f += step;
                }
                p.text(r.right_top() + Vec2::new(-3.0, 2.0), Align2::RIGHT_TOP, format!("MHz · {:.0}…{:.0} dB", wf.db[0], wf.db[1]), font.clone(), lcol);
            }
            Some(VizState::Scope(_)) => {}
        }
    }
}

#[cfg(test)]
mod route_tests {
    use super::*;

    fn r(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1))
    }
    /// No segment enters any module (own modules as they are, others with the margin minus 1).
    fn clear(p: &[Pos2], obst: &[Rect], a: Pos2, b: Pos2, m: f32) -> bool {
        p.windows(2).all(|w| {
            obst.iter().all(|o| {
                let own = o.expand(1.0).contains(a) || o.expand(1.0).contains(b);
                !seg_hits(w[0], w[1], &if own { o.shrink(0.5) } else { o.expand(m - 1.0) })
            })
        })
    }
    fn orthogonal(p: &[Pos2]) -> bool {
        p.windows(2).all(|w| (w[0].x - w[1].x).abs() < 0.01 || (w[0].y - w[1].y).abs() < 0.01)
    }

    #[test]
    fn free_path_is_plain() {
        let src = r(0.0, 0.0, 100.0, 80.0);
        let dst = r(300.0, 40.0, 400.0, 120.0);
        let (a, b) = (Pos2::new(100.0, 30.0), Pos2::new(300.0, 70.0));
        let p = route_cable(a, b, &[src, dst], 8.0);
        assert_eq!(p.len(), 4);
        assert_eq!(p[1].x, 200.0);
    }

    #[test]
    fn goes_around_a_module_in_the_way() {
        let src = r(0.0, 0.0, 100.0, 80.0);
        let mid = r(150.0, -50.0, 260.0, 200.0);
        let dst = r(300.0, 0.0, 400.0, 80.0);
        let obst = [src, mid, dst];
        let (a, b) = (Pos2::new(100.0, 30.0), Pos2::new(300.0, 40.0));
        let p = route_cable(a, b, &obst, 8.0);
        assert_eq!((p[0], *p.last().unwrap()), (a, b));
        assert!(orthogonal(&p), "{p:?}");
        assert!(clear(&p, &obst, a, b, 8.0), "{p:?}");
        assert!(p.len() > 4);
    }

    #[test]
    fn backwards_cable_avoids_both_modules() {
        // output on the right of a module, input of a module further left
        let src = r(300.0, 0.0, 400.0, 120.0);
        let dst = r(0.0, 20.0, 100.0, 140.0);
        let obst = [src, dst];
        let (a, b) = (Pos2::new(400.0, 30.0), Pos2::new(0.0, 60.0));
        let p = route_cable(a, b, &obst, 6.0);
        assert!(orthogonal(&p), "{p:?}");
        assert!(clear(&p, &obst, a, b, 6.0), "{p:?}");
        // enters the input from the left, leaves the output to the right
        assert!(p[1].x > a.x && p[p.len() - 2].x < b.x);
    }

    #[test]
    fn many_modules_still_clear() {
        let mut obst = Vec::new();
        for i in 0..6 {
            for j in 0..4 {
                obst.push(r(120.0 + i as f32 * 130.0, j as f32 * 150.0, 220.0 + i as f32 * 130.0, j as f32 * 150.0 + 110.0));
            }
        }
        let src = r(0.0, 200.0, 70.0, 300.0);
        let dst = r(950.0, 300.0, 1040.0, 400.0);
        obst.push(src);
        obst.push(dst);
        let (a, b) = (Pos2::new(70.0, 230.0), Pos2::new(950.0, 340.0));
        let t = std::time::Instant::now();
        let p = route_cable(a, b, &obst, 11.0);
        let dt = t.elapsed();
        assert!(orthogonal(&p), "{p:?}");
        assert!(clear(&p, &obst, a, b, 11.0), "{p:?}");
        eprintln!("route {} corners in {dt:?}", p.len());
    }

    #[test]
    fn enclosed_input_falls_back() {
        // destination boxed in by a ring of modules: no clear path
        let dst = r(300.0, 300.0, 400.0, 400.0);
        let ring = [r(200.0, 200.0, 500.0, 260.0), r(200.0, 440.0, 500.0, 500.0), r(200.0, 200.0, 260.0, 500.0), r(440.0, 200.0, 500.0, 500.0)];
        let src = r(0.0, 0.0, 100.0, 80.0);
        let mut obst = ring.to_vec();
        obst.push(dst);
        obst.push(src);
        let (a, b) = (Pos2::new(100.0, 40.0), Pos2::new(300.0, 350.0));
        let p = route_cable(a, b, &obst, 8.0);
        assert_eq!((p[0], *p.last().unwrap()), (a, b));
        assert_eq!(p.len(), 4); // the plain route
    }
}

#[cfg(test)]
mod draw_tests {
    use super::*;
    use ntsc_core::standard::System;

    /// (v0.8.145) Every face knob's words — at its ends, its default and seven points between
    /// (a stepped knob: every step) — fit its cell in the value font (one size for all): 57
    /// wide, 3 clear of the neighbour's.
    #[test]
    fn knob_values_fit_their_cells() {
        let std = Standard::new(System::NtscM);
        let mut bad: Vec<String> = Vec::new();
        for (kind, _, _) in modules::list() {
            let mut patch = Patch::default();
            let Some(id) = patch.add(kind, [0.0, 0.0], &std) else { continue };
            let Some(m) = modules::make(kind, &std) else { continue };
            let d = m.desc().clone();
            let n = patch.nodes.iter_mut().find(|n| n.id == id).unwrap();
            let lay = layout(n, &d);
            for lp in lay.params.iter().filter(|p| p.3) {
                let pi = lp.0;
                let (min, max, log) = match n.params.0[pi].kind {
                    ParamKind::Float { min, max, log, .. } => (min, max, log),
                    ParamKind::Int { min, max } => (min as f32, max as f32, false),
                    _ => continue,
                };
                let stepped = modules::knob_steps(kind, &n.params, n.params.0[pi].key);
                let mut vals = vec![min, max, n.params.0[pi].default];
                for k in 1..8 {
                    let t = k as f32 / 8.0;
                    vals.push(if log { (min.ln() + t * (max.ln() - min.ln())).exp() } else { min + t * (max - min) });
                }
                if let Some(st) = stepped {
                    vals = st.iter().map(|&s| s as f32).collect();
                }
                for v in vals {
                    let mut p = n.params.0[pi].clone();
                    p.value = v;
                    let fixed = modules::knob_text(kind, &n.params, p.key);
                    let t = knob_value_text(kind, &p, fixed, stepped.is_some(), (0, None), 0);
                    let w = theme::chars_width(t.chars().count(), theme::value_size());
                    if w > 54.0 {
                        bad.push(format!("{kind}.{}: {t:?} ({w:.0})", p.key));
                    }
                }
            }
        }
        bad.dedup();
        assert!(bad.is_empty(), "{} values too wide:\n{}", bad.len(), bad.join("\n"));
    }

    /// (v0.8.136) The SDR's face: band start and the two offsets first, then the sixteen Band
    /// settings to their right and on a second row (Medium display: ten knobs to a row, two
    /// rows; Small seven, Large fourteen), every knob inside the face, none overlapping, each
    /// Band knob with a caption that fits its cell.
    #[test]
    fn sdr_face_holds_the_band_knobs() {
        let std = Standard::new(System::NtscM);
        let mut patch = Patch::default();
        let id = patch.add("sdr", [0.0, 0.0], &std).unwrap();
        let d = modules::make("sdr", &std).unwrap().desc().clone();
        for (size, per_row, rows) in [(0.0, 7usize, 3usize), (1.0, 10, 2), (2.0, 14, 2)] {
            let n = patch.nodes.iter_mut().find(|n| n.id == id).unwrap();
            n.params.set("size", size);
            let lay = layout(n, &d);
            let knobs: Vec<(&str, Rect)> = lay.params.iter().filter(|p| p.3).map(|p| (n.params.0[p.0].key, p.1)).collect();
            let keys: Vec<&str> = knobs.iter().map(|k| k.0).collect();
            let mut want = vec!["start", "rx_pair_off", "rx3_pair_off"];
            want.extend_from_slice(ntsc_core::patch::SDR_BAND_KEYS);
            assert_eq!(keys, want, "size {size}");
            let ys: Vec<f32> = knobs.iter().map(|k| k.1.min.y).collect();
            let mut rows_y = ys.clone();
            rows_y.dedup();
            assert_eq!(rows_y.len(), rows, "size {size}: rows");
            assert_eq!(ys.iter().filter(|&&y| y == ys[0]).count(), per_row, "size {size}: knobs in the first row");
            for (k, (key, r)) in knobs.iter().enumerate() {
                assert!(lay.rect.contains_rect(*r), "{key} outside the face");
                for (key2, r2) in knobs.iter().skip(k + 1) {
                    assert!(!r.shrink(1.0).intersects(r2.shrink(1.0)), "{key} overlaps {key2}");
                }
            }
            for k in ntsc_core::patch::SDR_BAND_KEYS {
                let c = face_label("sdr", k).unwrap_or_else(|| panic!("{k} without a caption"));
                assert!(c.chars().count() <= 11, "{k}: {c}");
            }
        }
        assert_eq!(face_value("sdr", "dc_db", -140.0).as_deref(), Some("off"));
        assert_eq!(face_value("sdr", "spurs", 0.0).as_deref(), Some("none"));
        assert_eq!(face_value("sdr", "adc_bits", 12.0).as_deref(), Some("12 bit"));
        assert_eq!(face_value("sdr", "noise", -55.0), None);
    }

    /// (v0.8.134) Every module draws on the canvas and in the inspector without a panic, in the
    /// three systems (v0.8.133's canvas asked every module for the vision mixer's `mode`: every
    /// patch crashed at startup, and no test drew a module).
    #[test]
    fn every_module_draws() {
        for sys in [System::NtscM, System::PalBG, System::SecamL] {
            let std = Standard::new(sys);
            let mut patch = Patch::default();
            let mut ids = Vec::new();
            for (i, (kind, _, _)) in modules::list().into_iter().enumerate() {
                if let Some(id) = patch.add(kind, [(i % 8) as f32 * 1200.0, (i / 8) as f32 * 1200.0], &std) {
                    ids.push((id, kind));
                }
            }
            assert!(ids.len() > 40, "{} modules", ids.len());
            let mut pb = PatchUi::new(&std);
            pb.scene = Rect::from_min_max(Pos2::new(-200.0, -200.0), Pos2::new(10000.0, 20000.0));
            let ctx = egui::Context::default();
            let input = || egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(3000.0, 2000.0))), ..Default::default() };
            for _ in 0..2 {
                ctx.run_ui(input(), |ui| {
                    egui::CentralPanel::default().show(ui, |ui| pb.canvas(ui, &mut patch));
                })
                .drop_without_applying_deltas();
            }
            for &(id, kind) in &ids {
                pb.sel = Some(id);
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    ctx.run_ui(input(), |ui| {
                        egui::CentralPanel::default().show(ui, |ui| pb.inspector(ui, &mut patch));
                    })
                    .drop_without_applying_deltas();
                }));
                assert!(r.is_ok(), "{sys:?}: the inspector of {kind} panicked");
            }
        }
    }
}

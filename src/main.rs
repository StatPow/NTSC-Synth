#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(clippy::needless_range_loop, clippy::type_complexity)]

mod crtx_ui;
mod screen;
mod patch_ui;
mod ui_kit;
mod logo;
mod topbar;
/// (v0.8.153) the settings lists' look: the inspector, the receiver's settings, the right column's tabs
mod settings_ui;
mod help;
mod present;

/// mimalloc keeps freed blocks for reuse: the per-frame buffers (several
/// MB each) then don't go back to the OS and come back as fresh zeroed
/// pages every frame (page faults; with the system heap on Windows every
/// large block is a VirtualAlloc / VirtualFree).
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use ntsc_core::pipeline::{self, Controls, Shared};
use ntsc_core::patch::modules::io::TV_OWN;
use ntsc_core::preset;
use ntsc_core::stage::{ParamKind, ParamSet};
use ntsc_core::standard::{Scan, Standard, System};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Display aspect of the full 720-sample Rec.601 line (704 px = 4:3).
const ASPECT: f32 = 720.0 / 704.0 * 4.0 / 3.0;

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Receiver,
    Display,
    Audio,
    Status,
    /// The CRT Simulator's settings while CRTX is open.
    Crtx,
}

/// Hiccup recorder, UI side (see `ntsc_core::hiccup`).
#[derive(Default)]
struct HicUi {
    /// The last update's start and end.
    prev: Option<(std::time::Instant, std::time::Instant)>,
    /// Live worst cases for the Status tab (refreshed 4×/s) and when.
    live: Option<(std::time::Instant, ntsc_core::hiccup::Live)>,
    /// A GPU-latency probe is in flight (one at a time).
    gpu_pending: Arc<std::sync::atomic::AtomicBool>,
    /// The GPU adapter was written to the log header; the refresh written.
    adapter: bool,
    refresh_logged: f64,
}

/// (v0.8.161) The inspector panel's height at start (points): the owner's screenshot.
const INSP_H: f32 = 320.0;

struct App {
    shared: Arc<Shared>,
    hic: HicUi,
    sim: Option<std::thread::JoinHandle<()>>,
    screen: screen::Screen,
    disp_p: ParamSet,
    presenter: present::Presenter,
    bob_buf: Vec<u8>,
    /// Slow motion: the field being drawn by the beam.
    scan: present::SlowScan,
    /// Slow motion: time of the last UI frame (None at normal speed).
    slow_t: Option<std::time::Instant>,
    ctl: Controls,
    show_ui: bool,
    fullscreen: bool,
    /// How recordings are encoded.
    rec_set: ntsc_core::record::RecSettings,
    /// The record file dialog is open (on its own thread).
    rec_dialog: Arc<std::sync::atomic::AtomicBool>,
    /// Recording size readout: (last poll, bytes).
    rec_size: Option<(std::time::Instant, u64)>,
    tab: Tab,
    msg: Option<String>,
    /// Timeline scrub position (s) per Source node while dragging a seek bar.
    scrub: std::collections::HashMap<u32, f64>,
    /// When a seek was sent (the bar holds the target until the source
    /// reports the new position).
    seek_sent: std::collections::HashMap<u32, std::time::Instant>,
    pb: patch_ui::PatchUi,
    /// Video shown in its own window.
    detached: bool,
    /// Every TV after the first: its window, by node id.
    tv_wins: std::collections::HashMap<u32, TvWin>,
    /// All the TVs (the main one too) in one window, side by side.
    tv_grid: bool,
    /// The grid window: whose receiver settings show (0 = the main TV's),
    /// and whether they show.
    grid_sel: u32,
    grid_settings: bool,
    /// Receiver randomiser: how far the random settings stray from the
    /// defaults (0 = sliders stay put, 1 = anywhere in their range).
    rx_damage: f32,
    /// Its random generator (seeded from the clock at start-up).
    rx_rng: ntsc_core::dsp::Rng,
    /// CRTX: the CRT Simulator's tube as the main TV's display.
    crtx: crtx_ui::CrtxUi,
    /// (v0.8.126) The main window was out of sight (minimized), or every window was (no UI
    /// pass ran): its presenters start their cadence afresh when seen again — the fields not
    /// taken meanwhile were seen by nobody, so are not counted lost.
    unseen_main: bool,
    unseen_all: bool,
    /// (v0.8.126) The preset dialogs (on a thread of their own): the answer, and one open.
    dialog: Arc<std::sync::Mutex<Option<DialogDone>>>,
    dialog_open: Arc<std::sync::atomic::AtomicBool>,
    /// (v0.8.148) The top bar's logo with its lettering.
    lockup: logo::Lockup,
    external: ntsc_core::external_io::ExternalVideo,
}

/// (v0.8.126) What a preset dialog on its own thread answered.
enum DialogDone {
    /// A preset to load.
    Load(std::path::PathBuf),
    /// A preset written (or why not).
    Saved(String),
}

/// A TV in its own window: its screen and presentation, and whether its
/// receiver settings show under the picture.
struct TvWin {
    screen: screen::Screen,
    presenter: present::Presenter,
    bob_buf: Vec<u8>,
    settings: bool,
    /// Closing the window only hides it (the inspector's Show window opens
    /// it again).
    open: bool,
}

impl TvWin {
    /// `refresh`: the main screen's measured refresh (the same monitor, as
    /// a rule; the window measures its own from there).
    fn new(refresh: f64) -> Self {
        let mut presenter = present::Presenter::with_refresh(refresh);
        // (its queue is fed at the main screen's pace: follow it)
        presenter.follow = true;
        TvWin { screen: screen::Screen::new(), presenter, bob_buf: Vec::new(), settings: true, open: true }
    }
}

/// The places' counts: lost, repeated.
fn lost_table(ui: &mut egui::Ui) {
    let c = ntsc_core::lost::counts();
    egui::Grid::new(ui.next_auto_id()).striped(true).show(ui, |ui| {
        ui.strong("Where");
        ui.strong("Lost");
        ui.strong("Repeated");
        ui.end_row();
        for (i, (l, r)) in c.iter().enumerate() {
            ui.label(ntsc_core::lost::NAMES[i]);
            ui.colored_label(if *l > 0 { Color32::from_rgb(255, 90, 80) } else { ui.visuals().text_color() }, l.to_string());
            ui.colored_label(if *r > 0 { Color32::from_rgb(240, 200, 80) } else { ui.visuals().text_color() }, r.to_string());
            ui.end_row();
        }
    });
}

/// Put what a presenter shows on its screen: a whole picture (bobbed with
/// `bob`), or the beam's changed rows (bob applied by the presenter).
fn show_on(ctx: &egui::Context, screen: &mut screen::Screen, s: present::Shown, bob: bool, bob_buf: &mut Vec<u8>) {
    match s {
        present::Shown::Field(f) => {
            if bob {
                present::bob(&f, bob_buf);
                screen.upload(ctx, bob_buf, f.width, f.height);
            } else {
                screen.upload(ctx, &f.rgba, f.width, f.height);
            }
        }
        present::Shown::Rows { rgba, w, h, runs } => screen.upload_rows(ctx, rgba, w, h, runs),
    }
}

/// Reset a TV's receiver settings (its picture / Composite out switches kept).
fn reset_rx(ps: &mut ParamSet) {
    for p in ps.0.iter_mut().filter(|p| !TV_OWN.contains(&p.key)) {
        p.value = p.default;
    }
}

/// Random receiver settings. Toggles and choice lists are drawn uniformly
/// (any value, whatever the damage); a slider moves from its default by a
/// Gaussian step of 0.35·damage of its travel (in the slider's own scale,
/// log for log sliders) and, with probability damage², jumps anywhere in
/// its range — so low damage gives a slightly mis-set set, high damage a
/// wildly mis-adjusted one. Not touched: the input selector (which jack is
/// watched is the patch's wiring, not the set's condition) and the TV's
/// own picture / Composite out switches (`TV_OWN`).
fn random_rx(ps: &mut ParamSet, damage: f32, rng: &mut ntsc_core::dsp::Rng) {
    let d = damage.clamp(0.0, 1.0);
    for p in ps.0.iter_mut().filter(|p| !TV_OWN.contains(&p.key) && p.key != "input") {
        // a slider position u in 0..1 from the default, the value back from u
        let mut slide = |lo: f32, hi: f32, log: bool, def: f32| -> f32 {
            let log = log && lo > 0.0;
            let (a, b, x) = if log { (lo.ln(), hi.ln(), def.max(lo).ln()) } else { (lo, hi, def) };
            if b <= a {
                return def;
            }
            let u0 = ((x - a) / (b - a)).clamp(0.0, 1.0);
            let u = if rng.uniform() < d * d { rng.uniform() } else { (u0 + rng.gauss() * 0.35 * d).clamp(0.0, 1.0) };
            let v = a + u * (b - a);
            if log { v.exp() } else { v }
        };
        p.value = match p.kind {
            ParamKind::Float { min, max, log, .. } => slide(min, max, log, p.default),
            ParamKind::Int { min, max } => slide(min as f32, max as f32, false, p.default).round().clamp(min as f32, max as f32),
            ParamKind::Bool => (rng.uniform() < 0.5) as u8 as f32,
            ParamKind::Choice(c) => ((rng.uniform() * c.len() as f32) as usize).min(c.len().saturating_sub(1)) as f32,
        };
    }
    // Slider pairs a real set's designer orders (one part's value against
    // the other's): drawn independently they cross (e.g. ABL attack slower
    // than its release in 12 % of draws at damage 1), so a crossed pair is
    // swapped — both values stay random, only their order is the set's.
    for (lo, hi) in RX_ORDERED {
        let (Some(a), Some(b)) = (ps.0.iter().position(|p| p.key == lo), ps.0.iter().position(|p| p.key == hi)) else { continue };
        let (va, vb) = (ps.0[a].value, ps.0[b].value);
        if va > vb {
            ps.0[a].value = ps.0[a].clamp_value(vb);
            ps.0[b].value = ps.0[b].clamp_value(va);
        }
    }
}

/// (lower, higher) receiver settings a real set keeps in order: the slow
/// φ1 loop's static gain below the normal and the fast one's (TDA2579: slow
/// 2, normal 5, fast 3 kHz/µs), ABL attack shorter than its release, the
/// ACC peak detector's attack shorter than the ACC time constant, the
/// noise-slowed input clamp no faster than the normal one. (Not the V hold:
/// a hold knob set fast enough to roll the picture is a mis-set set.)
const RX_ORDERED: [(&str, &str); 5] = [
    ("afc_sens_slow", "afc_sens_fast"),
    ("afc_sens_slow", "afc_sens"),
    ("abl_attack", "abl_release"),
    ("acc_attack", "acc_tau"),
    ("clamp_tau", "clamp_tau_max"),
];

/// The randomiser's controls (a TV window's, the grid's): a button and the damage under it
/// ((v0.8.153) in the settings lists' look). Returns true when the button was pressed.
fn random_rx_ui(ui: &mut egui::Ui, damage: &mut f32) -> bool {
    settings_ui::random_row(ui, damage)
}

/// Generic parameter editor; returns true if anything changed.
fn param_ui(ui: &mut egui::Ui, ps: &mut ParamSet, salt: &str) -> bool {
    param_rows(ui, &mut ps.0, salt)
}

/// A receiver's settings in columns side by side (a TV window's, the grid's: as many of about
/// `col_w` points as the width allows), split at group starts into runs of about equal length;
/// (v0.8.153) in the settings lists' look, the receiver's accent.
fn param_ui_cols(ui: &mut egui::Ui, ps: &mut ParamSet, salt: &str, col_w: f32) -> bool {
    settings_ui::rows_cols(ui, &mut ps.0, salt, col_w, settings_ui::RX_ACCENT)
}

/// Tiles for `n` pictures in `r`, row by row: (tile, picture). The column
/// count is the one giving the largest picture (aspect `ASPECT`); each tile
/// keeps a caption strip of `cap` points above its picture, `gap` points
/// between tiles; the last row is centred, the whole grid too. Edges on
/// whole pixels (`ppp` pixels per point).
fn grid_tiles(r: Rect, n: usize, cap: f32, gap: f32, ppp: f32) -> Vec<(Rect, Rect)> {
    if n == 0 || r.width() <= 0.0 || r.height() <= 0.0 {
        return Vec::new();
    }
    let fit = |cols: usize| {
        let rows = n.div_ceil(cols);
        let tw = (r.width() - gap * (cols - 1) as f32) / cols as f32;
        let th = (r.height() - gap * (rows - 1) as f32) / rows as f32 - cap;
        let pw = tw.min(th * ASPECT).max(0.0);
        (rows, pw)
    };
    let cols = (1..=n).max_by(|&a, &b| fit(a).1.total_cmp(&fit(b).1)).unwrap_or(1);
    let (rows, pw) = fit(cols);
    let ph = pw / ASPECT;
    let (tw, th) = (pw, ph + cap);
    let px = |v: f32| (v * ppp).round() / ppp;
    let y0 = r.top() + (r.height() - (rows as f32 * th + (rows - 1) as f32 * gap)) * 0.5;
    let mut out = Vec::with_capacity(n);
    for row in 0..rows {
        let in_row = (n - row * cols).min(cols);
        let x0 = r.left() + (r.width() - (in_row as f32 * tw + (in_row - 1) as f32 * gap)) * 0.5;
        for c in 0..in_row {
            let (x, y) = (x0 + c as f32 * (tw + gap), y0 + row as f32 * (th + gap));
            let tile = Rect::from_min_max(Pos2::new(px(x), px(y)), Pos2::new(px(x + tw), px(y + th)));
            let pic = Rect::from_min_max(Pos2::new(tile.left(), px(y + cap)), tile.max);
            out.push((tile, pic));
        }
    }
    out
}

#[cfg(test)]
mod grid_tests {
    use super::*;

    /// Tiles never overlap, stay inside, keep the aspect; the column count
    /// follows the window's shape.
    #[test]
    fn grid_fits_the_window() {
        for &(w, h) in &[(1280.0f32, 960.0f32), (1920.0, 540.0), (500.0, 1600.0), (333.0, 251.0)] {
            let r = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(w, h));
            for n in 1..=9 {
                let t = grid_tiles(r, n, 18.0, 4.0, 1.0);
                assert_eq!(t.len(), n);
                for (i, (a, p)) in t.iter().enumerate() {
                    assert!(r.expand(0.5).contains_rect(*a), "{w}x{h} n {n}: tile {a:?} outside");
                    assert!(((p.width() / p.height()) - ASPECT).abs() < 0.03 || p.height() < 20.0, "aspect {}", p.width() / p.height());
                    for (b, _) in &t[i + 1..] {
                        let x = a.intersect(*b);
                        assert!(x.width() <= 0.0 || x.height() <= 0.0, "{w}x{h} n {n}: overlap {a:?} {b:?}");
                    }
                }
            }
        }
        // wide window, 4 TVs: one row; tall: one column
        let wide = grid_tiles(Rect::from_min_size(Pos2::ZERO, Vec2::new(4000.0, 500.0)), 4, 0.0, 0.0, 1.0);
        assert!(wide.iter().all(|t| (t.0.top() - wide[0].0.top()).abs() < 1.0));
        let tall = grid_tiles(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 3000.0)), 4, 0.0, 0.0, 1.0);
        assert!(tall.iter().all(|t| (t.0.left() - tall[0].0.left()).abs() < 1.0));
    }
}

/// The editor rows of some parameters (group headings where a group starts). (v0.8.146, the
/// patch bay's look) A row per setting: a number its name, a track and its value in a field
/// (`ui_kit::Slider`), an on / off a field with its name and a switch, a choice its name and a
/// drop-down where the tracks start (`ui_kit::named_row`); a group's name in small capitals with
/// a hairline.
fn param_rows(ui: &mut egui::Ui, ps: &mut [ntsc_core::stage::Param], salt: &str) -> bool {
    let mut changed = false;
    let mut group = "";
    // ((v0.8.146) every row as wide as the sliders': name, then the control)
    let w = ui_kit::list_width(ui);
    for p in ps.iter_mut() {
        if p.group != group {
            group = p.group;
            if !group.is_empty() {
                ui_kit::group_heading(ui, group);
            }
        }
        let resp = match &p.kind {
            ParamKind::Float { min, max, log, unit } => ui.add(ui_kit::Slider::new(&mut p.value, *min..=*max).logarithmic(*log).suffix(format!(" {unit}")).text(p.label)),
            ParamKind::Int { min, max } => {
                let mut v = p.value.round() as i32;
                let r = ui.add(ui_kit::Slider::new(&mut v, *min..=*max).text(p.label));
                p.value = v as f32;
                r
            }
            ParamKind::Bool => {
                let mut b = p.value >= 0.5;
                let r = ui_kit::switch_row(ui, &mut b, p.label, w);
                p.value = if b { 1.0 } else { 0.0 };
                r
            }
            ParamKind::Choice(opts) => {
                let mut idx = p.value.round().max(0.0) as usize;
                let r = ui_kit::named_row(ui, w, p.label, |ui, fw| {
                    egui::ComboBox::from_id_salt((salt, p.key))
                        .icon(ui_kit::chevron)
                        .width(fw)
                        .truncate()
                        .selected_text(opts.get(idx).copied().unwrap_or("?"))
                        .show_ui(ui, |ui| {
                            for (i, o) in opts.iter().enumerate() {
                                ui.selectable_value(&mut idx, i, *o);
                            }
                        })
                        .response
                });
                p.value = idx as f32;
                r
            }
        };
        let resp = match (salt == "display").then(|| screen::display_hover(p.key)).flatten() {
            Some(h) => resp.on_hover_text(h),
            None => resp,
        };
        if resp.double_clicked() {
            p.value = p.default;
        }
        changed |= resp.changed();
    }
    changed
}

fn scan_of(s: System) -> Scan {
    Standard::new(s).scan
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // installed fonts for the text modules: scanned in the background
        ntsc_core::fonts::preload();
        // ((v0.8.145) the patch bay's font, before the first frame)
        patch_ui::init_fonts(&cc.egui_ctx);
        // ((v0.8.146) the program's panels in the patch bay's look)
        ui_kit::style(&cc.egui_ctx);
        // can the GPU encoder record? (found out once, in the background)
        ntsc_core::record::probe_nvenc();
        let shared = Shared::new();
        let external = ntsc_core::external_io::ExternalVideo::new(cc.wgpu_render_state.as_ref(), shared.external.clone());
        let ctx = cc.egui_ctx.clone();
        let sim = pipeline::spawn(shared.clone(), Box::new(move || ctx.request_repaint()));
        let ctl = shared.controls.lock().unwrap().clone();
        let std = Standard::new(ctl.system);
        let mut app = App {
            shared,
            hic: HicUi::default(),
            sim: Some(sim),
            screen: screen::Screen::new(),
            disp_p: screen::display_params(),
            // ((v0.8.126) the main screen counts its lost and repeated fields: `lost`)
            presenter: present::Presenter::new(),
            bob_buf: Vec::new(),
            scan: present::SlowScan::new(),
            slow_t: None,
            ctl,
            show_ui: true,
            fullscreen: false,
            rec_set: Default::default(),
            rec_dialog: Default::default(),
            rec_size: None,
            tab: Tab::Receiver,
            msg: None,
            scrub: Default::default(),
            seek_sent: Default::default(),
            pb: patch_ui::PatchUi::new(&std),
            detached: false,
            tv_wins: Default::default(),
            tv_grid: false,
            grid_sel: 0,
            grid_settings: true,
            rx_damage: 0.3,
            rx_rng: ntsc_core::dsp::Rng(
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1) | 1,
            ),
            crtx: crtx_ui::CrtxUi::new(cc.wgpu_render_state.as_ref()),
            unseen_main: false,
            unseen_all: false,
            dialog: Default::default(),
            dialog_open: Default::default(),
            lockup: Default::default(),
            external,
        };
        // a preset given on the command line (e.g. a .json dropped on the exe)
        if let Some(path) = std::env::args().skip(1).find(|a| a.to_ascii_lowercase().ends_with(".json")) {
            app.load_preset_file(std::path::Path::new(&path));
        }
        app
    }

    /// (v0.8.126) The preset dialogs run on a thread of their own, as the recorder's: the window
    /// goes on while one is open (a dialog on the UI thread stopped it — no field shown, the
    /// programme's fields dropped). Saving writes the patch as it was when *Save preset* was
    /// pressed.
    fn save_preset(&mut self) {
        if self.dialog_open.swap(true, Ordering::Relaxed) {
            return;
        }
        let json = preset::to_json(&self.ctl, &self.disp_p);
        let (slot, open) = (self.dialog.clone(), self.dialog_open.clone());
        std::thread::spawn(move || {
            if let Some(p) = rfd::FileDialog::new().add_filter("Preset", &["json"]).set_file_name("preset.json").save_file() {
                let m = match std::fs::write(&p, json) {
                    Ok(_) => format!("Saved {}", p.display()),
                    Err(e) => e.to_string(),
                };
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(DialogDone::Saved(m));
            }
            open.store(false, Ordering::Relaxed);
        });
    }

    fn load_preset(&mut self) {
        if self.dialog_open.swap(true, Ordering::Relaxed) {
            return;
        }
        let (slot, open) = (self.dialog.clone(), self.dialog_open.clone());
        std::thread::spawn(move || {
            if let Some(p) = rfd::FileDialog::new().add_filter("Preset", &["json"]).pick_file() {
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(DialogDone::Load(p));
            }
            open.store(false, Ordering::Relaxed);
        });
    }

    /// (v0.8.126) A preset dialog's answer (every frame); a module's file dialog's into its node.
    fn take_dialogs(&mut self) {
        let got = self.dialog.lock().unwrap_or_else(|e| e.into_inner()).take();
        match got {
            Some(DialogDone::Load(p)) => self.load_preset_file(&p),
            Some(DialogDone::Saved(m)) => self.msg = Some(m),
            None => {}
        }
        self.pb.apply_picks(&mut self.ctl.patch);
    }

    fn load_preset_file(&mut self, p: &std::path::Path) {
        let r = std::fs::read_to_string(p)
            .map_err(|e| e.to_string())
            .and_then(|t| preset::apply_json(&mut self.ctl, &mut self.disp_p, &t));
        if r.is_ok() {
            // node ids start again: the patch bay's per-node state goes
            self.pb.patch_replaced();
        }
        self.msg = Some(match r {
            Ok(w) if w.is_empty() => format!("Loaded {}", p.display()),
            // loaded, but part of it not understood (e.g. an unknown system)
            Ok(w) => format!("Loaded {} — {}", p.display(), w.join("; ")),
            Err(e) => e,
        });
        self.pb.sel = None;
    }

    /// Recording, speakers, captions, live video outputs.
    fn audio_tab(&mut self, ui: &mut egui::Ui) {
        let c = &mut self.ctl;
        // ((v0.8.146) settings rows: switch, slider, drop-downs in place of radio buttons — a
        // line of radio buttons wider than the column widened it)
        let w = crate::ui_kit::list_width(ui);
        crate::ui_kit::switch_row(ui, &mut c.audio_out, "Play audio on speakers", w);
        ui.add_enabled(c.audio_out, crate::ui_kit::Slider::new(&mut c.volume, 0.0..=1.5).text("Volume"));
        crate::ui_kit::choice_row(ui, w, "audio_src", "Speakers and recording hear", &mut c.audio_src, &[(0, "Programme audio (clean)".into()), (1, "TV sound (as received)".into())]);
        if c.audio_out {
            let o = self.shared.output.lock().unwrap();
            let s = &o.stats;
            ui.weak(format!(
                "Speaker buffer {:.0} ms (target {:.0} ms) · drop-outs {} — each drop-out deepens the buffer by 60 ms (up to 600), easing back over ~10 min",
                s.audio_ms, s.audio_target_ms, s.audio_dropouts
            ));
        }
        ui.weak("When the TV's Audio L / R inputs are patched, the speakers and the recording play them instead (an Audio source, or composite video to hear it; one alone plays on both sides).");
        let c = &mut self.ctl;
        ui.weak(if c.audio_src == 0 {
            "Programme audio = the first Source module with \"Programme audio\" on, untouched."
        } else {
            "TV sound = the audio arriving with the TV's input. Through an RF link it is the demodulated sound carrier: noise, multipath, mistuning, over-modulation and the vision carrier's phase (intercarrier buzz from the picture) are in it. A baseband connection carries the audio as on a separate cable."
        });
        crate::ui_kit::group_heading(ui, "Record output");
        let (rec, rec_error) = {
            let o = self.shared.output.lock().unwrap();
            (o.recording.clone(), o.rec_error.clone())
        };
        {
            use ntsc_core::record::{Encoder, REC_PRESETS, REC_SIZES};
            let busy = rec.is_some();
            let s = &mut self.rec_set;
            ui.add_enabled_ui(!busy, |ui| {
                use crate::ui_kit::choice_row;
                choice_row(ui, w, "rec_enc", "Encoder", &mut s.enc, &[(Encoder::Nvenc, "GPU (NVENC)".into()), (Encoder::X264, "CPU (x264 / x265)".into())]);
                if ntsc_core::record::nvenc_available() == Some(false) {
                    ui.weak("NVENC is not available here: the CPU encoder is used.");
                }
                choice_row(ui, w, "rec_codec", "Codec", &mut s.hevc, &[(false, "H.264 (plays everywhere)".into()), (true, "H.265 / HEVC (smaller at the same quality)".into())]);
                choice_row(ui, w, "rec_rate", "Rate", &mut s.by_quality, &[(true, "Constant quality".into()), (false, "Bitrate".into())]);
                if s.by_quality {
                    ui.add(crate::ui_kit::Slider::new(&mut s.quality, 0..=51).text("CRF / CQ (lower = better, bigger)"));
                } else {
                    ui.add(crate::ui_kit::Slider::new(&mut s.kbps, 1_000..=150_000).logarithmic(true).text("Video bitrate (kb/s)"));
                }
                let presets: Vec<(usize, String)> = REC_PRESETS.iter().enumerate().map(|(k, p)| (k, p.0.to_string())).collect();
                choice_row(ui, w, "rec_speed", "Speed", &mut s.preset, &presets);
                let sizes: Vec<(usize, String)> = REC_SIZES.iter().enumerate().map(|(k, (sw, sh))| (k, format!("{sw}×{sh}"))).collect();
                choice_row(ui, w, "rec_size", "Size", &mut s.size, &sizes);
                crate::ui_kit::switch_row(ui, &mut s.chroma444, "4:4:4 colour (sharper colour edges; fewer players)", w);
                let rates: Vec<(u32, String)> = [128u32, 192, 256, 320].iter().map(|&k| (k, format!("{k} kb/s"))).collect();
                choice_row(ui, w, "rec_audio", "Audio", &mut s.audio_kbps, &rates);
                if ui.small_button("Defaults").clicked() {
                    *s = Default::default();
                }
            });
        }
        if let Some(e) = &rec_error {
            ui.colored_label(Color32::from_rgb(255, 120, 100), e);
        }
        match rec {
            None => {
                if ui.button("⏺ Record…").clicked() && !self.rec_dialog.load(Ordering::Relaxed) {
                    // the file name asked on a thread of its own: the window
                    // keeps drawing (and the simulation running smoothly)
                    // while the dialog is open; recording starts on Save
                    let (shared, set, open) = (self.shared.clone(), self.rec_set.clone(), self.rec_dialog.clone());
                    open.store(true, Ordering::Relaxed);
                    std::thread::spawn(move || {
                        if let Some(p) = rfd::FileDialog::new().add_filter("MP4 video", &["mp4"]).set_file_name("ntsc_synth.mp4").save_file() {
                            *shared.record.lock().unwrap() = Some(ntsc_core::pipeline::RecordCmd::Start(p, set));
                        }
                        open.store(false, Ordering::Relaxed);
                    });
                }
                ui.weak("MP4 (H.264 or H.265 + AAC), square pixels, full field rate (59.94/50 fps). For high-quality exports: lower CRF (14–18) or a high bitrate (30 000+ kb/s), Best speed, a bigger size.");
            }
            Some((secs, dropped, path)) => {
                ui.horizontal(|ui| {
                    if ui.button("⏹ Stop").clicked() {
                        *self.shared.record.lock().unwrap() = Some(ntsc_core::pipeline::RecordCmd::Stop);
                    }
                    ui.colored_label(Color32::from_rgb(255, 80, 80), format!("REC {:02}:{:05.2}", (secs / 60.0) as u32, secs % 60.0));
                    ui.label(format!("dropped {dropped}"));
                    // live size: the video being written + the AAC track the
                    // final mux adds (at the chosen audio rate); polled twice a second
                    let stale = self.rec_size.as_ref().is_none_or(|(t, _)| t.elapsed().as_secs_f32() > 0.5);
                    if stale {
                        let tmp = std::path::Path::new(&path).with_extension("video.tmp.mp4");
                        let v = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
                        self.rec_size = Some((std::time::Instant::now(), v + (secs * self.rec_set.audio_kbps as f64 * 1000.0 / 8.0) as u64));
                    }
                    let bytes = self.rec_size.as_ref().map(|r| r.1).unwrap_or(0) as f64;
                    let txt = if bytes >= 1e9 { format!("≈ {:.2} GB", bytes / 1e9) } else { format!("≈ {:.1} MB", bytes / 1e6) };
                    ui.label(egui::RichText::new(txt).strong()).on_hover_text("Size of the MP4 so far (video written + audio track added at the end)");
                });
                ui.weak(path);
            }
        }
        // (the main TV's picture to other programs: the Live outputs, in this tab's look)
        crate::ui_kit::group_heading(ui, "Live outputs");
        self.live_outputs(ui, w);
    }

    /// The Live outputs (`external_io::ExternalVideo`), as this tab's other settings: each
    /// output's switch, then the name it sends under in a field (set while the output is off: a
    /// sender keeps its name while it sends).
    fn live_outputs(&mut self, ui: &mut egui::Ui, w: f32) {
        use crate::ui_kit::{named_row, switch_row};
        let name_row = |ui: &mut egui::Ui, label: &str, name: &mut String, on: bool| {
            named_row(ui, w, label, |ui, _| {
                ui.add_enabled(!on, egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
            });
        };
        let s = &mut self.external.settings;
        switch_row(ui, &mut s.ndi, "NDI output", w);
        name_row(ui, "NDI name", &mut s.ndi_name, s.ndi);
        #[cfg(target_os = "macos")]
        {
            switch_row(ui, &mut s.syphon, "Syphon output", w);
            name_row(ui, "Syphon name", &mut s.syphon_name, s.syphon);
        }
        #[cfg(target_os = "windows")]
        {
            switch_row(ui, &mut s.spout, "Spout output", w);
            name_row(ui, "Spout name", &mut s.spout_name, s.spout);
        }
        #[cfg(target_os = "linux")]
        {
            switch_row(ui, &mut s.v4l2, "V4L2 loopback output", w);
            name_row(ui, "V4L2 device", &mut s.v4l2_path, s.v4l2);
        }
        ui.weak("Video only: the main TV's picture. NDI needs the NDI 6 runtime.");
        for e in self.external.errors() {
            ui.colored_label(Color32::from_rgb(255, 120, 100), e);
        }
        self.external.apply();
    }

    /// Seek bars for every Source module playing a file: click or drag to
    /// jump (the jump happens on release; the label shows the target).
    fn transport_ui(&mut self, ui: &mut egui::Ui) {
        let sources = self.shared.output.lock().unwrap().stats.sources.clone();
        let fmt = |t: f64| {
            let t = t.max(0.0);
            let h = (t / 3600.0) as u64;
            let m = ((t / 60.0) as u64) % 60;
            let sec = t % 60.0;
            if h > 0 { format!("{h}:{m:02}:{sec:04.1}") } else { format!("{m:02}:{sec:04.1}") }
        };
        let mut any = false;
        for s in &sources {
            let Some((t, dur)) = s.pos else { continue };
            any = true;
            let id = s.node;
            if let (Some(sent), Some(target)) = (self.seek_sent.get(&id).copied(), self.scrub.get(&id).copied()) {
                if (t - target).abs() < 0.5 || sent.elapsed().as_secs_f32() > 1.5 {
                    self.seek_sent.remove(&id);
                    self.scrub.remove(&id);
                }
            }
            let title = self.ctl.patch.node(id).map(|n| if n.title.is_empty() { format!("Source {id}") } else { n.title.clone() }).unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&title).strong()).on_hover_text(&s.name);
                // a folder's list: previous / next, where it is, the file
                if let Some((k, n, name)) = &s.playlist {
                    if ui.small_button("⏮").on_hover_text("Previous file in the folder").clicked() {
                        self.shared.steps.lock().unwrap().push((id, -1));
                    }
                    if ui.small_button("⏭").on_hover_text("Next file in the folder").clicked() {
                        self.shared.steps.lock().unwrap().push((id, 1));
                    }
                    ui.monospace(format!("{k}/{n}"));
                    ui.label(name).on_hover_text(&s.name);
                }
                if let Some(a) = &s.autocrop {
                    ui.weak(a);
                }
                if s.still {
                    // (a held picture: nothing to seek)
                    ui.weak("still image");
                    return;
                }
                let shown = self.scrub.get(&id).copied().unwrap_or(t);
                let dur_s = dur.map(fmt).unwrap_or_else(|| "?".into());
                ui.monospace(format!("{} / {}", fmt(shown), dur_s));
                let w = ui.available_width().max(50.0);
                let (area, resp) = ui.allocate_exact_size(Vec2::new(w, 18.0), Sense::click_and_drag());
                // ((v0.8.146) a slider's track in the program's look: a 4-point rail, the played
                // part light, a white thumb (the rail inset so the thumb stays in the bar))
                let rect = area.shrink2(Vec2::new(7.0, 0.0));
                let p = ui.painter();
                let track = Rect::from_min_max(Pos2::new(rect.left(), rect.center().y - 2.0), Pos2::new(rect.right(), rect.center().y + 2.0));
                p.rect_filled(track, 2.0, patch_ui::theme::TRACK);
                if let Some(d) = dur.filter(|d| *d > 0.0) {
                    let frac = (shown / d).clamp(0.0, 1.0) as f32;
                    let x = rect.left() + frac * rect.width();
                    p.rect_filled(Rect::from_min_max(track.min, Pos2::new(x, track.max.y)), 2.0, ui_kit::PILL);
                    p.circle_filled(Pos2::new(x, rect.center().y), if resp.hovered() || resp.dragged() { 7.0 } else { 6.0 }, Color32::WHITE);
                    let at = |pos: Pos2| ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64 * d;
                    if let Some(pp) = resp.interact_pointer_pos() {
                        if resp.dragged() || resp.is_pointer_button_down_on() {
                            self.seek_sent.remove(&id);
                            self.scrub.insert(id, at(pp));
                        }
                    }
                    if resp.drag_stopped() || resp.clicked() {
                        if let Some(target) = self.scrub.get(&id).copied().or(resp.interact_pointer_pos().map(at)) {
                            self.shared.seeks.lock().unwrap().push((id, target));
                            self.scrub.insert(id, target);
                            self.seek_sent.insert(id, std::time::Instant::now());
                        }
                    }
                    if let Some(h) = resp.hover_pos() {
                        resp.on_hover_text(fmt(at(h)));
                    }
                }
            });
        }
        if !any {
            ui.weak("No video file playing — open one in a Source module (select it, then Open video / image…), or drop a file on the window.");
        }
    }

    /// The main TV's receiver settings (its node's own params: the same
    /// ones as in its inspector; every other TV has its own in its window).
    /// ((v0.8.153) the settings lists' look, the receiver's accent: pale grey)
    fn receiver_tab(&mut self, ui: &mut egui::Ui) {
        let main = self.ctl.patch.tv_ids().first().copied();
        let (reset, random) = settings_ui::receiver_head(ui, &mut self.ctl.show_cc, &mut self.rx_damage);
        if reset {
            match main.and_then(|id| self.ctl.patch.node_mut(id)) {
                Some(n) => reset_rx(&mut n.params),
                None => self.ctl.dec.reset(),
            }
        }
        if random {
            match main.and_then(|id| self.ctl.patch.node_mut(id)) {
                Some(n) => random_rx(&mut n.params, self.rx_damage, &mut self.rx_rng),
                None => random_rx(&mut self.ctl.dec, self.rx_damage, &mut self.rx_rng),
            }
        }
        match main.and_then(|id| self.ctl.patch.node_mut(id)) {
            Some(n) => {
                settings_ui::note(ui, "The main TV's settings (the first TV in the patch). Every other TV has its own, in its window.");
                ui.add_space(2.0);
                settings_ui::rows(ui, &mut n.params.0, &format!("tv{}", n.id), None, settings_ui::RX_ACCENT);
            }
            None => {
                settings_ui::note(ui, "No TV in the patch: add one (Io → TV) to see a picture.");
                ui.add_space(2.0);
                settings_ui::rows(ui, &mut self.ctl.dec.0, "dec", None, settings_ui::RX_ACCENT);
            }
        }
    }

    fn display_tab(&mut self, ui: &mut egui::Ui) {
        if ui.button("Reset display").clicked() {
            self.disp_p.reset();
        }
        param_ui(ui, &mut self.disp_p, "display");
        ui.separator();
        // the scope shows the TV's input: its standard, not the starting one
        let tv_sys = self.shared.output.lock().unwrap().standard.as_ref().map(|s| s.system);
        let c = &mut self.ctl;
        let s525 = scan_of(tv_sys.unwrap_or(c.system)) == Scan::L525;
        let lines = if s525 { 525 } else { 625 };
        crate::ui_kit::group_heading(ui, "Scope (TV input)");
        ui.add(crate::ui_kit::Slider::new(&mut c.scope_line, 1..=lines).text("First line"));
        ui.add(crate::ui_kit::Slider::new(&mut c.scope_lines, 1..=32).text("Lines shown"));
        ui.horizontal(|ui| {
            if ui.button("Active line").clicked() {
                c.scope_line = 40;
                c.scope_lines = 1;
            }
            if ui.button("V-sync F1").clicked() {
                c.scope_line = if s525 { 522 } else { 620 };
                c.scope_lines = 16;
            }
            if ui.button("V-sync F2").clicked() {
                c.scope_line = if s525 { 260 } else { 308 };
                c.scope_lines = 16;
            }
            if ui.button("VBI data").clicked() {
                c.scope_line = if s525 { 10 } else { 6 };
                c.scope_lines = 14;
            }
        });
    }

    /// Per-module debug load for the patch bay: each node's share of the
    /// frame's processing (patch + receiver; the receiver counts for the TV).
    fn update_perf(&mut self) {
        let o = self.shared.output.lock().unwrap();
        let s = &o.stats;
        let cables: f32 = s.cable_ms.iter().map(|c| c.1).sum();
        let total = s.node_ms.iter().map(|n| n.1).sum::<f32>() + cables + s.decode_ms;
        if total <= 0.0 {
            return;
        }
        let k = 100.0 / total;
        let mut now: std::collections::HashMap<u32, (f32, bool)> = std::collections::HashMap::new();
        for &(id, ms, lp) in &s.node_ms {
            now.insert(id, (ms * k, lp));
        }
        if let Some(&tv) = self.ctl.patch.tv_ids().first() {
            now.entry(tv).or_insert((0.0, false)).0 += s.decode_ms * k;
        }
        // (the TVs in their own windows decode alongside the main one, inside
        // its decode time: their share is shown on them)
        for &(id, ms) in &s.screen_ms {
            now.entry(id).or_insert((0.0, false)).0 += ms * k;
        }
        // smoothed (≈ 0.3 s) so the numbers are readable
        let smooth = |old: Option<f32>, new: f32| old.map_or(new, |o| o + 0.1 * (new - o));
        let prev = std::mem::take(&mut self.pb.perf);
        for (id, (p, lp)) in now {
            self.pb.perf.insert(id, (smooth(prev.get(&id).map(|x| x.0), p), lp));
        }
        // Sources loading their file into RAM (progress on their faces)
        self.pb.src_loading = s.sources.iter().filter_map(|x| x.loading.map(|l| (x.node, l))).collect();
        // standard badges when the patch runs in more than one standard
        self.pb.node_sys.clear();
        let mut systems: Vec<System> = s.node_sys.iter().map(|x| x.1).collect();
        systems.dedup();
        systems.sort_by_key(|x| x.label());
        systems.dedup();
        if systems.len() > 1 {
            for &(id, sys) in &s.node_sys {
                self.pb.node_sys.insert(id, sys);
            }
        }
        // (v0.8.115) the faces' standard: the patch's when it runs in one (the cable plant's
        // panel drew the start-up standard's figures after a change of standard)
        let one = if systems.len() == 1 { systems[0] } else { self.ctl.system };
        if self.pb.std.system != one {
            self.pb.std = Standard::new(one);
        }
        let prevc = std::mem::take(&mut self.pb.cable_perf);
        for &(ci, ms) in &s.cable_ms {
            self.pb.cable_perf.insert(ci, smooth(prevc.get(&ci).copied(), ms * k));
        }
    }

    /// Hiccup recorder: one UI record per update — its time, the time
    /// outside it since the last one (eframe's paint, surface acquire,
    /// submit and present, vsync wait included), the update interval, the
    /// UI thread's CPU, and the display queue depths.
    fn hiccup_ui_record(&mut self, t0: std::time::Instant, cpu0: Option<u64>) {
        use ntsc_core::hiccup as h;
        if !h::on() {
            return;
        }
        let end = std::time::Instant::now();
        let (outside, interval) = self.hic.prev.map_or((0, 0), |(s, e)| (h::dur_us(t0.saturating_duration_since(e)), h::dur_us(t0 - s)));
        self.hic.prev = Some((t0, end));
        let tv = self.tv_wins.values().map(|w| w.presenter.stats.queue).max().unwrap_or(0) as u64;
        let main_q = self.presenter.stats.queue as u64;
        h::rec_at(h::at_us(t0), h::kind::UI, [h::dur_us(end - t0), outside, interval, h::cpu_delta(cpu0, h::thread_cpu_us()), main_q.min(255) + 256 * tv.min(255)]);
    }

    /// Hiccup recorder: GPU queue latency of this app's own work. At an
    /// update's start a callback is registered for "all work submitted so
    /// far is done" (the previous frame's rendering); its delay grows when
    /// the GPU is busy with another process's work. One probe in flight;
    /// a non-blocking poll delivers finished callbacks.
    fn hiccup_gpu_probe(&mut self, frame: &eframe::Frame) {
        use ntsc_core::hiccup as h;
        use std::sync::atomic::Ordering;
        let Some(rs) = frame.wgpu_render_state() else { return };
        if !self.hic.adapter {
            self.hic.adapter = true;
            let i = rs.adapter.get_info();
            h::set_info("GPU adapter", format!("{} · {:?} · driver {} {} · surface Fifo, 2 frames in flight", i.name, i.backend, i.driver, i.driver_info));
        }
        let _ = rs.device.poll(eframe::wgpu::PollType::Poll);
        if !self.hic.gpu_pending.swap(true, Ordering::Relaxed) {
            let (t, pending) = (h::now_us(), self.hic.gpu_pending.clone());
            let refresh = (1e6 / self.presenter.refresh().max(1.0)) as u64;
            if (self.presenter.refresh() - self.hic.refresh_logged).abs() > 0.01 {
                self.hic.refresh_logged = self.presenter.refresh();
                h::set_info("monitor refresh (measured)", format!("{:.3} Hz", self.presenter.refresh()));
            }
            rs.queue.on_submitted_work_done(move || {
                h::rec(h::kind::GPU, [h::now_us().saturating_sub(t), refresh, 0, 0, 0]);
                pending.store(false, Ordering::Relaxed);
            });
        }
    }

    /// Status tab: the hiccup recorder's live worst cases and its dump button.
    fn hiccup_status(hic: &HicUi, ui: &mut egui::Ui) {
        use ntsc_core::hiccup as h;
        if !h::on() {
            return;
        }
        let Some((_, l)) = hic.live else { return };
        ui.label(format!(
            "Hiccups (last 5 s): audio buffer min {} · under-runs {} (total) · worst present interval {:.1} ms ({} missed vsyncs) · worst UI GPU latency {:.1} ms · worst back-pressure wait {:.1} ms · worst preemption {:.1} ms · worst audio callback gap {:.1} ms{}",
            l.audio_min_ms.map_or("—".into(), |m| format!("{m:.0} ms")),
            l.underruns,
            l.worst_present_ms,
            l.missed_vsyncs,
            l.worst_gpu_ms,
            l.worst_backpressure_ms,
            l.worst_preempt_ms,
            l.worst_acb_gap_ms,
            if l.others_gpu_pct > 0.0 { format!(" · other processes' GPU up to {:.0} %", l.others_gpu_pct) } else { String::new() }
        ));
        ui.horizontal(|ui| {
            if ui.button("Dump hiccup log").on_hover_text("Writes the last 10 s of per-frame timings (display, receiver, patch, audio, CPU, GPU) into hiccup_log_<date>.txt in the logs folder beside the program. One is also written automatically 2 s after every audio under-run (at most one per 30 s).").clicked() {
                h::DUMP_REQ.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            if let Some(m) = h::LAST_MSG.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                ui.weak(m);
            }
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }

    fn status_ui(&mut self, ui: &mut egui::Ui) {
        // hiccup recorder's live numbers, 4×/s (read before the output lock:
        // the receiver needs it every frame)
        let now = std::time::Instant::now();
        if ntsc_core::hiccup::on() && self.hic.live.is_none_or(|(t, _)| now - t >= std::time::Duration::from_millis(250)) {
            self.hic.live = Some((now, ntsc_core::hiccup::live(ntsc_core::hiccup::global(), 5.0)));
        }
        let o = self.shared.output.lock().unwrap();
        let s = &o.stats;
        ui.label(format!("Source: {}", s.source));
        if let Some(e) = &s.error {
            ui.colored_label(Color32::from_rgb(255, 120, 100), e);
        }
        let total = s.chain_ms + s.decode_ms;
        ui.label(format!(
            "Sim {:.2} fps · fs {:.4} MHz · audio buffer {:.0} ms (target {:.0}) · drop-outs {}",
            s.fps, s.msps, s.audio_ms, s.audio_target_ms, s.audio_dropouts
        ));
        ui.label(format!("Patch {:.2} · Receiver {:.2} · Total {:.2} ms", s.chain_ms, s.decode_ms, total));
        egui::CollapsingHeader::new("Per module").default_open(false).show(ui, |ui| {
            for (id, ms) in &s.stage_ms {
                ui.weak(format!("{id}: {ms:.2} ms"));
            }
        });
        ui.label(format!(
            "V: {} · H lock {:.0}% · Burst {} · Colour {}",
            s.status.v_text(),
            s.status.h_lock_ratio * 100.0,
            s.status.burst_text(),
            s.status.colour_text()
        ));
        if let Some(n) = s.status.yc_note() {
            ui.weak(n);
        }
        if let Some(v) = s.status.vbi.summary() {
            ui.label(v);
        }
        if let Some(p) = s.status.open_pins() {
            // (no fallback to another jack, as on a real set: the pins with
            // no cable carry nothing)
            let what = match (s.status.input, s.status.input_open & 1 != 0) {
                // composite: nothing at all
                (0, _) => "no signal: a blank raster (and no lock)",
                // the sync-carrying pin open: the others still drive the
                // tube, but nothing locks the timebases — a torn, rolling
                // picture of whatever they carry (colour without its
                // luminance on component / RGB)
                // S-Video C alone: no luminance and no sync — without sync
                // no burst is keyed, so the killer (on by default) cuts the
                // only signal there is: a black screen
                (1, true) if !s.status.color_on => "C alone: no luminance and no sync, so no burst is keyed and the colour killer cuts the chroma — a black screen (killer off: the chroma alone, torn and rolling)",
                (1, true) => "C alone: no luminance and no sync — the deflection free-runs and the chroma alone shows as a torn, rolling picture",
                (_, true) => "with no Y / G there is no sync: the deflection free-runs and the other pins' signal shows as a torn, rolling picture",
                (1, false) => "Y alone: a monochrome picture",
                (_, false) => "the missing colour signals are simply absent from the picture",
            };
            ui.colored_label(
                Color32::from_rgb(255, 200, 80),
                format!("Selected input {p} at the TV — {what}. Patch the matching outputs into the TV, or select the input that is patched (Composite after an RF link or VCR)."),
            );
        }
        let col = |v: f32| if v < 70.0 { Color32::from_rgb(120, 220, 120) } else if v < 90.0 { Color32::from_rgb(240, 200, 80) } else { Color32::from_rgb(255, 90, 80) };
        ui.horizontal(|ui| {
            ui.label("CPU budget used:");
            ui.colored_label(col(s.load_avg), format!("{:.0}% avg", s.load_avg));
            ui.colored_label(col(s.load_peak), format!("{:.0}% peak (2 s)", s.load_peak));
        });
        ui.weak("100 % = frames start to be late. Peak is what matters for smoothness.");
        // performance log: ~10 s of every module's and Source's timings into
        // a text file in the logs folder beside the program
        ui.horizontal(|ui| {
            let active = self.shared.perf_active.load(std::sync::atomic::Ordering::Relaxed);
            if ui.add_enabled(!active, egui::Button::new("Write performance log (10 s)")).on_hover_text("Records 10 seconds of timings — the CPU budget, every module's time, how each Source plays (RAM or ffmpeg) and what it waits for — into perf_log_<date>.txt in the logs folder beside the program.").clicked() {
                *self.shared.perf_req.lock().unwrap() = Some(10.0);
            }
            if let Some(m) = self.shared.perf_msg.lock().unwrap().as_ref() {
                ui.weak(m);
            }
            if active {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
            }
        });
        Self::hiccup_status(&self.hic, ui);
        let p = self.presenter.stats;
        // (frame pairs / a capture rate: pictures without line times, shown whole)
        let frames = self.disp_p.idx("deint") == 0 || self.disp_p.idx("cap_rate") != 0;
        let pres = match (p.locked, p.beam && p.line_times, frames) {
            (true, false, _) => format!("LOCKED to monitor · whole fields, {} refreshes each", p.k),
            (true, true, _) => "LOCKED to monitor · beam scan".to_string(),
            (false, true, _) => "not integer-locked · beam scan (each line at its time, no judder)".to_string(),
            (false, false, true) => "NOT integer-locked · whole pictures (judder): frame pairs / a capture rate have no line times — for beam scan: Interlace display Weave (every field), Capture rate the signal's".to_string(),
            (false, false, false) => "NOT integer-locked · whole fields (judder) — Beam scan / Auto presentation, or a monitor at a multiple of the field rate".to_string(),
        };
        ui.label(format!(
            "Display {:.3} Hz{} · field {:.2} Hz · {:.2} refresh/field · {}",
            p.refresh,
            if p.measured { "" } else { " (measuring)" },
            p.field_rate,
            p.refresh / p.field_rate.max(1e-6),
            pres
        ));
        ui.label(format!(
            "Queue {} fields · late fields {} · missed refreshes {} · shown {}",
            p.queue, p.late_fields, p.missed_vsyncs, p.shown
        ));
        ui.label(format!("Late source frames: {}", s.late_frames));
        // (v0.8.126) lost and repeated pictures, by place, and the log
        ui.separator();
        ui.horizontal(|ui| {
            ui.strong("Lost and repeated pictures");
            if ui.button("Reset").on_hover_text("Back to zero (the log notes it)").clicked() {
                ntsc_core::lost::reset();
            }
        });
        lost_table(ui);
        ui.weak(format!("Every one is written to {} (an episode's first at once, the rest of it in one line).", ntsc_core::lost::log_path().display()));
        if self.ctl.show_cc && !o.cc_text.is_empty() {
            ui.label(egui::RichText::new(format!("CC: {}", o.cc_text)).monospace());
        }
        drop(o);
        if let Some(m) = &self.msg {
            ui.weak(m);
        }
        ui.weak("F11 fullscreen · H hide panels · drop a video file on the window");
    }

    fn scope_ui(&self, ui: &mut egui::Ui) {
        // ((v0.8.159) the receiver's scope lines copied out under the output lock, drawn after it:
        // until v0.8.158 the lock was held through the drawing, the receiver waiting on it to
        // publish its next field. The same numbers, taken at the same moment.)
        thread_local! {
            static SCOPE: std::cell::RefCell<Vec<f32>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        SCOPE.with(|buf| self.scope_draw(ui, &mut buf.borrow_mut()));
    }

    /// `scope_ui`'s drawing (`buf`: where the scope lines are copied to).
    fn scope_draw(&self, ui: &mut egui::Ui, buf: &mut Vec<f32>) {
        let (std, scope_spl, scope_first) = {
            let o = self.shared.output.lock().unwrap();
            let Some(std) = o.standard.clone() else { return };
            buf.clear();
            buf.extend_from_slice(&o.scope);
            (std, o.scope_spl, o.scope_first)
        };
        let (rect, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, Color32::from_rgb(8, 14, 10));
        let (vmin, vmax) = (-0.45f32, 1.0f32);
        let ymap = |v: f32| rect.bottom() - (v - vmin) / (vmax - vmin) * rect.height();
        let grid: Vec<(f32, String)> = if std.scan == Scan::L525 {
            [-40.0f32, 0.0, 7.5, 20.0, 50.0, 100.0].iter().map(|&i| (i / 140.0, format!("{i} IRE"))).collect()
        } else {
            [-0.3f32, 0.0, 0.15, 0.35, 0.7].iter().map(|&v| (v, format!("{:.0} mV", v * 1000.0))).collect()
        };
        let gcol = Color32::from_rgb(30, 60, 40);
        let tcol = Color32::from_rgb(90, 140, 100);
        for (v, label) in grid {
            let y = ymap(v);
            p.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], Stroke::new(1.0, gcol));
            p.text(Pos2::new(rect.left() + 4.0, y - 2.0), egui::Align2::LEFT_BOTTOM, label, egui::FontId::monospace(10.0), tcol);
        }
        // slow motion: the lines under the beam, drawn up to the beam
        let slow = if self.ctl.speed < 1.0 { self.scan.scope(self.ctl.scope_lines.clamp(1, 32)) } else { None };
        let (data, spl, first, drawn): (&[f32], usize, usize, usize) = match slow {
            Some((d, shown, spl, first)) => (d, spl, first, shown),
            None => (&buf[..], scope_spl, scope_first, buf.len()),
        };
        let n = data.len();
        if n == 0 || spl == 0 {
            return;
        }
        let nl = n / spl;
        for i in 0..=nl {
            let x = rect.left() + rect.width() * i as f32 / nl as f32;
            p.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(1.0, Color32::from_rgb(25, 45, 32)));
            if i < nl {
                let l = (first - 1 + i) % std.lines + 1;
                p.text(Pos2::new(x + 3.0, rect.top() + 2.0), egui::Align2::LEFT_TOP, format!("L{l}"), egui::FontId::monospace(10.0), tcol);
            }
        }
        let n_all = n;
        let data = &data[..drawn.min(n)];
        let n = data.len();
        if n < 2 {
            return;
        }
        // x scale: the whole window of lines (a partly drawn trace stops at
        // the beam)
        let cols_all = rect.width().max(1.0) as usize;
        let cols = (cols_all * n / n_all.max(1)).max(1);
        let col = Color32::from_rgb(120, 255, 140);
        let xw = rect.width() * n as f32 / n_all.max(1) as f32;
        if n <= cols * 2 {
            let pts: Vec<Pos2> = data
                .iter()
                .enumerate()
                .map(|(i, &v)| Pos2::new(rect.left() + xw * i as f32 / (n - 1) as f32, ymap(v)))
                .collect();
            p.add(egui::Shape::line(pts, Stroke::new(1.2, col)));
        } else {
            let mut prev: Option<(f32, f32)> = None;
            for c in 0..cols {
                let a = c * n / cols;
                let b = ((c + 1) * n / cols).max(a + 1).min(n);
                let (mut lo, mut hi) = (f32::MAX, f32::MIN);
                for &v in &data[a..b] {
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
                if let Some((pl, ph)) = prev {
                    lo = lo.min(ph);
                    hi = hi.max(pl);
                }
                let x = rect.left() + c as f32 + 0.5;
                p.line_segment([Pos2::new(x, ymap(hi)), Pos2::new(x, ymap(lo) + 0.5)], Stroke::new(1.0, col));
                prev = Some((lo, hi));
            }
        }
    }

    /// Every TV after the first: a receiver in its own window — its picture,
    /// with its receiver settings under it (hidden by the window's button).
    /// Fields are taken whether or not the window shows, at the field rate
    /// (each window paces its own, as the main screen does).
    fn tv_windows(&mut self, ctx: &egui::Context, now: std::time::Instant) {
        let ids: Vec<u32> = self.ctl.patch.tv_ids().into_iter().skip(1).collect();
        self.tv_wins.retain(|id, _| ids.contains(id));
        if let Some(id) = self.pb.tv_show.take() {
            if self.tv_grid {
                // (in the grid: its tile, with its settings)
                self.grid_sel = id;
                ctx.send_viewport_cmd_to(egui::ViewportId::from_hash_of("ntsc_tv_grid"), egui::ViewportCommand::Focus);
            } else if let Some(w) = self.tv_wins.get_mut(&id) {
                w.open = true;
                ctx.send_viewport_cmd_to(egui::ViewportId::from_hash_of(("ntsc_tv", id)), egui::ViewportCommand::Focus);
            }
        }
        if let Some(id) = self.pb.tv_copy_main.take() {
            // (the main TV's receiver settings; this TV keeps its own
            // picture / Composite out switches)
            let main = self.ctl.main_rx();
            if let Some(n) = self.ctl.patch.node_mut(id) {
                for p in n.params.0.iter_mut() {
                    if TV_OWN.contains(&p.key) {
                        continue;
                    }
                    if let Some(q) = main.0.iter().find(|q| q.key == p.key) {
                        p.value = q.value;
                    }
                }
            }
        }
        // (in the grid every TV shows)
        let grid = self.tv_grid;
        self.ctl.tv_hidden = if grid { Vec::new() } else { self.tv_wins.iter().filter(|(_, w)| !w.open).map(|(id, _)| *id).collect() };
        if ids.is_empty() && !grid {
            return;
        }
        let screens = self.shared.screens.lock().unwrap().clone();
        let bob = self.disp_p.idx("deint") == 1;
        let mode = present::PresMode::from_idx(self.disp_p.idx("scan_pres"));
        let refresh = self.presenter.refresh();
        let mut to_grid = false;
        let (patch, speed) = (&mut self.ctl.patch, self.ctl.speed);
        let (damage, rng) = (&mut self.rx_damage, &mut self.rx_rng);
        // ((v0.8.126) every window was out of sight: the TV windows' presenters ran none —
        // their cadence starts afresh)
        let unseen = std::mem::take(&mut self.unseen_all);
        for (k, &id) in ids.iter().enumerate() {
            let w = self.tv_wins.entry(id).or_insert_with(|| TvWin::new(refresh));
            // (closed, the grid, or the TV's Show picture off)
            let shown = patch.node(id).is_none_or(|n| !n.params.0.iter().any(|p| p.key == "show" && p.value < 0.5));
            if let Some(sc) = screens.get(&id) {
                // ((v0.8.126) its fields count when lost only while its picture is in sight)
                let watched = grid || (w.open && shown);
                sc.display.watched.store(watched, Ordering::Relaxed);
                w.presenter.count = watched;
                if unseen {
                    w.presenter.restart();
                }
                (w.presenter.speed, w.presenter.mode, w.presenter.bob) = (speed, mode, bob);
                if let Some(s) = w.presenter.tick(&sc.display, now) {
                    show_on(ctx, &mut w.screen, s, bob, &mut w.bob_buf);
                }
            }
            if !w.open || grid || !shown {
                continue;
            }
            let status = screens.get(&id).map(|sc| *sc.status.lock().unwrap());
            let Some(node) = patch.node_mut(id) else { continue };
            let name = if node.title.is_empty() { format!("TV {}", k + 2) } else { node.title.clone() };
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of(("ntsc_tv", id)),
                egui::ViewportBuilder::default().with_title(format!("NTSC Synth — {name}")).with_inner_size([820.0, 900.0]).with_icon(logo::icon()),
                |ui, _class| {
                    let c = ui.ctx().clone();
                    if c.input(|i| i.viewport().close_requested()) {
                        w.open = false;
                    }
                    let (f11, esc) = c.input(|i| (i.key_pressed(egui::Key::F11), i.key_pressed(egui::Key::Escape)));
                    let fs = c.input(|i| i.viewport().fullscreen.unwrap_or(false));
                    if f11 {
                        c.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fs));
                    }
                    if esc {
                        c.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                    }
                    // (fullscreen: the picture alone)
                    if !fs {
                        egui::Panel::bottom(egui::IdSalt::new(("tv_set", id))).resizable(w.settings).default_size(380.0).min_size(30.0).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let label = if w.settings { "Hide settings" } else { "Receiver settings" };
                                if ui.button(label).clicked() {
                                    w.settings = !w.settings;
                                }
                                if w.settings {
                                    if ui.button("Reset receiver").clicked() {
                                        reset_rx(&mut node.params);
                                    }
                                }
                                if let Some(s) = status {
                                    ui.weak(format!(
                                        "V {} · H lock {:.0}% · colour {}",
                                        s.v_text(),
                                        s.h_lock_ratio * 100.0,
                                        s.colour_text()
                                    ));
                                }
                                ui.weak("F11 fullscreen · Esc leaves it");
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.button("All TVs in one window").on_hover_text("Every TV, the main one too, side by side in one window").clicked() {
                                        to_grid = true;
                                    }
                                });
                            });
                            if w.settings {
                                if random_rx_ui(ui, damage) {
                                    random_rx(&mut node.params, *damage, rng);
                                }
                                ui.separator();
                                egui::ScrollArea::vertical().id_salt(("tv_set_scroll", id)).show(ui, |ui| {
                                    param_ui_cols(ui, &mut node.params, &format!("tv{id}"), 380.0);
                                });
                            }
                        });
                    }
                    egui::CentralPanel::no_frame().show(ui, |ui| {
                        let r = ui.max_rect();
                        ui.painter().rect_filled(r, 0.0, Color32::BLACK);
                        let mut size = Vec2::new(r.width(), r.width() / ASPECT);
                        if size.y > r.height() {
                            size = Vec2::new(r.height() * ASPECT, r.height());
                        }
                        w.screen.paint(ui, Rect::from_center_size(r.center(), size));
                    });
                },
            );
        }
        if to_grid {
            self.tv_grid = true;
        }
        if grid {
            self.grid_window(ctx, &ids, &screens);
        }
    }

    /// All the TVs in one window, in a grid: the tiles as large as the
    /// window allows (the column count that gives the largest picture,
    /// recomputed on every resize), each with its name and receiver status
    /// above it; a click picks the TV whose receiver settings show under
    /// the grid.
    fn grid_window(&mut self, ctx: &egui::Context, ids: &[u32], screens: &std::collections::HashMap<u32, Arc<ntsc_core::pipeline::Screen>>) {
        let main_id = self.ctl.patch.tv_ids().first().copied();
        // (0 = the main TV)
        let tiles: Vec<u32> = main_id.map(|_| 0).into_iter().chain(ids.iter().copied()).collect();
        if !tiles.contains(&self.grid_sel) {
            self.grid_sel = tiles.first().copied().unwrap_or(0);
        }
        let main_status = self.shared.output.lock().unwrap().stats.status;
        let names: Vec<String> = tiles
            .iter()
            .enumerate()
            .map(|(k, &id)| {
                let t = if id == 0 { main_id } else { Some(id) }.and_then(|i| self.ctl.patch.node(i)).map(|n| n.title.clone()).unwrap_or_default();
                match (t.is_empty(), id == 0) {
                    (false, _) => t,
                    (true, true) => "TV 1 (main)".to_string(),
                    (true, false) => format!("TV {}", k + 1),
                }
            })
            .collect();
        let status: Vec<Option<ntsc_core::decoder::DecoderStatus>> =
            tiles.iter().map(|&id| if id == 0 { Some(main_status) } else { screens.get(&id).map(|sc| *sc.status.lock().unwrap()) }).collect();
        let main_id = self.ctl.patch.tv_ids().first().copied();
        let (main_screen, wins, dec, patch) = (&mut self.screen, &mut self.tv_wins, &mut self.ctl.dec, &mut self.ctl.patch);
        let (sel, settings) = (&mut self.grid_sel, &mut self.grid_settings);
        let (damage, rng) = (&mut self.rx_damage, &mut self.rx_rng);
        let mut close = false;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("ntsc_tv_grid"),
            egui::ViewportBuilder::default().with_title("NTSC Synth — all TVs").with_inner_size([1280.0, 960.0]).with_icon(logo::icon()),
            |ui, _class| {
                let c = ui.ctx().clone();
                if c.input(|i| i.viewport().close_requested()) {
                    close = true;
                }
                let (f11, esc) = c.input(|i| (i.key_pressed(egui::Key::F11), i.key_pressed(egui::Key::Escape)));
                let fs = c.input(|i| i.viewport().fullscreen.unwrap_or(false));
                if f11 {
                    c.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fs));
                }
                if esc {
                    c.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                }
                if !fs {
                    egui::Panel::bottom("grid_set").resizable(*settings).default_size(340.0).min_size(30.0).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let label = if *settings { "Hide settings" } else { "Receiver settings" };
                            if ui.button(label).clicked() {
                                *settings = !*settings;
                            }
                            let k = tiles.iter().position(|&t| t == *sel).unwrap_or(0);
                            egui::ComboBox::from_id_salt("grid_sel").icon(crate::ui_kit::chevron).selected_text(names.get(k).cloned().unwrap_or_default()).show_ui(ui, |ui| {
                                for (t, n) in tiles.iter().zip(&names) {
                                    ui.selectable_value(sel, *t, n);
                                }
                            });
                            if *settings && ui.button("Reset receiver").clicked() {
                                // (tile 0 = the main TV: its node)
                                let id = if *sel == 0 { main_id } else { Some(*sel) };
                                match id.and_then(|id| patch.node_mut(id)) {
                                    Some(n) => reset_rx(&mut n.params),
                                    None => dec.reset(),
                                }
                            }
                            ui.weak("click a picture to set it · F11 fullscreen · Esc leaves it");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("Separate windows").on_hover_text("The main TV back in the main window, the others in their own windows").clicked() {
                                    close = true;
                                }
                            });
                        });
                        if *settings {
                            if random_rx_ui(ui, damage) {
                                // (tile 0 = the main TV: its node)
                                let id = if *sel == 0 { main_id } else { Some(*sel) };
                                match id.and_then(|id| patch.node_mut(id)) {
                                    Some(n) => random_rx(&mut n.params, *damage, rng),
                                    None => random_rx(dec, *damage, rng),
                                }
                            }
                            ui.separator();
                            egui::ScrollArea::vertical().id_salt("grid_set_scroll").show(ui, |ui| {
                                let id = if *sel == 0 { main_id } else { Some(*sel) };
                                match id.and_then(|id| patch.node_mut(id)) {
                                    Some(n) => {
                                        param_ui_cols(ui, &mut n.params, &format!("tv{}", n.id), 380.0);
                                    }
                                    None => {
                                        param_ui_cols(ui, dec, "dec", 380.0);
                                    }
                                }
                            });
                        }
                    });
                }
                egui::CentralPanel::no_frame().show(ui, |ui| {
                    let r = ui.max_rect();
                    ui.painter().rect_filled(r, 0.0, Color32::BLACK);
                    if tiles.is_empty() {
                        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "No TV in the patch", egui::FontId::proportional(16.0), Color32::GRAY);
                        return;
                    }
                    let ppp = ui.ctx().pixels_per_point();
                    let cap = if fs { 0.0 } else { 18.0 };
                    for (k, (tile, pic)) in grid_tiles(r, tiles.len(), cap, 4.0, ppp).into_iter().enumerate() {
                        let id = tiles[k];
                        if !fs {
                            let resp = ui.interact(tile, ui.scope_id().with(("grid_tile", id)), Sense::click());
                            if resp.clicked() {
                                *sel = id;
                            }
                            let txt = match status[k] {
                                Some(s) => format!(
                                    "{} · V {} · H {:.0}% · colour {}",
                                    names[k],
                                    s.v_text(),
                                    s.h_lock_ratio * 100.0,
                                    s.colour_text()
                                ),
                                None => names[k].clone(),
                            };
                            let col = if id == *sel { Color32::from_rgb(120, 180, 255) } else { Color32::GRAY };
                            ui.painter().text(tile.left_top() + Vec2::new(4.0, 1.0), egui::Align2::LEFT_TOP, txt, egui::FontId::proportional(13.0), col);
                            if id == *sel && tiles.len() > 1 {
                                ui.painter().rect_stroke(pic.expand(1.0), 0.0, Stroke::new(1.0, col), egui::StrokeKind::Outside);
                            }
                        }
                        if id == 0 {
                            main_screen.paint(ui, pic);
                        } else if let Some(w) = wins.get_mut(&id) {
                            w.screen.paint(ui, pic);
                        }
                    }
                });
            },
        );
        if close {
            self.tv_grid = false;
        }
    }

    fn shutdown(&mut self) {
        self.crtx.shutdown(&self.shared);
        self.shared.running.store(false, Ordering::Relaxed);
        if let Some(h) = self.sim.take() {
            let _ = h.join();
        }
    }
}

impl eframe::App for App {
    /// Runs every pass, the windows in sight or not (minimized, eframe runs only this, ten times
    /// a second). (v0.8.126) The windows' sight for the lost-picture count: a field dropped from
    /// a queue nobody is looking at is not lost.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let (main, any) = ctx.input(|i| (i.viewport().visible() != Some(false), i.raw.viewports.values().any(|v| v.visible() != Some(false))));
        self.shared.display.watched.store(main, Ordering::Relaxed);
        if !any {
            for sc in self.shared.screens.lock().unwrap().values() {
                sc.display.watched.store(false, Ordering::Relaxed);
            }
        }
        self.unseen_main |= !main;
        self.unseen_all |= !any;
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // ((v0.8.148) Windows: every window's icons, the .exe's, at its DPI's sizes)
        #[cfg(windows)]
        logo::win_icons();
        // (v0.8.126) the frame log's episodes that have ended; the dialogs' answers
        ntsc_core::lost::tick();
        self.take_dialogs();
        // hiccup recorder: this update's start, the UI thread's CPU, and a
        // probe of this app's GPU queue latency
        let hic_t0 = std::time::Instant::now();
        let hic_cpu0 = ntsc_core::hiccup::on().then(ntsc_core::hiccup::thread_cpu_us).flatten();
        if ntsc_core::hiccup::on() {
            self.hiccup_gpu_probe(frame);
        }
        let (f11, h_key, dropped) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::F11),
                i.key_pressed(egui::Key::H) && !i.modifiers.any(),
                i.raw.dropped_files.first().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()),
            )
        });
        if f11 {
            self.fullscreen = !self.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        }
        if h_key && !ctx.egui_wants_keyboard_input() {
            self.show_ui = !self.show_ui;
        }
        if let Some(p) = dropped {
            // a dropped file plays in the selected Source (else the first one)
            let sel = self.pb.sel.filter(|id| self.ctl.patch.node(*id).is_some_and(|n| n.kind == "source"));
            let id = sel.or_else(|| self.ctl.patch.nodes.iter().find(|n| n.kind == "source").map(|n| n.id));
            if let Some(n) = id.and_then(|id| self.ctl.patch.node_mut(id)) {
                n.data = p.display().to_string();
            }
        }
        self.pb.external_inputs.tick();
        self.external.tick(&self.ctl.patch);

        // Presentation at real time (`present.rs`): whole fields every k
        // refreshes on a monitor at a multiple of the field rate, else (Auto)
        // beam scan — each row put in at its own time, every refresh.
        // Slow motion (speed < 1): fields come at field rate × speed and each
        // is drawn progressively, as the beam scans it.
        // The beam runs on a signal clock advanced by real time × speed every
        // UI frame (a speed change acts at once); when it finishes a field
        // the next one is taken from the queue.
        let now = std::time::Instant::now();
        // CRTX: the tube is the display (its own thread paces the drive by
        // the clock × the speed slider); the 2D presentation rests
        let crt_on = self.crtx.on;
        self.crtx.tick(self.ctl.speed);
        // ((v0.8.126) back from CRTX, or the main window seen again after it was minimized: the 2D
        // screen took no field meanwhile — its cadence starts afresh, not a stall: nothing lost)
        let main_seen = ctx.input(|i| i.viewport().visible() != Some(false));
        if (self.ctl.crtx && !crt_on) || (main_seen && std::mem::take(&mut self.unseen_main)) {
            self.presenter.restart();
        }
        self.presenter.count = main_seen;
        self.ctl.crtx = crt_on;
        let slow = self.ctl.speed < 0.999 && !crt_on;
        if slow {
            let dt = self.slow_t.map_or(0.0, |t| (now - t).as_secs_f64()).min(0.25);
            self.slow_t = Some(now);
            self.scan.advance(dt * self.ctl.speed);
            while self.scan.need_field() {
                let f = {
                    let dq = &self.shared.display;
                    let f = dq.q.lock().unwrap().pop_front();
                    dq.cv.notify_all();
                    f
                };
                match f {
                    Some(f) => self.scan.start(f),
                    None => break, // (the receiver has not made the next one yet)
                }
            }
        } else if self.slow_t.take().is_some() {
            // back to real time: the presenter starts its cadence afresh,
            // its measured refresh kept (a new one assumed 60 Hz for its
            // first 61 refreshes: 2.76× fast on a 165 Hz monitor)
            self.presenter.restart();
        }
        let bob = self.disp_p.idx("deint") == 1;
        (self.presenter.mode, self.presenter.bob) = (present::PresMode::from_idx(self.disp_p.idx("scan_pres")), bob);
        if let Some(s) = (!slow && !crt_on).then(|| self.presenter.tick(&self.shared.display, now)).flatten() {
            show_on(&ctx, &mut self.screen, s, bob, &mut self.bob_buf);
        }
        if slow {
            if let Some((rgba, w, h, _, _)) = self.scan.frame() {
                self.screen.upload(&ctx, rgba, w, h);
            }
        } else {
            self.scan.reset();
        }
        ctx.request_repaint(); // run every vsync
        // visualiser modules: new data, and the waterfalls scroll on
        {
            let viz = std::mem::take(&mut self.shared.output.lock().unwrap().viz);
            self.pb.feed_viz(&ctx, viz);
        }

        self.tv_windows(&ctx, now);

        // ---- video in its own window
        if self.detached && !self.tv_grid {
            let mut close = false;
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("ntsc_video"),
                egui::ViewportBuilder::default().with_title("NTSC Synth — video").with_inner_size([960.0, 720.0]).with_icon(logo::icon()),
                |ui, _class| {
                    if ui.ctx().input(|i| i.viewport().close_requested()) {
                        close = true;
                    }
                    let (f11v, esc) = ui.ctx().input(|i| (i.key_pressed(egui::Key::F11), i.key_pressed(egui::Key::Escape)));
                    if f11v {
                        let fs = ui.ctx().input(|i| i.viewport().fullscreen.unwrap_or(false));
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fs));
                    }
                    if esc {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                    }
                    // a slim bar above the picture (hidden in fullscreen) holds the
                    // Attach button, so nothing is drawn over the video
                    let fs = ui.ctx().input(|i| i.viewport().fullscreen.unwrap_or(false));
                    if !fs {
                        egui::Panel::top("video_bar").show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.weak("F11 fullscreen · Esc leaves it");
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.button("Attach").on_hover_text("Put the video back in the main window").clicked() {
                                        close = true;
                                    }
                                });
                            });
                        });
                    }
                    egui::CentralPanel::no_frame().show(ui, |ui| {
                        let r = ui.max_rect();
                        if self.crtx.on {
                            // (the tube's camera frames the whole window)
                            self.crtx.view(ui, r, "NTSC Synth — video");
                            return;
                        }
                        ui.painter().rect_filled(r, 0.0, Color32::BLACK);
                        let mut size = Vec2::new(r.width(), r.width() / ASPECT);
                        if size.y > r.height() {
                            size = Vec2::new(r.height() * ASPECT, r.height());
                        }
                        self.screen.paint(ui, Rect::from_center_size(r.center(), size));
                    });
                    // ((v0.8.156) CRTX's child window cut away under this window's tooltips)
                    self.crtx.uncover(ui.ctx());
                },
            );
            if close {
                self.detached = false;
            }
        }

        if self.show_ui {
            // ((v0.8.150, DECISIONS 422) the top bar: `topbar.rs`)
            // ((v0.8.151) its sizes scaled with the window)
            let k = topbar::scale(ui.ctx());
            egui::Panel::top("topbar").frame(topbar::frame(ui.style(), k)).show(ui, |ui| self.top_bar(ui, k));
            // right column: video (unless detached), tabs, scope
            egui::Panel::right("video_col").default_size(700.0).resizable(true).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !self.tv_grid {
                            let label = if self.detached { "Attach video" } else { "Detach video" };
                            if ui.button(label).on_hover_text("Show the video in its own window (move it to another screen; F11 there = fullscreen)").clicked() {
                                self.detached = !self.detached;
                            }
                        }
                        // CRTX: the CRT Simulator's tube as the display
                        let mut on = self.crtx.on;
                        let r = ui
                            .add_enabled(!self.tv_grid, egui::Button::new("CRTX").selected(on))
                            .on_hover_text("CRTX: the main TV's picture on the CRT Simulator's ray-traced tube instead of the 2D screen. The receiver stays this program's (sync, colour, contrast, beam limiter…); from the deflection and the guns on it is the tube: yoke, beam, shadow mask, phosphor, glass, cabinet, room. The 2D screen stops while it is open. Settings: the CRTX tab.")
                            .on_disabled_hover_text("Not with all TVs in one window");
                        if r.clicked() {
                            on = !on;
                            self.crtx.set_on(on, &self.shared);
                            self.tab = if on { Tab::Crtx } else if self.tab == Tab::Crtx { Tab::Receiver } else { self.tab };
                        }
                        let n_tv = self.ctl.patch.tv_ids().len();
                        ui.add_enabled_ui(n_tv > 1 || self.tv_grid, |ui| {
                            ui.toggle_value(&mut self.tv_grid, "All TVs in one window")
                                .on_hover_text("Every TV (this one too) side by side in one window, to watch them all and move them together")
                                .on_disabled_hover_text("Needs a second TV in the patch");
                        });
                        // (the all-TVs window shows 2D screens: CRTX closes)
                        if self.tv_grid && self.crtx.on {
                            self.crtx.set_on(false, &self.shared);
                            if self.tab == Tab::Crtx {
                                self.tab = Tab::Receiver;
                            }
                        }
                    });
                });
                if self.tv_grid {
                    ui.weak("The video is in the all-TVs window.");
                } else if !self.detached {
                    let w = ui.available_width();
                    let h = (w / ASPECT).min(ui.available_height() * 0.6);
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
                    if self.crtx.on {
                        // (the tube's camera frames the whole rectangle)
                        self.crtx.view(ui, rect, "NTSC Synth");
                    } else {
                        ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
                        let mut size = Vec2::new(rect.width(), rect.width() / ASPECT);
                        if size.y > rect.height() {
                            size = Vec2::new(rect.height() * ASPECT, rect.height());
                        }
                        self.screen.paint(ui, Rect::from_center_size(rect.center(), size));
                    }
                }
                // ((v0.8.153) the tabs a switch in a well, the chosen one pale grey)
                let mut items = vec![(Tab::Receiver, "Receiver"), (Tab::Display, "Display"), (Tab::Audio, "Audio / record"), (Tab::Status, "Status")];
                if self.crtx.on {
                    items.push((Tab::Crtx, "CRTX"));
                }
                settings_ui::tab_row(ui, &mut self.tab, &items);
                let scope_h = 170.0;
                let avail = ui.available_height();
                egui::ScrollArea::vertical().max_height((avail - scope_h - 10.0).max(80.0)).show(ui, |ui| match self.tab {
                    Tab::Receiver => self.receiver_tab(ui),
                    Tab::Display => self.display_tab(ui),
                    Tab::Audio => self.audio_tab(ui),
                    Tab::Status => self.status_ui(ui),
                    Tab::Crtx => self.crtx.tab(ui),
                });
                ui.separator();
                self.scope_ui(ui);
            });
            // the module browser first: it runs the full height of the window;
            // the inspector and the transport bar sit under the canvas only
            if self.pb.show_browser {
                egui::Panel::left("browser").default_size(patch_ui::browser::WIDTH).resizable(true).show(ui, |ui| self.pb.browser(ui, &mut self.ctl.patch));
            }
            egui::Panel::bottom("transport").resizable(false).show(ui, |ui| self.transport_ui(ui));
            // ((v0.8.161) owner: "resize by default the bottom section to this size … so that the
            // user doesn't have to click and drag up the section everytime": `INSP_H` as their
            // screenshot, from 260.) (v0.8.162) egui 0.37 keeps a bottom panel at the height of
            // what it drew last frame (`PanelState` is the frame's rect, the content's height,
            // at least the minimum): a module with a few settings shrank the inspector, which
            // stayed small for the next one — what had to be dragged up every time. The
            // content now fills the panel, so its height is the default or the owner's drag,
            // whatever is shown. (v0.8.161 made the panel again under a new name while it was
            // short of `INSP_H`: with a module of few settings selected first, every frame —
            // the inspector's clicks then went nowhere.)
            egui::Panel::bottom("inspector").default_size(INSP_H).min_size(160.0).resizable(true).show(ui, |ui| {
                ui.set_min_height(ui.available_height());
                self.pb.inspector(ui, &mut self.ctl.patch)
            });
            egui::CentralPanel::default().show(ui, |ui| {
                self.update_perf();
                self.pb.canvas(ui, &mut self.ctl.patch);
            });
        } else {
            egui::CentralPanel::no_frame().show(ui, |ui| {
                let r = ui.max_rect();
                ui.painter().rect_filled(r, 0.0, Color32::BLACK);
                if !self.detached && !self.tv_grid {
                    if self.crtx.on {
                        self.crtx.view(ui, r, "NTSC Synth");
                    } else {
                        let mut size = Vec2::new(r.width(), r.width() / ASPECT);
                        if size.y > r.height() {
                            size = Vec2::new(r.height() * ASPECT, r.height());
                        }
                        self.screen.paint(ui, Rect::from_center_size(r.center(), size));
                    }
                }
            });
        }

        self.ctl.deint = self.disp_p.idx("deint");
        self.ctl.cap_rate = self.disp_p.idx("cap_rate");
        self.ctl.cap_blend = self.disp_p.idx("cap_mode") == 1;
        *self.shared.controls.lock().unwrap() = self.ctl.clone();
        // ((v0.8.156) once the frame's menus, popups and tooltips are drawn: CRTX's child window
        // cut away under those over the picture)
        self.crtx.uncover(&ctx);
        self.hiccup_ui_record(hic_t0, hic_cpu0);
    }

    fn on_exit(&mut self) {
        self.shutdown();
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Scheduling for frame-perfect output: high process priority, 1 ms timer
/// resolution, the UI/present thread above the workers, and one core kept
/// free of rayon workers so presentation never waits for a CPU.
fn tune_scheduling() {
    let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(n.saturating_sub(1).max(1))
        .thread_name(|i| format!("sim-worker-{i}"))
        .build_global();
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Media::timeBeginPeriod;
        use windows_sys::Win32::System::Threading::{
            GetCurrentProcess, GetCurrentThread, SetPriorityClass, SetThreadPriority, HIGH_PRIORITY_CLASS,
            THREAD_PRIORITY_HIGHEST,
        };
        timeBeginPeriod(1);
        SetPriorityClass(GetCurrentProcess(), HIGH_PRIORITY_CLASS);
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
}

/// (v0.8.123) A panic anywhere leaves `crash_log_<unix time>.txt` ((v0.8.136) in the `logs` folder beside the program) (the
/// message, where, which thread, a backtrace): a crash on the owner's machine can be read
/// afterwards. The default report still goes to stderr.
fn crash_log_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let dir = ntsc_core::hiccup::log_dir();
        let thread = std::thread::current().name().unwrap_or("?").to_string();
        let bt = std::backtrace::Backtrace::force_capture();
        let text = format!("NTSC Synth {} crash\nthread: {thread}\n{info}\n\nbacktrace:\n{bt}\n", option_env!("NTSC_SYNTH_VERSION").unwrap_or("dev build"));
        let _ = std::fs::write(dir.join(format!("crash_log_{secs}.txt")), text);
        default(info);
    }));
}

fn main() -> eframe::Result<()> {
    crash_log_hook();
    tune_scheduling();
    // hiccup recorder: always on (a few atomics per frame / callback)
    ntsc_core::hiccup::start();
    // (v0.8.126) the frame log: lost and repeated pictures
    ntsc_core::lost::start(option_env!("NTSC_SYNTH_VERSION").unwrap_or(env!("CARGO_PKG_VERSION")));
    ntsc_core::hiccup::note_thread("UI");
    ntsc_core::hiccup::set_info(
        "scheduling",
        format!(
            "rayon pool {} threads (hw − 1){}",
            rayon::current_num_threads(),
            if cfg!(windows) { " · process HIGH_PRIORITY_CLASS · timeBeginPeriod(1) · UI thread THREAD_PRIORITY_HIGHEST (the others: their \"thread\" lines) · hiccup sampler BELOW_NORMAL" } else { "" }
        ),
    );
    let mut opts = eframe::NativeOptions {
        // ((v0.8.148) the app icon, in place of egui's)
        viewport: egui::ViewportBuilder::default().with_inner_size([1880.0, 1040.0]).with_title("NTSC Synth").with_icon(logo::icon()),
        ..Default::default()
    };
    // Strict FIFO vsync, 2 frames in flight: every refresh presents exactly one frame.
    opts.wgpu_options.surface = eframe::egui_wgpu::SurfaceConfig {
        present_mode: eframe::wgpu::PresentMode::Fifo,
        desired_maximum_frame_latency: Some(2),
    };
    eframe::run_native("NTSC Synth", opts, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The randomiser keeps the slider pairs a real set orders (slow ≤
    /// fast φ1 gain, ABL attack ≤ release, ACC attack ≤ its time
    /// constant, clamp ≤ its noise-slowed time constant) at every damage,
    /// while toggles / lists stay fully random and every value in range.
    #[test]
    fn random_settings_keep_ordered_pairs() {
        let mut rng = ntsc_core::dsp::Rng(0x9E37_79B9_7F4A_7C15);
        for &d in &[0.3f32, 1.0] {
            let mut on = 0usize;
            for _ in 0..2000 {
                let mut ps = ntsc_core::decoder::decoder_params();
                random_rx(&mut ps, d, &mut rng);
                for (lo, hi) in RX_ORDERED {
                    assert!(ps.get(lo) <= ps.get(hi), "{lo} {} > {hi} {} (damage {d})", ps.get(lo), ps.get(hi));
                }
                for p in &ps.0 {
                    assert_eq!(p.clamp_value(p.value), p.value, "{} out of range", p.key);
                }
                on += ps.on("afc_auto") as usize;
            }
            // (toggles: still a coin toss)
            assert!((800..1200).contains(&on), "afc_auto on {on} of 2000");
        }
    }
}

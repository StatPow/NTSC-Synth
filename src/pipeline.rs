//! Real-time engine. Data flow per frame:
//!
//! ```text
//! patch (Engine: every module, any graph) -> the main TV's inputs
//!        -> receiver (decoder) -> capture card (rate)
//!        -> display queue (monitor-locked presenter) / recorder / speakers
//! (the other TVs: their own receivers, each with its own window's queue)
//! ```
//!
//! Threads: (1) the patch engine, (2) the receivers + audio + recording +
//! publishing, (3) the UI/display thread (main.rs, present.rs). Frames
//! overlap between (1) and (2). Pacing comes only from the display queue's
//! back-pressure (the monitor's vsync is the master clock).

use crate::audio::AudioOut;
use crate::decoder::{decoder_params, Decoder, DecoderStatus, DriveField, ScreenPic};
use crate::patch::engine::{Engine, SourceInfo, TvIn};
use crate::patch::Patch;
use crate::stage::{Block, ParamSet, AUDIO_RATE};
use crate::standard::{Standard, System};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Controls {
    pub system: System,
    /// Receiver settings when the patch has no TV (the Receiver tab edits
    /// them then); a preset's "receiver" set loads here and goes into the
    /// main TV (`dec_to_main_tv`). Every TV keeps its own settings in its
    /// node's params — the main TV's too.
    pub dec: ParamSet,
    /// The patch: every module, cable and setting of the signal path.
    pub patch: Patch,
    pub scope_line: usize,
    pub scope_lines: usize,
    pub volume: f32,
    /// Play the programme audio on the speakers (off by default).
    pub audio_out: bool,
    /// Show decoded closed captions in the status panel.
    pub show_cc: bool,
    /// Deinterlace mode for display and recording: 0 = weave (the two
    /// fields of each frame: the picture changes once per frame), 1 = bob,
    /// 2 = weave of every field pair (the newest field with the one before,
    /// across frame boundaries: every field shows, as on a CRT; default).
    pub deint: usize,
    /// Capture card: output picture rate (index into `CAPTURE_RATES`,
    /// 0 = the TV signal's own field rate) and blend instead of drop /
    /// repeat.
    pub cap_rate: usize,
    pub cap_blend: bool,
    /// What the speakers and the recorder get: 0 = the programme audio
    /// (first Source, untouched), 1 = the TV's sound as received (the audio
    /// that arrives with the TV's input: demodulated by an RF link, through
    /// a VCR's audio track…).
    pub audio_src: usize,
    /// Simulation speed (1 = real time; slower = slow motion: the display
    /// takes fields at field rate × speed and everything upstream waits).
    pub speed: f64,
    /// TVs whose windows are closed (they decode nothing until shown).
    pub tv_hidden: Vec<u32>,
    /// CRTX (v0.8.104): the main TV's picture goes to the simulated tube
    /// (`Shared::crtx`) instead of the 2D screen.
    pub crtx: bool,
}

/// Capture card picture rates (labels; 0 = the signal's field rate).
pub const CAPTURE_RATES: &[&str] = &["Signal's field rate", "59.94 fps", "60 fps", "50 fps", "30 fps", "29.97 fps", "25 fps", "24 fps", "23.976 fps"];

/// Picture rate of capture rate choice `i` (None = the signal's).
pub fn capture_rate(i: usize) -> Option<f64> {
    [None, Some(60000.0 / 1001.0), Some(60.0), Some(50.0), Some(30.0), Some(30000.0 / 1001.0), Some(25.0), Some(24.0), Some(24000.0 / 1001.0)].get(i).copied().flatten()
}

/// Display pacing (see `receiver_loop`): screen pictures in, exactly two
/// out per frame of signal on average. The receiver already makes one
/// picture per field period of the signal (`Decoder::by_time`), so in
/// steady state this passes them through 1:1; it repeats / drops only at
/// start-up, without a signal, in slow motion (one picture per set field)
/// and when pictures come late beyond the one-field jitter.
#[derive(Default)]
struct Pacer {
    pending: std::collections::VecDeque<ScreenPic>,
    last: Option<ScreenPic>,
    credit: f64,
    /// (v0.8.126) A picture has been decoded (the black one before it is not the programme's).
    decoded: bool,
}

impl Pacer {
    /// `blank`: size (bytes, RGBA) of the black picture shown while the
    /// receiver has never decoded a field. `count` (v0.8.126): its repeats and drops go to the
    /// lost-picture count (`lost::Place::Pacing`) — at real time, the picture in sight.
    fn run(&mut self, fields: Vec<ScreenPic>, blank: usize, count: bool) -> Vec<ScreenPic> {
        self.decoded |= !fields.is_empty();
        self.pending.extend(fields);
        // nothing decoded yet (the first field, or a TV with no input):
        // the screen is black — but it still gets its 2 fields per frame.
        // Those fields are what paces the whole simulation (display-queue
        // back-pressure); without them it would run flat out.
        if self.last.is_none() && self.pending.is_empty() {
            let black: Vec<u8> = [0u8, 0, 0, 255].iter().copied().cycle().take(blank).collect();
            self.last = Some((black, 0, 0.0, Vec::new()));
        }
        self.credit += 2.0;
        let mut out = Vec::new();
        // (v0.8.157) the newest field taken in this call: its index in `out` (it becomes
        // `last` once, after the loop — before, every field taken was cloned into `last`, two
        // picture copies a frame; a repeat copies the same picture as before)
        let mut newest: Option<usize> = None;
        while self.credit >= 1.0 {
            if let Some(f) = self.pending.pop_front() {
                newest = Some(out.len());
                out.push(f);
                self.credit -= 1.0;
            } else if self.credit > 2.5 {
                // short of fields beyond the normal one-field jitter: the
                // screen holds the last one
                let l = match newest {
                    Some(i) => Some(out[i].clone()),
                    None => self.last.clone(),
                };
                if let Some(l) = l {
                    out.push(l);
                    if count && self.decoded {
                        crate::lost::repeated(crate::lost::Place::Pacing, 1, "the receiver made no picture for a field period: the last one shown again");
                    }
                }
                self.credit -= 1.0;
            } else {
                break;
            }
        }
        if let Some(i) = newest {
            self.last = Some(out[i].clone());
        }
        // more fields than the display shows: the oldest go
        let extra = self.pending.len().saturating_sub(2);
        self.pending.drain(..extra);
        if count && extra > 0 {
            crate::lost::lost(crate::lost::Place::Pacing, extra as u64, "the receiver made more pictures than field periods: the oldest dropped");
        }
        out
    }
}

/// The capture card's rate converter: decoded fields in at the signal's
/// field rate, pictures out at the capture rate (drop / repeat, or a blend
/// of the two pictures either side).
#[derive(Default)]
struct Capture {
    /// Time of the next incoming field / outgoing picture (s).
    t_in: f64,
    t_out: f64,
    prev: Option<ScreenPic>,
    /// (v0.8.126) Fields in so far, and the one the last picture out showed (drop / repeat).
    n_in: u64,
    shown: Option<u64>,
}

impl Capture {
    /// Fields of one frame in, pictures out (`rate` = output picture rate). (v0.8.126) Drop /
    /// repeat counts its dropped and repeated fields (`lost::Place::Capture`) beyond the steady
    /// step (a field a picture at 59.94 / 60, two at 29.97 / 30 …) when `count`.
    fn convert(&mut self, fields: Vec<ScreenPic>, field_rate: f64, rate: f64, blend: bool, count: bool) -> Vec<ScreenPic> {
        let mut out = Vec::new();
        let dt_in = 1.0 / field_rate;
        // (the steady step: fields a picture, at least one)
        let m = (field_rate / rate).round().max(1.0) as u64;
        for f in fields {
            let ti = self.t_in;
            self.t_in += dt_in;
            self.n_in += 1;
            // the field is shown from ti (drop / repeat); a blend fades from
            // the previous field (at ti − dt) to this one (at ti)
            let (a, b) = if blend { (ti - dt_in, ti) } else { (ti, ti + dt_in) };
            // ((v0.8.126) a picture time on a field boundary to within `TIE` belongs to the field
            // that starts there: the two clocks' sums differ in their last bits, and at a whole
            // ratio — 29.97 from 59.94 fields — a picture came a field early now and then, the
            // next a field late: a judder, and a field lost and one repeated)
            const TIE: f64 = 1e-6;
            while self.t_out < b - TIE {
                if self.t_out < a - TIE {
                    self.t_out = a; // (start / after a jump)
                    self.shown = None;
                }
                if !blend {
                    if let (Some(s), true) = (self.shown, count) {
                        let d = self.n_in - s;
                        if d > m {
                            crate::lost::lost(crate::lost::Place::Capture, d - m, &format!("{rate:.3} pictures a second from {field_rate:.3} fields: field(s) passed over"));
                        } else if d < m {
                            crate::lost::repeated(crate::lost::Place::Capture, m - d, &format!("{rate:.3} pictures a second from {field_rate:.3} fields: a field shown again"));
                        }
                    }
                    self.shown = Some(self.n_in);
                }
                let pic = match (&self.prev, blend) {
                    (Some(p), true) if p.0.len() == f.0.len() => {
                        let w = (((self.t_out - a) / dt_in).clamp(0.0, 1.0) * 256.0) as u32;
                        let rgba: Vec<u8> = p.0.iter().zip(&f.0).map(|(&x, &y)| ((x as u32 * (256 - w) + y as u32 * w + 128) >> 8) as u8).collect();
                        (rgba, f.1, p.2 + (f.2 - p.2) * w as f32 / 256.0, Vec::new())
                    }
                    // (a frame grabber's pictures: no line times — shown
                    // whole, `ScreenPic`)
                    _ => (f.0.clone(), f.1, f.2, Vec::new()),
                };
                out.push(pic);
                self.t_out += 1.0 / rate;
            }
            self.prev = Some(f);
        }
        // keep the clocks small (precision over long runs)
        if self.t_in > 3600.0 && self.t_out > 3600.0 {
            self.t_in -= 3600.0;
            self.t_out -= 3600.0;
        }
        out
    }
}

impl Controls {
    pub fn new() -> Self {
        let std = Standard::new(System::NtscM);
        Controls {
            system: System::NtscM,
            dec: decoder_params(),
            patch: crate::patch::default_patch(&std),
            scope_line: 40,
            scope_lines: 1,
            volume: 0.7,
            audio_out: false,
            show_cc: false,
            deint: 2,
            cap_rate: 0,
            cap_blend: false,
            speed: 1.0,
            audio_src: 0,
            tv_hidden: Vec::new(),
            crtx: false,
        }
    }
}

impl Controls {
    /// The main TV's receiver settings: its node's params (every TV keeps
    /// its own), or `dec` when the patch has no TV.
    pub fn main_rx(&self) -> ParamSet {
        self.patch.tv_ids().first().and_then(|&id| self.patch.node(id)).map_or_else(|| self.dec.clone(), |n| n.params.clone())
    }
    /// Copy `dec` into the main TV's node (a preset's "receiver" set).
    pub fn dec_to_main_tv(&mut self) {
        if let Some(id) = self.patch.tv_ids().first().copied() {
            if let Some(n) = self.patch.node_mut(id) {
                n.params.copy_values(&self.dec);
            }
        }
    }
}

impl Default for Controls {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub chain_ms: f32,
    pub decode_ms: f32,
    /// Per-module times (title, ms).
    pub stage_ms: Vec<(String, f32)>,
    /// Per patch node (id, ms, in a loop) and per physical cable (index, ms).
    pub node_ms: Vec<(u32, f32, bool)>,
    pub cable_ms: Vec<(usize, f32)>,
    pub fps: f32,
    pub late_frames: u64,
    pub status: DecoderStatus,
    pub source: String,
    pub error: Option<String>,
    pub msps: f32,
    pub audio_ms: f32,
    /// Speaker buffer target (ms, adaptive) and drop-outs so far.
    pub audio_target_ms: f32,
    pub audio_dropouts: u64,
    /// The slower of the patch and receiver threads per frame, as % of the
    /// frame period (100 % = real-time limit).
    pub load_avg: f32,
    /// Worst frame over the last ~2 s.
    pub load_peak: f32,
    /// Every Source module: name, position / duration, errors.
    pub sources: Vec<SourceInfo>,
    /// Decode time of each TV in its own window (node id, ms).
    pub screen_ms: Vec<(u32, f32)>,
    /// Per node id: the standard it runs in.
    pub node_sys: Vec<(u32, System)>,
}

#[derive(Default)]
pub struct Output {
    pub frame: Vec<u8>,
    pub width: usize,
    pub height: usize,
    pub seq: u64,
    pub scope: Vec<f32>,
    pub scope_spl: usize,
    pub scope_first: usize,
    pub stats: Stats,
    pub standard: Option<Standard>,
    pub cc_text: String,
    /// Recording status: (seconds, dropped frames, file).
    pub recording: Option<(f64, u64, String)>,
    /// Why the last recording could not start or stopped by itself (kept
    /// apart from `stats.error`, which is rewritten every frame).
    pub rec_error: Option<String>,
    /// Visualiser modules' output not yet taken by the patch bay.
    pub viz: std::collections::HashMap<u32, crate::patch::Viz>,
}

/// One screen picture (a field period of the signal; in slow motion one
/// field of the set), ready for display.
pub struct FieldImg {
    /// The screen at this picture's instant (RGBA, width*height*4: the
    /// light of the last two field periods, `Decoder::by_time`).
    pub rgba: Vec<u8>,
    pub width: usize,
    pub height: usize,
    /// Rows carrying the newest field's lines: 0 = even rows, 1 = odd rows.
    pub row_parity: u8,
    /// Per row: when its newest light was drawn, in field periods before
    /// this picture's instant (0..2; empty: not known — shown whole). See
    /// `decoder::ScreenPic`; used by the beam-scan presentation.
    pub row_age: Vec<f32>,
    pub apl: f32,
    /// Nominal field rate of the standard (59.94 / 50 Hz), or the capture
    /// rate.
    pub field_rate: f64,
    /// Lines per frame of the standard (525 / 625) and where the picture
    /// lies in a line (fraction of the line period, from 0H): for drawing
    /// the beam in slow motion.
    pub lines: u16,
    pub line_pic: [f32; 2],
    /// The field's composite samples (one field period from its start) and
    /// samples per line, for the slow-motion beam-following scope. (Shared:
    /// at normal speed every picture of a frame carries the latest field's;
    /// the TV windows carry none.)
    pub raw: Arc<Vec<f32>>,
    pub spl: usize,
    /// Half-lines from the field's start (first broad pulse) to picture row
    /// 0 (`Standard::row_base_half`), and the frame line number of the
    /// field's start.
    pub rbh: f32,
    pub line0: u16,
}

/// Fields queued for display. The display (locked to the monitor's vsync)
/// consumes them at the field rate; the simulation runs ahead and is paced
/// purely by this queue's back-pressure, so CPU jitter is absorbed here.
/// The window taking no field for this long (normally one every 17–20 ms)
/// counts as stalled: the simulation paces itself by the clock meanwhile.
const DISPLAY_STALL: Duration = Duration::from_millis(250);
/// (v0.8.125) The sound the speakers must still have buffered when the receiver gives up waiting
/// for a stalled window (ms): waiting on, they would run dry. Covers the frame the patch makes
/// next (at most a frame period, 40 ms) and the ring's fade (8 ms).
const SOUND_SPARE_MS: f64 = 60.0;

/// (v0.8.125) The latest the receiver may wait for a window (or the CRTX tube) to take a field
/// before the speakers would run short: the time their buffered sound lasts, less
/// `SOUND_SPARE_MS`. None while no sound plays (off, slow motion). (Before, only DISPLAY_STALL:
/// 250 ms of waiting against 140 ms of buffered sound — a window that took nothing for longer
/// than the sound lasted (CRTX opening or closing, a minimised window, a dialog) made an
/// under-run, and the sound 60 ms later for 10 s after: owner's hiccup logs 2026-11-12 08:13 and
/// 08:18.)
fn sound_deadline(buffered_ms: Option<f64>, from: Instant) -> Option<Instant> {
    Some(from + Duration::from_secs_f64(((buffered_ms? - SOUND_SPARE_MS) / 1e3).max(0.0)))
}

/// The speakers' buffered sound (ms), while they play (`sound_deadline`).
fn sound_left(out: Option<&AudioOut>, playing: bool) -> Option<f64> {
    out.filter(|_| playing).map(|a| a.buffered_ms() as f64)
}

/// CRTX: the tube's stream clock. Each drive source counts its own samples
/// from its start (the main receiver here; the main TV's own receiver in the
/// patch when its Composite out is patched; the free-running deflection with
/// Show picture off), and a new receiver (another standard) starts again
/// from 0: the tube's clock must only go forward, so a source change or a
/// clock going back continues one field after the last drive.
#[derive(Clone, Copy)]
struct DriveClock {
    src: u8,
    off: f64,
    last_end: f64,
}

impl Default for DriveClock {
    fn default() -> Self {
        DriveClock { src: u8::MAX, off: 0.0, last_end: f64::NAN }
    }
}

impl DriveClock {
    fn map(&mut self, src: u8, f: &mut DriveField, field_len: f64) {
        let first = f.hdrive.first().copied().unwrap_or(f.vdrive).min(f.vdrive);
        if src != self.src || (self.last_end.is_finite() && first + self.off < self.last_end - 1.0) {
            self.off = if self.last_end.is_finite() { self.last_end + field_len - first } else { 0.0 };
            self.src = src;
        }
        let o = self.off;
        if o != 0.0 {
            f.hdrive.iter_mut().for_each(|t| *t += o);
            f.vdrive += o;
            f.end += o;
            f.lines.iter_mut().for_each(|l| l.t0 += o);
        }
        self.last_end = f.end;
    }
}

pub struct DisplayQueue {
    pub q: Mutex<std::collections::VecDeque<FieldImg>>,
    pub cv: std::sync::Condvar,
    pub capacity: usize,
    /// (v0.8.126) Someone is looking (the app sets it: the main window not minimized; a TV
    /// window open, or in the grid): only then is a field dropped from the queue counted lost.
    pub watched: AtomicBool,
}

impl DisplayQueue {
    fn new(capacity: usize) -> Self {
        DisplayQueue { q: Mutex::new(Default::default()), cv: std::sync::Condvar::new(), capacity, watched: AtomicBool::new(true) }
    }
}

/// A TV shown in its own window (every TV after the first): its fields,
/// paced like the main screen's but never holding the simulation back (when
/// the window takes none, the oldest are dropped), and its receiver status.
pub struct Screen {
    pub display: DisplayQueue,
    pub status: Mutex<DecoderStatus>,
}

/// One decoded field as the display takes it (`rgba` = the woven frame
/// after this field; see `FieldImg`).
fn field_img(std: &Standard, rgba: Vec<u8>, parity: u8, apl: f32, row_age: Vec<f32>, field_rate: f64, raw: Arc<Vec<f32>>) -> FieldImg {
    // (v0.8.123) a picture of another size (held across a change of standard) goes black
    // rather than to the screen with this standard's size
    let rgba = if rgba.len() == std.width * std.height * 4 { rgba } else { [0u8, 0, 0, 255].iter().copied().cycle().take(std.width * std.height * 4).collect() };
    let row_age = if row_age.is_empty() || row_age.len() == std.height { row_age } else { Vec::new() };
    FieldImg {
        rgba,
        row_age,
        width: std.width,
        height: std.height,
        row_parity: parity,
        apl,
        field_rate,
        lines: std.lines as u16,
        line_pic: [(std.pix_start * std.fh) as f32, ((std.pix_start + std.width as f64 / std.pix_rate) * std.fh) as f32],
        raw,
        spl: std.spl,
        rbh: std.row_base_half as f32,
        line0: {
            let s525 = std.scan == crate::standard::Scan::L525;
            let second = if s525 { parity == 0 } else { parity == 1 };
            match (s525, second) {
                (true, false) => 4,
                (true, true) => 266,
                (false, false) => 1,
                (false, true) => 313,
            }
        },
    }
}

/// Weave by frame (see `receiver_loop`): a field that does not end a frame
/// shows the last complete frame, so both fields shown together belong to
/// one frame; without interlace (`alt_run` < 4) every field shows as it
/// comes.
fn weave_frames(fields: &mut [ScreenPic], scan: crate::standard::Scan, pair_buf: &mut Vec<u8>, last_par: &mut Option<u8>, alt_run: &mut u32) {
    let end_par = if scan == crate::standard::Scan::L625 { 1 } else { 0 };
    for (rgba, parity, _, age) in fields.iter_mut() {
        // (a frame is shown whole: its pictures carry no line times, so a
        // beam-scan display updates them per frame too)
        age.clear();
        // interlace is intact after 4 alternating fields in a row
        if *last_par != Some(*parity) {
            *alt_run = alt_run.saturating_add(1);
        } else {
            *alt_run = 0;
        }
        *last_par = Some(*parity);
        if *parity == end_par || *alt_run < 4 || pair_buf.len() != rgba.len() {
            pair_buf.clone_from(rgba);
        } else {
            rgba.clone_from(pair_buf);
        }
    }
}

/// The receiver of a TV in its own window (in the receiver thread).
struct ScreenRx {
    dec: Decoder,
    pace: Pacer,
    pair_buf: Vec<u8>,
    last_par: Option<u8>,
    alt_run: u32,
    screen: Arc<Screen>,
    ms: f32,
}

impl ScreenRx {
    fn new(sys: System, screen: Arc<Screen>) -> Self {
        let mut dec = Decoder::new(Standard::new(sys));
        dec.screen = true;
        // (no slow-motion beam scope in these windows)
        dec.want_raw = false;
        ScreenRx { dec, pace: Pacer::default(), pair_buf: Vec::new(), last_par: None, alt_run: 0, screen, ms: 0.0 }
    }

    /// Decode this step's frames: their fields, per frame.
    fn decode(&mut self, dec: &ParamSet, blocks: &[&Block]) -> Vec<Vec<ScreenPic>> {
        let t = Instant::now();
        self.dec.set_params(dec);
        let mut out = Vec::with_capacity(blocks.len());
        for b in blocks {
            self.dec.feed_block(b);
            self.dec.fields_raw.clear();
            out.push(std::mem::take(&mut self.dec.fields_out));
        }
        self.ms = t.elapsed().as_secs_f32() * 1e3;
        out
    }

    /// Queue decoded fields (per frame of signal) for the window: woven
    /// and paced as the main screen's.
    fn present(&mut self, frames: Vec<Vec<ScreenPic>>, status: DecoderStatus, deint: usize, speed: f64) {
        let std = &self.dec.std;
        for mut fields in frames {
            if deint == 0 && speed >= 1.0 {
                weave_frames(&mut fields, std.scan, &mut self.pair_buf, &mut self.last_par, &mut self.alt_run);
            }
            let fields = self.pace.run(fields, std.width * std.height * 4, speed >= 1.0 && self.screen.display.watched.load(Ordering::Relaxed));
            let dq = &self.screen.display;
            let mut q = dq.q.lock().unwrap();
            for (rgba, parity, apl, age) in fields {
                // the window is behind (or closed): the oldest go
                while q.len() >= dq.capacity {
                    q.pop_front();
                    // ((v0.8.126) lost when the window is being looked at)
                    if dq.watched.load(Ordering::Relaxed) {
                        crate::lost::lost(crate::lost::Place::Receiver, 1, "a TV window took no field: its oldest field dropped");
                    }
                }
                q.push_back(field_img(std, rgba, parity, apl, age, std.field_rate, Arc::default()));
            }
        }
        *self.screen.status.lock().unwrap() = status;
    }
}

/// Where a TV window's frame comes from: the main TV's signal, job k's
/// own frame f, or nowhere (its source frame is gone).
#[derive(Clone, Copy, PartialEq)]
enum Sig {
    Main,
    Own(usize, usize),
    Gone,
}

fn sig_of(sj: &[ScreenJob], i: usize, f: usize) -> Sig {
    match &sj[i].frames[f] {
        TvIn::Own(_) => Sig::Own(i, f),
        TvIn::Main => Sig::Main,
        // (a TV whose frames are all decoded is taken out before; a mix —
        // its Composite out just patched — decodes the rest itself)
        TvIn::Decoded(_) => Sig::Gone,
        TvIn::Same(id) => {
            // (the same frame counted from the end of both lists)
            let Some(k) = sj.iter().position(|j| j.id == *id) else { return Sig::Gone };
            let (ni, nk) = (sj[i].frames.len(), sj[k].frames.len());
            match (f + nk).checked_sub(ni) {
                Some(fk) if matches!(sj[k].frames[fk], TvIn::Own(_)) => Sig::Own(k, fk),
                _ => Sig::Gone,
            }
        }
    }
}

/// Same receiver settings.
fn same_params(a: &ParamSet, b: &ParamSet) -> bool {
    a.0.len() == b.0.len() && a.0.iter().zip(&b.0).all(|(x, y)| x.key == y.key && x.value == y.value)
}

/// One step's frames for a TV in its own window.
struct ScreenJob {
    id: u32,
    sys: System,
    frames: Vec<TvIn>,
    /// Its receiver settings (the TV node's own).
    dec: ParamSet,
    /// Its window is closed: nothing decoded (its signal still serves the
    /// TVs wired alike).
    hidden: bool,
}

pub enum RecordCmd {
    Start(PathBuf, crate::record::RecSettings),
    Stop,
}

pub struct Shared {
    pub record: Mutex<Option<RecordCmd>>,
    pub display: DisplayQueue,
    pub controls: Mutex<Controls>,
    pub output: Mutex<Output>,
    /// The TVs in their own windows, by node id.
    pub screens: Mutex<std::collections::HashMap<u32, Arc<Screen>>>,
    /// Seek requests (Source node id, seconds).
    pub seeks: Mutex<Vec<(u32, f64)>>,
    /// Folder-list steps from the transport bar (node, ±files).
    pub steps: Mutex<Vec<(u32, i64)>>,
    pub running: AtomicBool,
    /// Copy the receiver's frame into `Output::frame` (only the headless
    /// test reads it; the display gets its fields through the queue).
    pub want_frame: AtomicBool,
    /// Performance log: a request (seconds to record), whether one is
    /// recording, and the last result (file path or error).
    pub perf_req: Mutex<Option<f64>>,
    pub perf_active: AtomicBool,
    pub perf_msg: Mutex<Option<String>>,
    /// CRTX (v0.8.104): the running tube's drive queue, while the main TV is
    /// shown on it (the UI starts and stops it); None: the 2D screen.
    pub crtx: Mutex<Option<Arc<ntsc_crtx::Shared>>>,
    /// Latest main-TV picture for NDI / Syphon / Spout / V4L2 output.
    pub external: Arc<crate::external_io::FrameHub>,
}

impl Shared {
    pub fn new() -> Arc<Self> {
        Arc::new(Shared {
            record: Mutex::new(None),
            display: DisplayQueue::new(8),
            controls: Mutex::new(Controls::new()),
            output: Mutex::new(Output::default()),
            screens: Mutex::new(Default::default()),
            seeks: Mutex::new(Vec::new()),
            steps: Mutex::new(Vec::new()),
            running: AtomicBool::new(true),
            want_frame: AtomicBool::new(false),
            perf_req: Mutex::new(None),
            perf_active: AtomicBool::new(false),
            perf_msg: Mutex::new(None),
            crtx: Mutex::new(None),
            external: Arc::new(crate::external_io::FrameHub::default()),
        })
    }
}

/// The complete signal path for one standard. Usable headless (tests/benches).
pub struct Sim {
    /// The starting standard (top bar): modules not tied to a standards
    /// converter run in it.
    pub std: Standard,
    /// The standard the TV node receives (the receiver decodes it).
    pub tv_std: Standard,
    pub engine: Engine,
    pub dec: Decoder,
    audio_frac: f64,
    /// Headless: keep the screen picture (`screen`) as the main window
    /// shows it — the receiver's screen pictures by time (rows not redrawn
    /// fade, gradual field pairing) woven by frame as at normal speed with
    /// Weave (frame pairs) — instead of only the raw `dec.frame`.
    pub want_screen: bool,
    pub screen: Vec<u8>,
    /// weave_frames state (last frame-ending field, last parity, run of
    /// alternating fields)
    weave: (Vec<u8>, Option<u8>, u32),
}

impl Sim {
    pub fn new(sys: System) -> Self {
        let std = Standard::new(sys);
        Sim { engine: Engine::new(&std), dec: Decoder::new(std.clone()), audio_frac: 0.0, tv_std: std.clone(), std, want_screen: false, screen: Vec::new(), weave: (Vec::new(), None, 0) }
    }

    /// Number of audio samples belonging to the next frame (exact long-run rate).
    pub fn audio_len(&mut self) -> usize {
        self.audio_frac += AUDIO_RATE / self.std.frame_rate;
        let n = self.audio_frac.floor();
        self.audio_frac -= n;
        n as usize
    }

    /// Run one frame of the patch. Returns the per-node times (ms).
    pub fn run_patch(&mut self, ctl: &Controls) -> Vec<(String, f32)> {
        let na = self.audio_len();
        self.engine.slow = ctl.speed < 1.0;
        self.engine.crtx = ctl.crtx;
        self.engine.tv_sound = ctl.audio_src == 1;
        self.engine.run(&ctl.patch, na);
        if self.engine.tv_system != self.tv_std.system {
            self.tv_std = Standard::new(self.engine.tv_system);
            self.dec = Decoder::new(self.tv_std.clone());
        }
        self.engine.times.clone()
    }

    /// The main TV's receiver settings this frame: its node's, modulated
    /// when cables go into its knobs.
    pub fn main_rx(&self, ctl: &Controls) -> ParamSet {
        ctl.patch.tv_ids().first().and_then(|&id| self.engine.mod_params(id)).cloned().unwrap_or_else(|| ctl.main_rx())
    }

    /// The signal at the TV's inputs (last frame).
    pub fn block(&self) -> &Block {
        &self.engine.tv
    }

    /// Headless receive (tests): decode this frame's TV signal.
    pub fn decode(&mut self, dec_params: &ParamSet) -> bool {
        self.dec.set_params(dec_params);
        // SNAPDUMP=file (dev): the receiver's screen snapshot (with the fading
        // of lines not redrawn) of the last field, as a PPM
        let snap = std::env::var("SNAPDUMP").ok();
        self.dec.screen = snap.is_some() || self.want_screen;
        let r = self.dec.feed_block(&self.engine.tv);
        if self.want_screen {
            let (pb, lp, ar) = &mut self.weave;
            weave_frames(&mut self.dec.fields_out, self.dec.std.scan, pb, lp, ar);
            if let Some((rgba, ..)) = self.dec.fields_out.last() {
                self.screen.clone_from(rgba);
            }
        }
        if let (Some(path), Some((rgba, ..))) = (snap, self.dec.fields_out.last()) {
            let (w, h) = (self.dec.std.width, self.dec.std.height);
            let mut d = format!("P6\n{w} {h}\n255\n").into_bytes();
            d.extend(rgba.chunks(4).flat_map(|p| [p[0], p[1], p[2]]));
            let _ = std::fs::write(path, d);
        }
        if std::env::var_os("PARDUMP").is_some() {
            let p: Vec<u8> = self.dec.fields_out.iter().map(|f| f.1).collect();
            println!("  fields {:?} v_locked {} h_lock {:.2}", p, self.dec.status.v_locked, self.dec.status.h_lock_ratio);
        }
        self.dec.fields_out.clear();
        r
    }
}

pub fn spawn(shared: Arc<Shared>, notify: Box<dyn Fn() + Send>) -> std::thread::JoinHandle<()> {
    // (CRTX's tube frames into the hiccup recorder)
    // ((v0.8.126) and its fields jumped over undrawn into the lost count)
    let _ = ntsc_crtx::LOST.set(|lost, repeated| {
        crate::lost::lost(crate::lost::Place::Tube, lost, "fields jumped over undrawn (a tube frame later than two fields, or the drive resumed after a gap)");
        crate::lost::repeated(crate::lost::Place::Tube, repeated, "the tube out of drive (the simulation behind real time): the picture held");
    });
    let _ = ntsc_crtx::HICCUP.set(|k, v| {
        let kind = match k {
            0 => crate::hiccup::kind::TUBE,
            1 => crate::hiccup::kind::TUBE_COST,
            2 => crate::hiccup::kind::TUBE_CAM,
            4 => crate::hiccup::kind::TUBE_GPU,
            _ => crate::hiccup::kind::CRTX_GOV,
        };
        crate::hiccup::rec(kind, v)
    });
    std::thread::Builder::new().name("ntsc-sim".into()).spawn(move || run(shared, notify)).expect("spawn sim thread")
}

/// The sound arriving with the TV's input (stereo; silence of the frame's
/// length when nothing comes with it).
fn tv_audio(e: &Engine) -> (Vec<f32>, Vec<f32>) {
    let n = e.audio.0.len();
    let l = &e.tv.audio;
    if l.len() != n {
        return (vec![0.0; n], vec![0.0; n]);
    }
    let r = if e.tv.audio_r.len() == n { e.tv.audio_r.clone() } else { l.clone() };
    (l.clone(), r)
}

/// One frame handed from the generator/chain thread to the receiver thread.
struct Job {
    std: Standard,
    /// Module names by node id (only while a performance log records).
    titles: Vec<(u32, String)>,
    /// The signal at the main TV's inputs (all wires).
    block: Block,
    /// The other TVs (own windows): this step's frames, and every such TV
    /// in the patch (the rest are gone).
    screens: Vec<ScreenJob>,
    screen_ids: Vec<u32>,
    /// Untouched programme audio (what the speakers / recorder get).
    audio: Vec<f32>,
    audio_r: Vec<f32>,
    dec: ParamSet,
    /// The main TV's screen pictures decoded already by its own receiver
    /// (its Composite out is patched): shown instead of decoding `block`.
    main_pre: Option<crate::patch::modules::io::TvPre>,
    /// The main TV's Show picture (off: not decoded, the screen black).
    main_show: bool,
    volume: f32,
    audio_out: bool,
    deint: usize,
    cap_rate: usize,
    cap_blend: bool,
    speed: f64,
    scope_line: usize,
    scope_lines: usize,
    gen_ms: f32,
    period_ms: f32,
    stage_ms: Vec<(String, f32)>,
    node_ms: Vec<(u32, f32, bool)>,
    cable_ms: Vec<(usize, f32)>,
    node_sys: Vec<(u32, System)>,
    viz: std::collections::HashMap<u32, crate::patch::Viz>,
    source: String,
    sources: Vec<SourceInfo>,
    error: Option<String>,
    late: u64,
    fps: f32,
}

/// Two-stage pipeline: this thread runs the patch; a second thread runs the
/// receivers, audio output, recording and publishing, so consecutive frames
/// overlap on the CPU.
fn run(shared: Arc<Shared>, notify: Box<dyn Fn() + Send>) {
    let (tx, rx) = std::sync::mpsc::sync_channel::<Job>(2);
    let rshared = shared.clone();
    let receiver = std::thread::Builder::new()
        .name("ntsc-receiver".into())
        .spawn(move || receiver_loop(rshared, rx, notify))
        .expect("spawn receiver");

    crate::hiccup::note_thread("patch");
    let mut ctl = shared.controls.lock().unwrap().clone();
    let mut sim = Sim::new(ctl.system);
    let mut fps_t = Instant::now();
    let mut fps_n = 0u32;
    let mut fps = 0.0f32;
    // hiccup recorder: the Sources' total time waiting for pictures so far
    let mut vwait_prev = 0.0f64;

    while shared.running.load(Ordering::Relaxed) {
        let new_ctl = shared.controls.lock().unwrap().clone();
        if new_ctl.system != ctl.system {
            // (v0.8.125) the sound stops while the new system's simulation is built and runs its
            // first frame: an announced break, not a hiccup to buffer against
            crate::audio::expect_break(Duration::from_secs(2));
            sim = Sim::new(new_ctl.system);
            shared.display.q.lock().unwrap().clear(); // fields of the old standard
        }
        ctl = new_ctl;
        let seeks = std::mem::take(&mut *shared.seeks.lock().unwrap());
        if !seeks.is_empty() {
            shared.display.q.lock().unwrap().clear(); // drop fields from before the jump
        }
        sim.engine.seeks.extend(seeks);
        let steps = std::mem::take(&mut *shared.steps.lock().unwrap());
        if !steps.is_empty() {
            shared.display.q.lock().unwrap().clear();
        }
        sim.engine.steps.extend(steps);

        let t_work = Instant::now();
        // hiccup recorder: this thread's CPU over the run (wall ≫ CPU =
        // preempted, or waiting for rayon workers)
        let cpu0 = crate::hiccup::on().then(crate::hiccup::thread_cpu_us).flatten();
        let stage_ms = sim.run_patch(&ctl);
        // (v0.8.125) a long run's modules for the hiccup log
        if crate::hiccup::on() {
            crate::hiccup::note_long_run(crate::hiccup::at_us(t_work), t_work.elapsed().as_secs_f32() * 1e3, &stage_ms);
        }
        // the speakers / recorder get the programme audio untouched, or
        // the TV's received sound
        // (the TV's Audio input, when patched, is what they hear)
        let (audio, audio_r) = if let Some(a) = sim.engine.tv_audio_in.as_ref().filter(|a| a.0.len() == sim.engine.audio.0.len()) {
            a.clone()
        } else if ctl.audio_src == 1 {
            tv_audio(&sim.engine)
        } else {
            sim.engine.audio.clone()
        };
        let src0 = sim.engine.sources.first();
        let screens: Vec<ScreenJob> = std::mem::take(&mut sim.engine.tv_extra)
            .into_iter()
            .filter(|e| !e.2.is_empty())
            .map(|(id, sys, frames)| ScreenJob {
                id,
                sys,
                frames,
                // (this frame's, when its knobs are modulated)
                dec: sim.engine.mod_params(id).cloned().or_else(|| ctl.patch.node(id).map(|n| n.params.clone())).unwrap_or_else(decoder_params),
                // (closed window, or the TV's Show picture off)
                hidden: ctl.tv_hidden.contains(&id) || ctl.patch.node(id).is_some_and(|n| n.params.0.iter().any(|p| p.key == "show" && p.value < 0.5)),
            })
            .collect();
        let titles: Vec<(u32, String)> = if shared.perf_active.load(Ordering::Relaxed) {
            ctl.patch.nodes.iter().map(|n| (n.id, if n.title.is_empty() { crate::patch::modules::name_of(&n.kind).to_string() } else { n.title.clone() })).collect()
        } else {
            Vec::new()
        };
        let job = Job {
            titles,
            screens,
            screen_ids: sim.engine.tv_ids.iter().skip(1).copied().collect(),
            std: sim.tv_std.clone(),
            // (moved, not copied: the engine builds a new TV block every
            // frame and reads nothing of the old one but its audio)
            block: Block {
                video: std::mem::take(&mut sim.engine.tv.video),
                wires: std::mem::take(&mut sim.engine.tv.wires),
                audio: Vec::new(),
                audio_r: Vec::new(),
                audio2: None,
                video_open: sim.engine.tv.video_open,
            },
            audio,
            audio_r,
            gen_ms: t_work.elapsed().as_secs_f32() * 1e3,
            period_ms: (1000.0 / sim.tv_std.frame_rate) as f32,
            dec: sim.main_rx(&ctl),
            main_pre: sim.engine.tv_pre.take(),
            main_show: ctl.patch.tv_ids().first().and_then(|&t| ctl.patch.node(t)).is_none_or(|n| !n.params.0.iter().any(|p| p.key == "show" && p.value < 0.5)),
            volume: ctl.volume,
            audio_out: ctl.audio_out,
            deint: ctl.deint,
            cap_rate: ctl.cap_rate,
            cap_blend: ctl.cap_blend,
            speed: ctl.speed,
            scope_line: ctl.scope_line,
            scope_lines: ctl.scope_lines,
            stage_ms,
            node_ms: sim.engine.node_ms.clone(),
            cable_ms: sim.engine.cable_ms.clone(),
            node_sys: sim.engine.node_sys.clone(),
            viz: std::mem::take(&mut sim.engine.viz),
            source: src0.map(|s| s.name.clone()).unwrap_or_else(|| "(no source)".into()),
            sources: sim.engine.sources.clone(),
            error: sim.engine.sources.iter().find_map(|s| s.error.clone()),
            late: sim.engine.sources.iter().map(|s| s.late).sum(),
            fps,
        };
        let (run_us, cpu_us) = (crate::hiccup::dur_us(t_work.elapsed()), crate::hiccup::cpu_delta(cpu0, crate::hiccup::thread_cpu_us()));
        // (this frame's video-input wait: the change of the Sources' total)
        let vwait = if crate::hiccup::on() {
            let w: f64 = job.sources.iter().map(|s| s.feed.wait_ms).sum();
            let d = (w - vwait_prev).max(0.0);
            vwait_prev = w;
            (d * 1e3) as u64
        } else {
            0
        };
        // Back-pressure: with 2 frames already waiting for the receiver,
        // wait for it.
        let t_send = Instant::now();
        if tx.send(job).is_err() {
            break;
        }
        crate::hiccup::rec_at(crate::hiccup::at_us(t_work), crate::hiccup::kind::PATCH, [run_us, cpu_us, crate::hiccup::dur_us(t_send.elapsed()), vwait, 0]);

        fps_n += 1;
        let el = fps_t.elapsed().as_secs_f32();
        if el >= 1.0 {
            fps = fps_n as f32 / el;
            fps_n = 0;
            fps_t = Instant::now();
        }
        // No timer: the display consumes fields at the monitor-locked field
        // rate and back-pressure through the queues paces this thread.
    }
    drop(tx);
    let _ = receiver.join();
}

/// A recording in progress: the recorder, the file it writes, the path
/// asked for and the part number (a file holds one picture format: when
/// the size or rate changes the recording goes on in a new numbered file).
struct Rec {
    r: crate::record::Recorder,
    path: String,
    base: PathBuf,
    part: u32,
}

/// Part `part` (≥ 2) of a recording: "name_2.mp4", … (a number whose file
/// already exists is skipped).
fn rec_part(base: &std::path::Path, mut part: u32) -> (PathBuf, u32) {
    let stem = base.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = base.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_else(|| "mp4".into());
    loop {
        let p = base.with_file_name(format!("{stem}_{part}.{ext}"));
        if !p.exists() {
            return (p, part);
        }
        part += 1;
    }
}

fn receiver_loop(shared: Arc<Shared>, rx: std::sync::mpsc::Receiver<Job>, notify: Box<dyn Fn() + Send>) {
    let mut audio_out: Option<AudioOut> = None;
    let mut dec: Option<Decoder> = None;
    let mut loads: std::collections::VecDeque<f32> = std::collections::VecDeque::new();
    let mut rec: Option<Rec> = None;
    let mut rec_error: Option<String> = None;
    let mut bob_buf: Vec<u8> = Vec::new();
    // last complete frame (weave by frame pairs)
    let mut pair_buf: Vec<u8> = Vec::new();
    let mut finishing: Vec<std::thread::JoinHandle<()>> = Vec::new();
    let mut cap = Capture::default();
    let mut pace = Pacer::default();
    // the window stopped taking fields: pacing by the clock (see below)
    let mut free_run: Option<Instant> = None;
    let mut last_par: Option<u8> = None;
    let mut alt_run = 0u32;
    let mut screens: std::collections::HashMap<u32, ScreenRx> = Default::default();
    // CRTX: the drive's stream clock (one that only goes forward: see
    // `DriveClock`) and its free-run state (the tube not taking drive)
    let mut drive_clock = DriveClock::default();
    let mut crt_free: Option<Instant> = None;
    let mut was_crt = false;
    let mut perf: Option<crate::perflog::PerfLog> = None;
    // (dev: NTSC_PERFLOG=<seconds>[@<start after s>] records one log)
    let mut dev_log: Option<(f64, f64)> = std::env::var("NTSC_PERFLOG").ok().and_then(|v| {
        let (a, b) = v.split_once('@').unwrap_or((v.as_str(), "0"));
        Some((a.parse().ok()?, b.parse().unwrap_or(0.0)))
    });
    let t_start = Instant::now();
    // hiccup recorder: end of the last frame's work (the wait for the next
    // job is measured from here)
    crate::hiccup::note_thread("receiver");
    let mut t_idle = Instant::now();
    while let Ok(mut job) = rx.recv() {
        let t_frame = Instant::now();
        let recv_wait = t_frame - t_idle;
        if let Some((secs, at)) = dev_log {
            if t_start.elapsed().as_secs_f64() >= at {
                *shared.perf_req.lock().unwrap() = Some(secs);
                dev_log = None;
            }
        }
        if perf.is_none() {
            if let Some(secs) = shared.perf_req.lock().unwrap().take() {
                perf = Some(crate::perflog::PerfLog::new(secs));
                shared.perf_active.store(true, Ordering::Relaxed);
                *shared.perf_msg.lock().unwrap() = Some("recording…".into());
            }
        }
        // the TVs in their own windows: gone ones dropped, new ones made
        // (a new receiver when its standard changes)
        {
            let mut sh = shared.screens.lock().unwrap();
            sh.retain(|id, _| job.screen_ids.contains(id));
            screens.retain(|id, _| job.screen_ids.contains(id));
            for j in &job.screens {
                if screens.get(&j.id).is_none_or(|r| r.dec.std.system != j.sys) {
                    let sc = Arc::new(Screen { display: DisplayQueue::new(8), status: Mutex::new(DecoderStatus::default()) });
                    sh.insert(j.id, sc.clone());
                    screens.insert(j.id, ScreenRx::new(j.sys, sc));
                }
            }
        }
        if dec.as_ref().map(|d| d.std.system) != Some(job.std.system) {
            dec = Some(Decoder::new(job.std.clone()));
            // (v0.8.123) a new standard: nothing held from the old one may reach the screen —
            // the pacer repeated its last picture, the capture card blended with its own, while
            // the new receiver had none yet (a VCR locking up), and the window made a texture
            // of the new size from the old picture: the app crashed (epaint's size assertion)
            pace = Pacer::default();
            cap = Capture::default();
            pair_buf.clear();
            last_par = None;
            alt_run = 0;
        }
        let d = dec.as_mut().unwrap();
        d.screen = true;
        // (always: fields queued before slowing down need it too)
        d.want_raw = true;
        // screen pictures by time (one per field period of the signal); in
        // slow motion one per set field (the beam draws each)
        d.by_time = job.speed >= 1.0;
        // CRTX: the main TV's picture goes to the tube as drive; the 2D screen
        // work stops unless recording or live video output needs its pictures
        let crt = shared.crtx.lock().unwrap().clone();
        d.want_drive = crt.is_some();
        let live_video = shared.external.enabled();
        d.picture = crt.is_none() || rec.is_some() || live_video;
        if crt.is_some() != was_crt {
            was_crt = crt.is_some();
            // (the 2D screen's queued pictures are stale either way)
            shared.display.q.lock().unwrap().clear();
            shared.display.cv.notify_all();
            d.drive_out.clear();
        }
        let t = Instant::now();
        let dec_cpu0 = crate::hiccup::on().then(crate::hiccup::thread_cpu_us).flatten();
        d.set_params(&job.dec);
        let pal = job.std.scan == crate::standard::Scan::L625;
        // recorded at the capture rate
        let rec_rate = capture_rate(job.cap_rate).unwrap_or(job.std.field_rate);
        if let Some(cmd) = shared.record.lock().unwrap().take() {
            if let Some(c) = rec.take() {
                finishing.push(c.r.stop());
            }
            if let RecordCmd::Start(path, set) = cmd {
                rec_error = None;
                match crate::record::Recorder::start(&path, job.std.width, job.std.height, rec_rate, pal, &set) {
                    Ok(r) => rec = Some(Rec { r, path: path.display().to_string(), base: path, part: 1 }),
                    Err(e) => rec_error = Some(e),
                }
            }
        }
        // the picture size / rate / colour system changed (standard or
        // capture rate): this file is finished, the recording goes on in
        // the next numbered one
        if rec.as_ref().is_some_and(|c| (c.r.width, c.r.height, c.r.pal) != (job.std.width, job.std.height, pal) || c.r.fps != rec_rate) {
            let c = rec.take().unwrap();
            let set = c.r.set.clone();
            finishing.push(c.r.stop());
            let (path, part) = rec_part(&c.base, c.part + 1);
            match crate::record::Recorder::start(&path, job.std.width, job.std.height, rec_rate, pal, &set) {
                Ok(r) => rec = Some(Rec { r, path: path.display().to_string(), base: c.base, part }),
                Err(e) => rec_error = Some(e),
            }
        }
        // ffmpeg died (encoder / disk error): stop and say why
        if let Some(e) = rec.as_mut().and_then(|c| c.r.failed()) {
            rec_error = Some(e);
            finishing.push(rec.take().unwrap().r.stop());
        }
        // the main receiver here, the other TVs' receivers alongside it on
        // the worker threads
        let mut done = false;
        // (the main TV's captions as its own receiver decoded them, see main_pre)
        let mut main_cc: Option<String> = None;
        // (CRTX: the drive came from the main TV's own receiver in the patch)
        let mut pre_used = false;
        {
            let mut sj = std::mem::take(&mut job.screens);
            let (deint, speed) = (job.deint, job.speed);
            // TVs whose own receiver (in the patch: their Composite out is
            // patched) already decoded every frame: those pictures, no
            // second decode
            let mut pre: Vec<Option<(Vec<Vec<ScreenPic>>, DecoderStatus)>> = sj
                .iter_mut()
                .map(|j| {
                    if j.hidden || j.frames.is_empty() || !j.frames.iter().all(|f| matches!(f, TvIn::Decoded(_))) {
                        return None;
                    }
                    let mut st = DecoderStatus::default();
                    let fr = std::mem::take(&mut j.frames)
                        .into_iter()
                        .map(|f| match f {
                            TvIn::Decoded(p) => {
                                st = p.status;
                                p.fields
                            }
                            _ => Vec::new(),
                        })
                        .collect();
                    Some((fr, st))
                })
                .collect();
            let sj = sj;
            // A TV fed what another receiver gets (wired alike: same
            // standard and signal; and the same settings — a monitor wall on
            // one feed) shows that one's pictures: one decode for all of
            // them. `lead[i]`: None = decodes itself, Some(MAIN) = the main
            // TV's pictures, Some(k) = TV window k's.
            const MAIN: usize = usize::MAX;
            // (a closed window: no decode, no pictures)
            const SKIP: usize = usize::MAX - 1;
            // (decoded already: `pre`)
            const PRE: usize = usize::MAX - 2;
            let sigs: Vec<Vec<Sig>> = (0..sj.len()).map(|i| (0..sj[i].frames.len()).map(|f| sig_of(&sj, i, f)).collect()).collect();
            let mut lead: Vec<Option<usize>> = Vec::with_capacity(sj.len());
            for (i, j) in sj.iter().enumerate() {
                let l = if j.hidden {
                    Some(SKIP)
                } else if pre[i].is_some() {
                    Some(PRE)
                } else if job.main_show && sigs[i] == [Sig::Main] && same_params(&j.dec, &job.dec) {
                    Some(MAIN)
                } else {
                    (0..i).find(|&k| lead[k].is_none() && sj[k].sys == j.sys && sigs[k] == sigs[i] && !sigs[i].contains(&Sig::Gone) && same_params(&sj[k].dec, &j.dec))
                };
                lead.push(l);
            }
            // the signal of each frame a TV decodes itself
            let inputs: Vec<Vec<&Block>> = sigs
                .iter()
                .map(|ss| {
                    ss.iter()
                        .filter_map(|s| match *s {
                            Sig::Main => Some(&job.block),
                            Sig::Own(k, f) => match &sj[k].frames[f] {
                                TvIn::Own(b) => Some(b),
                                _ => None,
                            },
                            Sig::Gone => None,
                        })
                        .collect()
                })
                .collect();
            let mut by_id: std::collections::HashMap<u32, &mut ScreenRx> = screens.iter_mut().map(|(k, v)| (*k, v)).collect();
            let mut rxs: Vec<Option<&mut ScreenRx>> = sj.iter().map(|j| by_id.remove(&j.id)).collect();
            let mut decoded: Vec<Option<Vec<Vec<ScreenPic>>>> = (0..sj.len()).map(|_| None).collect();
            let main_block = &job.block;
            let main_pre = job.main_pre.take();
            let pre_used = &mut pre_used;
            let main_cc = &mut main_cc;
            rayon::scope(|sc| {
                for (i, (r, out)) in rxs.iter_mut().zip(decoded.iter_mut()).enumerate() {
                    if let (Some(r), None) = (r.as_mut(), lead[i]) {
                        let (dec, inp) = (&sj[i].dec, &inputs[i]);
                        sc.spawn(move |_| *out = Some(r.decode(dec, inp)));
                    }
                }
                if let Some(p) = main_pre.filter(|_| job.main_show) {
                    // (decoded already by the main TV's own receiver: its
                    // Composite out is patched)
                    done = !p.fields.is_empty();
                    d.fields_out.extend(p.fields);
                    d.fields_raw.extend(p.raws);
                    d.status = p.status;
                    *main_cc = Some(p.cc);
                    // (CRTX: the drive this receiver made, on its own clock)
                    if d.want_drive {
                        d.drive_out.extend(p.drive);
                        *pre_used = true;
                    }
                } else if job.main_show {
                    done = d.feed_block(main_block);
                } else {
                    // Show picture off: no decode, a black field (the
                    // screen and its pacing keep going)
                    let par = d.fields_out.last().map_or(0, |f| f.1 ^ 1);
                    d.fields_out.push((vec![0u8; job.std.width * job.std.height * 4], par, 0.0, Vec::new()));
                    done = true;
                }
            });
            // (the main TV's fields as decoded, before its own weave / pacing)
            let main_f = lead.contains(&Some(MAIN)).then(|| d.fields_out.clone());
            let mut status: Vec<DecoderStatus> = rxs.iter().map(|r| r.as_ref().map(|r| r.dec.status).unwrap_or_default()).collect();
            for (i, p) in pre.iter_mut().enumerate() {
                if let Some((fr, st)) = p.take() {
                    decoded[i] = Some(fr);
                    status[i] = st;
                }
            }
            let main_st = d.status;
            for (r, l) in rxs.iter_mut().zip(&lead) {
                if let (Some(r), Some(SKIP)) = (r.as_mut(), l) {
                    r.ms = 0.0;
                }
            }
            // the windows' fields woven, paced and queued, side by side:
            // first the TVs showing another's pictures (copied from them),
            // then those showing their own
            // ((v0.8.157) only with TV windows: without, both scopes spawned nothing and cost
            // a hand-over to the pool and back each frame. The main TV's fields go to the
            // windows showing them in an `Arc`: the last one to take them takes the Vec itself
            // instead of a copy — the same fields either way)
            if !rxs.is_empty() {
                let main_f = std::sync::Arc::new(main_f);
                rayon::scope(|sc| {
                    for (i, r) in rxs.iter_mut().enumerate() {
                        let (Some(r), Some(l)) = (r.as_mut(), lead[i].filter(|&l| l != SKIP && l != PRE)) else { continue };
                        let (dec, main_f, st) = (&decoded, main_f.clone(), if l == MAIN { main_st } else { status[l] });
                        sc.spawn(move |_| {
                            let frames = if l == MAIN { vec![std::sync::Arc::try_unwrap(main_f).unwrap_or_else(|a| (*a).clone()).unwrap_or_default()] } else { dec[l].clone().unwrap_or_default() };
                            r.ms = 0.0;
                            r.present(frames, st, deint, speed);
                        });
                    }
                    drop(main_f);
                });
                rayon::scope(|sc| {
                    for (i, (r, out)) in rxs.iter_mut().zip(decoded.iter_mut()).enumerate() {
                        let (Some(r), None | Some(PRE)) = (r.as_mut(), lead[i]) else { continue };
                        if lead[i] == Some(PRE) {
                            r.ms = 0.0;
                        }
                        let st = status[i];
                        sc.spawn(move |_| r.present(out.take().unwrap_or_default(), st, deint, speed));
                    }
                });
            }
        }
        // Weave by frame: the picture changes only when the field that ends
        // a frame arrives, so both fields shown together belong to the same
        // frame (progressive sources show no combing; output still 59.94/50
        // updates per second, each frame twice). The frame-ending field is
        // the decoder's parity 0 on 525 lines, 1 on 625 (measured with a
        // moving progressive source); a disturbed signal can swap it, like a
        // real field-dominance error.
        // (slow motion shows each field as the beam draws it: no pairing)
        // Without interlace (an unlocked V oscillator, a broken signal) the
        // field parity stops alternating: then there are no frames to pair
        // and every field is shown as it comes, as a CRT would.
        if job.deint == 0 && job.speed >= 1.0 {
            weave_frames(&mut d.fields_out, job.std.scan, &mut pair_buf, &mut last_par, &mut alt_run);
        }
        // Display pacing: the screen gets exactly the signal's field rate
        // (2 pictures per frame of signal), whatever the receiver's V
        // oscillator does. The receiver makes its pictures by time (one per
        // field period of the signal, each the light of the lines drawn in
        // the two field periods before it: `Decoder::by_time`), so an
        // unlocked V oscillator running slow or fast still gives a new
        // picture every field, the roll moving on each (as a camera at the
        // display rate filming a rolling CRT sees it; before v0.8.96 one
        // picture per set field: the pacer repeated / dropped, a stutter).
        // The pacer is the safety net (start-up, no signal, late pictures),
        // and the simulation is not slowed down or sped up by the receiver.
        // (slow motion: the beam takes each field as it comes, no pacing or
        // capture conversion; the fields keep their composite for the scope)
        let slow = job.speed < 1.0;
        let raws_v = std::mem::take(&mut d.fields_raw);
        // (at normal speed the paced pictures no longer map 1:1 to fields:
        // they carry the latest field's composite)
        let mut raws = raws_v.into_iter();
        let raw_last: Arc<Vec<f32>> = if slow { Arc::default() } else { Arc::new(raws.next_back().unwrap_or_default()) };
        // (CRTX with neither recording nor live output: no 2D pictures to pace or convert)
        let pic2d = crt.is_none() || rec.is_some() || live_video;
        if !pic2d {
            d.fields_out.clear();
            pace = Pacer::default();
        } else if !slow {
            let fields = std::mem::take(&mut d.fields_out);
            // ((v0.8.126) counted with the picture in sight — the main window's, or the
            // recording's)
            let count = rec.is_some() || (crt.is_none() && shared.display.watched.load(Ordering::Relaxed));
            d.fields_out = pace.run(fields, job.std.width * job.std.height * 4, count);
        } else if d.fields_out.is_empty() {
            // slow motion, nothing drawn this frame (no sync): the held /
            // black picture keeps the display — and so the simulation —
            // paced
            d.fields_out = pace.run(Vec::new(), job.std.width * job.std.height * 4, false);
        }
        // the capture card: pictures at the capture rate
        let pic_rate = match capture_rate(job.cap_rate).filter(|_| !slow && pic2d) {
            Some(rate) => {
                let f = std::mem::take(&mut d.fields_out);
                let count = rec.is_some() || (crt.is_none() && shared.display.watched.load(Ordering::Relaxed));
                d.fields_out = cap.convert(f, job.std.field_rate, rate, job.cap_blend, count);
                rate
            }
            None => {
                cap = Capture::default();
                job.std.field_rate
            }
        };
        if let Some(Rec { r, .. }) = rec.as_mut() {
            r.push_audio(&job.audio, &job.audio_r);
        }
        for (rgba, parity, ..) in &d.fields_out {
            if rec.is_none() && !live_video {
                break;
            }
            let pixels = if job.deint == 1 {
                crate::record::bob_rgba(rgba, job.std.width, job.std.height, *parity, &mut bob_buf);
                &bob_buf
            } else {
                rgba
            };
            if live_video {
                shared.external.publish_rgba(pixels, job.std.width, job.std.height);
            }
            if let Some(Rec { r, .. }) = rec.as_mut() {
                r.push_video(pixels);
            }
        }
        let dec_ms = t.elapsed().as_secs_f32() * 1e3;
        let (dec_us, dec_cpu) = (crate::hiccup::dur_us(t.elapsed()), crate::hiccup::cpu_delta(dec_cpu0, crate::hiccup::thread_cpu_us()));
        // The patch thread and this receiver thread work at the same time
        // (frame n+1's patch while frame n is received): frames are late
        // when either one takes longer than a frame period. (Each one's
        // time already includes waiting for cores the other uses.)
        let load = job.gen_ms.max(dec_ms) / job.period_ms * 100.0;
        if loads.len() >= 60 {
            loads.pop_front();
        }
        loads.push_back(load);
        let load_avg = loads.iter().sum::<f32>() / loads.len() as f32;
        let load_peak = loads.iter().cloned().fold(0.0, f32::max);
        if let Some(pl) = perf.as_mut() {
            let sm: Vec<(u32, f32)> = screens.iter().map(|(id, r)| (*id, r.ms)).collect();
            pl.add(job.std.name, job.period_ms, job.gen_ms, dec_ms, load, &job.node_ms, &sm, &job.titles, &job.sources);
            if pl.done() {
                let msg = match perf.take().unwrap().write() {
                    Ok(p) => format!("written: {p}"),
                    Err(e) => format!("could not write: {e}"),
                };
                shared.perf_active.store(false, Ordering::Relaxed);
                *shared.perf_msg.lock().unwrap() = Some(msg);
            }
        }
        // The window (its presenter runs on the UI thread, at the monitor's
        // refresh) takes the fields, and its queue being full is what paces
        // the simulation. When it takes none for DISPLAY_STALL — a modal file
        // dialog, a window being moved or resized on Windows, a minimised
        // window — the simulation must not stop with it (the sound, the
        // recorder go on): it paces itself by the clock at the picture rate
        // and drops the window's oldest field. When the window takes fields
        // again, it paces as before.
        let period = Duration::from_secs_f64(1.0 / (pic_rate * job.speed.max(0.05)).max(1.0));
        // hiccup recorder: time blocked on the full queue, depth, fields
        let (mut bp, mut depth, mut nf) = (Duration::ZERO, 0u64, 0u64);
        if let Some(cx) = crt.as_ref() {
            // CRTX: the 2D pictures (made only for the recorder) go no further
            d.fields_out.clear();
            let mut drive = std::mem::take(&mut d.drive_out);
            let std = &job.std;
            let (field_len, spl) = (std.samples_per_field(), std.spl as f64);
            if drive.is_empty() && !job.main_show {
                // Show picture off: no decode — the set's deflection runs on
                // free (nominal H and V drive), the guns black
                let t0 = if drive_clock.last_end.is_finite() { drive_clock.last_end } else { 0.0 };
                for k in 0..2 {
                    let v = t0 + k as f64 * field_len;
                    let hdrive = (0..).map(|i| v + i as f64 * spl).take_while(|&t| t < v + field_len).collect();
                    drive.push(DriveField { hdrive, vdrive: v, lines: Vec::new(), end: v + field_len });
                }
            }
            let src = if !job.main_show { 2 } else if pre_used { 1 } else { 0 };
            let timing = ntsc_crtx::crt_core::Timing { fs: std.fs, fh: std.fh, field_rate: std.field_rate };
            // (one field per this period while the tube takes none)
            let field_period = Duration::from_secs_f64(1.0 / (std.field_rate * job.speed.max(0.05)).max(1.0));
            for mut f in drive {
                drive_clock.map(src, &mut f, field_len);
                let dq = &cx.drive;
                let mut q = dq.q.lock().unwrap();
                let t_wait = Instant::now();
                let sound = sound_deadline(sound_left(audio_out.as_ref(), job.audio_out && job.speed >= 1.0), t_wait);
                // The tube takes the drive in real time: its queue full is
                // what paces the simulation, as the 2D window's. While it
                // takes none (starting: calibration, shaders; a rebuild; a
                // stall over DISPLAY_STALL) the simulation runs on by the
                // clock and the oldest field goes.
                let mut dropped = false;
                while q.len() >= dq.cap() && shared.running.load(Ordering::Relaxed) {
                    let consuming = cx.consuming.load(Ordering::Relaxed);
                    let now = Instant::now();
                    // (how long the tube may take to make room: DISPLAY_STALL,
                    // or once stalled, until the clock's next field)
                    let limit = match crt_free {
                        // (and never past the speakers' sound: `sound_deadline`)
                        None => sound.map_or(t_wait + DISPLAY_STALL, |s| s.min(t_wait + DISPLAY_STALL)),
                        Some(t) => t.max(now - Duration::from_millis(500)),
                    };
                    if consuming && now < limit {
                        q = dq.cv.wait_timeout(q, (limit - now).min(Duration::from_millis(50))).unwrap().0;
                        continue;
                    }
                    // not taking drive, or stalled: a field per period by the
                    // clock, the oldest dropped
                    let next = crt_free.map_or(now, |t| t.max(now - Duration::from_millis(500)));
                    drop(q);
                    if next > now {
                        std::thread::sleep(next - now);
                    }
                    let engaged = crt_free.is_none();
                    if engaged {
                        crate::hiccup::rec(crate::hiccup::kind::FREERUN, [1, 0, 0, 0, 0]);
                    }
                    crt_free = Some(next + field_period);
                    q = dq.q.lock().unwrap();
                    if q.len() >= dq.cap() {
                        q.pop_front();
                        dropped = true;
                        // ((v0.8.126) a loss while the tube was taking drive; not taking it — CRTX
                        // starting, rebuilding, closing — nothing is shown anyway)
                        if consuming {
                            let what = if engaged {
                                format!("the CRTX tube took no field for {:.0} ms: its oldest field dropped", t_wait.elapsed().as_secs_f64() * 1e3)
                            } else {
                                "the CRTX tube still behind (the receiver on at the field rate): its oldest field dropped".to_string()
                            };
                            crate::lost::lost(crate::lost::Place::Drive, 1, &what);
                        }
                    }
                }
                bp += t_wait.elapsed();
                if crt_free.is_some() && !dropped && cx.consuming.load(Ordering::Relaxed) {
                    crt_free = None; // the tube takes drive again
                    crate::hiccup::rec(crate::hiccup::kind::FREERUN, [0, 0, 0, 0, 0]);
                }
                q.push_back(ntsc_crtx::Packet { timing, field: f });
                (depth, nf) = (q.len() as u64, nf + 1);
            }
        } else {
            crt_free = None;
            drive_clock = DriveClock::default();
        }
        for (rgba, parity, apl, age) in d.fields_out.drain(..) {
            let dq = &shared.display;
            let mut q = dq.q.lock().unwrap();
            let t_wait = Instant::now();
            // (never past the speakers' sound: `sound_deadline`)
            let limit = sound_deadline(sound_left(audio_out.as_ref(), job.audio_out && job.speed >= 1.0), t_wait).map_or(t_wait + DISPLAY_STALL, |s| s.min(t_wait + DISPLAY_STALL));
            let mut dropped = false;
            while q.len() >= dq.capacity && shared.running.load(Ordering::Relaxed) {
                let now = Instant::now();
                if free_run.is_none() && now < limit {
                    q = dq.cv.wait_timeout(q, (limit - now).min(Duration::from_millis(50))).unwrap().0;
                    continue;
                }
                // stalled window: at most one field per period, by the clock
                let now = Instant::now();
                let next = free_run.map_or(now, |t| t.max(now - Duration::from_millis(500)));
                drop(q);
                if next > now {
                    std::thread::sleep(next - now);
                }
                let engaged = free_run.is_none();
                if engaged {
                    crate::hiccup::rec(crate::hiccup::kind::FREERUN, [1, 0, 0, 0, 0]);
                }
                free_run = Some(next + period);
                q = dq.q.lock().unwrap();
                if q.len() >= dq.capacity {
                    q.pop_front();
                    dropped = true;
                    // ((v0.8.126) lost when the window is being looked at: minimized, it takes
                    // none, and none is seen)
                    if dq.watched.load(Ordering::Relaxed) {
                        let what = if engaged {
                            format!("the window took no field for {:.0} ms: its oldest field dropped", t_wait.elapsed().as_secs_f64() * 1e3)
                        } else {
                            "the window still behind (the receiver on at the field rate): its oldest field dropped".to_string()
                        };
                        crate::lost::lost(crate::lost::Place::Receiver, 1, &what);
                    }
                }
            }
            bp += t_wait.elapsed();
            // the window takes fields again: this one found its place without a field dropped
            // ((v0.8.128) as the CRTX tube's drive: it waited for two places free, and a window
            // taking at the field rate from a queue the receiver refills at once never leaves
            // two — one stall kept it free-running for good, its clock dropping a field whenever
            // the window's take came after it: the owner's LaserDisc patch, 2–4 a second for
            // minutes, and the speakers' sound bunched)
            if free_run.is_some() && !dropped {
                free_run = None;
                crate::hiccup::rec(crate::hiccup::kind::FREERUN, [0, 0, 0, 0, 0]);
            }
            let raw = if slow { Arc::new(raws.next().unwrap_or_default()) } else { raw_last.clone() };
            q.push_back(field_img(&job.std, rgba, parity, apl, age, pic_rate, raw));
            (depth, nf) = (q.len() as u64, nf + 1);
        }
        crate::hiccup::rec_at(crate::hiccup::at_us(t_frame), crate::hiccup::kind::RX, [crate::hiccup::dur_us(recv_wait), dec_us, crate::hiccup::dur_us(bp), dec_cpu, depth.min(255) + 256 * nf]);
        if job.audio_out && audio_out.is_none() {
            audio_out = AudioOut::new().ok();
        } else if !job.audio_out {
            audio_out = None;
        }
        // (CRTX's RTX sound: the speakers play)
        ntsc_crtx::sound::SPEAKERS.store(audio_out.is_some() && job.speed >= 1.0, Ordering::Relaxed);
        // (silent in slow motion: there is no sound to play at that speed)
        if let Some(out) = audio_out.as_ref().filter(|_| job.speed >= 1.0) {
            out.set_volume(job.volume);
            out.push_stereo(&job.audio, &job.audio_r);
        }
        {
            let mut o = shared.output.lock().unwrap();
            let std = &job.std;
            if done || o.width != std.width || o.height != std.height {
                o.frame.clear();
                if shared.want_frame.load(Ordering::Relaxed) {
                    o.frame.extend_from_slice(&d.frame);
                }
                o.width = std.width;
                o.height = std.height;
                o.seq += 1;
            }
            let spl = std.spl;
            let nl = job.scope_lines.clamp(1, 32);
            let first = job.scope_line.clamp(1, std.lines);
            o.scope.clear();
            for i in 0..nl {
                let l = (first - 1 + i) % std.lines;
                o.scope.extend_from_slice(&job.block.video[l * spl..(l + 1) * spl]);
            }
            o.scope_spl = spl;
            o.scope_first = first;
            o.cc_text = main_cc.take().unwrap_or_else(|| d.cc_text().to_string());
            o.recording = rec.as_ref().map(|c| (c.r.seconds(), c.r.dropped, c.path.clone()));
            o.rec_error.clone_from(&rec_error);
            for (id, z) in job.viz {
                crate::patch::merge_viz(&mut o.viz, id, z);
            }
            o.stats = Stats {
                chain_ms: job.stage_ms.iter().map(|s| s.1).sum(),
                decode_ms: dec_ms,
                stage_ms: job.stage_ms,
                node_ms: job.node_ms,
                cable_ms: job.cable_ms,
                node_sys: job.node_sys,
                fps: job.fps,
                late_frames: job.late,
                status: d.status,
                source: job.source,
                sources: job.sources,
                screen_ms: screens.iter().map(|(id, r)| (*id, r.ms)).collect(),
                error: job.error,
                msps: (std.fs / 1e6) as f32,
                audio_ms: audio_out.as_ref().map(|a| a.buffered_ms()).unwrap_or(0.0),
                audio_target_ms: audio_out.as_ref().map(|a| a.health().0).unwrap_or(0.0),
                audio_dropouts: audio_out.as_ref().map(|a| a.health().1).unwrap_or(0),
                load_avg,
                load_peak,
            };
            if o.standard.as_ref().map(|s| s.system) != Some(std.system) {
                o.standard = Some(std.clone());
            }
        }
        notify();
        t_idle = Instant::now();
    }
    // finish any recording before the process exits
    if let Some(c) = rec.take() {
        finishing.push(c.r.stop());
    }
    for h in finishing {
        let _ = h.join();
    }
}

#[cfg(test)]
mod capture_tests {
    use super::{Capture, Pacer, ScreenPic};

    fn f(i: usize) -> ScreenPic {
        (vec![(i % 256) as u8], (i % 2) as u8, 0.0, Vec::new())
    }

    /// Display pacing: a locked receiver (2 fields per frame, with a field
    /// now and then landing in the next frame) passes 1:1, in order, no
    /// repeats; a slow / fast V oscillator still gives 2 per frame on
    /// average.
    #[test]
    fn pacer_keeps_field_rate() {
        let mut p = Pacer::default();
        let mut out = Vec::new();
        let mut k = 0;
        for j in 0..300 {
            // jitter: frame 50 gets 1 field, frame 51 gets 3
            let m = match j {
                0 => 1,
                50 => 1,
                51 => 3,
                _ => 2,
            };
            out.extend(p.run((0..m).map(|_| {
                k += 1;
                f(k - 1)
            }).collect(), 4, false));
        }
        let ids: Vec<u8> = out.iter().map(|x| x.0[0]).collect();
        let want: Vec<u8> = (0..k).map(|i| (i % 256) as u8).collect();
        assert_eq!(ids, want, "locked: every field once, in order");
        for (rate, name) in [(58.7f64, "slow"), (71.0, "fast")] {
            let mut p = Pacer::default();
            let (mut acc, mut k, mut n) = (0.0f64, 0usize, 0usize);
            for _ in 0..600 {
                acc += rate / 29.97;
                let m = acc.floor() as usize;
                acc -= m as f64;
                n += p.run((0..m).map(|_| {
                    k += 1;
                    f(k)
                }).collect(), 4, false).len();
            }
            assert!((n as i64 - 1200).abs() <= 3, "{name}: {n} pictures for 600 frames");
        }
        // no signal ever decoded: black, still 2 per frame (it paces the
        // simulation)
        let mut p = Pacer::default();
        let n: usize = (0..100).map(|_| p.run(Vec::new(), 8, false).len()).sum();
        // (the hold starts after the normal one-field jitter allowance)
        assert!((196..=200).contains(&n), "no fields ever: {n} pictures for 100 frames");
    }

    /// 10 s of 59.94 fields captured at 25 fps: 250 pictures, each the
    /// field current at its time (drop / repeat), or a mix (blend).
    #[test]
    fn capture_rate_conversion() {
        let fr = 60000.0 / 1001.0;
        let n = (10.0 * fr) as usize;
        for blend in [false, true] {
            let mut c = Capture::default();
            let mut out = Vec::new();
            for k in 0..n / 2 {
                let f = |i: usize| (vec![(i % 256) as u8; 4], (i % 2) as u8, 0.0f32, vec![0.5f32]);
                out.extend(c.convert(vec![f(2 * k), f(2 * k + 1)], fr, 25.0, blend, false));
            }
            let want = (n as f64 / fr * 25.0).ceil() as usize;
            assert!((out.len() as i64 - want as i64).abs() <= 2, "{} vs {want}", out.len());
            // (a frame grabber's pictures: no line times, shown whole)
            assert!(out.iter().all(|p| p.3.is_empty()), "capture pictures kept row ages");
            if !blend {
                for (j, p) in out.iter().enumerate() {
                    let field = ((j as f64 / 25.0) * fr + 1e-9).floor() as usize;
                    assert_eq!(p.0[0], (field % 256) as u8, "picture {j}");
                }
            }
        }
    }

    /// (v0.8.126) The capture card's drop / repeat counted beyond its steady step: a minute of
    /// 59.94 fields at 60 pictures a second repeats 3.6 fields (one every 16.7 s), none lost; at
    /// 29.97 (two fields a picture, exactly) none either way; a blend none. (The only test that
    /// counts at `Place::Capture`: the differences are this test's.)
    #[test]
    fn capture_counts_its_drops_and_repeats() {
        let fr = 60000.0 / 1001.0;
        let at = || crate::lost::counts()[crate::lost::Place::Capture as usize];
        for (rate, blend, want) in [(60.0, false, 3..=4), (30000.0 / 1001.0, false, 0..=0), (60.0, true, 0..=0)] {
            let before = at();
            let mut c = Capture::default();
            let f = |i: usize| (vec![(i % 256) as u8; 4], (i % 2) as u8, 0.0f32, Vec::new());
            for k in 0..(60.0 * fr / 2.0) as usize {
                c.convert(vec![f(2 * k), f(2 * k + 1)], fr, rate, blend, true);
            }
            let after = at();
            let (lost, rep) = (after.0 - before.0, after.1 - before.1);
            assert_eq!(lost, 0, "{rate} blend {blend}");
            assert!(want.contains(&rep), "{rate} blend {blend}: {rep} repeated");
        }
    }
}

#[cfg(test)]
mod screen_tests {
    use super::*;

    /// Nobody takes the main window's fields (its presenter stalled: a
    /// modal file dialog): the simulation goes on, paced at real time
    /// (about 30 frames a second), instead of stopping with a full queue.
    /// CRTX (v0.8.104): with a tube attached the main TV's drive goes to
    /// its queue — one packet per set field, on a stream clock that only
    /// goes forward, the H drive a line apart — the 2D display gets nothing,
    /// and the queue paces the simulation: a tube taking a field period of
    /// drive per field period holds it to real time; a tube taking none
    /// (starting up) does not stop it (the oldest fields go, about real time).
    #[test]
    fn crtx_drive_paces_the_simulation() {
        let sh = Shared::new();
        let std = Standard::new(System::NtscM);
        sh.controls.lock().unwrap().patch = crate::patch::default_patch(&std);
        sh.controls.lock().unwrap().crtx = true;
        let tube = Arc::new(ntsc_crtx::Shared {
            drive: ntsc_crtx::DriveQueue::new(8),
            settings: Mutex::new(ntsc_crtx::Settings::default()),
            status: Mutex::new(Default::default()),
            frame: Mutex::new(None),
            spare: Mutex::new(Vec::new()),
            running: AtomicBool::new(true),
            consuming: AtomicBool::new(false),
            seq: Default::default(),
            finished: Default::default(),
        });
        *sh.crtx.lock().unwrap() = Some(tube.clone());
        let h = spawn(sh.clone(), Box::new(|| {}));
        let seq = || sh.output.lock().unwrap().seq;
        // not consuming (the tube starting): the simulation runs on
        std::thread::sleep(Duration::from_millis(1500));
        let (a, t) = (seq(), Instant::now());
        std::thread::sleep(Duration::from_millis(2000));
        let fps_free = (seq() - a) as f64 / t.elapsed().as_secs_f64();
        assert!(tube.drive.q.lock().unwrap().len() <= 8);
        // consuming at a field per field period: real time
        tube.consuming.store(true, Ordering::Relaxed);
        let period = Duration::from_secs_f64(1.0 / std.field_rate);
        let t0 = Instant::now();
        let mut got: Vec<ntsc_crtx::Packet> = Vec::new();
        let (mut a2, mut t2) = (0, t0);
        let mut k = 0u32;
        while t0.elapsed() < Duration::from_secs(5) {
            k += 1;
            let due = t0 + period * k;
            if let Some(d) = due.checked_duration_since(Instant::now()) {
                std::thread::sleep(d);
            }
            let p = tube.drive.q.lock().unwrap().pop_front();
            tube.drive.cv.notify_all();
            got.extend(p);
            if k == 60 {
                (a2, t2) = (seq(), Instant::now());
            }
        }
        let fps = (seq() - a2) as f64 / t2.elapsed().as_secs_f64();
        let shown = sh.display.q.lock().unwrap().len();
        sh.running.store(false, Ordering::Relaxed);
        tube.drive.cv.notify_all();
        let _ = h.join();
        eprintln!("CRTX: {fps_free:.1} frames/s with the tube starting, {fps:.1} with it taking drive; {} packets", got.len());
        assert!(fps_free > 15.0 && fps_free < 40.0, "{fps_free}");
        assert!((fps - std.frame_rate).abs() < 2.0, "{fps} frames a second with the tube taking drive");
        assert_eq!(shown, 0, "2D pictures queued while CRTX shows");
        let (spl, field) = (std.spl as f64, std.samples_per_field());
        assert!(got.len() > 200);
        for w in got.windows(2) {
            let (p, q) = (&w[0].field, &w[1].field);
            assert!(q.vdrive > p.vdrive && q.hdrive[0] >= p.end - 1e-6, "the stream clock went back");
            assert!((q.vdrive - p.vdrive - field).abs() < 2.0 * spl || q.vdrive - p.vdrive > 1.5 * field, "V step {}", q.vdrive - p.vdrive);
        }
        let f = &got[got.len() / 2].field;
        assert!(f.hdrive.windows(2).all(|w| (w[1] - w[0] - spl).abs() < 2.0));
        assert!(f.lines.len() > 200 && f.lines.iter().all(|l| l.rgb.len() == std.width));
    }

    #[test]
    fn stalled_window_does_not_stop_the_simulation() {
        let sh = Shared::new();
        let std = Standard::new(System::NtscM);
        sh.controls.lock().unwrap().patch = crate::patch::default_patch(&std);
        let h = spawn(sh.clone(), Box::new(|| {}));
        let seq = || sh.output.lock().unwrap().seq;
        std::thread::sleep(Duration::from_millis(1500));
        let (a, t) = (seq(), Instant::now());
        std::thread::sleep(Duration::from_millis(3000));
        let n = seq() - a;
        let fps = n as f64 / t.elapsed().as_secs_f64();
        sh.running.store(false, Ordering::Relaxed);
        let _ = h.join();
        eprintln!("frames with no display: {n} ({fps:.1} a second)");
        assert!(fps > 15.0 && fps < 40.0, "{fps} frames a second with the window stalled");
    }

    /// (v0.8.128) The owner's LaserDisc patch lost fields at the receiver 2–4 times a second for
    /// minutes, and the sound stuttered: one stall (the patch rebuilt; the speakers short of
    /// sound) set the receiver free-running, and it stayed so with the window taking fields
    /// again — free-running ended only with two places free in the queue, and a window taking at
    /// the field rate never makes two —, its clock dropping a field whenever the window's take
    /// came after it. Here a window on a 165 Hz monitor (a picture taken at the first refresh
    /// after it is due: 12 or 18 ms apart; taken only from a full queue — the owner's receiver
    /// refills a place at once, this machine's is slower) stops for 400 ms (past DISPLAY_STALL:
    /// free-running), then takes on: from a second after, no field is lost at the receiver.
    #[test]
    fn free_run_ends_when_the_window_takes_again() {
        let sh = Shared::new();
        let std = Standard::new(System::NtscM);
        sh.controls.lock().unwrap().patch = crate::patch::default_patch(&std);
        let th = spawn(sh.clone(), Box::new(|| {}));
        let (per, refresh) = (1.0 / 60.0, 1.0 / 165.0);
        let t0 = Instant::now();
        let take = |ms: u64| {
            let t = Instant::now();
            let mut k = ((t - t0).as_secs_f64() / per).ceil();
            while t.elapsed() < Duration::from_millis(ms) {
                k += 1.0;
                let due = ((k * per) / refresh).ceil() * refresh;
                if let Some(d) = (t0 + Duration::from_secs_f64(due)).checked_duration_since(Instant::now()) {
                    std::thread::sleep(d);
                }
                {
                    let mut q = sh.display.q.lock().unwrap();
                    if q.len() >= sh.display.capacity {
                        q.pop_front();
                    }
                }
                sh.display.cv.notify_all();
            }
        };
        let lost = || crate::lost::counts()[crate::lost::Place::Receiver as usize].0;
        take(2500);
        let ls = lost();
        std::thread::sleep(Duration::from_millis(400));
        take(1000);
        let l0 = lost();
        eprintln!("lost at the receiver before the stall {ls}, in it and the second after {}", l0 - ls);
        let seq = || sh.output.lock().unwrap().seq;
        let (a, t) = (seq(), Instant::now());
        take(3000);
        let l1 = lost();
        // (the frames made a second: the sound with them — free-running, the patch ran faster than
        // real time: more sound than the speakers play; slower is the test machine's load)
        let fps = (seq() - a) as f64 / t.elapsed().as_secs_f64();
        sh.running.store(false, Ordering::Relaxed);
        sh.display.cv.notify_all();
        let _ = th.join();
        eprintln!("lost at the receiver in the 3 s after the stall's second: {}; {fps:.2} frames a second", l1 - l0);
        assert_eq!(l1 - l0, 0, "fields lost at the receiver with the window taking them again");
        assert!(fps < std.frame_rate + 0.5, "{fps} frames a second: ahead of real time");
    }

    /// Hiccup recorder on the real pipeline: a window taking a field every
    /// 50 ms (the queue stays full: the receiver is paced by back-pressure)
    /// stops for 150 ms, then for good. The patch / receiver records show
    /// it: a back-pressure wait of ~200 ms (no free-run: < DISPLAY_STALL),
    /// then free-run engaged. (Other tests may record into the same global
    /// ring meanwhile; this only checks what this run must have produced.)
    /// ((v0.8.126) The stop was 200 ms: with the 50 ms before the window's next take the
    /// window took no field for 250 ms — `DISPLAY_STALL` itself —, and under the full test
    /// run's load (the test thread's sleeps running long) the receiver went free-running in
    /// the stall and stayed so: no new free-run at the stop, the test failed. 150 ms: ~200 ms
    /// without a field, as meant.)
    #[test]
    fn hiccup_records_back_pressure_and_free_run() {
        use crate::hiccup::{self as h, kind};
        h::ON.store(true, Ordering::Relaxed);
        let sh = Shared::new();
        let std = Standard::new(System::NtscM);
        sh.controls.lock().unwrap().patch = crate::patch::default_patch(&std);
        let h0 = h::now_us();
        let th = spawn(sh.clone(), Box::new(|| {}));
        let take = |ms: u64| {
            let t = Instant::now();
            while t.elapsed() < Duration::from_millis(ms) {
                std::thread::sleep(Duration::from_millis(50));
                sh.display.q.lock().unwrap().pop_front();
                sh.display.cv.notify_all();
            }
        };
        take(2500);
        let stall = h::now_us();
        std::thread::sleep(Duration::from_millis(150));
        take(600);
        let stop = h::now_us();
        std::thread::sleep(Duration::from_millis(700));
        sh.running.store(false, Ordering::Relaxed);
        let _ = th.join();
        let recs = h::global().snapshot(h0, h::now_us());
        let patch = recs.iter().filter(|r| r.kind == kind::PATCH).count();
        let bp = recs.iter().filter(|r| r.kind == kind::RX && r.t >= stall).map(|r| r.v[2]).max().unwrap_or(0);
        let fr = recs.iter().any(|r| r.kind == kind::FREERUN && r.v[0] == 1 && r.t >= stop);
        let text = h::format_dump(&recs, stall + 200_000, "pipeline test: window stalled 150 ms (200 ms without a field)");
        eprintln!("patch records {patch}, worst back-pressure after the stall {:.1} ms, free-run after the stop {fr}\n{}", bp as f64 / 1e3, text.split("== LEGEND").next().unwrap());
        if let Ok(d) = std::env::var("NTSC_HICCUP_TEST_DIR") {
            let _ = std::fs::write(std::path::Path::new(&d).join("pipeline_dump.txt"), &text);
        }
        assert!(patch > 10, "patch records {patch}");
        assert!(bp >= 150_000, "back-pressure wait {bp} µs");
        assert!(fr, "free-run should engage when the window stops for good");
    }

    /// A Source playing a folder (three 1.5 s clips): the frames where one
    /// file ends and the next starts take no longer than the others (the
    /// next file is opened ahead of time, in its own thread). Needs ffmpeg
    /// with libx264 (skipped otherwise).
    #[test]
    fn folder_file_change_does_not_stall() {
        let dir = std::env::temp_dir().join("ntsc_folder_stall");
        let _ = std::fs::create_dir_all(&dir);
        for (i, c) in ["red", "lime", "blue"].iter().enumerate() {
            let f = dir.join(format!("{i}_{c}.mp4"));
            if f.exists() {
                continue;
            }
            let ok = std::process::Command::new(crate::source::ffmpeg_path())
                .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", &format!("color=c={c}:size=1280x720:rate=30:duration=1.5"), "-f", "lavfi", "-i", "sine=frequency=440:duration=1.5", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"])
                .arg(&f)
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if !ok {
                eprintln!("(no ffmpeg with libx264: skipped)");
                return;
            }
        }
        let std = Standard::new(System::NtscM);
        let mut ctl = Controls::default();
        ctl.patch = crate::patch::default_patch(&std);
        let src = ctl.patch.nodes.iter().find(|n| n.kind == "source").unwrap().id;
        ctl.patch.node_mut(src).unwrap().data = dir.display().to_string();
        let mut sim = Sim::new(System::NtscM);
        let mut ms = Vec::new();
        let mut names = Vec::new();
        for _ in 0..200 {
            let t = Instant::now();
            sim.run_patch(&ctl);
            ms.push(t.elapsed().as_secs_f64() * 1e3);
            names.push(sim.engine.sources.first().and_then(|s| s.playlist.clone()).map(|p| p.0).unwrap_or(0));
            // (real time: the prepared file's thread runs meanwhile)
            std::thread::sleep(Duration::from_millis(33));
        }
        // the frames where the playing file changed, after the first
        let changes: Vec<usize> = (31..ms.len()).filter(|&i| names[i] != names[i - 1]).collect();
        let at: Vec<f64> = changes.iter().map(|&i| ms[i]).collect();
        let mut steady: Vec<f64> = (31..ms.len()).filter(|i| !changes.contains(i)).map(|i| ms[i]).collect();
        steady.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let p90 = steady[steady.len() * 9 / 10];
        eprintln!("file changes at frames {changes:?}: {at:.1?} ms; other frames: median {:.1} ms, 90th percentile {p90:.1} ms, max {:.1}", steady[steady.len() / 2], steady.last().unwrap());
        assert!(changes.len() >= 3, "the list did not move on: {names:?}");
        for m in at {
            assert!(m < (p90 * 3.0).max(30.0), "a file change took {m:.1} ms");
        }
    }

    /// Headless screen picture (simtest `--screen`): as the window shows it.
    /// A locked picture equals the decoded frame (woven by frame). A V
    /// oscillator that never locks (analog, 12 % fast: its fields end
    /// early) leaves the bottom rows undrawn: black on the screen. Its
    /// third pass over a row within two field periods replaces the oldest
    /// (v0.8.96, pictures by time): the screen is no brighter than locked.
    /// (A flat field: the roll moves no content, so the screen at its
    /// instant compares with the decoded frame and the locked screen.)
    #[test]
    fn headless_screen_snapshot_fades() {
        let std = Standard::new(System::NtscM);
        let mean = |f: &[u8]| f.chunks(4).map(|p| p[1] as f64).sum::<f64>() / (f.len() / 4) as f64;
        let run = |set: &[(&str, f32)]| -> (f64, f64, f64) {
            let mut ctl = Controls::default();
            ctl.patch = crate::patch::default_patch(&std);
            let tv = ctl.patch.tv_ids()[0];
            let src = ctl.patch.nodes.iter().find(|n| n.kind == "source").unwrap().id;
            ctl.patch.node_mut(src).unwrap().params.set("pattern", 21.0); // flat field 50 %
            for &(k, v) in set {
                ctl.patch.node_mut(tv).unwrap().params.set(k, v);
            }
            let mut sim = Sim::new(System::NtscM);
            sim.want_screen = true;
            for _ in 0..10 {
                sim.run_patch(&ctl);
                sim.decode(&sim.main_rx(&ctl));
            }
            assert_eq!(sim.screen.len(), std.width * std.height * 4);
            let w4 = std.width * 4;
            (mean(&sim.dec.frame), mean(&sim.screen), mean(&sim.screen[sim.screen.len() - 20 * w4..]))
        };
        let (f, s0, _) = run(&[]);
        assert!((f - s0).abs() < 1.0, "locked: frame {f:.1} screen {s0:.1}");
        // (V free-running 12 % fast, above the field rate: a triggered
        // oscillator cannot be pulled slower)
        let (f, s, bottom) = run(&[("sync_mode", 1.0), ("v_range", 5.0), ("v_hold", -15.0)]);
        assert!(bottom < 2.0, "unlocked: the undrawn bottom rows are {bottom:.1} (frame {f:.1})");
        assert!(s <= s0 && s > 0.75 * s0, "unlocked: screen {s:.1}, locked {s0:.1}");
    }

    /// A rolling picture (analog V held far slower / faster than the
    /// field rate) through the display pacing: 2 pictures per frame of
    /// signal, none a repeat of the one before (v0.8.96: the receiver's
    /// pictures are by time; before, the pacer repeated the last picture
    /// whenever the set's slow V gave none, or dropped one). The slowest V
    /// the knobs allow (hold 40 %, free-running 80 %, pull-in 5 %: a set
    /// field 2.5 field periods long, unlocked) still gives 2 pictures per
    /// frame with no repeat from the pacer — two pictures can be the same
    /// there, rightly: the beam spends 1.5 field periods below the screen,
    /// and two instants a field period apart can see the same lines.
    #[test]
    fn rolling_picture_is_not_repeated() {
        let std = Standard::new(System::NtscM);
        for (hold, free, range) in [(30.0, 97.0, 15.0), (-10.0, 97.0, 15.0), (40.0, 80.0, 5.0)] {
            let mut ctl = Controls::default();
            ctl.patch = crate::patch::default_patch(&std);
            let tv = ctl.patch.tv_ids()[0];
            for (k, v) in [("sync_mode", 1.0), ("v_hold", hold), ("v_free", free), ("v_range", range)] {
                ctl.patch.node_mut(tv).unwrap().params.set(k, v);
            }
            let mut sim = Sim::new(System::NtscM);
            let mut pace = Pacer::default();
            let (mut raw, mut out) = (Vec::new(), Vec::new());
            for f in 0..40 {
                sim.run_patch(&ctl);
                let p = sim.main_rx(&ctl);
                sim.dec.set_params(&p);
                sim.dec.screen = true;
                sim.dec.feed_block(&sim.engine.tv);
                let fields = std::mem::take(&mut sim.dec.fields_out);
                let pics = pace.run(fields.clone(), std.width * std.height * 4, false);
                if f >= 6 {
                    raw.extend(fields);
                    out.extend(pics);
                }
            }
            assert!(!sim.dec.status.v_locked, "hold {hold}: the V locked");
            let same = |v: &[ScreenPic]| v.windows(2).filter(|p| p[0].0 == p[1].0).count();
            assert!((out.len() as i64 - 68).abs() <= 1, "hold {hold}: {} pictures in 34 frames", out.len());
            assert!((raw.len() as i64 - 68).abs() <= 3, "hold {hold}: the receiver made {} pictures in 34 frames", raw.len());
            if hold < 40.0 {
                assert_eq!(same(&out), 0, "hold {hold}: {} pictures repeated", same(&out));
            } else {
                assert!(same(&out) <= same(&raw), "hold {hold}: the pacer repeated pictures ({} vs {})", same(&out), same(&raw));
            }
        }
    }

    /// Several TVs on one feed; their receivers' settings change so that
    /// which one decodes for which changes (TV 2's sync mode, then the main
    /// TV's, then TV 3's): the pipeline keeps running and every window keeps
    /// getting fields.
    #[test]
    fn tv_windows_change_leaders() {
        let sh = Shared::new();
        let std = Standard::new(System::NtscM);
        {
            let mut c = sh.controls.lock().unwrap();
            // (the default patch: Source -> encoder -> TV; 4 more TVs
            // on the TV's feed)
            let mut p = crate::patch::default_patch(&std);
            let tv = p.tv_ids()[0];
            let feed = p.cables.iter().find(|c| c.to.0 == tv && c.to.1 == crate::patch::Jack::In(0)).unwrap().from;
            for _ in 0..4 {
                let t = p.add("tv", [0.0, 0.0], &std).unwrap();
                p.connect(feed, (t, crate::patch::Jack::In(0)));
            }
            c.patch = p;
        }
        let h = spawn(sh.clone(), Box::new(|| {}));
        let ids: Vec<u32> = sh.controls.lock().unwrap().patch.tv_ids();
        // stand-in displays: take every queue's fields
        let run = |secs: f64| -> Vec<usize> {
            let t0 = Instant::now();
            let mut got = vec![0usize; ids.len()];
            while t0.elapsed().as_secs_f64() < secs {
                std::thread::sleep(Duration::from_millis(8));
                if sh.display.q.lock().unwrap().pop_front().is_some() {
                    got[0] += 1;
                }
                sh.display.cv.notify_all();
                for (k, id) in ids.iter().enumerate().skip(1) {
                    if let Some(sc) = sh.screens.lock().unwrap().get(id) {
                        if sc.display.q.lock().unwrap().pop_front().is_some() {
                            got[k] += 1;
                        }
                    }
                }
            }
            got
        };
        let a = run(1.5);
        let sync = |ps: &mut ParamSet| ps.set("sync_mode", 1.0);
        sync(&mut sh.controls.lock().unwrap().patch.node_mut(ids[1]).unwrap().params);
        let b = run(1.5);
        sync(&mut sh.controls.lock().unwrap().patch.node_mut(ids[0]).unwrap().params);
        let c = run(1.5);
        sync(&mut sh.controls.lock().unwrap().patch.node_mut(ids[2]).unwrap().params);
        let d = run(1.5);
        sh.running.store(false, Ordering::Relaxed);
        assert!(!h.is_finished() || h.join().is_ok());
        eprintln!("fields per TV: {a:?} {b:?} {c:?} {d:?}");
        for g in [&a, &b, &c, &d] {
            assert!(g.iter().all(|&n| n > 10), "a TV got no fields: {g:?}");
        }
    }
}

#[cfg(test)]
mod switch_tests {
    use super::*;

    /// (v0.8.125) The receiver waits for a stalled window (or tube) only as long as the speakers'
    /// sound lasts, less `SOUND_SPARE_MS`; without sound playing, DISPLAY_STALL alone.
    #[test]
    fn waits_end_before_the_sound_does() {
        let t = Instant::now();
        assert_eq!(sound_deadline(Some(150.0), t), Some(t + Duration::from_millis(90)));
        assert_eq!(sound_deadline(Some(30.0), t), Some(t));
        assert_eq!(sound_deadline(None, t), None);
        assert_eq!(sound_left(None, true), None);
    }

    /// (v0.8.125) What a standard switch costs the patch thread with a VCR set up as the
    /// owner's (hiccup log 2026-11-12 08:09: the first PAL frame took 320 ms, the sound ran
    /// out): the old simulation's drop, then each of the new standard's first frames.
    /// `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn bench_standard_switch() {
        let ntsc = Standard::new(System::NtscM);
        let (patch, ids) = crate::patch::linear(&ntsc, &[], &["vcr"]);
        let mut ctl = Controls { patch, ..Controls::default() };
        let vcr = ids[2].unwrap();
        for (k, x) in [("rec_deck", 2.0), ("play_deck", 2.0), ("interchange", 3.0), ("dropouts", 0.3), ("head_wear", 1.0), ("clog_rate", 20.0), ("tracking", 1.0), ("track_skew", 1.0), ("path_res", 0.78), ("nr_mode", 2.0), ("nr", 1.0), ("audio", 2.0), ("audio_alc", 0.0)] {
            ctl.patch.node_mut(vcr).unwrap().params.set(k, x);
        }
        for (from, to) in [(System::NtscM, System::PalBG), (System::PalBG, System::NtscM)] {
            ctl.system = from;
            let mut sim = Sim::new(from);
            for _ in 0..8 {
                sim.run_patch(&ctl);
            }
            ctl.system = to;
            let t = Instant::now();
            drop(sim);
            let dropped = t.elapsed().as_secs_f64() * 1e3;
            let t = Instant::now();
            let mut sim = Sim::new(to);
            let made = t.elapsed().as_secs_f64() * 1e3;
            let mut ms = Vec::new();
            for _ in 0..6 {
                let t = Instant::now();
                sim.run_patch(&ctl);
                ms.push(format!("{:.1}", t.elapsed().as_secs_f64() * 1e3));
            }
            eprintln!("{from:?} → {to:?}: old dropped {dropped:.1} ms, new made {made:.1} ms, frames {}", ms.join(" "));
            eprintln!("  the first frame's modules: {:?}", sim.engine.times.iter().map(|(n, t)| format!("{n} {t:.1}")).collect::<Vec<_>>());
        }
    }
}

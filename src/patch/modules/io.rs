//! I/O modules: Source (video file / live input / colour bars -> R, G, B), Encoder
//! (R, G, B -> composite + S-Video / component / RGB), TV (the receiver and
//! screen), Decoder (composite -> R, G, B), sync splitter.

use super::{desc, Blk, Kernel, Simple};
use crate::audio::AudioIn;
use crate::decoder::{decoder_params, Decoder};
use crate::encoder::{encoder_params, EncSrc, Encoder};
use crate::feeder::{Feeder, Timing, TIMING_LABELS};
use crate::patch::{audio_to_signal, port, Category, Desc, Io, Module, Port, Raster, Tick};
use crate::stage::{FieldImage, Param, ParamSet};
use crate::standard::{Scan, Standard};
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// Source
// ---------------------------------------------------------------------------

/// Outputs: picture, then the sound (file / tone) as signals at the video
/// rate (appended: saved cables keep their indices).
const SRC_OUT: [Port; 7] = [
    port("r", "R"),
    port("g", "G"),
    port("b", "B"),
    port("y", "Luma"),
    port("audio_l", "Audio L"),
    port("audio_r", "Audio R"),
    port("audio_m", "Audio mono"),
];

/// A folder's play order.
pub const PLAY_ORDER: &[&str] = &["In order (by name)", "Shuffle"];

/// A folder played as a list: its video files (`source::VIDEO_EXTS`, by
/// name), the order they play in and which one plays.
struct Playlist {
    dir: PathBuf,
    files: Vec<PathBuf>,
    /// Indices into `files` in play order (shuffled or not).
    order: Vec<usize>,
    pos: usize,
    shuffled: bool,
    /// The list after a wrap (the folder read again, shuffled again),
    /// decided on reaching the last file so the first one of the next round
    /// is known — and opened ahead of time — like any next file.
    next_cycle: Option<(Vec<PathBuf>, Vec<usize>)>,
}

impl Playlist {
    fn scan(dir: &std::path::Path) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| p.is_file() && p.extension().and_then(|e| e.to_str()).is_some_and(|e| crate::source::VIDEO_EXTS.contains(&e.to_ascii_lowercase().as_str())))
                    .collect()
            })
            .unwrap_or_default();
        // by name, ignoring case
        v.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default());
        v
    }
    fn new(dir: &std::path::Path, shuffle: bool) -> Self {
        let mut p = Playlist { dir: dir.to_path_buf(), files: Self::scan(dir), order: Vec::new(), pos: 0, shuffled: shuffle, next_cycle: None };
        p.reorder(None);
        p
    }
    /// A new play order (`keep`: this file stays the one playing, first).
    fn reorder(&mut self, keep: Option<usize>) {
        self.next_cycle = None;
        let n = self.files.len();
        self.order = (0..n).collect();
        if self.shuffled {
            // Fisher–Yates with a clock-seeded xorshift
            let mut x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1) | 1;
            for i in (1..n).rev() {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                self.order.swap(i, (x % (i as u64 + 1)) as usize);
            }
        }
        self.pos = 0;
        if let Some(k) = keep {
            if let Some(i) = self.order.iter().position(|&o| o == k) {
                self.order.remove(i);
                self.order.insert(0, k);
            }
        }
    }
    fn current(&self) -> Option<&PathBuf> {
        self.order.get(self.pos).and_then(|&i| self.files.get(i))
    }
    /// The file after the current one (None at the end without `wrap`).
    /// On the last file with `wrap`, the next round is decided now (see
    /// `next_cycle`).
    fn next_file(&mut self, wrap: bool) -> Option<PathBuf> {
        let n = self.order.len();
        if n == 0 {
            return None;
        }
        let i = self.pos + 1;
        if i < n {
            return self.files.get(self.order[i]).cloned();
        }
        if !wrap {
            return None;
        }
        if self.next_cycle.is_none() {
            self.next_cycle = Some(self.new_cycle());
        }
        let (files, order) = self.next_cycle.as_ref().unwrap();
        order.first().and_then(|&k| files.get(k)).cloned()
    }
    /// The next round: the folder read again, a new order (shuffled: not
    /// starting with the file playing now).
    fn new_cycle(&self) -> (Vec<PathBuf>, Vec<usize>) {
        let mut t = Playlist { dir: self.dir.clone(), files: Self::scan(&self.dir), order: Vec::new(), pos: 0, shuffled: self.shuffled, next_cycle: None };
        t.reorder(None);
        let cur = self.current().cloned();
        if t.shuffled && t.order.len() > 1 && t.current() == cur.as_ref() {
            t.order.swap(0, 1);
        }
        (t.files, t.order)
    }
    /// Move by `d` files. Past either end: `wrap` goes round (the folder
    /// read again — files added or removed count —, a shuffle shuffled
    /// again); without it, stays at the end. True if it moved.
    fn step(&mut self, d: i64, wrap: bool) -> bool {
        let n = self.order.len() as i64;
        if n == 0 {
            return false;
        }
        let i = self.pos as i64 + d;
        if (0..n).contains(&i) {
            self.pos = i as usize;
            return true;
        }
        if !wrap {
            return false;
        }
        let (files, order) = self.next_cycle.take().unwrap_or_else(|| self.new_cycle());
        self.files = files;
        self.order = order;
        let n = self.order.len() as i64;
        if n == 0 {
            return false;
        }
        self.pos = if i < 0 { (n - 1) as usize } else { 0 };
        true
    }
}

/// A list's next file opened ahead of time (in its own thread): its
/// pictures (first one decoded) and its sound (first chunk decoded).
struct Prepared {
    file: PathBuf,
    timing: usize,
    feeder: Feeder,
    audio: Option<AudioIn>,
}

/// Something dropped off the patch thread (a feeder or sound reader:
/// stopping their ffmpeg waits for the process to end).
fn drop_aside<T: Send + 'static>(x: T) {
    let _ = std::thread::Builder::new().name("source-drop".into()).spawn(move || drop(x));
}

pub struct Source {
    d: Desc,
    p: ParamSet,
    std: Option<Standard>,
    raster: Option<Raster>,
    feeder: Option<Feeder>,
    audio_in: Option<AudioIn>,
    /// The file's sound from RAM (when its pictures play from RAM): the
    /// clip and the next sample.
    /// (The clip's sound and the read position in its samples: fractional for a retimed file.)
    audio_ram: Option<(std::sync::Arc<crate::media::AudioClip>, f64)>,
    file: Option<PathBuf>,
    /// (file, timing, loop, RAM) the feeder was opened with.
    opened: Option<(Option<PathBuf>, usize, bool, bool)>,
    seek: Option<f64>,
    planes: [Vec<f32>; 3],
    /// The feeder's two field images (buffers kept from frame to frame)
    pics: crate::feeder::FramePics,
    /// The still test pattern `planes` (and `luma`) hold: the next frame
    /// is the same picture, so it is not rendered and rasterised again.
    still: Option<usize>,
    luma: Vec<f32>,
    luma_ok: bool,
    framing: ParamSet,
    tone: crate::audio::Tone,
    /// Last sample of the previous frame's L, R, mono (the audio outputs'
    /// interpolation runs on from it).
    aprev: [f32; 3],
    /// Time spent rasterising (ms, running total; performance log).
    raster_ms: f64,
    /// A folder chosen (node data a directory): its list.
    list: Option<Playlist>,
    /// Steps asked for from the transport bar (previous / next).
    steps: i64,
    /// When the list last moved on by itself (a file's end).
    adv_t: Option<std::time::Instant>,
    /// Auto-crop's H / V size factors in use (Fit), for the transport bar.
    auto_size: Option<(f32, f32)>,
    /// The list's next file being opened ahead of time: (file, timing,
    /// its thread). Opening a file (reading it, starting two ffmpeg, the
    /// first picture) takes from a few hundred ms to over a second; in the
    /// patch's frame that stopped the whole synth at every file change.
    prep: Option<(PathBuf, usize, std::thread::JoinHandle<Option<Prepared>>)>,
    live: Option<crate::external_io::LiveInput>,
    live_seq: u64,
    live_frame: Option<std::sync::Arc<crate::external_io::LiveFrame>>,
    live_framer: crate::framing::Framer,
    live_framing: ParamSet,
}

impl Source {
    pub fn new(_std: &Standard) -> Self {
        let mut ps = vec![
            Param::choice("pattern", "Test pattern (no file)", crate::pattern::PATTERNS, 0),
            Param::choice("timing", "Timing", TIMING_LABELS, 0),
            Param::toggle("loop", "Loop", true),
            Param::toggle("freeze", "Freeze frame", false),
            Param::toggle("audio", "Programme audio", true),
            Param::toggle("tone", "1 kHz tone with test patterns", false),
            // a folder (Open folder…): its videos one after the other; Loop
            // then repeats the whole list
            Param::choice("order", "Folder: order", PLAY_ORDER, 0),
            // cut off the black bars the file carries (found by
            // `autocrop`) instead of the Crop settings
            Param::toggle("autocrop", "Auto-crop black bars", false).in_group("Framing"),
        ];
        for p in crate::framing::framing_params().0 {
            ps.push(p.in_group("Framing"));
        }
        let d = Desc {
            frame_only: true,
            modulatable: false,
            native_in: false,
            audio_in: None,
            audio_in2: None,
            viz: false,
            ..desc(
                "source",
                Category::Io,
                "A video file, live input (NDI, Syphon, Spout, camera or V4L2), or a standard test pattern (SMPTE / EBU bars, bars over red, Philips PM5544 with clock, ColorChecker, keyed rainbow, modulated staircase, red / purity fields, PLUGE, grey scale, multiburst, sweep, 2T pulse & bar, window, convergence, zone plate (still / moving), APL bounce, AV sync flash + beep, black burst, 50 % field), as R, G, B (0…1) and luma, on the line grid. Its sound (the file's, or the test tone / AV-sync beep; live inputs are video-only) rides with the picture as programme audio and is also on Audio L, Audio R and Audio mono (signals: into a TV's Audio inputs, an SDR's audio inputs, or as modulation).",
                &[],
                &SRC_OUT,
                None,
            )
        };
        Source {
            d,
            p: ParamSet::new(ps),
            std: None,
            raster: None,
            feeder: None,
            audio_in: None,
            audio_ram: None,
            file: None,
            opened: None,
            seek: None,
            planes: Default::default(),
            pics: crate::feeder::FramePics { fields: [FieldImage::black(0, 0), FieldImage::black(0, 0)], new_picture: [false; 2] },
            still: None,
            luma: Vec::new(),
            luma_ok: false,
            framing: crate::framing::framing_params(),
            tone: crate::audio::Tone::new(),
            aprev: [0.0; 3],
            raster_ms: 0.0,
            list: None,
            steps: 0,
            adv_t: None,
            auto_size: None,
            prep: None,
            live: None,
            live_seq: 0,
            live_frame: None,
            live_framer: Default::default(),
            live_framing: Default::default(),
        }
    }
    /// Previous (−1) / next (+1) file of a folder's list.
    pub fn step(&mut self, d: i64) {
        self.steps += d;
    }
    /// A folder's list: (1-based position, count, the file's name).
    pub fn playlist(&self) -> Option<(usize, usize, String)> {
        let l = self.list.as_ref()?;
        let name = l.current().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "(no videos in the folder)".into());
        Some(((l.pos + 1).min(l.order.len()), l.order.len(), name))
    }
    /// Auto-crop's state for the transport bar: None when off or no file.
    pub fn autocrop_text(&self) -> Option<String> {
        if !self.p.on("autocrop") {
            return None;
        }
        let f = self.file.as_ref()?;
        Some(match crate::autocrop::result(f) {
            crate::autocrop::Status::Pending => "auto-crop: looking for bars…".into(),
            crate::autocrop::Status::Done(None) => "auto-crop: could not read the picture".into(),
            crate::autocrop::Status::Done(Some(c)) => {
                let bars = if c.iter().all(|v| *v == 0.0) { "no bars".to_string() } else { format!("L {:.1} % R {:.1} % T {:.1} % B {:.1} %", c[0], c[1], c[2], c[3]) };
                match self.auto_size {
                    Some((h, v)) if h > 1.001 || v > 1.001 => format!("auto-crop: {bars}, size H ×{h:.3} V ×{v:.3}"),
                    _ => format!("auto-crop: {bars}"),
                }
            }
        })
    }
    pub fn seek(&mut self, t: f64) {
        self.seek = Some(t);
    }
    pub fn name(&self) -> String {
        self.live.as_ref().map(|l| l.spec.label()).or_else(|| self.feeder.as_ref().map(|f| f.name())).unwrap_or_else(|| "Colour bars".into())
    }
    pub fn position(&self) -> Option<(f64, Option<f64>)> {
        self.feeder.as_ref().and_then(|f| f.position())
    }
    pub fn error(&self) -> Option<String> {
        if let Some(live) = &self.live {
            return live.snapshot().error;
        }
        // (or the error of the clip it plays from memory: e.g. an image
        // ffmpeg opens but cannot decode, e.g. an animated WebP to an ffmpeg
        // build without an animated-WebP decoder)
        self.feeder.as_ref().and_then(|f| f.error.clone().or_else(|| f.clip().and_then(|c| c.error())))
    }
    pub fn still(&self) -> bool {
        self.feeder.as_ref().is_some_and(|f| f.is_still())
    }
    pub fn late(&self) -> u64 {
        self.feeder.as_ref().map(|f| f.late).unwrap_or(0)
    }
    /// Loading into RAM: (fraction done, seconds left).
    pub fn loading(&self) -> Option<(f32, Option<f64>)> {
        self.feeder.as_ref().and_then(|f| f.loading())
    }
    /// Performance log: how it plays, and running totals (feeder, and the
    /// rasterising time in ms).
    pub fn perf(&self) -> (String, crate::feeder::FeedStats, f64) {
        match &self.feeder {
            Some(f) => (f.mode(), f.stats, self.raster_ms),
            None => (String::new(), Default::default(), self.raster_ms),
        }
    }
    fn process_live(&mut self, io: &mut Io) {
        let std = self.std.clone().unwrap();
        let snapshot = self.live.as_ref().unwrap().snapshot();
        let freeze = self.p.on("freeze");
        let new_frame = !freeze && snapshot.seq != self.live_seq;
        if new_frame {
            self.live_seq = snapshot.seq;
            self.live_frame = snapshot.frame;
        }
        for q in self.framing.0.iter_mut() {
            q.value = self.p.get(q.key);
        }
        let reframed = self.live_framing.0.len() != self.framing.0.len()
            || self.live_framing.0.iter().zip(&self.framing.0).any(|(a, b)| a.key != b.key || a.value.to_bits() != b.value.to_bits());
        let wrong_size = self.pics.fields[0].w != std.width || self.pics.fields[0].h != std.height;
        if new_frame || reframed || wrong_size {
            if let Some(frame) = &self.live_frame {
                self.live_framer.render(&frame.rgb, frame.width, frame.height, frame.width as f64 / frame.height.max(1) as f64, &self.framing, std.width, std.height, &mut self.pics.fields[0]);
                let (a, b) = self.pics.fields.split_at_mut(1);
                b[0].clone_from(&a[0]);
            } else {
                self.pics.fields = [FieldImage::black(std.width, std.height), FieldImage::black(std.width, std.height)];
            }
            self.live_framing = self.framing.clone();
            self.luma_ok = false;
        }
        let r = self.raster.as_ref().unwrap();
        let s525 = std.scan == Scan::L525;
        let whole = io.outs.len() >= 3 && io.outs[..3].iter().all(|o| o.len() == r.frame_len) && io.n == r.frame_len;
        if whole {
            let (a, rest) = io.outs.split_at_mut(1);
            let (b, c) = rest.split_at_mut(1);
            r.rasterize_into(s525, [&self.pics.fields[0], &self.pics.fields[1]], [&mut *a[0], &mut *b[0], &mut *c[0]]);
        } else {
            r.rasterize(s525, [&self.pics.fields[0], &self.pics.fields[1]], &mut self.planes);
            for (o, p) in io.outs.iter_mut().zip(&self.planes) {
                o.copy_from_slice(&p[..io.n]);
            }
        }
        if io.outs.len() > 3 && io.used.get(3).copied().unwrap_or(true) {
            for i in 0..io.n {
                io.outs[3][i] = 0.299 * io.outs[0][i] + 0.587 * io.outs[1][i] + 0.114 * io.outs[2][i];
            }
        }
        let na = io.audio.0.len();
        io.audio.0.clear();
        io.audio.1.clear();
        io.audio.0.resize(na, 0.0);
        io.audio.1.resize(na, 0.0);
        for k in 0..3 {
            if io.used.get(4 + k).copied().unwrap_or(false) {
                if let Some(o) = io.outs.get_mut(4 + k) {
                    let len = o.len().min(io.n);
                    audio_to_signal(&io.audio.0, &mut self.aprev[k], &mut o[..len]);
                }
            }
        }
    }

    pub fn programme_audio(&self) -> bool {
        self.p.on("audio")
    }
}

impl Module for Source {
    fn desc(&self) -> &Desc {
        &self.d
    }
    fn params(&self) -> &ParamSet {
        &self.p
    }
    fn params_mut(&mut self) -> &mut ParamSet {
        &mut self.p
    }
    fn reset(&mut self, std: &Standard) {
        if self.std.as_ref().map(|s| s.system) != Some(std.system) {
            // reopen at the current position for the new standard (taken
            // before the feeder is replaced: the new one has none)
            if self.seek.is_none() {
                self.seek = self.feeder.as_ref().and_then(|f| f.position()).map(|p| p.0);
            }
            self.std = Some(std.clone());
            self.raster = Some(Raster::new(std));
            if let Some(f) = self.feeder.take() {
                drop_aside(f);
            }
            if let Some(p) = self.prep.take() {
                drop_aside(p.2);
            }
            self.feeder = Some(Feeder::new(std));
            self.opened = None;
            self.still = None;
        }
    }
    fn set_data(&mut self, data: &str) {
        if let Some(spec) = crate::external_io::SourceSpec::parse(data) {
            if self.live.as_ref().is_some_and(|live| live.spec == spec) {
                return;
            }
            if let Some(feeder) = self.feeder.take() {
                drop_aside(feeder);
            }
            if let Some(audio) = self.audio_in.take() {
                drop_aside(audio);
            }
            if let Some(prep) = self.prep.take() {
                drop_aside(prep.2);
            }
            self.audio_ram = None;
            self.file = None;
            self.list = None;
            self.opened = None;
            self.live_seq = 0;
            self.live_frame = None;
            self.live_framing = Default::default();
            self.live = Some(crate::external_io::LiveInput::new(spec));
            return;
        }
        if self.live.take().is_some() {
            self.live_frame = None;
            self.opened = None;
            self.seek = Some(0.0);
            if let Some(std) = &self.std {
                self.feeder = Some(Feeder::new(std));
            }
        }
        let f = if data.is_empty() { None } else { Some(PathBuf::from(data)) };
        // a folder: its videos as a list (the first one plays)
        if let Some(dir) = f.as_ref().filter(|p| p.is_dir()) {
            if self.list.as_ref().is_some_and(|l| &l.dir == dir) {
                return;
            }
            let l = Playlist::new(dir, self.p.idx("order") == 1);
            self.file = l.current().cloned();
            self.list = Some(l);
            self.seek = Some(0.0);
            return;
        }
        self.list = None;
        if f != self.file {
            self.file = f;
            self.seek = Some(0.0);
        }
    }
    fn process(&mut self, io: &mut Io) {
        if self.live.is_some() {
            self.process_live(io);
            return;
        }
        let std = self.std.clone().unwrap();
        let timing = self.p.idx("timing").min(2);
        // (a folder's files each play once; Loop repeats the list)
        let looped = self.p.on("loop") && self.list.is_none();
        if let Some(l) = self.list.as_mut() {
            let wrap = self.p.on("loop");
            // the order setting changed: a new order, the playing file first
            let shuffle = self.p.idx("order") == 1;
            if shuffle != l.shuffled {
                l.shuffled = shuffle;
                let cur = l.order.get(l.pos).copied();
                l.reorder(cur);
            }
            // previous / next, or the file ended: the next one from its start
            let ended = self.feeder.as_ref().is_some_and(|f| f.ended()) && !self.p.on("freeze");
            let d = std::mem::take(&mut self.steps);
            // (an end at most every half second: a folder of files that all
            // fail to open must not start ffmpeg every frame)
            let soon = self.adv_t.is_some_and(|t| t.elapsed().as_secs_f64() < 0.5);
            let moved = if d != 0 { l.step(d, true) } else if ended && !soon { l.step(1, wrap) } else { false };
            if moved && d == 0 {
                self.adv_t = Some(std::time::Instant::now());
            }
            let ram = crate::media::RAM_LOAD.load(std::sync::atomic::Ordering::Relaxed);
            if moved {
                self.file = l.current().cloned();
                self.seek = Some(0.0);
                // the file opened ahead of time: put in at once
                if let Some((f, t, h)) = self.prep.take() {
                    if Some(&f) == self.file.as_ref() && t == timing && !ram {
                        // (a thread not quite done: waiting for it is no
                        // longer than opening the file here)
                        if let Ok(Some(pr)) = h.join() {
                            if let Some(old) = self.feeder.replace(pr.feeder) {
                                drop_aside(old);
                            }
                            if let Some(old) = std::mem::replace(&mut self.audio_in, pr.audio) {
                                drop_aside(old);
                            }
                            self.audio_ram = None;
                            self.opened = Some((Some(pr.file), pr.timing, false, false));
                            self.seek = None;
                            self.still = None;
                        }
                    } else {
                        drop_aside(h);
                    }
                }
            }
            // the next file: opened ahead of time (its own thread), and
            // auto-crop looks at it, so both are ready when it starts
            let next = l.next_file(wrap);
            if let Some(n) = next.as_ref() {
                if self.p.on("autocrop") {
                    crate::autocrop::request(n);
                }
            }
            let stale = self.prep.as_ref().is_some_and(|(f, t, _)| Some(f) != next.as_ref() || *t != timing);
            if stale || ram {
                if let Some(p) = self.prep.take() {
                    drop_aside(p.2);
                }
            }
            if let (None, Some(n), false) = (self.prep.as_ref(), next, ram) {
                let (std2, framing, pattern) = (std.clone(), self.framing.clone(), self.p.idx("pattern"));
                let n2 = n.clone();
                if let Ok(h) = std::thread::Builder::new().name("source-prepare".into()).spawn(move || {
                    let mut feeder = Feeder::new(&std2);
                    feeder.set_framing(&framing);
                    feeder.set_pattern(pattern);
                    feeder.open_at(&std2, Some(&n2), Timing::from_index(timing), false, 0.0, false);
                    feeder.prime();
                    let mut audio = AudioIn::open_at(&n2, false, 0.0, feeder.speed()).ok();
                    if let Some(a) = audio.as_mut() {
                        a.prime(std::time::Duration::from_millis(3000));
                    }
                    Some(Prepared { file: n2, timing, feeder, audio })
                }) {
                    self.prep = Some((n, timing, h));
                }
            }
        }
        if self.p.on("autocrop") {
            if let Some(f) = self.file.as_ref() {
                crate::autocrop::request(f);
            }
        }
        let auto = match (self.p.on("autocrop"), self.file.as_ref()) {
            (true, Some(f)) => match crate::autocrop::result(f) {
                crate::autocrop::Status::Done(c) => c,
                crate::autocrop::Status::Pending => None,
            },
            _ => None,
        };
        // (Patch settings: off by default; on, files are decoded once into
        // memory, see `media`)
        let ram = crate::media::RAM_LOAD.load(std::sync::atomic::Ordering::Relaxed);
        let key = (self.file.clone(), timing, looped, ram);
        let feeder = self.feeder.as_mut().unwrap();
        // (the framing settings: `framing::framing_params`, by key; given
        // to the feeder before a file opens, so a file — a still image
        // above all, loaded once into memory in its framing — opens in the
        // framing set, not in the default one)
        for q in self.framing.0.iter_mut() {
            q.value = self.p.get(q.key);
            // (auto-crop on, the file's bars found: they replace the crop)
            if let Some(c) = auto {
                if let Some(k) = ["crop_l", "crop_r", "crop_t", "crop_b"].iter().position(|k| *k == q.key) {
                    q.value = c[k];
                }
            }
        }
        if self.opened.as_ref() != Some(&key) || self.seek.is_some() {
            // (with the auto-crop sizing found so far — it needs the open
            // file's aspect, see below: a new file's follows as a framing
            // change)
            let mut f0 = self.framing.clone();
            if let Some((h, v)) = self.auto_size {
                for q in f0.0.iter_mut() {
                    match q.key {
                        "hsize" => q.value *= h,
                        "vsize" => q.value *= v,
                        _ => {}
                    }
                }
            }
            feeder.set_framing(&f0);
            let t0 = self.seek.take().or_else(|| feeder.position().map(|p| p.0)).unwrap_or(0.0);
            feeder.open_at(&std, self.file.as_deref(), Timing::from_index(timing), looped, t0, ram);
            // the sound: from the clip in RAM with the pictures, else its
            // own ffmpeg
            match feeder.clip() {
                Some(c) => {
                    self.audio_ram = Some((c.audio.clone(), (t0 * crate::media::AUDIO_RATE as f64).round()));
                    self.audio_in = None;
                }
                None => {
                    self.audio_ram = None;
                    self.audio_in = self.file.as_ref().and_then(|p| AudioIn::open_at(p, looped, t0, feeder.speed()).ok());
                }
            }
            self.opened = Some(key);
            self.still = None;
        }
        // the file's clip finished loading (the pictures switched to it):
        // the sound follows, from the pictures' play time
        if self.audio_ram.is_none() {
            if let Some(c) = feeder.clip() {
                let t = feeder.play_time().unwrap_or(0.0);
                self.audio_ram = Some((c.audio.clone(), (t * crate::media::AUDIO_RATE as f64).round().max(0.0)));
                self.audio_in = None;
            }
        }
        // Auto-crop with Fit: the picture left after the bars is sized to
        // fill the 4:3 screen (H size for one narrower than 4:3, V size for
        // a wider one, on top of the settings' own): no bars at all, the
        // whole picture kept, slightly squeezed or stretched instead. (Fill
        // already has none: it cuts the picture's sides or top / bottom.)
        self.auto_size = None;
        if let (Some(_), Some(d0)) = (auto, feeder.dar()) {
            if self.framing.idx("mode") == 0 {
                let (_, _, fw, fh) = crate::framing::crop(&self.framing);
                let dar = crate::framing::eff_dar(d0, &self.framing) * fw / fh;
                let a = 4.0 / 3.0;
                let (h, v) = ((a / dar).max(1.0) as f32, (dar / a).max(1.0) as f32);
                for q in self.framing.0.iter_mut() {
                    match q.key {
                        "hsize" => q.value *= h,
                        "vsize" => q.value *= v,
                        _ => {}
                    }
                }
                self.auto_size = Some((h, v));
            }
        }
        feeder.set_framing(&self.framing);
        feeder.set_pattern(self.p.idx("pattern"));
        let freeze = self.p.on("freeze");
        // a still test pattern already rasterised: the same picture again
        // (only the feeder's clock moves)
        let same = feeder.still_pattern().is_some_and(|p| self.still == Some(p)) && self.planes[0].len() >= io.n;
        let mut direct = false;
        if same {
            feeder.skip_frame();
        } else {
            let r = self.raster.as_ref().unwrap();
            let s525 = std.scan == Scan::L525;
            // a pattern with one picture for both fields: rasterised from
            // the feeder's own image (no field copies)
            if let Some(img) = feeder.next_pattern_frame(freeze) {
                r.rasterize(s525, [img, img], &mut self.planes);
            } else {
                feeder.next_frame_into(freeze, &mut self.pics);
                let t_r = std::time::Instant::now();
                let whole = io.outs.len() >= 3 && io.outs[..3].iter().all(|o| o.len() == r.frame_len) && io.n == r.frame_len;
                // a file from RAM: its stored pictures are already the
                // raster's form — each line is its picture row converted
                // to R, G, B (the field's own picture), nothing else
                if let (true, Some((pics, fmt))) = (whole, feeder.raster_pics()) {
                    use rayon::prelude::*;
                    let spl = r.spl;
                    let (a, rest) = io.outs.split_at_mut(1);
                    let (b, c) = rest.split_at_mut(1);
                    let rows = &r.row_of_line;
                    a[0].par_chunks_mut(spl).zip(b[0].par_chunks_mut(spl)).zip(c[0].par_chunks_mut(spl)).enumerate().with_min_len(16).for_each(|(l, ((rr, gg), bb))| {
                        let row = rows[l];
                        if row < 0 || row as usize >= fmt.h {
                            rr.fill(0.0);
                            gg.fill(0.0);
                            bb.fill(0.0);
                            return;
                        }
                        let pic = pics[crate::encoder::row_field(s525, row as usize)];
                        crate::media::raster_line(pic, fmt.w, fmt.h, fmt.k0, row as usize, rr, gg, bb);
                    });
                    direct = true;
                } else if whole {
                    let (a, rest) = io.outs.split_at_mut(1);
                    let (b, c) = rest.split_at_mut(1);
                    r.rasterize_into(s525, [&self.pics.fields[0], &self.pics.fields[1]], [&mut *a[0], &mut *b[0], &mut *c[0]]);
                    direct = true;
                } else {
                    r.rasterize(s525, [&self.pics.fields[0], &self.pics.fields[1]], &mut self.planes);
                }
                self.raster_ms += t_r.elapsed().as_secs_f64() * 1e3;
            }
            self.still = if direct { None } else { feeder.still_pattern() };
            self.luma_ok = false;
        }
        // AV sync pattern: its beep goes with the flash frame
        let av_beep = self.file.is_none() && self.p.idx("pattern") == crate::pattern::AV_SYNC && crate::pattern::av_flash(feeder.last_frame_time(), std.scan == Scan::L525);
        let n = io.n;
        if !direct {
            for (o, p) in io.outs.iter_mut().zip(&self.planes) {
                o.copy_from_slice(&p[..n]);
            }
        }
        // luma: only when patched (kept with a still picture)
        if io.outs.len() > 3 && io.used.get(3).copied().unwrap_or(true) {
            if direct {
                let (rgb, rest) = io.outs.split_at_mut(3);
                for (((y, r), g), b) in rest[0][..n].iter_mut().zip(&rgb[0][..n]).zip(&rgb[1][..n]).zip(&rgb[2][..n]) {
                    *y = 0.299 * r + 0.587 * g + 0.114 * b;
                }
            } else {
                if !self.luma_ok || self.luma.len() != n {
                    let [r, g, b] = &self.planes;
                    self.luma.clear();
                    self.luma.extend(r[..n].iter().zip(&g[..n]).zip(&b[..n]).map(|((r, g), b)| 0.299 * r + 0.587 * g + 0.114 * b));
                    self.luma_ok = true;
                }
                io.outs[3][..n].copy_from_slice(&self.luma);
            }
        }
        // programme audio
        let na = io.audio.0.len();
        let (l, rr) = &mut *io.audio;
        l.clear();
        rr.clear();
        // ((v0.8.126) the file's seconds a played second: a retimed file's sound with its pictures)
        let feeder_speed = self.feeder.as_ref().map_or(1.0, |f| f.speed());
        match (self.audio_ram.as_mut(), self.audio_in.as_mut()) {
            (Some((c, pos)), _) if !freeze => {
                // (the stored sound is at 48 kHz; the programme audio rate
                // is too; (v0.8.126) a retimed file's read at its speed)
                *pos = c.take_at(*pos, na, feeder_speed, looped, l, rr);
            }
            (None, Some(a)) if !freeze => a.take_stereo(na, l, rr),
            (None, None) if av_beep => {
                // AV sync: 1 kHz at −12 dBFS for the flash frame
                self.tone.take(na, 1000.0, 0.25, l);
                rr.extend_from_slice(l);
            }
            (None, None) if self.file.is_none() && self.p.on("tone") && self.p.idx("pattern") != crate::pattern::AV_SYNC => {
                // bars and tone: 1 kHz at −12 dBFS on both channels
                self.tone.take(na, 1000.0, 0.25, l);
                rr.extend_from_slice(l);
            }
            _ => {}
        }
        l.resize(na, 0.0);
        rr.resize(na, 0.0);
        // the sound on the audio outputs (patched ones only): L, R, (L + R) / 2
        let (l, rr) = (&io.audio.0, &io.audio.1);
        for k in 0..3 {
            if !io.used.get(4 + k).copied().unwrap_or(false) {
                continue;
            }
            let m: Vec<f32>;
            let a: &[f32] = match k {
                0 => l,
                1 => rr,
                _ => {
                    m = l.iter().zip(rr.iter()).map(|(x, y)| 0.5 * (x + y)).collect();
                    &m
                }
            };
            if let Some(o) = io.outs.get_mut(4 + k) {
                let len = o.len().min(n);
                audio_to_signal(a, &mut self.aprev[k], &mut o[..len]);
            }
        }
    }
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

// ---------------------------------------------------------------------------
// Encoder
// ---------------------------------------------------------------------------

const ENC_IN: [Port; 3] = [port("r", "R"), port("g", "G"), port("b", "B")];
const ENC_OUT: [Port; 9] = [
    port("video", "Composite"),
    port("y", "S-Video Y"),
    port("c", "S-Video C"),
    port("y_comp", "Component Y"),
    port("pb", "Pb"),
    port("pr", "Pr"),
    port("r", "R"),
    port("g", "G (sync)"),
    port("b", "B"),
];

pub struct EncoderM {
    d: Desc,
    p: ParamSet,
    enc: Encoder,
    cc: String,
    /// zero input for unpatched ports; frame buffers for odd block sizes
    zero: Vec<f32>,
    video: Vec<f32>,
    ybuf: Vec<f32>,
}

impl EncoderM {
    pub fn new(std: &Standard) -> Self {
        let mut ps = encoder_params();
        ps.0.retain(|p| p.key != "outputs");
        let d = Desc {
            frame_only: true,
            modulatable: false,
            native_in: false,
            audio_in: Some(0),
            audio_in2: None,
            viz: false,
            ..desc(
                "encoder",
                Category::Io,
                "Broadcast generator: R, G, B (0…1) -> composite with sync, burst and VBI data, plus S-Video, component and RGB. Patch R alone for monochrome (G and B then follow R).",
                &ENC_IN,
                &ENC_OUT,
                None,
            )
        };
        EncoderM { d, p: ps, enc: Encoder::new(std.clone()), cc: String::new(), zero: Vec::new(), video: Vec::new(), ybuf: Vec::new() }
    }
}

impl Module for EncoderM {
    fn desc(&self) -> &Desc {
        &self.d
    }
    fn params(&self) -> &ParamSet {
        &self.p
    }
    fn params_mut(&mut self) -> &mut ParamSet {
        &mut self.p
    }
    fn reset(&mut self, std: &Standard) {
        if self.enc.base.system != std.system {
            self.enc = Encoder::new(std.clone());
        }
    }
    fn set_data(&mut self, data: &str) {
        self.cc = data.to_string();
    }
    fn process(&mut self, io: &mut Io) {
        let n = io.n;
        // unpatched inputs read as 0 (a persistent zero buffer: no allocation per frame)
        if self.zero.len() != n {
            self.zero = vec![0.0; n];
        }
        let ins = io.ins;
        let inp = |i: usize| ins.get(i).copied().flatten();
        let z: &[f32] = &self.zero;
        let r = inp(0).unwrap_or(z);
        // R alone = monochrome
        let (g, b) = match (inp(1), inp(2)) {
            (None, None) if inp(0).is_some() => (r, r),
            (g, b) => (g.unwrap_or(z), b.unwrap_or(z)),
        };
        // genlocked: colour framing from the house sample counter
        self.enc.abs_sample = io.abs;
        self.enc.frame_index = io.frame;
        self.enc.cc_text = if self.cc.is_empty() { "NTSC SYNTH - REAL TIME COMPOSITE VIDEO".into() } else { self.cc.clone() };
        let sv = io.used.get(1).copied().unwrap_or(false) || io.used.get(2).copied().unwrap_or(false);
        let src = EncSrc::Raster([r, g, b]);
        // straight into the output buffers (the composite, and for S-Video
        // the luma wire; C = composite - Y)
        let spf = self.enc.std.samples_per_frame();
        if n == spf && io.outs.len() >= 3 {
            let (o0, rest) = io.outs.split_at_mut(1);
            let y: &mut [f32] = if sv { &mut rest[0][..] } else { &mut [] };
            self.enc.encode_slices(src, &mut o0[0][..], sv.then_some(y), &self.p);
            if sv {
                let (y, c) = rest.split_at_mut(1);
                for ((c, &v), &y) in c[0].iter_mut().zip(o0[0].iter()).zip(y[0].iter()) {
                    *c = v - y;
                }
            }
        } else {
            // (other block sizes: through the encoder's own buffers)
            let mut v = std::mem::take(&mut self.video);
            let mut yb = std::mem::take(&mut self.ybuf);
            v.resize(spf, 0.0);
            yb.resize(spf, 0.0);
            self.enc.encode_slices(src, &mut v, sv.then_some(&mut yb[..]), &self.p);
            let m = n.min(spf);
            io.outs[0][..m].copy_from_slice(&v[..m]);
            if sv {
                if let Some(o) = io.outs.get_mut(1) {
                    o[..m].copy_from_slice(&yb[..m]);
                }
                if let Some(o) = io.outs.get_mut(2) {
                    for k in 0..m {
                        o[k] = v[k] - yb[k];
                    }
                }
            }
            self.video = v;
            self.ybuf = yb;
        }
        // component / RGB: only when patched
        let any = |a: usize, b: usize| (a..b).any(|k| io.used.get(k).copied().unwrap_or(false));
        for (rgb, a) in [(false, 3usize), (true, 6)] {
            if any(a, a + 3) {
                let pl = self.enc.encode_rgb_like(src, rgb);
                for (k, s) in (a..a + 3).zip(pl.iter()) {
                    if let Some(o) = io.outs.get_mut(k) {
                        o.copy_from_slice(&s[..n]);
                    }
                }
            }
        }
    }
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

// ---------------------------------------------------------------------------
// TV
// ---------------------------------------------------------------------------

/// TV input ports (Block wire names, in port order).
pub const TV_PORTS: [&str; 9] = ["video", "y", "c", "y_comp", "pb", "pr", "r", "g", "b"];
/// The TV's Audio L / R inputs (after the video ports): heard on the
/// speakers (one alone plays on both sides).
pub const TV_AUDIO_L: usize = 9;
pub const TV_AUDIO_R: usize = 10;
const TV_IN: [Port; 11] = [
    port("video", "Composite"),
    port("y", "S-Video Y"),
    port("c", "S-Video C"),
    port("y_comp", "Component Y"),
    port("pb", "Pb"),
    port("pr", "Pr"),
    port("r", "R"),
    port("g", "G (sync)"),
    port("b", "B"),
    port("audio_l", "Audio L"),
    port("audio_r", "Audio R"),
];

pub struct Tv {
    d: Desc,
    p: ParamSet,
    /// Composite out (when patched): this TV's own receiver — the picture
    /// as it decodes it — and an encoder making composite of it again.
    out: Option<TvOut>,
    /// The main TV (set by the engine): its screen also wants each field's
    /// composite (the slow-motion scope).
    pub main: bool,
    /// Slow motion (set by the engine): the main screen draws each set
    /// field as the beam does, so its pictures are one per set field
    /// (`Decoder::by_time` off).
    pub slow: bool,
    /// CRTX on (the main TV only makes tube drive).
    pub crtx: bool,
    /// This frame's screen pictures from the Composite out's receiver
    /// (shown TV, Composite out patched): the screen shows these instead
    /// of decoding the same signal a second time. Taken by the engine.
    pub pre: Option<TvPre>,
}

/// A TV's screen output as its own receiver decoded it (see `Tv::pre`).
#[derive(Clone, Debug, Default)]
pub struct TvPre {
    /// (woven frame snapshot RGBA, row parity, APL, row ages) per field
    pub fields: Vec<crate::decoder::ScreenPic>,
    /// per field its composite (main TV only)
    pub raws: Vec<Vec<f32>>,
    pub status: crate::decoder::DecoderStatus,
    pub cc: String,
    /// CRTX: the tube's drive per field (main TV with CRTX on).
    pub drive: Vec<crate::decoder::DriveField>,
}

/// A TV's composite output: its picture (decoded with its settings, about
/// one frame late, both fields of a frame together) encoded again.
struct TvOut {
    rx: DecoderM,
    enc: Encoder,
    ep: ParamSet,
    buf: Vec<f32>,
}

const TV_OUT: [Port; 1] = [port("video", "Composite out")];

/// A TV's own switches (not receiver settings): kept when another TV's
/// receiver settings are copied over.
pub const TV_OWN: [&str; 3] = ["show", "out_vbi", "out_color"];

/// The TV module's own settings (after the receiver's): whether its
/// picture is shown, and what its composite output carries.
fn tv_params() -> ParamSet {
    let mut p = decoder_params();
    // off: no picture (no window, the main screen black), the receiver not
    // run for the screen — a TV in a chain kept for its Composite out
    p.0.push(Param::toggle("show", "Show picture", true).in_group("TV"));
    // (on: the received vertical interval — teletext, captions, test
    // lines, WSS — passed on, as a set's CVBS out; off: blanked)
    p.0.push(Param::toggle("out_vbi", "Composite out: VBI data (test lines, captions…)", false).in_group("TV"));
    p.0.push(Param::toggle("out_color", "Composite out: colour", true).in_group("TV"));
    p
}

impl Tv {
    pub fn new() -> Self {
        let d = Desc {
            frame_only: true,
            modulatable: false,
            native_in: false,
            audio_in: None,
            audio_in2: None,
            viz: false,
            ..desc(
                "tv",
                Category::Io,
                "The receiver and screen. Show picture (the face's button) off: no picture, the screen not decoded — the TV kept for its Composite out, its picture (as this receiver decodes it, with its sync, colour decoding, killer, ABL…) encoded into composite again, one frame late (a frame store: both fields of a frame together, in their order, its VBI with it): TVs in a chain each add their own interpretation and a frame. Every TV has its own receiver settings (input connector, sync, colour…). The first TV in the patch is the main screen: its settings are also in the Receiver tab. Every other TV is a separate receiver in its own window (video, with that TV's receiver settings under it; the window's button hides them), set in its own window or in the inspector; closing the window hides it, the inspector's Show window opens it again. Audio L / Audio R (as a set's RCA audio jacks): whatever is patched there is what the speakers (and the recorder) play — an Audio source's outputs, or even composite video, to hear it (line whine, field buzz); one alone plays on both sides.",
                &TV_IN,
                &TV_OUT,
                Some(0),
            )
        };
        // (its receiver settings: every TV's own, the main TV's too — the
        // Receiver tab edits the main TV's node)
        Tv { d, p: tv_params(), out: None, main: false, slow: false, crtx: false, pre: None }
    }
}

impl Default for Tv {
    fn default() -> Self {
        Self::new()
    }
}

impl Module for Tv {
    fn desc(&self) -> &Desc {
        &self.d
    }
    fn params(&self) -> &ParamSet {
        &self.p
    }
    fn params_mut(&mut self) -> &mut ParamSet {
        &mut self.p
    }
    fn reset(&mut self, std: &Standard) {
        if let Some(o) = self.out.as_mut() {
            if o.rx.dec.std.system != std.system {
                self.out = None;
            }
        }
    }
    fn process(&mut self, io: &mut Io) {
        self.pre = None;
        // nothing to do unless the Composite out is patched
        if !io.used.first().copied().unwrap_or(false) || io.outs.is_empty() {
            self.out = None;
            return;
        }
        let n = io.n;
        let o = self.out.get_or_insert_with(|| TvOut {
            rx: DecoderM::new(io.std),
            enc: Encoder::new(io.std.clone()),
            ep: encoder_params(),
            buf: Vec::new(),
        });
        o.rx.p.copy_values(&self.p);
        // a shown TV: this receiver is also its screen's (one decode: the
        // screen takes these fields, `pre`)
        let show = self.p.on("show");
        o.rx.keep = show;
        o.rx.dec.screen = show;
        o.rx.dec.want_raw = show && self.main;
        o.rx.dec.by_time = !(self.main && self.slow);
        // (CRTX: the tube's drive as well; the 2D picture stays — the
        // Composite out re-encodes it)
        o.rx.dec.want_drive = show && self.main && self.crtx;
        // "VBI data" on: the received vertical interval goes out again
        let vbi = self.p.on("out_vbi");
        o.rx.dec.want_vbi = vbi;
        o.rx.decode_io(io);
        if show {
            let dec = &mut o.rx.dec;
            self.pre = Some(TvPre {
                fields: std::mem::take(&mut dec.fields_out),
                raws: std::mem::take(&mut dec.fields_raw),
                status: dec.status,
                cc: dec.cc_text().to_string(),
                drive: std::mem::take(&mut dec.drive_out),
            });
        } else {
            o.rx.dec.fields_raw.clear();
            o.rx.dec.drive_out.clear();
        }
        let planes = &o.rx.planes;
        // the picture as composite again (genlocked to the house counter).
        // The vertical interval: blank, or ("VBI data" on) what the set
        // received there — as a real set's CVBS / monitor out, which passes
        // the demodulated video on (teletext, captions, test lines, WSS a
        // recorder can take from it); never data of the TV's own (the
        // encoder's generators stay off)
        for k in ["vits", "cc", "teletext", "wss"] {
            o.ep.set(k, 0.0);
        }
        o.enc.vbi_pass.clear();
        if vbi {
            let dec = &o.rx.dec;
            // (lines not refreshed in the last few fields: none received)
            // (from the frame store: the VBI of the frame the picture comes
            // from, delayed with it)
            let fresh = dec.status.fields.saturating_sub(4);
            o.enc.vbi_pass.extend(dec.pair_vbi.iter().map(|(f, v)| if *f >= fresh && *f > 0 { v.clone() } else { Vec::new() }));
        }
        o.ep.set("color", if self.p.on("out_color") { 1.0 } else { 0.0 });
        o.enc.abs_sample = io.abs;
        o.enc.frame_index = io.frame;
        let src = EncSrc::Raster([&planes[0][..], &planes[1][..], &planes[2][..]]);
        let spf = o.enc.std.samples_per_frame();
        if n == spf {
            o.enc.encode_slices(src, &mut io.outs[0][..n], None, &o.ep);
        } else {
            o.buf.resize(spf, 0.0);
            o.enc.encode_slices(src, &mut o.buf, None, &o.ep);
            let m = n.min(spf);
            io.outs[0][..m].copy_from_slice(&o.buf[..m]);
        }
    }
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

// ---------------------------------------------------------------------------
// Decoder (composite -> R, G, B)
// ---------------------------------------------------------------------------

const DEC_OUT: [Port; 3] = [port("r", "R"), port("g", "G"), port("b", "B")];

pub struct DecoderM {
    d: Desc,
    p: ParamSet,
    dec: Decoder,
    /// Keep the decoder's screen fields (`fields_out`) for the caller
    /// (a TV whose screen shows them) instead of dropping them.
    keep: bool,
    raster: Raster,
    /// (v0.8.157) The woven frame as RGB 0…1: the image of both fields (`rasterize` takes
    /// each row from the field it belongs to — here the same image). Before, two images,
    /// each the whole frame converted again.
    field: FieldImage,
    planes: [Vec<f32>; 3],
    s525: bool,
}

impl DecoderM {
    pub fn new(std: &Standard) -> Self {
        let d = Desc {
            frame_only: true,
            modulatable: false,
            native_in: false,
            audio_in: None,
            audio_in2: None,
            viz: false,
            ..desc(
                "decoder",
                Category::Io,
                "A full TV receiver whose picture comes out as R, G, B (0…1) signals again, to process a decoded picture with synth modules (one frame of delay: a frame store holding both fields of a frame).",
                &TV_IN,
                &DEC_OUT,
                Some(0),
            )
        };
        DecoderM {
            d,
            p: decoder_params(),
            dec: Decoder::new(std.clone()),
            keep: false,
            raster: Raster::new(std),
            field: FieldImage::black(std.width, std.height),
            planes: Default::default(),
            s525: std.scan == Scan::L525,
        }
    }
}

impl Module for DecoderM {
    fn desc(&self) -> &Desc {
        &self.d
    }
    fn params(&self) -> &ParamSet {
        &self.p
    }
    fn params_mut(&mut self) -> &mut ParamSet {
        &mut self.p
    }
    fn reset(&mut self, std: &Standard) {
        if self.dec.std.system != std.system {
            // a new receiver for the new standard, with the user's settings
            let p = self.p.clone();
            *self = DecoderM::new(std);
            self.p.copy_values(&p);
        }
    }
    fn process(&mut self, io: &mut Io) {
        let n = io.n;
        self.decode_io(io);
        for (o, p) in io.outs.iter_mut().zip(&self.planes) {
            o.copy_from_slice(&p[..n]);
        }
    }
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl DecoderM {
    /// Decode this frame's inputs (the TV ports) with the settings `p`:
    /// the woven picture as R, G, B planes on the raster (`planes`, about a
    /// frame late). Also the TV module's Composite out.
    fn decode_io(&mut self, io: &Io) {
        let n = io.n;
        // (v0.8.157) the wires straight from the inputs (`feed_wires`: what `feed_block` did
        // with a Block of their copies — the same samples; an open composite jack 0 V of the
        // block's length), not copied into a Block first
        let zeros: Vec<f32>;
        let video: &[f32] = match io.input(0) {
            Some(s) => s,
            None => {
                zeros = vec![0.0; n];
                &zeros
            }
        };
        let wire = |name: &str| match TV_PORTS.iter().position(|w| *w == name) {
            Some(0) => Some(video),
            Some(k) => io.input(k),
            None => None,
        };
        self.dec.set_params(&self.p);
        self.dec.want_pair = true;
        // (v0.8.157) the screen's pictures only for a caller that keeps them (a shown TV):
        // otherwise they were made and dropped below
        self.dec.want_pictures = self.keep;
        self.dec.feed_wires(video.len(), io.input(0).is_none(), wire);
        if !self.keep {
            self.dec.fields_out.clear();
        }
        // the woven frame (RGBA) -> the field image (both fields) -> raster. The
        // outputs are the receiver's decoded picture as a signal (the CRT
        // drive, retimed to the house raster through a frame store, which
        // the re-encoding needs anyway), not the screen: no phosphor
        // fading, no gradual field pairing; a row the receiver did not
        // redraw holds its last value, as in a frame synchroniser. The
        // store holds whole frames (`pair_frame`: the woven frame when a
        // frame's second field was complete): both fields of one frame go
        // out together, in their order, one frame late. (Before v0.8.98
        // the frame at the block end: field 1 of frame n with field 2 of
        // n − 1 — the field order reversed on motion.)
        let (w, h) = (self.raster.width, self.raster.height);
        let fr: &[u8] = if self.dec.pair_frame.len() >= w * h * 4 { &self.dec.pair_frame } else { &self.dec.frame };
        if fr.len() >= w * h * 4 {
            let f = &mut self.field;
            if f.w != w || f.h != h {
                *f = FieldImage::black(w, h);
            }
            // ((v0.8.157) once, row by row in parallel: the same conversion per pixel)
            use rayon::prelude::*;
            f.rgb.par_chunks_mut((3 * w).max(1)).zip(fr.par_chunks((4 * w).max(1))).for_each(|(d, s)| {
                for (d, s) in d.chunks_exact_mut(3).zip(s.chunks_exact(4)) {
                    d[0] = s[0] as f32 * (1.0 / 255.0);
                    d[1] = s[1] as f32 * (1.0 / 255.0);
                    d[2] = s[2] as f32 * (1.0 / 255.0);
                }
            });
        }
        self.raster.rasterize(self.s525, [&self.field, &self.field], &mut self.planes);
    }
}

// ---------------------------------------------------------------------------
// Sync splitter
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct SyncSplit {
    sep: Option<super::syncsep::SyncSep>,
    /// (v0.8.137) The separator chip's input (LM1881): coupling capacitor,
    /// sync-tip clamp, input filter.
    clamp: Option<super::syncsep::TipClamp>,
    /// Any of the separator's outputs (H / V sync, field, burst) patched:
    /// otherwise it is not run (the clamp runs: the split needs it).
    need_sep: bool,
    /// Line period the separator was made for (a standard change remakes it)
    /// and the sample rate the clamp was made for.
    spl: usize,
    fs: f64,
    /// The standard's sync level (V, negative): the H / V sync pulses' depth
    /// set to "Sync pulses".
    sync_lv: f32,
}

/// Sync splitter parameter indices (`sync_split()` order).
mod ssx {
    pub const SLICING: usize = 0;
    pub const TIP: usize = 1;
    pub const PULSES: usize = 2;
    pub const FILTER: usize = 3;
    pub const THR: usize = 4;
}

impl SyncSplit {
    /// One sample → the seven outputs (parameter values `p`, `sync_split()` order).
    #[inline(always)]
    fn one(&mut self, x: f32, p: &[f32]) -> [f32; 7] {
        let clamp = self.clamp.as_mut().expect("begin() made the clamp");
        let (lp, c) = clamp.step(x);
        let (s, ss) = slice(x, lp, c, p);
        let lv = if p[ssx::PULSES] >= 0.5 { self.sync_lv } else { 1.0 };
        let sep = if self.need_sep { self.sep.as_mut().expect("begin() made the separator").step(ss) } else { [0.0; 4] };
        [if s { x } else { 0.0 }, if s { 0.0 } else { x }, s as u8 as f32, sep[0] * lv, sep[1] * lv, sep[2], sep[3]]
    }
    fn set_up(&mut self, std: &Standard, filter: bool) {
        if self.sep.is_none() || self.spl != std.spl {
            self.sep = Some(super::syncsep::SyncSep::new(std));
            self.spl = std.spl;
        }
        match self.clamp.as_mut() {
            Some(c) if self.fs == std.fs => c.set_filter(std.fs, filter),
            _ => {
                self.clamp = Some(super::syncsep::TipClamp::new(std.fs, filter));
                self.fs = std.fs;
            }
        }
        self.sync_lv = std.v_sync as f32;
    }
}

/// Is the sample sync? (the split's gate: the input itself; the separator's:
/// its filtered input `lp`), the clamp's capacitor at `c`. Sync-tip clamp:
/// below the slicing level above the clamped tips; fixed level: below it.
#[inline(always)]
fn slice(x: f32, lp: f32, c: f32, p: &[f32]) -> (bool, bool) {
    if p[ssx::SLICING] < 0.5 {
        let k = p[ssx::TIP] * 1e-3;
        (x + c < k, lp + c < k)
    } else {
        let thr = p[ssx::THR];
        (x < thr, lp < thr)
    }
}

impl Kernel for SyncSplit {
    /// Only a fixed level without the separator keeps nothing from line to
    /// line (the clamp's capacitor and the separator carry on).
    fn line_parallel(&self, p: &ParamSet, _h: &[bool], m: &[usize]) -> bool {
        !self.need_sep && p.0[ssx::SLICING].value >= 0.5 && !m.contains(&ssx::SLICING)
    }
    fn outputs_used(&mut self, used: &[bool]) {
        self.need_sep = used.iter().skip(3).any(|&u| u);
    }
    fn begin(&mut self, std: &Standard, _r: &Raster, _abs: u64, _frame: u64, p: &ParamSet) {
        // on unless outputs_used() (block runs) says otherwise: the 1-sample
        // loop path does not report which outputs are used
        self.need_sep = true;
        self.set_up(std, p.0[ssx::FILTER].value >= 0.5);
    }
    fn reset(&mut self, std: &Standard) {
        self.sep = Some(super::syncsep::SyncSep::new(std));
        self.spl = std.spl;
        let filter = self.clamp.as_ref().is_none_or(|c| c.filtered());
        self.clamp = Some(super::syncsep::TipClamp::new(std.fs, filter));
        self.fs = std.fs;
        self.sync_lv = std.v_sync as f32;
    }
    fn sample(&mut self, t: &mut Tick, _r: &Raster) {
        let o = self.one(t.ins[0], &t.p);
        t.outs[..7].copy_from_slice(&o);
    }
    fn has_block(&self, _p: &[f32], _h: &[bool]) -> bool {
        true
    }
    fn block(&mut self, _b: &Blk, _h: &[bool], i: &[&[f32]], p: &[f32], o: &mut [&mut [f32]]) {
        let x = i[0];
        let lv = if p[ssx::PULSES] >= 0.5 { self.sync_lv } else { 1.0 };
        let need = self.need_sep;
        let (Some(clamp), Some(sep)) = (self.clamp.as_mut(), self.sep.as_mut()) else { return };
        let [o0, o1, o2, h, v, f, b, ..] = o else { return };
        // the clamp along the signal (its capacitor carries over from sample
        // to sample): each sample's gates, bit 0 the split's (the input
        // itself), bit 1 the separator's (its filtered input); one loop per
        // slicing mode
        let (clamped, k, thr) = (p[ssx::SLICING] < 0.5, p[ssx::TIP] * 1e-3, p[ssx::THR]);
        let mut g = vec![0u8; x.len()];
        if clamped {
            for (gj, &xv) in g.iter_mut().zip(x) {
                let (lp, c) = clamp.step(xv);
                *gj = (xv + c < k) as u8 | ((lp + c < k) as u8) << 1;
            }
        } else {
            for (gj, &xv) in g.iter_mut().zip(x) {
                let (lp, _) = clamp.step(xv);
                *gj = (xv < thr) as u8 | ((lp < thr) as u8) << 1;
            }
        }
        // then the split (in parallel chunks) while the separator runs
        // along the gates (its state carries on)
        let split = || {
            use rayon::prelude::*;
            const CH: usize = 16384;
            o0.par_chunks_mut(CH).zip(o1.par_chunks_mut(CH)).zip(o2.par_chunks_mut(CH)).zip(x.par_chunks(CH).zip(g.par_chunks(CH))).for_each(|(((o0, o1), o2), (x, g))| {
                for j in 0..x.len() {
                    let s = g[j] & 1 != 0;
                    o0[j] = if s { x[j] } else { 0.0 };
                    o1[j] = if s { 0.0 } else { x[j] };
                    o2[j] = s as u8 as f32;
                }
            });
        };
        let separate = || {
            if need {
                for (j, &gj) in g.iter().enumerate() {
                    let r = sep.step(gj & 2 != 0);
                    h[j] = r[0] * lv;
                    v[j] = r[1] * lv;
                    f[j] = r[2];
                    b[j] = r[3];
                }
            } else {
                for out in [h, v, f, b] {
                    out.fill(0.0);
                }
            }
        };
        rayon::join(split, separate);
    }
}

pub fn sync_split() -> Box<dyn Module> {
    Box::new(Simple::new(
        desc(
            "sync_split",
            Category::Io,
            "Sync separator. Splits a composite signal at the sync slicing level: the sync pulses alone, the picture without its sync, and the composite sync gate (1 during any sync pulse); and, like a sync-separator chip, from the signal's own timing: H sync (one pulse per line, equalising pulses and serrations removed), V sync (the vertical sync interval), Field (0 / 1, odd / even) and Burst gate (the back porch). H / V sync follow the source: an unstable source moves them with it. Slicing: as an LM1881 — the input AC-coupled, its sync tips clamped, sliced 70 mV above them whatever the signal's DC level and size (0.5–2 V p-p: a signal halved by a blend still splits) — or at a fixed level. Input filter: the chip's 500 kHz input low-pass for the separator (chroma and noise near the tips are not taken for sync). H / V sync: gates from 0 to +1 V (triggers), or sync pulses from 0 V down to the sync level (below black: mixed into a picture they are its sync).",
            &[port("in", "Composite")],
            &[
                port("sync", "Sync"),
                port("video", "No sync"),
                port("gate", "Sync gate"),
                port("hsync", "H sync"),
                port("vsync", "V sync"),
                port("field", "Field"),
                port("burst", "Burst gate"),
            ],
            Some(0),
        ),
        // (a module of the I/O shelf: its face shows the first four; the
        // fixed level, used only with that slicing, is in the inspector)
        ParamSet::new(vec![
            Param::choice("slicing", "Slicing", &["Sync-tip clamp (LM1881)", "Fixed level"], 0),
            Param::float("tip", "Above tips", 20.0, 300.0, 70.0, "mV"),
            Param::choice("pulses", "H / V sync", super::gen::SYNC_PULSES, 0),
            Param::toggle("filter", "Input filter (500 kHz)", true),
            Param::float("thr", "Fixed level", -0.4, 0.2, -0.15, "V"),
        ]),
        SyncSplit { sep: None, clamp: None, need_sep: true, spl: 0, fs: 0.0, sync_lv: -0.3 },
    ))
}

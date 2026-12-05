//! Audio: programme audio input (ffmpeg, 48 kHz stereo f32) and output (cpal).
//!
//! * [`AudioIn`] runs a second ffmpeg process that decodes the first audio
//!   stream of the file to raw interleaved stereo f32le at 48 kHz.  A reader
//!   thread fills a bounded channel (~2 s, backpressure on ffmpeg).  The sim
//!   thread pulls exactly `48000 / frame_rate` frames per video frame
//!   ([`AudioIn::take_stereo`] = real L/R, [`AudioIn::take`] = mono mix
//!   (L+R)/2); samples are never dropped or duplicated, missing data
//!   (start-up, no audio stream, end of file) is padded with zeros.
//!   Channel mapping (ffmpeg `pan` filter with renormalised gains): a mono
//!   file gives L = R = the mono signal at unity gain (ffmpeg's default
//!   `-ac 2` upmix would put it 3 dB down in each channel), stereo passes
//!   unchanged, multichannel files get the usual ITU-style downmix
//!   L = FL + 0.707·(FC + BL/SL), normalised so a single source channel keeps
//!   unity gain (LFE dropped).
//! * [`AudioOut`] plays the processed 48 kHz stereo stream on the default
//!   output device (cpal / WASAPI on Windows).  The sim thread pushes ~1600
//!   frames per video frame; the device callback consumes at its own clock.
//!   An [`OutRing`] of stereo frames in between does cubic (Catmull-Rom)
//!   resampling to the device rate (both channels at the same fractional
//!   positions) and adaptive drift control: the read ratio is nudged by at
//!   most ±0.5 % to hold the buffer near 140 ms — as deep as the display
//!   queue (8 fields ≈ 133 / 160 ms), so sound rides out the same
//!   processing hiccups the picture does, and stays in step with it.
//!   Under-runs fade out to silence and re-buffer to the target before
//!   fading back in; excessive growth (> 450 ms, or > target + 300 ms)
//!   fades out, drops the excess and fades back in (no clicks).  Device channel layout: 1 channel → (L+R)/2; 2 → L, R;
//!   more → L, R, then silence on the remaining channels.

use crate::stage::AUDIO_RATE;
use std::collections::VecDeque;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// Input
// ---------------------------------------------------------------------------

/// Stereo frames per chunk sent by the reader thread (42.7 ms).
const IN_CHUNK: usize = 2048;
/// ffmpeg filter mapping any channel layout to stereo (see module docs).
/// `<` renormalises each output's gains over the input channels present, so
/// mono → L = R = mono (unity), stereo → unchanged.
/// (v0.8.126) The sound of a file played at `speed` of its own (its seconds a played second,
/// `source::retime`): resampled to 48 kHz ÷ speed and taken as 48 kHz — slowed or sped up with
/// the pictures, its pitch too, as on a telecine (NTSC's 1000/1001: 48 048 Hz; PAL's film
/// speed-up: 46 080 Hz).
pub fn retime_filter(speed: f64) -> String {
    format!("aresample={},asetrate=48000", (48_000.0 / speed).round() as u32)
}

pub(crate) const PAN_STEREO: &str =
    "pan=stereo|FL<FL+0.7071*FC+0.7071*BL+0.7071*SL|FR<FR+0.7071*FC+0.7071*BR+0.7071*SR";
/// Channel depth: 47 chunks ≈ 2 s of look-ahead.
const IN_CHUNKS: usize = 47;
/// Once audio is flowing, `take` may wait this long for a late chunk.
const IN_WAIT: Duration = Duration::from_millis(20);

/// Desktop audio: what the computer is playing, captured from the default
/// output device (WASAPI loopback on Windows). A capture thread owns the
/// stream and fills a ring at the device's rate; `take_stereo` resamples it
/// to 48 kHz and keeps the delay short (about 0.1 s), dropping old sound if
/// the ring runs ahead and giving silence if it runs dry.
pub struct DesktopIn {
    ring: Arc<Mutex<VecDeque<[f32; 2]>>>,
    rate: Arc<std::sync::atomic::AtomicU32>,
    stop: Arc<AtomicBool>,
    err: Arc<Mutex<Option<String>>>,
    /// Fractional read position in the ring.
    pos: f64,
}

impl DesktopIn {
    pub fn open() -> Self {
        let me = DesktopIn {
            ring: Arc::new(Mutex::new(VecDeque::new())),
            rate: Arc::new(std::sync::atomic::AtomicU32::new(48_000)),
            stop: Arc::new(AtomicBool::new(false)),
            err: Arc::new(Mutex::new(None)),
            pos: 0.0,
        };
        let (ring, rate, stop, err) = (me.ring.clone(), me.rate.clone(), me.stop.clone(), me.err.clone());
        std::thread::Builder::new()
            .name("desktop-audio".into())
            .spawn(move || {
                if let Err(e) = desktop_capture(&ring, &rate, &stop) {
                    *err.lock().unwrap() = Some(e);
                }
            })
            .ok();
        me
    }

    /// Why capturing failed (no device, not supported here…).
    pub fn error(&self) -> Option<String> {
        self.err.lock().unwrap().clone()
    }

    /// Append exactly `n` stereo frames at 48 kHz.
    pub fn take_stereo(&mut self, n: usize, l: &mut Vec<f32>, r: &mut Vec<f32>) {
        let dev = self.rate.load(Ordering::Relaxed).max(1) as f64;
        let step = dev / AUDIO_RATE;
        let mut q = self.ring.lock().unwrap();
        let need = (self.pos + n as f64 * step).ceil() as usize + 1;
        // keep the delay short: past need + 0.25 s, drop down to need + 0.1 s
        let keep = need + (0.1 * dev) as usize;
        if q.len() > keep + (0.15 * dev) as usize {
            let d = q.len() - keep;
            q.drain(..d);
        }
        for i in 0..n {
            let p = self.pos + i as f64 * step;
            let i0 = p as usize;
            let f = (p - i0 as f64) as f32;
            match (q.get(i0), q.get(i0 + 1)) {
                (Some(a), Some(b)) => {
                    l.push(a[0] + (b[0] - a[0]) * f);
                    r.push(a[1] + (b[1] - a[1]) * f);
                }
                _ => {
                    l.push(0.0);
                    r.push(0.0);
                }
            }
        }
        let end = self.pos + n as f64 * step;
        let used = (end as usize).min(q.len());
        q.drain(..used);
        // ran dry: start over at the next sound
        self.pos = if (end as usize) <= used { end - used as f64 } else { 0.0 };
    }
}

impl Drop for DesktopIn {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The capture thread: loopback stream on the default output device until
/// `stop`.
#[cfg(windows)]
fn desktop_capture(ring: &Arc<Mutex<VecDeque<[f32; 2]>>>, rate: &Arc<std::sync::atomic::AtomicU32>, stop: &Arc<AtomicBool>) -> Result<(), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::SampleFormat as F;
    let host = cpal::default_host();
    let dev = host.default_output_device().ok_or("no audio output device")?;
    let sc = dev.default_output_config().map_err(|e| e.to_string())?;
    let cfg: cpal::StreamConfig = sc.config();
    rate.store(cfg.sample_rate, Ordering::Relaxed);
    let ch = cfg.channels.max(1) as usize;
    let cap = cfg.sample_rate as usize * 2;
    fn build<T: cpal::SizedSample + Send + 'static>(dev: &cpal::Device, cfg: &cpal::StreamConfig, ch: usize, cap: usize, ring: Arc<Mutex<VecDeque<[f32; 2]>>>) -> Result<cpal::Stream, cpal::Error>
    where
        f32: cpal::FromSample<T>,
    {
        dev.build_input_stream(
            cfg.clone(),
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let mut q = ring.lock().unwrap();
                for fr in data.chunks(ch) {
                    let a: f32 = fr[0].to_sample();
                    let b: f32 = if ch > 1 { fr[1].to_sample() } else { a };
                    q.push_back([a, b]);
                }
                while q.len() > cap {
                    q.pop_front();
                }
            },
            |_e| {},
            None,
        )
    }
    // (an output device used as an input: WASAPI captures in loopback mode)
    let stream = match sc.sample_format() {
        F::F32 => build::<f32>(&dev, &cfg, ch, cap, ring.clone()),
        F::I16 => build::<i16>(&dev, &cfg, ch, cap, ring.clone()),
        F::U16 => build::<u16>(&dev, &cfg, ch, cap, ring.clone()),
        F::I32 => build::<i32>(&dev, &cfg, ch, cap, ring.clone()),
        f => return Err(format!("unsupported sample format {f:?}")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

#[cfg(not(windows))]
fn desktop_capture(_ring: &Arc<Mutex<VecDeque<[f32; 2]>>>, _rate: &Arc<std::sync::atomic::AtomicU32>, _stop: &Arc<AtomicBool>) -> Result<(), String> {
    Err("desktop audio capture needs Windows (WASAPI loopback)".into())
}

/// Programme audio source decoded by ffmpeg.
pub struct AudioIn {
    rx: Receiver<Vec<f32>>,
    child: Child,
    /// Interleaved stereo frames (L, R, L, R, ...).
    pending: VecDeque<f32>,
    started: bool,
    ended: bool,
    /// Chunks in the channel (hiccup recorder: input starvation).
    queued: Arc<std::sync::atomic::AtomicUsize>,
}

impl AudioIn {
    pub fn open(path: &Path, looped: bool) -> Result<Self, String> {
        Self::open_at(path, looped, 0.0, 1.0)
    }

    /// As `open`, starting at `start` seconds (seek; same `-ss` input seek
    /// as the video source so picture and sound stay together). (v0.8.126) `speed`: the file's
    /// seconds a played second (1/K of a retimed file, `Feeder::speed`): the sound slowed or sped
    /// up with the pictures (`retime_filter`).
    pub fn open_at(path: &Path, looped: bool, start: f64, speed: f64) -> Result<Self, String> {
        let ff = crate::source::ffmpeg_path();
        let mut cmd = Command::new(&ff);
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
        if looped {
            cmd.args(["-stream_loop", "-1"]);
        }
        if start > 0.0 {
            cmd.args(["-ss", &format!("{start:.3}")]);
        }
        cmd.arg("-i").arg(path);
        let af = if (speed - 1.0).abs() > 1e-9 { format!("{PAN_STEREO},{}", retime_filter(speed)) } else { PAN_STEREO.to_string() };
        cmd.args(["-map", "0:a:0?", "-vn", "-sn", "-dn", "-af", &af]);
        cmd.args(["-ac", "2", "-ar", "48000", "-f", "f32le", "pipe:1"]);
        cmd.stdout(Stdio::piped()).stderr(Stdio::null()).stdin(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd.spawn().map_err(|e| format!("cannot start ffmpeg ({}): {e}", ff.display()))?;
        let mut out = child.stdout.take().ok_or("no ffmpeg stdout")?;
        let (tx, rx) = sync_channel::<Vec<f32>>(IN_CHUNKS);
        let queued = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let q2 = queued.clone();
        std::thread::Builder::new()
            .name("ffmpeg-audio".into())
            .spawn(move || {
                let mut bytes = vec![0u8; IN_CHUNK * 8];
                loop {
                    // Fill a whole chunk (or whatever is left at EOF).
                    let mut got = 0;
                    while got < bytes.len() {
                        match out.read(&mut bytes[got..]) {
                            Ok(0) => break,
                            Ok(k) => got += k,
                            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                            Err(_) => break,
                        }
                    }
                    // whole stereo frames only (a partial one can only occur at EOF)
                    let n = got / 8 * 2;
                    if n > 0 {
                        let v: Vec<f32> = bytes[..n * 4]
                            .chunks_exact(4)
                            .map(|b| {
                                let x = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                                if x.is_finite() {
                                    x
                                } else {
                                    0.0
                                }
                            })
                            .collect();
                        // (counted before the send: the reader may take it at once)
                        q2.fetch_add(1, Ordering::Relaxed);
                        if tx.send(v).is_err() {
                            return;
                        }
                    }
                    if got < bytes.len() {
                        return; // EOF / error: dropping tx signals the end
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(AudioIn { rx, child, pending: VecDeque::with_capacity(IN_CHUNK * 2), started: false, ended: false, queued })
    }

    /// Wait (up to `wait`) for the first decoded sound: for a file opened
    /// ahead of time in another thread, so its sound starts with its first
    /// picture instead of a moment of silence.
    pub fn prime(&mut self, wait: std::time::Duration) {
        if self.started || self.ended {
            return;
        }
        match self.rx.recv_timeout(wait) {
            Ok(v) => {
                self.started = true;
                self.pending.extend(v);
                self.queued.fetch_sub(1, Ordering::Relaxed);
            }
            Err(RecvTimeoutError::Disconnected) => self.ended = true,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }

    /// Append exactly `n` stereo frames: left to `l`, right to `r` (zeros if
    /// ffmpeg is not ready / ended).
    pub fn take_stereo(&mut self, n: usize, l: &mut Vec<f32>, r: &mut Vec<f32>) {
        let k = self.fill(n);
        l.reserve(n);
        r.reserve(n);
        let mut it = self.pending.drain(..2 * k);
        while let (Some(a), Some(b)) = (it.next(), it.next()) {
            l.push(a);
            r.push(b);
        }
        drop(it);
        l.extend(std::iter::repeat_n(0.0, n - k));
        r.extend(std::iter::repeat_n(0.0, n - k));
    }

    /// Append exactly `n` samples of the mono mix (L+R)/2 to `out` (zeros if
    /// ffmpeg is not ready / ended). For a mono file this is the file's
    /// signal, bit-exact.
    pub fn take(&mut self, n: usize, out: &mut Vec<f32>) {
        let k = self.fill(n);
        out.reserve(n);
        let mut it = self.pending.drain(..2 * k);
        while let (Some(a), Some(b)) = (it.next(), it.next()) {
            out.push(0.5 * (a + b));
        }
        drop(it);
        out.extend(std::iter::repeat_n(0.0, n - k));
    }

    /// Try to have `n` frames pending; returns how many are available (≤ n).
    fn fill(&mut self, n: usize) -> usize {
        let t0 = crate::hiccup::on().then(Instant::now);
        let k = self.fill_inner(n);
        // hiccup recorder: chunks waiting, time waited, frames padded
        if let Some(t0) = t0 {
            let q = self.queued.load(Ordering::Relaxed) as u64;
            crate::hiccup::rec_at(crate::hiccup::at_us(t0), crate::hiccup::kind::AIN, [q, crate::hiccup::dur_us(t0.elapsed()), (n - k) as u64, 0, 0]);
        }
        k
    }

    fn fill_inner(&mut self, n: usize) -> usize {
        let need = 2 * n;
        let mut deadline: Option<Instant> = None;
        while self.pending.len() < need && !self.ended {
            match self.rx.try_recv() {
                Ok(v) => {
                    self.started = true;
                    self.pending.extend(v);
                    self.queued.fetch_sub(1, Ordering::Relaxed);
                }
                Err(TryRecvError::Disconnected) => self.ended = true,
                Err(TryRecvError::Empty) => {
                    // Before the first chunk: don't stall the sim (ffmpeg start-up).
                    // Afterwards ffmpeg decodes far faster than real time, so an
                    // empty queue is a short hiccup: wait briefly for it.
                    if !self.started {
                        break;
                    }
                    let d = *deadline.get_or_insert_with(|| Instant::now() + IN_WAIT);
                    let now = Instant::now();
                    if now >= d {
                        break;
                    }
                    match self.rx.recv_timeout(d - now) {
                        Ok(v) => {
                            self.pending.extend(v);
                            self.queued.fetch_sub(1, Ordering::Relaxed);
                        }
                        Err(RecvTimeoutError::Disconnected) => self.ended = true,
                        Err(RecvTimeoutError::Timeout) => break,
                    }
                }
            }
        }
        n.min(self.pending.len() / 2)
    }
}

impl Drop for AudioIn {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// ---------------------------------------------------------------------------
// Output ring + resampler + drift control (no cpal dependency, testable)
// ---------------------------------------------------------------------------

/// Buffer level held by the drift control. Matches the display queue's
/// depth: the picture is shown that much after it is made, so the sound
/// is in step with it, and both survive the same production hiccups (a
/// 70 ms buffer under-ran on load spikes the 8-field video queue absorbed).
const TARGET_MS: f64 = 140.0;
/// Adaptive jitter buffer: each drop-out raises the target by this much
/// (up to MAX_TARGET_MS), so a patch that keeps starving the sound gets a
/// deeper buffer. A dropped field on screen is hardly visible, a hole in
/// the sound is not, so the sound may buffer deeper than the picture.
/// Every RECOVER_S without a drop-out the target comes down by what the
/// buffer did not use in that time (its lowest level, less LOW_MS +
/// SPARE_MS): after a one-off hiccup it is back to TARGET_MS within
/// RECOVER_S; with stalls that keep coming it settles just deep enough for
/// them. An excess of more than SKIP_OVER_MS over the lowered target is
/// dropped at once (one short fade), the rest by the drift control.
const STEP_MS: f64 = 60.0;
const MAX_TARGET_MS: f64 = 600.0;

/// (v0.8.125) The speakers' ring (`AudioOut`), for `expect_break` from the simulation's thread.
static SPEAKERS: Mutex<Option<std::sync::Weak<Mutex<OutRing>>>> = Mutex::new(None);

/// (v0.8.125) The program is about to stop the sound for a moment, at most `most`: a standard
/// switch builds the simulation anew for the other system (the owner's patch took 320 ms for its
/// first PAL frame, hiccup log 2026-11-12 08:09). A drop-out in that time fades out and back in
/// as any other but does not deepen the buffer (STEP_MS): a one-off, not a load to buffer
/// against — deepened, the sound lagged the picture by 60 ms for the next 10 s.
pub fn expect_break(most: Duration) {
    let ring = SPEAKERS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|w| w.upgrade());
    if let Some(r) = ring {
        lock(&r).break_until = Some(Instant::now() + most);
    }
}
const RECOVER_S: f64 = 10.0;
const SPARE_MS: f64 = 40.0;
const SKIP_OVER_MS: f64 = 30.0;
/// Start fading out when less than this is left (fade takes FADE_MS).
const LOW_MS: f64 = 8.0;
/// Above this (or above the target + 300 ms, if more) the excess is
/// dropped (with fades).
const HIGH_MS: f64 = 450.0;
/// Hard cap applied in `push` (protects memory if the callback stalls).
const HARD_MS: f64 = 1000.0;
const FADE_MS: f64 = 4.0;
/// Maximum ratio correction (±0.5 %).
const MAX_ADJ: f64 = 0.005;
/// Proportional gain: full correction at 28 ms level error at TARGET_MS
/// (the level error
/// is measured relative to the target, so the gain scales with it: the
/// loop keeps the same dynamics whatever the target).
const KP: f64 = MAX_ADJ / (28.0 / TARGET_MS);
/// Integral gain (integral time 20 s): removes the static level offset that
/// a pure P controller leaves for a constant clock drift. With the plant
/// d(err)/dt = -adj / target this gives a damping ratio of ~0.95.
const KI: f64 = KP / 20.0;
/// Smoothing of the measured buffer level (averages the 33 ms push sawtooth).
const LEVEL_TAU: f64 = 0.5;
/// Smoothing of the ratio correction itself (no audible pitch steps).
const ADJ_TAU: f64 = 0.3;

const MS: f64 = AUDIO_RATE / 1000.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum OutState {
    /// Silence; waiting for the buffer to reach the target.
    Buffering,
    Playing,
    /// Fading out because the buffer is about to run dry.
    Draining,
    /// Fading out before dropping the excess of an over-full buffer.
    Skipping,
}

/// 48 kHz stereo FIFO (frames `[L, R]`) read by a fractional-rate cubic
/// interpolator (both channels at the same positions, so the stereo image
/// and inter-channel timing are untouched).
pub(crate) struct OutRing {
    q: VecDeque<[f32; 2]>,
    /// Read position into `q`; `q[floor(pos) - 1]` is kept as history.
    pos: f64,
    /// Nominal input samples per output frame (48000 / device rate).
    base: f64,
    dev_rate: f64,
    adj: f64,
    integ: f64,
    level_avg: f64,
    /// Current buffer target (48 kHz samples), adaptive (see STEP_MS).
    target: f64,
    /// Playing time since the last drop-out or target change (s), and the
    /// lowest buffer level in it (samples): see RECOVER_S.
    calm: f64,
    low_lvl: f64,
    state: OutState,
    gain: f32,
    fade_step: f32,
    vol: f32,
    vol_target: f32,
    /// (v0.8.125) An announced break (`expect_break`) until then: its drop-out does not deepen
    /// the buffer.
    break_until: Option<Instant>,
    vol_k: f32,
    last: [f32; 2],
    /// Counters (diagnostics / tests).
    underruns: u64,
    skips: u64,
    /// Hiccup recorder for under-run / overflow / resume events and the
    /// device callback records (`AudioOut` sets the app's; None: nothing
    /// recorded, as in the tests).
    pub(crate) diag: Option<&'static crate::hiccup::Recorder>,
}

impl OutRing {
    pub(crate) fn new(dev_rate: f64) -> Self {
        let mut r = OutRing {
            q: VecDeque::with_capacity((HARD_MS * MS) as usize + 4096),
            pos: 0.0,
            base: 1.0,
            dev_rate: 48_000.0,
            adj: 0.0,
            integ: 0.0,
            level_avg: 0.0,
            target: TARGET_MS * MS,
            calm: 0.0,
            low_lvl: f64::INFINITY,
            state: OutState::Buffering,
            gain: 0.0,
            fade_step: 0.0,
            vol: 1.0,
            vol_target: 1.0,
            break_until: None,
            vol_k: 0.0,
            last: [0.0; 2],
            underruns: 0,
            skips: 0,
            diag: None,
        };
        r.set_rate(dev_rate);
        r
    }

    pub(crate) fn set_rate(&mut self, dev_rate: f64) {
        self.dev_rate = dev_rate.max(1000.0);
        self.base = AUDIO_RATE / self.dev_rate;
        self.fade_step = (1.0 / (FADE_MS * 1e-3 * self.dev_rate)) as f32;
        self.vol_k = (1.0 - (-1.0 / (0.02 * self.dev_rate)).exp()) as f32; // 20 ms volume glide
    }

    pub(crate) fn set_volume(&mut self, v: f32) {
        self.vol_target = if v.is_finite() { v.max(0.0) } else { 0.0 };
    }

    /// Samples (at 48 kHz) queued ahead of the read position.
    fn avail(&self) -> f64 {
        (self.q.len() as f64 - self.pos).max(0.0)
    }

    pub(crate) fn buffered_ms(&self) -> f32 {
        (self.avail() / MS) as f32
    }

    /// Hiccup recorder: buffered audio (µs), target (µs), state code (low 4
    /// bits) + 16 × device rate (Hz), and drift ratio (ppm + 1e6).
    pub(crate) fn diag_state(&self) -> (u64, u64, u64, u64) {
        let st = match self.state {
            OutState::Buffering => 0,
            OutState::Playing => 1,
            OutState::Draining => 2,
            OutState::Skipping => 3,
        };
        ((self.avail() / MS * 1e3) as u64, (self.target / MS * 1e3) as u64, st + 16 * self.dev_rate as u64, (1e6 + self.adj * 1e6).max(0.0) as u64)
    }

    /// Record an event (kind, extra field c) when a recorder is set.
    fn diag_event(&self, k: u64, c: u64) {
        if let Some(r) = self.diag {
            let (fill, target, _, _) = self.diag_state();
            r.rec(k, [fill, target, c, 0, 0]);
        }
    }

    /// (current target ms, drop-outs so far)
    pub(crate) fn health(&self) -> (f32, u64) {
        ((self.target / MS) as f32, self.underruns)
    }

    /// Queue mono samples (duplicated to both channels; tests).
    #[cfg(test)]
    pub(crate) fn push(&mut self, s: &[f32]) {
        self.q.extend(s.iter().map(|&x| {
            let x = if x.is_finite() { x } else { 0.0 };
            [x, x]
        }));
        self.cap();
    }

    /// Queue stereo frames (`l`/`r` of equal length; the shorter one bounds).
    pub(crate) fn push_stereo(&mut self, l: &[f32], r: &[f32]) {
        let f = |x: f32| if x.is_finite() { x } else { 0.0 };
        self.q.extend(l.iter().zip(r).map(|(&a, &b)| [f(a), f(b)]));
        self.cap();
    }

    fn cap(&mut self) {
        let hard = (HARD_MS * MS) as usize;
        if self.q.len() > hard {
            // Callback not running (device lost / stalled): keep the newest data.
            let k = self.q.len().saturating_sub(self.target as usize);
            self.q.drain(..k);
            self.pos = 0.0;
            if self.state != OutState::Buffering {
                self.state = OutState::Buffering;
                self.gain = 0.0;
            }
            self.diag_event(crate::hiccup::kind::OVERFLOW, 1);
        }
    }

    /// Discard everything already consumed (used when entering Buffering).
    fn flush_consumed(&mut self) {
        let k = (self.pos.floor().max(0.0) as usize).min(self.q.len());
        self.q.drain(..k);
        self.pos = 0.0;
    }

    /// Fill interleaved `out` (`channels` per frame) with the next frames.
    pub(crate) fn render(&mut self, out: &mut [f32], channels: usize) {
        let channels = channels.max(1);
        let frames = out.len() / channels;
        if frames == 0 {
            return;
        }
        let target = self.target;

        if self.state == OutState::Buffering && self.avail() >= target {
            // Resume: keep one sample of history for the interpolator.
            self.pos = self.pos.max(1.0);
            self.state = OutState::Playing;
            self.gain = 0.0;
            self.level_avg = self.avail();
            self.diag_event(crate::hiccup::kind::RESUME, 0);
        }

        // Drift control, once per callback.
        if self.state == OutState::Playing {
            let dt = frames as f64 / self.dev_rate;
            // the adaptive target comes down by what the buffer did not use
            // (lowest level at the end of a callback, over RECOVER_S)
            let base_t = TARGET_MS * MS;
            self.calm += dt;
            self.low_lvl = self.low_lvl.min(self.avail() - frames as f64 * self.base);
            if self.calm >= RECOVER_S {
                let spare = self.low_lvl - (LOW_MS + SPARE_MS) * MS;
                if self.target > base_t && spare > 0.0 {
                    self.target = (self.target - spare).max(base_t);
                }
                self.calm = 0.0;
                self.low_lvl = f64::INFINITY;
            }
            let a = 1.0 - (-dt / LEVEL_TAU).exp();
            // Level at the middle of this callback (removes the bias of the
            // callback size from the measurement).
            let mid = self.avail() - 0.5 * frames as f64 * self.base;
            self.level_avg += a * (mid - self.level_avg);
            let e = (self.level_avg - target) / target;
            let p = KP * e;
            // Conditional integration (anti-windup): hold while saturated.
            let ni = (self.integ + KI * e * dt).clamp(-MAX_ADJ, MAX_ADJ);
            if (p + ni).abs() < MAX_ADJ || (p + ni).abs() < (p + self.integ).abs() {
                self.integ = ni;
            }
            let want = (p + self.integ).clamp(-MAX_ADJ, MAX_ADJ);
            let b = 1.0 - (-dt / ADJ_TAU).exp();
            self.adj += b * (want - self.adj);
            // (over-full; or the target just came down a lot)
            let lowered = self.target < target && self.level_avg > self.target + SKIP_OVER_MS * MS;
            if self.avail() > (HIGH_MS * MS).max(self.target + 300.0 * MS) || lowered {
                self.state = OutState::Skipping;
                self.skips += 1;
                self.diag_event(crate::hiccup::kind::OVERFLOW, 2);
            }
        }
        let step = self.base * (1.0 + self.adj);
        let low = LOW_MS * MS;

        for f in 0..frames {
            let y = if self.state == OutState::Buffering {
                [0.0; 2]
            } else {
                // Interpolate (or hold the last value if the data ran out).
                let i = self.pos.floor() as usize;
                let x = if i >= 1 && i + 2 < self.q.len() {
                    let t = (self.pos - i as f64) as f32;
                    let (p0, p1, p2, p3) = (self.q[i - 1], self.q[i], self.q[i + 1], self.q[i + 2]);
                    let mut v = [0.0f32; 2];
                    for c in 0..2 {
                        let (y0, y1, y2, y3) = (p0[c], p1[c], p2[c], p3[c]);
                        let c1 = 0.5 * (y2 - y0);
                        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
                        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
                        v[c] = ((c3 * t + c2) * t + c1) * t + y1;
                    }
                    self.pos += step;
                    v
                } else {
                    if self.state == OutState::Playing {
                        self.state = OutState::Draining;
                    }
                    self.last
                };
                self.last = x;

                match self.state {
                    OutState::Playing => {
                        if self.avail() < low {
                            self.state = OutState::Draining;
                        } else if self.gain < 1.0 {
                            self.gain = (self.gain + self.fade_step).min(1.0);
                        }
                    }
                    OutState::Draining | OutState::Skipping => {
                        self.gain = (self.gain - self.fade_step).max(0.0);
                    }
                    OutState::Buffering => {}
                }
                let g = self.gain;
                if g <= 0.0 {
                    match self.state {
                        OutState::Draining => {
                            self.state = OutState::Buffering;
                            self.underruns += 1;
                            // (an announced break does not deepen the buffer: `expect_break`)
                            if !self.break_until.take().is_some_and(|t| Instant::now() <= t) {
                                self.target = (self.target + STEP_MS * MS).min(MAX_TARGET_MS * MS);
                            }
                            self.calm = 0.0;
                            self.low_lvl = f64::INFINITY;
                            self.flush_consumed();
                            self.last = [0.0; 2];
                            self.diag_event(crate::hiccup::kind::UNDERRUN, 0);
                        }
                        OutState::Skipping => {
                            // Drop the excess down to the target, then fade back in.
                            let keep = self.target.ceil() as usize + 2;
                            if self.q.len() > keep {
                                let k = self.q.len() - keep;
                                self.q.drain(..k);
                            }
                            self.pos = 1.0;
                            self.level_avg = self.avail();
                            self.state = OutState::Playing;
                        }
                        _ => {}
                    }
                }
                [x[0] * g, x[1] * g]
            };
            self.vol += self.vol_k * (self.vol_target - self.vol);
            let (l, r) = (y[0] * self.vol, y[1] * self.vol);
            let fr = &mut out[f * channels..(f + 1) * channels];
            if channels == 1 {
                // mono device: mix
                fr[0] = 0.5 * (l + r);
            } else {
                fr[0] = l;
                fr[1] = r;
                // surround / multichannel devices: L, R, then silence
                for c in &mut fr[2..] {
                    *c = 0.0;
                }
            }
        }
        for c in &mut out[frames * channels..] {
            *c = 0.0;
        }

        // Release consumed input, keeping one sample of history.
        if self.state != OutState::Buffering {
            let i = self.pos.floor() as usize;
            if i > 1 {
                let k = (i - 1).min(self.q.len());
                self.q.drain(..k);
                self.pos -= k as f64;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Output device (cpal)
// ---------------------------------------------------------------------------

/// Real-time audio output with an adaptive-rate ring buffer.
pub struct AudioOut {
    ring: Arc<Mutex<OutRing>>,
    stream: Mutex<Option<cpal::Stream>>,
    failed: Arc<AtomicBool>,
    last_try: Mutex<Instant>,
}

fn lock(r: &Mutex<OutRing>) -> std::sync::MutexGuard<'_, OutRing> {
    r.lock().unwrap_or_else(|e| e.into_inner())
}

fn build_typed<T>(
    dev: &cpal::Device,
    cfg: &cpal::StreamConfig,
    ring: Arc<Mutex<OutRing>>,
    failed: Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    use cpal::traits::DeviceTrait;
    let ch = cfg.channels as usize;
    let rate = cfg.sample_rate;
    let mut scratch: Vec<f32> = Vec::with_capacity(16384);
    dev.build_output_stream::<T, _, _>(
        cfg.clone(),
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            scratch.resize(data.len(), 0.0);
            // hiccup recorder: callback start, fill before, duration (lock
            // wait + render) — a few atomics, no lock / allocation
            let t0 = crate::hiccup::on().then(crate::hiccup::now_us);
            let mut g = lock(&ring);
            let pre = g.diag.and(t0).map(|_| g.diag_state());
            g.render(&mut scratch, ch);
            if let (Some(r), Some(t0), Some((fill, _, _, _))) = (g.diag, t0, pre) {
                let (_, _, st, adj) = g.diag_state();
                crate::hiccup::audio_thread_seen();
                r.rec_at(t0, crate::hiccup::kind::ACB, [(data.len() / ch.max(1)) as u64, fill, crate::hiccup::now_us().saturating_sub(t0), adj, st]);
            }
            drop(g);
            // CRTX's RTX sound: the speakers' block through the room to the
            // ears, while it runs (never waits)
            ntsc_crtx::sound::process(&mut scratch, ch, rate);
            for (d, &s) in data.iter_mut().zip(scratch.iter()) {
                *d = T::from_sample(s.clamp(-1.0, 1.0));
            }
        },
        move |_e: cpal::Error| failed.store(true, Ordering::Relaxed),
        None,
    )
}

fn open_stream(ring: &Arc<Mutex<OutRing>>, failed: &Arc<AtomicBool>) -> Result<cpal::Stream, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::SampleFormat as F;
    let host = cpal::default_host();
    let dev = host.default_output_device().ok_or("no audio output device")?;
    let sup = dev.default_output_config().map_err(|e| format!("audio output config: {e}"))?;
    let cfg = sup.config();
    lock(ring).set_rate(cfg.sample_rate as f64);
    ntsc_crtx::sound::DEVICE_RATE.store(cfg.sample_rate, Ordering::Relaxed);
    crate::hiccup::set_info(
        "audio device",
        format!("{} · {} Hz · {} ch · {:?} · buffer {:?} (supported {:?}) · host {:?}", dev, cfg.sample_rate, cfg.channels, sup.sample_format(), cfg.buffer_size, sup.buffer_size(), host.id()),
    );
    let (r, f) = (ring.clone(), failed.clone());
    let stream = match sup.sample_format() {
        F::F32 => build_typed::<f32>(&dev, &cfg, r, f),
        F::F64 => build_typed::<f64>(&dev, &cfg, r, f),
        F::I16 => build_typed::<i16>(&dev, &cfg, r, f),
        F::I32 => build_typed::<i32>(&dev, &cfg, r, f),
        F::I8 => build_typed::<i8>(&dev, &cfg, r, f),
        F::I64 => build_typed::<i64>(&dev, &cfg, r, f),
        F::U8 => build_typed::<u8>(&dev, &cfg, r, f),
        F::U16 => build_typed::<u16>(&dev, &cfg, r, f),
        F::U32 => build_typed::<u32>(&dev, &cfg, r, f),
        F::U64 => build_typed::<u64>(&dev, &cfg, r, f),
        other => return Err(format!("unsupported audio sample format {other:?}")),
    }
    .map_err(|e| format!("audio output stream: {e}"))?;
    stream.play().map_err(|e| format!("audio output play: {e}"))?;
    failed.store(false, Ordering::Relaxed);
    Ok(stream)
}

impl AudioOut {
    pub fn new() -> Result<Self, String> {
        let mut r = OutRing::new(48_000.0);
        // (the app's hiccup recorder, when recording)
        r.diag = crate::hiccup::on().then(crate::hiccup::global);
        let ring = Arc::new(Mutex::new(r));
        *SPEAKERS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::downgrade(&ring));
        let failed = Arc::new(AtomicBool::new(false));
        let stream = open_stream(&ring, &failed)?;
        Ok(AudioOut { ring, stream: Mutex::new(Some(stream)), failed, last_try: Mutex::new(Instant::now()) })
    }

    /// Queue 48 kHz stereo audio (real L/R; `l` and `r` of equal length).
    pub fn push_stereo(&self, l: &[f32], r: &[f32]) {
        let t0 = crate::hiccup::on().then(crate::hiccup::now_us);
        let mut g = lock(&self.ring);
        g.push_stereo(l, r);
        // hiccup recorder: frames pushed, fill after, lock + push time
        if let (Some(rc), Some(t0)) = (g.diag, t0) {
            let (fill, target, _, _) = g.diag_state();
            rc.rec(crate::hiccup::kind::APUSH, [l.len().min(r.len()) as u64, fill, crate::hiccup::now_us().saturating_sub(t0), target, 0]);
        }
        drop(g);
        self.retry_device();
    }

    fn retry_device(&self) {
        if self.failed.load(Ordering::Relaxed) {
            // Device lost (unplugged / default device changed): retry every 2 s.
            let mut t = self.last_try.lock().unwrap_or_else(|e| e.into_inner());
            if t.elapsed() >= Duration::from_secs(2) {
                *t = Instant::now();
                let mut s = self.stream.lock().unwrap_or_else(|e| e.into_inner());
                *s = None;
                if let Ok(new) = open_stream(&self.ring, &self.failed) {
                    *s = Some(new);
                }
            }
        }
    }

    pub fn set_volume(&self, v: f32) {
        lock(&self.ring).set_volume(v);
    }

    pub fn buffered_ms(&self) -> f32 {
        lock(&self.ring).buffered_ms()
    }

    /// (buffer target ms, drop-outs so far)
    pub fn health(&self) -> (f32, u64) {
        lock(&self.ring).health()
    }
}

// ---------------------------------------------------------------------------
// Tone
// ---------------------------------------------------------------------------

/// Line-up tone generator (continuous phase); `take` appends `n` samples
/// of a sine at `freq`.
pub struct Tone {
    phase: f64,
}

impl Tone {
    pub fn new() -> Self {
        Tone { phase: 0.0 }
    }
    pub fn take(&mut self, n: usize, freq: f64, amp: f32, out: &mut Vec<f32>) {
        for _ in 0..n {
            out.push(amp * (2.0 * std::f64::consts::PI * self.phase).sin() as f32);
            self.phase = (self.phase + freq / crate::stage::AUDIO_RATE).fract();
        }
    }
}

impl Default for Tone {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// Event-driven simulation of the pipeline (pushes at 29.97 fps, 1601/1602
    /// samples) against a device callback of `cb` frames at `dev_rate *
    /// (1 + drift)` real Hz. Returns (channel-0 output, level after each
    /// callback in ms, ring).
    fn simulate(
        dev_rate: f64,
        drift: f64,
        cb: usize,
        secs: f64,
        jitter: bool,
        mut tone: impl FnMut(usize, &mut Vec<f32>),
    ) -> (Vec<f32>, Vec<(f32, f64)>, OutRing) {
        let mut ring = OutRing::new(dev_rate);
        let fr = 30000.0 / 1001.0;
        let (mut t_push, mut t_cb) = (0.0f64, 0.0f64);
        let cb_period = cb as f64 / (dev_rate * (1.0 + drift));
        let mut frac = 0.0f64;
        let mut out = Vec::new();
        let mut levels = Vec::new();
        let mut buf = vec![0.0f32; cb * 2];
        let mut blk = Vec::new();
        let mut rng = crate::dsp::Rng(0x9E37_79B9_7F4A_7C15);
        let mut k = 0u64;
        while t_cb < secs {
            if t_push <= t_cb {
                frac += AUDIO_RATE / fr;
                let n = frac.floor();
                frac -= n;
                blk.clear();
                tone(n as usize, &mut blk);
                ring.push(&blk);
                k += 1;
                // Optional scheduling jitter of the sim thread (±8 ms).
                let j = if jitter { (rng.gauss() as f64 * 4e-3).clamp(-8e-3, 8e-3) } else { 0.0 };
                t_push = k as f64 / fr + j;
            } else {
                let pre = ring.buffered_ms();
                ring.render(&mut buf, 2);
                out.extend(buf.chunks_exact(2).map(|c| c[0]));
                assert!(buf.chunks_exact(2).all(|c| c[0] == c[1]));
                // Level at mid-callback (independent of the callback size).
                levels.push((0.5 * (pre + ring.buffered_ms()), ring.adj));
                t_cb += cb_period;
            }
        }
        (out, levels, ring)
    }

    fn sine(freq: f64, amp: f32) -> impl FnMut(usize, &mut Vec<f32>) {
        let mut t = Tone::new();
        move |n, v| t.take(n, freq, amp, v)
    }

    /// Fraction of energy outside ±`bw` Hz of the strongest peak (Blackman-
    /// Harris window), and the peak frequency.
    fn spectrum_check(x: &[f32], rate: f64, bw: f64) -> (f64, f64) {
        use rustfft::{num_complex::Complex, FftPlanner};
        let n = x.len();
        let mut b: Vec<Complex<f64>> = x
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let p = 2.0 * std::f64::consts::PI * i as f64 / n as f64;
                let w = 0.35875 - 0.48829 * p.cos() + 0.14128 * (2.0 * p).cos() - 0.01168 * (3.0 * p).cos();
                Complex::new(v as f64 * w, 0.0)
            })
            .collect();
        FftPlanner::new().plan_fft_forward(n).process(&mut b);
        let p: Vec<f64> = b[..n / 2].iter().map(|c| c.norm_sqr()).collect();
        let (pk, _) = p.iter().enumerate().fold((0, 0.0), |a, (i, &v)| if v > a.1 { (i, v) } else { a });
        let hz = rate / n as f64;
        let w = (bw / hz).ceil() as usize;
        let total: f64 = p.iter().sum();
        let near: f64 = p[pk.saturating_sub(w)..(pk + w + 1).min(p.len())].iter().sum();
        ((total - near) / total, pk as f64 * hz)
    }

    fn check_rate(dev_rate: f64, drift: f64, cb: usize, jitter: bool) {
        let (out, levels, ring) = simulate(dev_rate, drift, cb, 60.0, jitter, sine(1000.0, 0.5));
        // After settling (10 s) the level must stay bounded around the target.
        let cbs_per_s = dev_rate / cb as f64;
        let tail = &levels[(10.0 * cbs_per_s) as usize..];
        let mean = tail.iter().map(|v| v.0 as f64).sum::<f64>() / tail.len() as f64;
        let adj = tail.iter().map(|v| v.1).sum::<f64>() / tail.len() as f64;
        let (mn, mx) = tail.iter().fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v.0), a.1.max(v.0)));
        eprintln!(
            "rate {dev_rate} drift {drift:+e} cb {cb} jitter {jitter}: level mean {mean:.1} min {mn:.1} max {mx:.1} ms, adj mean {adj:+.5}, underruns {} skips {}",
            ring.underruns, ring.skips
        );
        let t = TARGET_MS;
        assert!((t - 5.0..=t + 5.0).contains(&mean), "mean level {mean}");
        assert!(mn as f64 > t - 40.0 && (mx as f64) < t + 40.0, "level range {mn}..{mx}");
        assert_eq!(ring.underruns, 0);
        assert_eq!(ring.skips, 0);
        // The ratio correction should cancel the clock drift (a faster device
        // clock needs fewer input samples per output frame).
        assert!((adj + drift).abs() < 1e-4 + 0.1 * drift.abs(), "adj {adj} drift {drift}");
        // Output: clean 1 kHz sine.
        let n = 1 << 15;
        let seg = &out[out.len() - n..];
        let (resid, f) = spectrum_check(seg, dev_rate * (1.0 + drift), 60.0);
        let db = 10.0 * resid.log10();
        eprintln!("   peak {f:.1} Hz, energy off-peak {db:.1} dB");
        assert!((f - 1000.0).abs() < 5.0, "peak at {f}");
        assert!(db < -70.0, "THD+N {db} dB");
        let peak = seg.iter().fold(0.0f32, |a, &v| a.max(v.abs()));
        assert!((peak - 0.5).abs() < 0.01, "amplitude {peak}");
    }

    #[test]
    fn drift_48k() {
        check_rate(48_000.0, 0.0, 480, false);
        check_rate(48_000.0, 3e-4, 480, false);
        check_rate(48_000.0, -3e-4, 512, true);
        check_rate(48_000.0, 2e-3, 1024, true);
    }

    #[test]
    fn drift_44k1() {
        check_rate(44_100.0, 0.0, 441, false);
        check_rate(44_100.0, 2e-4, 448, true);
        check_rate(44_100.0, -2e-3, 1024, false);
    }

    #[test]
    fn other_rates() {
        check_rate(96_000.0, 1e-4, 960, false);
        check_rate(32_000.0, 0.0, 256, true);
    }

    /// Max sample-to-sample step of the output (click detector).
    fn max_step(x: &[f32]) -> f32 {
        x.windows(2).fold(0.0, |a, w| a.max((w[1] - w[0]).abs()))
    }

    /// Stalls longer than the base buffer (250 ms every 2 s): the first
    /// drop-outs deepen the buffer, after which the sound stays continuous.
    #[test]
    fn long_stalls_deepen_the_buffer() {
        let n = stall_run(60.0, 2.0, 0.25);
        assert!(n.0 <= 4, "{} drop-outs", n.0);
        assert!(n.1 == 0, "drop-outs after adapting: {}", n.1);
    }

    /// One long stall: the buffer deepens, and once the stalls stop it is
    /// back to the base target (and level) within RECOVER_S.
    #[test]
    fn one_stall_recovers_in_10_s() {
        let rate = 48_000.0;
        let mut ring = OutRing::new(rate);
        let mut tone = Tone::new();
        let mut blk = Vec::new();
        let mut buf = vec![0.0f32; 2 * 480];
        let fr = 30000.0 / 1001.0;
        let (mut t_cb, mut k, mut frac) = (0.0f64, 0u64, 0.0f64);
        let mut back_at = None;
        // 3 × 300 ms stalls at 3, 4.5 and 6 s
        let stall = |due: f64| [3.0, 4.5, 6.0].iter().find(|&&s| due > s && due < s + 0.3).map(|&s| s + 0.3);
        while t_cb < 30.0 {
            while stall(k as f64 / fr).unwrap_or(k as f64 / fr) <= t_cb {
                frac += AUDIO_RATE / fr;
                let m = frac.floor();
                frac -= m;
                blk.clear();
                tone.take(m as usize, 440.0, 0.5, &mut blk);
                ring.push(&blk);
                k += 1;
            }
            ring.render(&mut buf, 2);
            t_cb += 480.0 / rate;
            if t_cb > 6.3 && back_at.is_none() && ring.target <= TARGET_MS * MS + 1.0 && (ring.buffered_ms() as f64) < TARGET_MS + 45.0 {
                back_at = Some(t_cb);
            }
        }
        assert!(ring.underruns >= 1, "the stalls should drop out");
        let t = back_at.expect("not recovered");
        eprintln!("drop-outs {}, skips {}, back at {t:.1} s", ring.underruns, ring.skips);
        assert!(t < 6.3 + RECOVER_S + 1.0, "recovered at {t} s");
    }

    /// (drop-outs in total, drop-outs in the last half) with a stall of
    /// `len` s every `every` s.
    fn stall_run(secs: f64, every: f64, len: f64) -> (u64, u64) {
        let rate = 48_000.0;
        let mut ring = OutRing::new(rate);
        let mut tone = Tone::new();
        let mut blk = Vec::new();
        let mut buf = vec![0.0f32; 2 * 480];
        let fr = 30000.0 / 1001.0;
        let (mut t_cb, mut k, mut frac) = (0.0f64, 0u64, 0.0f64);
        let mut half = 0;
        let ready_at = |k: u64| {
            let due = k as f64 / fr;
            let ph = due % every;
            if ph > 0.5 && ph < 0.5 + len { due - ph + 0.5 + len } else { due }
        };
        while t_cb < secs {
            while ready_at(k) <= t_cb {
                frac += AUDIO_RATE / fr;
                let m = frac.floor();
                frac -= m;
                blk.clear();
                tone.take(m as usize, 440.0, 0.5, &mut blk);
                ring.push(&blk);
                k += 1;
            }
            ring.render(&mut buf, 2);
            t_cb += 480.0 / rate;
            if half == 0 && t_cb >= secs / 2.0 {
                half = ring.underruns;
            }
        }
        (ring.underruns, ring.underruns - half)
    }

    /// Heavy processing: the frames' audio arrives in bursts (a 100 ms stall
    /// every second, then the late frames at once), as the display queue
    /// absorbs it for the picture. The sound must not drop out.
    #[test]
    fn production_stalls_do_not_underrun() {
        let rate = 48_000.0;
        let mut ring = OutRing::new(rate);
        let mut tone = Tone::new();
        let mut blk = Vec::new();
        let mut buf = vec![0.0f32; 2 * 480];
        let fr = 30000.0 / 1001.0;
        let (mut t_cb, mut k, mut frac) = (0.0f64, 0u64, 0.0f64);
        let mut started = false;
        while t_cb < 30.0 {
            // frame k is ready at k / fr, or (in a stall) up to 100 ms late
            let due = k as f64 / fr;
            let ready = if due.fract() > 0.5 && due.fract() < 0.6 { due.floor() + 0.6 } else { due };
            while ready <= t_cb {
                frac += AUDIO_RATE / fr;
                let n = frac.floor();
                frac -= n;
                blk.clear();
                tone.take(n as usize, 440.0, 0.5, &mut blk);
                ring.push(&blk);
                k += 1;
                let due = k as f64 / fr;
                if !(ready.max(due) <= t_cb) {
                    break;
                }
            }
            ring.render(&mut buf, 2);
            started |= ring.state == OutState::Playing;
            t_cb += 480.0 / rate;
        }
        assert!(started);
        assert_eq!(ring.underruns, 0, "drop-outs under production stalls");
    }

    #[test]
    fn announced_break_does_not_deepen_the_buffer() {
        // (v0.8.125) a drop-out after `expect_break` (a standard switch) leaves the target where
        // it was; the next, unannounced, deepens it as before
        let mut ring = OutRing::new(48_000.0);
        let mut out = vec![0.0f32; 960];
        let feed = |ring: &mut OutRing, ms: f64| {
            let n = (ms * 48.0) as usize;
            ring.push_stereo(&vec![0.1; n], &vec![0.1; n]);
        };
        // (10 ms a render: playing after the target, 100 ms in)
        feed(&mut ring, TARGET_MS + 20.0);
        for _ in 0..10 {
            ring.render(&mut out, 2);
        }
        assert_eq!(ring.underruns, 0);
        ring.break_until = Some(Instant::now() + Duration::from_secs(2));
        // (nothing more pushed: it drains and drops out)
        for _ in 0..20 {
            ring.render(&mut out, 2);
        }
        assert_eq!(ring.underruns, 1);
        assert!((ring.target - TARGET_MS * MS).abs() < 1.0, "{}", ring.target / MS);
        feed(&mut ring, TARGET_MS + 20.0);
        for _ in 0..30 {
            ring.render(&mut out, 2);
        }
        assert_eq!(ring.underruns, 2);
        assert!((ring.target - (TARGET_MS + STEP_MS) * MS).abs() < 1.0, "{}", ring.target / MS);
    }

    #[test]
    fn underrun_and_overflow_are_click_free() {
        let rate = 44_100.0;
        let mut ring = OutRing::new(rate);
        let mut tone = Tone::new();
        let mut out = Vec::new();
        let mut buf = vec![0.0f32; 441];
        let mut blk = Vec::new();
        let mut feed = |ring: &mut OutRing, n: usize| {
            blk.clear();
            tone.take(n, 1000.0, 0.5, &mut blk);
            ring.push(&blk);
        };
        // Start: silence until target is reached.
        let tgt = (TARGET_MS * MS) as usize;
        feed(&mut ring, tgt / 2);
        ring.render(&mut buf, 1);
        assert!(buf.iter().all(|&v| v == 0.0));
        assert_eq!(ring.state, OutState::Buffering);
        feed(&mut ring, tgt - tgt / 2 + 100);
        // Play the whole buffer and beyond (starve).
        for _ in 0..(TARGET_MS / 10.0) as usize + 8 {
            ring.render(&mut buf, 1);
            out.extend_from_slice(&buf);
        }
        assert_eq!(ring.underruns, 1);
        assert_eq!(ring.state, OutState::Buffering);
        assert!(out[out.len() - 441..].iter().all(|&v| v == 0.0));
        // A drop-out deepens the buffer by one step.
        assert!((ring.target - (TARGET_MS + STEP_MS) * MS).abs() < 1.0);
        // Refill to the (new) target and resume with a fade-in.
        let t2 = ring.target as usize;
        feed(&mut ring, t2 + 100);
        for _ in 0..3 {
            ring.render(&mut buf, 1);
            out.extend_from_slice(&buf);
        }
        assert_eq!(ring.state, OutState::Playing);
        // Overflow: 600 ms burst -> fade, drop excess, fade in.
        feed(&mut ring, 28_800);
        for _ in 0..5 {
            ring.render(&mut buf, 1);
            out.extend_from_slice(&buf);
        }
        assert_eq!(ring.skips, 1);
        assert!((ring.buffered_ms() as f64) < ring.target / MS + 10.0, "after skip {}", ring.buffered_ms());
        // 1 kHz at 0.5 FS, 44.1 kHz: natural max step 0.0712; fades add < 0.004.
        let st = max_step(&out);
        assert!(st < 0.075, "click: step {st}");
        assert!(out.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn volume_and_formats() {
        let mut ring = OutRing::new(48_000.0);
        ring.set_volume(0.25);
        let mut buf = vec![0.0f32; 960];
        ring.push(&vec![0.8; 8000]);
        for _ in 0..30 {
            ring.push(&[0.8; 480]);
            ring.render(&mut buf, 2);
        }
        assert_eq!(ring.state, OutState::Playing);
        assert!(buf.iter().all(|&v| (v - 0.2).abs() < 1e-3), "{}", buf[0]);
        ring.set_volume(f32::NAN);
        ring.push(&[f32::NAN, f32::INFINITY]);
        for _ in 0..10 {
            ring.render(&mut buf, 2);
        }
        assert!(buf.iter().all(|v| v.is_finite()));
        // Hard cap when the callback is not running.
        ring.push(&vec![0.1; 96_000]);
        assert!(ring.buffered_ms() <= 1000.0);
    }

    // ---- AudioIn (needs ffmpeg) ----

    fn make_av(path: &str, secs: u32) -> bool {
        if std::path::Path::new(path).is_file() {
            return true;
        }
        Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("sine=frequency=440:duration={secs}"))
            .args(["-f", "lavfi", "-i", "testsrc2=size=320x240:rate=30", "-t", &secs.to_string(), "-shortest", path])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    /// Least-squares fit of a 440 Hz sinusoid; returns (amplitude, residual dB).
    fn fit440(x: &[f32]) -> (f64, f64) {
        fit_sine(x, 440.0)
    }

    /// Least-squares fit of a sinusoid at `hz` (48 kHz); (amplitude, residual dB).
    fn fit_sine(x: &[f32], hz: f64) -> (f64, f64) {
        let w = 2.0 * std::f64::consts::PI * hz / AUDIO_RATE;
        let (mut ss, mut cc, mut sc, mut xs, mut xc, mut xx) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for (i, &v) in x.iter().enumerate() {
            let (s, c) = (w * i as f64).sin_cos();
            let v = v as f64;
            ss += s * s;
            cc += c * c;
            sc += s * c;
            xs += v * s;
            xc += v * c;
            xx += v * v;
        }
        let det = ss * cc - sc * sc;
        let a = (xs * cc - xc * sc) / det;
        let b = (xc * ss - xs * sc) / det;
        let mut r = 0.0;
        for (i, &v) in x.iter().enumerate() {
            let (s, c) = (w * i as f64).sin_cos();
            let e = v as f64 - a * s - b * c;
            r += e * e;
        }
        ((a * a + b * b).sqrt(), 10.0 * (r / xx).log10())
    }

    fn tmp(name: &str) -> String {
        std::env::temp_dir().join(format!("ntsc_audio_test_{name}")).to_string_lossy().into_owned()
    }

    fn pull(a: &mut AudioIn, secs: f64, paced: bool) -> Vec<f32> {
        let t0 = Instant::now();
        let mut k = 0u32;
        let fr = 30000.0 / 1001.0;
        let mut frac = 0.0;
        let mut v = Vec::new();
        while (v.len() as f64) < secs * AUDIO_RATE {
            frac += AUDIO_RATE / fr;
            let n = frac.floor();
            frac -= n;
            if paced {
                k += 1;
                let due = t0 + Duration::from_secs_f64(k as f64 / fr);
                if let Some(d) = due.checked_duration_since(Instant::now()) {
                    std::thread::sleep(d);
                }
            }
            let before = v.len();
            a.take(n as usize, &mut v);
            assert_eq!(v.len() - before, n as usize);
        }
        v
    }

    #[test]
    fn audio_in_reads_440() {
        let p = &tmp("av.mp4");
        if !make_av(p, 3) {
            eprintln!("ffmpeg not available, skipping");
            return;
        }
        let mut a = AudioIn::open(Path::new(p.as_str()), false).unwrap();
        // (let ffmpeg start: until it delivers, take() gives zeros)
        std::thread::sleep(Duration::from_millis(600));
        // Real-time pacing as in the pipeline (the queue then always holds
        // ~2 s ahead, so no padding can occur).
        let v = pull(&mut a, 4.0, true);
        let first = v.iter().position(|&x| x.abs() > 1e-3).unwrap();
        let last = v.iter().rposition(|&x| x.abs() > 1e-3).unwrap();
        let dur = (last - first) as f64 / AUDIO_RATE;
        eprintln!("audio_in: first {first} last {last} dur {dur:.3} s, ended {}", a.ended);
        assert!(first < 4800, "audio started late: {first}");
        assert!((dur - 3.0).abs() < 0.05, "duration {dur}");
        // Continuous phase across all chunks: a dropped/duplicated sample would
        // leave a large residual against a single fitted sinusoid.
        let seg = &v[first + 4800..last - 4800];
        let (amp, db) = fit440(seg);
        eprintln!("   440 Hz fit amp {amp:.4}, residual {db:.1} dB");
        assert!(amp > 0.1 && amp < 0.15, "amp {amp}"); // lavfi sine = 1/8
        assert!(db < -30.0, "residual {db} dB"); // AAC coding noise
        // Bit-exact against a direct ffmpeg decode: nothing dropped,
        // duplicated or reordered across chunk / take boundaries.
        let raw = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-i", p.as_str()])
            .args(["-vn", "-ac", "1", "-ar", "48000", "-f", "f32le", "pipe:1"])
            .output()
            .unwrap()
            .stdout;
        let r: Vec<f32> = raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let lead = v.iter().position(|&x| x != 0.0).unwrap();
        let r0 = r.iter().position(|&x| x != 0.0).unwrap();
        assert!(lead == r0, "AudioIn padded {} zeros at start", lead as i64 - r0 as i64);
        assert!(v.len() >= r.len(), "short: {} < {}", v.len(), r.len());
        if let Some(i) = (0..r.len()).find(|&i| v[i] != r[i]) {
            panic!("sample mismatch vs direct decode at {i}/{}: {:?} vs {:?}", r.len(), &v[i..i + 4], &r[i..i + 4]);
        }
        assert!(a.ended);
        assert!(v[last + 1..].iter().all(|&x| x.abs() < 1e-3));
    }

    #[test]
    fn audio_in_loops() {
        let p = &tmp("av.mp4");
        if !make_av(p, 3) {
            return;
        }
        let mut a = AudioIn::open(Path::new(p.as_str()), true).unwrap();
        std::thread::sleep(Duration::from_millis(600));
        let v = pull(&mut a, 7.0, false);
        let first = v.iter().position(|&x| x.abs() > 1e-3).unwrap();
        // Every 50 ms window after the start carries the tone (looping, no gaps
        // beyond the codec's priming at the loop point).
        let mut quiet = 0;
        for w in v[first..].chunks_exact(2400) {
            let rms = (w.iter().map(|&x| (x * x) as f64).sum::<f64>() / w.len() as f64).sqrt();
            if rms < 0.05 {
                quiet += 1;
            }
        }
        assert!(quiet <= 2, "quiet windows {quiet}");
        assert!(!a.ended);
    }

    #[test]
    fn audio_in_no_audio_stream() {
        let p = &tmp("vonly.mp4");
        let ok = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=160x120:rate=30", "-t", "1", p.as_str()])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            return;
        }
        let mut a = AudioIn::open(Path::new(p.as_str()), false).unwrap();
        std::thread::sleep(Duration::from_millis(400));
        let v = pull(&mut a, 0.5, false);
        assert!(v.iter().all(|&x| x == 0.0));
    }

    /// Real stereo through the ring: L = 1 kHz, R = 1.6 kHz at a 44.1 kHz
    /// device; each channel must carry only its own tone. Also checks the
    /// device channel mapping (1 channel = mix, 6 channels = L, R, silence).
    #[test]
    fn stereo_ring() {
        let rate = 44_100.0;
        let mut ring = OutRing::new(rate);
        let (mut tl, mut tr) = (Tone::new(), Tone::new());
        let (mut l, mut r) = (Vec::new(), Vec::new());
        let mut out = Vec::new();
        let mut buf = vec![0.0f32; 441 * 2];
        let fr = 30000.0 / 1001.0;
        let mut frac = 0.0f64;
        let (mut t_push, mut t_cb, mut k) = (0.0f64, 0.0f64, 0u64);
        while t_cb < 6.0 {
            if t_push <= t_cb {
                frac += AUDIO_RATE / fr;
                let n = frac.floor();
                frac -= n;
                l.clear();
                r.clear();
                tl.take(n as usize, 1000.0, 0.5, &mut l);
                tr.take(n as usize, 1600.0, 0.3, &mut r);
                ring.push_stereo(&l, &r);
                k += 1;
                t_push = k as f64 / fr;
            } else {
                ring.render(&mut buf, 2);
                out.extend_from_slice(&buf);
                t_cb += 441.0 / rate;
            }
        }
        assert_eq!(ring.underruns, 0);
        let n = 1 << 15;
        let seg = &out[out.len() - 2 * n..];
        let ch = |c: usize| seg.iter().skip(c).step_by(2).copied().collect::<Vec<f32>>();
        let (cl, cr) = (ch(0), ch(1));
        let (rl, fl) = spectrum_check(&cl, rate, 60.0);
        let (rr, fr2) = spectrum_check(&cr, rate, 60.0);
        eprintln!("stereo ring: L peak {fl:.1} Hz off-peak {:.1} dB, R peak {fr2:.1} Hz off-peak {:.1} dB",
            10.0 * rl.log10(), 10.0 * rr.log10());
        assert!((fl - 1000.0).abs() < 5.0 && (fr2 - 1600.0).abs() < 5.0);
        // off-peak energy includes the other channel's tone if it leaked
        assert!(10.0 * rl.log10() < -70.0 && 10.0 * rr.log10() < -70.0);
        let pk = |x: &[f32]| x.iter().fold(0.0f32, |a, &v| a.max(v.abs()));
        assert!((pk(&cl) - 0.5).abs() < 0.01 && (pk(&cr) - 0.3).abs() < 0.01);
        // Channel layouts.
        let mut m1 = vec![0.0f32; 441];
        ring.render(&mut m1, 1);
        let mut m6 = vec![0.0f32; 441 * 6];
        ring.render(&mut m6, 6);
        assert!(m1.iter().any(|&v| v.abs() > 0.1));
        assert!(m1.iter().all(|&v| v.abs() <= 0.4 + 1e-3), "mono device must get (L+R)/2");
        for f in m6.chunks_exact(6) {
            assert!(f[2..].iter().all(|&v| v == 0.0));
        }
        assert!(m6.chunks_exact(6).any(|f| (f[0] - f[1]).abs() > 0.1), "6ch: L and R must differ");
        // Mono push into the same ring (no check: must not panic).
        ring.push(&[0.25; 4000]);
    }

    /// Stereo file: 440 Hz left, 700 Hz right. `take_stereo` must return the
    /// two channels separately and bit-exact; `take` returns (L+R)/2.
    #[test]
    fn audio_in_stereo() {
        let p = tmp("st.mp4");
        if !std::path::Path::new(&p).is_file() {
            let ok = Command::new("ffmpeg")
                .args(["-hide_banner", "-loglevel", "error", "-y"])
                .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=3"])
                .args(["-f", "lavfi", "-i", "sine=frequency=700:duration=3"])
                .args(["-filter_complex", "[0][1]join=inputs=2:channel_layout=stereo", "-c:a", "aac", &p])
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if !ok {
                eprintln!("ffmpeg not available, skipping");
                return;
            }
        }
        let mut a = AudioIn::open(Path::new(&p), false).unwrap();
        std::thread::sleep(Duration::from_millis(600));
        let (mut l, mut r) = (Vec::new(), Vec::new());
        let mut frac = 0.0;
        while l.len() < 4 * 48_000 {
            frac += AUDIO_RATE / 29.97;
            let n = frac.floor();
            frac -= n;
            a.take_stereo(n as usize, &mut l, &mut r);
            assert_eq!(l.len(), r.len());
        }
        let raw = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-i", &p])
            .args(["-vn", "-ac", "2", "-ar", "48000", "-f", "f32le", "pipe:1"])
            .output()
            .unwrap()
            .stdout;
        let d: Vec<f32> = raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let frames = d.len() / 2;
        assert!(l.len() >= frames);
        for i in 0..frames {
            assert!(l[i] == d[2 * i] && r[i] == d[2 * i + 1], "mismatch at frame {i}");
        }
        let seg = |x: &[f32]| x[24_000..120_000].to_vec();
        let (al, dl) = fit_sine(&seg(&l), 440.0);
        let (ar, dr) = fit_sine(&seg(&r), 700.0);
        let (xl, _) = fit_sine(&seg(&l), 700.0);
        let (xr, _) = fit_sine(&seg(&r), 440.0);
        eprintln!("stereo in: L 440 amp {al:.4} ({dl:.1} dB), R 700 amp {ar:.4} ({dr:.1} dB), leak {xl:.5} {xr:.5}");
        assert!(al > 0.1 && ar > 0.1 && dl < -25.0 && dr < -25.0); // AAC coding noise
        assert!(xl < 1e-3 && xr < 1e-3);
        // Mono mix of the same file.
        let mut b = AudioIn::open(Path::new(&p), false).unwrap();
        std::thread::sleep(Duration::from_millis(600));
        let mut m = Vec::new();
        b.take(frames, &mut m);
        for i in 0..frames {
            assert_eq!(m[i], 0.5 * (d[2 * i] + d[2 * i + 1]));
        }
    }
}

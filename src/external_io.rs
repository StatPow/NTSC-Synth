//! Live video input and output through rustjay-engine's `rustjay-io` backends.

use eframe::egui;
use rustjay_io::{InputManager, OutputManager};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SourceSpec {
    Ndi(String),
    Syphon { uuid: String, name: String },
    Spout(String),
    Webcam(usize),
    V4l2(u32),
}

impl SourceSpec {
    pub fn parse(data: &str) -> Option<Self> {
        let (kind, value) = data.split_once(':')?;
        match kind {
            "ndi" if !value.is_empty() => Some(Self::Ndi(value.to_string())),
            "syphon" => {
                let (uuid, name) = value.split_once('|')?;
                (!uuid.is_empty()).then(|| Self::Syphon {
                    uuid: uuid.to_string(),
                    name: name.to_string(),
                })
            }
            "spout" if !value.is_empty() => Some(Self::Spout(value.to_string())),
            "webcam" => value.parse().ok().map(Self::Webcam),
            "v4l2" => value.parse().ok().map(Self::V4l2),
            _ => None,
        }
    }

    pub fn encode(&self) -> String {
        match self {
            Self::Ndi(name) => format!("ndi:{name}"),
            Self::Syphon { uuid, name } => format!("syphon:{uuid}|{name}"),
            Self::Spout(name) => format!("spout:{name}"),
            Self::Webcam(index) => format!("webcam:{index}"),
            Self::V4l2(index) => format!("v4l2:{index}"),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Ndi(name) => format!("NDI · {name}"),
            Self::Syphon { name, .. } => format!("Syphon · {name}"),
            Self::Spout(name) => format!("Spout · {name}"),
            Self::Webcam(index) => format!("Camera · {index}"),
            Self::V4l2(index) => format!("V4L2 · /dev/video{index}"),
        }
    }
}

pub struct LiveFrame {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

#[derive(Default)]
struct InputState {
    seq: u64,
    frame: Option<Arc<LiveFrame>>,
    error: Option<String>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn slots() -> &'static Mutex<HashMap<SourceSpec, Weak<Mutex<InputState>>>> {
    static SLOTS: OnceLock<Mutex<HashMap<SourceSpec, Weak<Mutex<InputState>>>>> = OnceLock::new();
    SLOTS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn input_slot(spec: &SourceSpec) -> Arc<Mutex<InputState>> {
    let mut all = lock(slots());
    all.retain(|_, slot| slot.strong_count() > 0);
    if let Some(slot) = all.get(spec).and_then(Weak::upgrade) {
        return slot;
    }
    let slot = Arc::new(Mutex::new(InputState::default()));
    all.insert(spec.clone(), Arc::downgrade(&slot));
    slot
}

fn input_error(slot: &Arc<Mutex<InputState>>, error: impl Into<String>) {
    lock(slot).error = Some(error.into());
}

fn publish_input(slot: &Arc<Mutex<InputState>>, width: usize, height: usize, rgb: Vec<u8>) {
    let mut state = lock(slot);
    state.seq = state.seq.wrapping_add(1);
    state.frame = Some(Arc::new(LiveFrame { width, height, rgb }));
    state.error = None;
}

pub struct InputSnapshot {
    pub seq: u64,
    pub frame: Option<Arc<LiveFrame>>,
    pub error: Option<String>,
}

pub struct LiveInput {
    pub spec: SourceSpec,
    slot: Arc<Mutex<InputState>>,
    stop: Option<mpsc::Sender<()>>,
}

impl LiveInput {
    pub fn new(spec: SourceSpec) -> Self {
        let slot = input_slot(&spec);
        let stop = if matches!(spec, SourceSpec::Syphon { .. }) {
            #[cfg(not(target_os = "macos"))]
            input_error(&slot, "Syphon input is only available on macOS");
            None
        } else {
            let (tx, rx) = mpsc::channel();
            let worker_slot = slot.clone();
            let worker_spec = spec.clone();
            if std::thread::Builder::new()
                .name("live-video-input".into())
                .spawn(move || run_input(worker_spec, worker_slot, rx))
                .is_err()
            {
                input_error(&slot, "Could not start the live input worker");
                None
            } else {
                Some(tx)
            }
        };
        Self { spec, slot, stop }
    }

    pub fn snapshot(&self) -> InputSnapshot {
        let state = lock(&self.slot);
        InputSnapshot {
            seq: state.seq,
            frame: state.frame.clone(),
            error: state.error.clone(),
        }
    }
}

impl Drop for LiveInput {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

fn run_input(spec: SourceSpec, slot: Arc<Mutex<InputState>>, stop: mpsc::Receiver<()>) {
    let mut manager = InputManager::new();
    let started = match &spec {
        SourceSpec::Ndi(name) => manager.start_ndi(name.clone()).map_err(|e| e.to_string()),
        SourceSpec::Spout(name) => manager.start_spout(name.clone()).map_err(|e| e.to_string()),
        SourceSpec::Webcam(index) => manager
            .start_webcam(*index, 1280, 720, 30)
            .map_err(|e| e.to_string()),
        SourceSpec::V4l2(index) => {
            #[cfg(target_os = "linux")]
            {
                manager
                    .start_webcam(*index as usize, 1280, 720, 30)
                    .map_err(|e| e.to_string())
            }
            #[cfg(not(target_os = "linux"))]
            {
                let _ = index;
                Err("V4L2 input is only available on Linux".to_string())
            }
        }
        SourceSpec::Syphon { .. } => return,
    };
    if let Err(e) = started {
        input_error(&slot, format!("{}: {e}", spec.label()));
        return;
    }
    let mut lost_reported = false;
    while stop.try_recv().is_err() {
        manager.update();
        if manager.has_frame() {
            let (width, height) = manager.resolution();
            #[allow(unused_mut)]
            let mut consumed = false;
            #[cfg(target_os = "windows")]
            if matches!(spec, SourceSpec::Spout(_)) {
                if let Some(bgra) = manager.spout_pixels() {
                    match bgra_to_rgb(bgra, width as usize, height as usize) {
                        Ok(rgb) => publish_input(&slot, width as usize, height as usize, rgb),
                        Err(e) => input_error(&slot, e),
                    }
                }
                manager.clear_spout_frame();
                consumed = true;
            }
            if !consumed {
                if let Some(data) = manager.take_frame() {
                    let (w, h) = (width as usize, height as usize);
                    let converted = if data.len() == w.saturating_mul(h).saturating_mul(2) {
                        uyvy_to_rgb(&data, w, h)
                    } else {
                        bgra_to_rgb(&data, w, h)
                    };
                    match converted {
                        Ok(rgb) => publish_input(&slot, w, h, rgb),
                        Err(e) => input_error(&slot, e),
                    }
                }
            }
        }
        if manager.is_ndi_source_lost() && !lost_reported {
            input_error(&slot, format!("{}: source lost", spec.label()));
            lost_reported = true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    manager.stop();
}

fn bgra_to_rgb(data: &[u8], width: usize, height: usize) -> Result<Vec<u8>, String> {
    let pixels = width.checked_mul(height).ok_or("Live frame is too large")?;
    if data.len() != pixels.saturating_mul(4) {
        return Err(format!(
            "Live frame has {} bytes; expected {} BGRA bytes at {width}×{height}",
            data.len(),
            pixels * 4
        ));
    }
    let mut rgb = Vec::with_capacity(pixels * 3);
    for px in data.chunks_exact(4) {
        rgb.extend_from_slice(&[px[2], px[1], px[0]]);
    }
    Ok(rgb)
}

fn uyvy_to_rgb(data: &[u8], width: usize, height: usize) -> Result<Vec<u8>, String> {
    if width % 2 != 0 || data.len() != width.saturating_mul(height).saturating_mul(2) {
        return Err(format!(
            "Unsupported UYVY frame: {width}×{height}, {} bytes",
            data.len()
        ));
    }
    let mut rgb = vec![0u8; width * height * 3];
    for (pair, out) in data.chunks_exact(4).zip(rgb.chunks_exact_mut(6)) {
        let (u, v) = (pair[0] as f32 - 128.0, pair[2] as f32 - 128.0);
        for k in 0..2 {
            let y = 1.164 * (pair[1 + k * 2] as f32 - 16.0);
            let px = [y + 1.596 * v, y - 0.392 * u - 0.813 * v, y + 2.017 * u];
            for c in 0..3 {
                out[k * 3 + c] = px[c].round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Ok(rgb)
}

pub struct InputCatalog {
    manager: InputManager,
    last_syphon: Instant,
}

impl InputCatalog {
    pub fn refresh(&mut self) {
        self.manager.begin_refresh_devices();
    }

    pub fn tick(&mut self) {
        self.manager.poll_discovery();
        #[cfg(target_os = "macos")]
        if self.last_syphon.elapsed() >= Duration::from_millis(500) {
            self.manager.refresh_syphon_servers();
            self.last_syphon = Instant::now();
        }
    }

    pub fn options(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for name in self.manager.ndi_sources() {
            out.push((
                SourceSpec::Ndi(name.clone()).encode(),
                format!("NDI · {name}"),
            ));
        }
        #[cfg(target_os = "macos")]
        for server in self.manager.syphon_servers() {
            let spec = SourceSpec::Syphon {
                uuid: server.uuid.clone(),
                name: server.name.clone(),
            };
            out.push((
                spec.encode(),
                format!("Syphon · {} ({})", server.name, server.app_name),
            ));
        }
        #[cfg(target_os = "windows")]
        for sender in self.manager.spout_senders() {
            out.push((
                SourceSpec::Spout(sender.name.clone()).encode(),
                format!("Spout · {}", sender.name),
            ));
        }
        #[cfg(target_os = "linux")]
        for device in self.manager.v4l2_capture_devices() {
            out.push((
                SourceSpec::V4l2(device.index).encode(),
                format!("V4L2 · {}", device.display_name()),
            ));
        }
        #[cfg(not(target_os = "linux"))]
        for (index, name) in self.manager.webcam_devices().iter().enumerate() {
            out.push((
                SourceSpec::Webcam(index).encode(),
                format!("Camera · {name}"),
            ));
        }
        out
    }
}

impl Default for InputCatalog {
    fn default() -> Self {
        Self {
            manager: InputManager::new(),
            last_syphon: Instant::now() - Duration::from_secs(1),
        }
    }
}

pub struct OutputFrame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

#[derive(Default)]
struct HubState {
    seq: u64,
    frame: Option<Arc<OutputFrame>>,
}

pub struct FrameHub {
    state: Mutex<HubState>,
    wake: Condvar,
    enabled: AtomicBool,
}

impl FrameHub {
    fn new() -> Self {
        Self {
            state: Mutex::new(HubState::default()),
            wake: Condvar::new(),
            enabled: AtomicBool::new(false),
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
        self.wake.notify_all();
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn publish_rgba(&self, rgba: &[u8], width: usize, height: usize) {
        if !self.enabled.load(Ordering::Relaxed)
            || rgba.len() != width.saturating_mul(height).saturating_mul(4)
        {
            return;
        }
        let mut bgra = Vec::with_capacity(rgba.len());
        for px in rgba.chunks_exact(4) {
            bgra.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
        let mut state = lock(&self.state);
        state.seq = state.seq.wrapping_add(1);
        state.frame = Some(Arc::new(OutputFrame {
            width: width as u32,
            height: height as u32,
            bgra,
        }));
        drop(state);
        self.wake.notify_all();
    }

    fn latest(&self) -> (u64, Option<Arc<OutputFrame>>) {
        let state = lock(&self.state);
        (state.seq, state.frame.clone())
    }

    fn wait_newer(&self, seq: u64) -> (u64, Option<Arc<OutputFrame>>) {
        let mut state = lock(&self.state);
        if state.seq == seq {
            let (next, _) = self
                .wake
                .wait_timeout(state, Duration::from_millis(50))
                .unwrap_or_else(|e| e.into_inner());
            state = next;
        }
        (state.seq, state.frame.clone())
    }
}

impl Default for FrameHub {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Default, PartialEq)]
struct CpuOutputConfig {
    ndi: Option<String>,
    spout: Option<String>,
    v4l2: Option<String>,
}

pub struct OutputSettings {
    pub ndi: bool,
    pub ndi_name: String,
    pub syphon: bool,
    pub syphon_name: String,
    pub spout: bool,
    pub spout_name: String,
    pub v4l2: bool,
    pub v4l2_path: String,
}

impl Default for OutputSettings {
    fn default() -> Self {
        Self {
            ndi: false,
            ndi_name: "NTSC Synth".into(),
            syphon: false,
            syphon_name: "NTSC Synth".into(),
            spout: false,
            spout_name: "NTSC Synth".into(),
            v4l2: false,
            v4l2_path: "/dev/video10".into(),
        }
    }
}

enum CpuCommand {
    Configure(CpuOutputConfig),
    Stop,
}

#[cfg(target_os = "macos")]
struct PendingReadback {
    buffer: eframe::wgpu::Buffer,
    width: usize,
    height: usize,
    stride: usize,
    ready: mpsc::Receiver<bool>,
}

#[cfg(target_os = "macos")]
struct SyphonInput {
    manager: InputManager,
    slot: Arc<Mutex<InputState>>,
    pending: Option<PendingReadback>,
}

pub struct ExternalVideo {
    hub: Arc<FrameHub>,
    device: Option<Arc<eframe::wgpu::Device>>,
    queue: Option<Arc<eframe::wgpu::Queue>>,
    #[cfg(target_os = "macos")]
    syphon_inputs: HashMap<SourceSpec, SyphonInput>,
    syphon_output: Option<OutputManager>,
    syphon_output_name: Option<String>,
    syphon_error: Option<String>,
    output_texture: Option<eframe::wgpu::Texture>,
    output_seen: u64,
    pub settings: OutputSettings,
    sent_cpu: CpuOutputConfig,
    cpu_tx: mpsc::Sender<CpuCommand>,
    cpu_error: Arc<Mutex<Option<String>>>,
}

impl ExternalVideo {
    pub fn new(render: Option<&eframe::egui_wgpu::RenderState>, hub: Arc<FrameHub>) -> Self {
        let device = render.map(|r| Arc::new(r.device.clone()));
        let queue = render.map(|r| Arc::new(r.queue.clone()));
        let (cpu_tx, cpu_rx) = mpsc::channel();
        let cpu_error = Arc::new(Mutex::new(None));
        let worker_error = cpu_error.clone();
        let worker_hub = hub.clone();
        let worker_device = device.clone();
        let worker_queue = queue.clone();
        std::thread::Builder::new()
            .name("live-video-output".into())
            .spawn(move || {
                run_outputs(
                    worker_hub,
                    worker_device,
                    worker_queue,
                    cpu_rx,
                    worker_error,
                )
            })
            .ok();
        Self {
            hub,
            device,
            queue,
            #[cfg(target_os = "macos")]
            syphon_inputs: HashMap::new(),
            syphon_output: None,
            syphon_output_name: None,
            syphon_error: None,
            output_texture: None,
            output_seen: 0,
            settings: OutputSettings::default(),
            sent_cpu: CpuOutputConfig::default(),
            cpu_tx,
            cpu_error,
        }
    }

    pub fn tick(&mut self, patch: &crate::patch::Patch) {
        #[cfg(target_os = "macos")]
        self.tick_syphon_inputs(patch);
        #[cfg(not(target_os = "macos"))]
        let _ = patch;
        self.publish_syphon_output();
    }

    fn cpu_config(&self) -> CpuOutputConfig {
        CpuOutputConfig {
            ndi: self.settings.ndi.then(|| self.settings.ndi_name.clone()),
            spout: self
                .settings
                .spout
                .then(|| self.settings.spout_name.clone()),
            v4l2: self.settings.v4l2.then(|| self.settings.v4l2_path.clone()),
        }
    }

    fn sync_outputs(&mut self) {
        let config = self.cpu_config();
        self.hub.set_enabled(
            self.settings.ndi || self.settings.syphon || self.settings.spout || self.settings.v4l2,
        );
        if config != self.sent_cpu {
            let _ = self.cpu_tx.send(CpuCommand::Configure(config.clone()));
            self.sent_cpu = config;
        }
        #[cfg(target_os = "macos")]
        {
            let wanted = self
                .settings
                .syphon
                .then(|| self.settings.syphon_name.clone());
            if self.syphon_output_name != wanted {
                self.syphon_output = None;
                self.syphon_output_name = wanted.clone();
                self.syphon_error = None;
                if let Some(name) = wanted {
                    match (self.device.clone(), self.queue.clone()) {
                        (Some(device), Some(queue)) => {
                            let mut manager = OutputManager::new();
                            match manager.start_syphon(&name, device, queue) {
                                Ok(()) => self.syphon_output = Some(manager),
                                Err(e) => self.syphon_error = Some(format!("Syphon output: {e}")),
                            }
                        }
                        _ => {
                            self.syphon_error = Some("Syphon output needs the wgpu renderer".into())
                        }
                    }
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        if self.settings.syphon {
            self.syphon_error = Some("Syphon output is only available on macOS".into());
        }
    }

    fn publish_syphon_output(&mut self) {
        #[cfg(target_os = "macos")]
        {
            let Some(manager) = self.syphon_output.as_mut() else {
                return;
            };
            let (Some(device), Some(queue)) = (self.device.clone(), self.queue.clone()) else {
                return;
            };
            let (seq, frame) = self.hub.latest();
            let Some(frame) = frame.filter(|_| seq != self.output_seen) else {
                return;
            };
            self.output_seen = seq;
            let size = eframe::wgpu::Extent3d {
                width: frame.width,
                height: frame.height,
                depth_or_array_layers: 1,
            };
            if self
                .output_texture
                .as_ref()
                .is_none_or(|t| t.width() != frame.width || t.height() != frame.height)
            {
                self.output_texture =
                    Some(device.create_texture(&eframe::wgpu::TextureDescriptor {
                        label: Some("NTSC Synth Syphon output"),
                        size,
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: eframe::wgpu::TextureDimension::D2,
                        format: eframe::wgpu::TextureFormat::Bgra8Unorm,
                        usage: eframe::wgpu::TextureUsages::TEXTURE_BINDING
                            | eframe::wgpu::TextureUsages::COPY_DST
                            | eframe::wgpu::TextureUsages::COPY_SRC,
                        view_formats: &[],
                    }));
            }
            let texture = self.output_texture.as_ref().unwrap();
            queue.write_texture(
                eframe::wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: eframe::wgpu::Origin3d::ZERO,
                    aspect: eframe::wgpu::TextureAspect::All,
                },
                &frame.bgra,
                eframe::wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(frame.width * 4),
                    rows_per_image: Some(frame.height),
                },
                size,
            );
            manager.submit_frame(texture, &device, &queue);
        }
    }

    #[cfg(target_os = "macos")]
    fn tick_syphon_inputs(&mut self, patch: &crate::patch::Patch) {
        let wanted: Vec<SourceSpec> = patch
            .nodes
            .iter()
            .filter_map(|n| SourceSpec::parse(&n.data))
            .filter(|s| matches!(s, SourceSpec::Syphon { .. }))
            .collect();
        self.syphon_inputs.retain(|spec, _| wanted.contains(spec));
        for spec in wanted {
            if self.syphon_inputs.contains_key(&spec) {
                continue;
            }
            let slot = input_slot(&spec);
            let (Some(device), Some(queue)) = (self.device.as_ref(), self.queue.as_ref()) else {
                input_error(&slot, "Syphon input needs the wgpu renderer");
                continue;
            };
            let SourceSpec::Syphon { uuid, name } = &spec else {
                continue;
            };
            let mut manager = InputManager::new();
            manager.initialize(device, queue);
            match manager.start_syphon(name.clone(), uuid.clone()) {
                Ok(()) => {
                    self.syphon_inputs.insert(
                        spec,
                        SyphonInput {
                            manager,
                            slot,
                            pending: None,
                        },
                    );
                }
                Err(e) => input_error(&slot, format!("Syphon input: {e}")),
            }
        }
        if self.syphon_inputs.is_empty() {
            return;
        }
        let (Some(device), Some(queue)) = (self.device.clone(), self.queue.clone()) else {
            return;
        };
        device.poll(eframe::wgpu::PollType::Poll).ok();
        for input in self.syphon_inputs.values_mut() {
            if let Some(pending) = input.pending.take() {
                match pending.ready.try_recv() {
                    Ok(true) => {
                        let row = pending.width * 4;
                        match pending.buffer.slice(..).get_mapped_range() {
                            Ok(view) => {
                                let mut bgra = Vec::with_capacity(row * pending.height);
                                for y in 0..pending.height {
                                    bgra.extend_from_slice(
                                        &view[y * pending.stride..y * pending.stride + row],
                                    );
                                }
                                drop(view);
                                pending.buffer.unmap();
                                match bgra_to_rgb(&bgra, pending.width, pending.height) {
                                    Ok(rgb) => publish_input(
                                        &input.slot,
                                        pending.width,
                                        pending.height,
                                        rgb,
                                    ),
                                    Err(e) => input_error(&input.slot, e),
                                }
                            }
                            Err(e) => input_error(&input.slot, format!("Syphon GPU readback: {e}")),
                        }
                    }
                    Ok(false) => input_error(&input.slot, "Syphon GPU readback failed"),
                    Err(mpsc::TryRecvError::Empty) => input.pending = Some(pending),
                    Err(mpsc::TryRecvError::Disconnected) => {
                        input_error(&input.slot, "Syphon GPU readback stopped")
                    }
                }
            }
            input.manager.update();
            if !input.manager.has_frame() {
                continue;
            }
            input.manager.clear_syphon_frame();
            if input.pending.is_some() {
                continue;
            }
            let (width, height) = input.manager.resolution();
            let Some(texture) = input.manager.syphon_output_texture() else {
                continue;
            };
            let align = eframe::wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize;
            let stride = (width as usize * 4).div_ceil(align) * align;
            let buffer = device.create_buffer(&eframe::wgpu::BufferDescriptor {
                label: Some("NTSC Synth Syphon input"),
                size: (stride * height as usize) as u64,
                usage: eframe::wgpu::BufferUsages::COPY_DST | eframe::wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut encoder =
                device.create_command_encoder(&eframe::wgpu::CommandEncoderDescriptor {
                    label: Some("Syphon input readback"),
                });
            encoder.copy_texture_to_buffer(
                eframe::wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: eframe::wgpu::Origin3d::ZERO,
                    aspect: eframe::wgpu::TextureAspect::All,
                },
                eframe::wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: eframe::wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(stride as u32),
                        rows_per_image: Some(height),
                    },
                },
                eframe::wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
            queue.submit(Some(encoder.finish()));
            let (tx, ready) = mpsc::channel();
            buffer
                .slice(..)
                .map_async(eframe::wgpu::MapMode::Read, move |result| {
                    let _ = tx.send(result.is_ok());
                });
            input.pending = Some(PendingReadback {
                buffer,
                width: width as usize,
                height: height as usize,
                stride,
                ready,
            });
        }
    }

    pub fn outputs_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.settings.ndi, "NDI");
            ui.add_enabled(
                !self.settings.ndi,
                egui::TextEdit::singleline(&mut self.settings.ndi_name).desired_width(150.0),
            );
        });
        #[cfg(target_os = "macos")]
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.settings.syphon, "Syphon");
            ui.add_enabled(
                !self.settings.syphon,
                egui::TextEdit::singleline(&mut self.settings.syphon_name).desired_width(150.0),
            );
        });
        #[cfg(target_os = "windows")]
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.settings.spout, "Spout");
            ui.add_enabled(
                !self.settings.spout,
                egui::TextEdit::singleline(&mut self.settings.spout_name).desired_width(150.0),
            );
        });
        #[cfg(target_os = "linux")]
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.settings.v4l2, "V4L2 loopback");
            ui.add_enabled(
                !self.settings.v4l2,
                egui::TextEdit::singleline(&mut self.settings.v4l2_path).desired_width(150.0),
            );
        });
        ui.weak("Video only. Sends the main TV's decoded picture; NDI needs the NDI 6 runtime.");
        if let Some(error) = lock(&self.cpu_error).clone() {
            ui.colored_label(egui::Color32::from_rgb(255, 120, 100), error);
        }
        if let Some(error) = &self.syphon_error {
            ui.colored_label(egui::Color32::from_rgb(255, 120, 100), error);
        }
        self.sync_outputs();
    }
}

impl Drop for ExternalVideo {
    fn drop(&mut self) {
        self.hub.set_enabled(false);
        let _ = self.cpu_tx.send(CpuCommand::Stop);
        self.syphon_output = None;
    }
}

fn run_outputs(
    hub: Arc<FrameHub>,
    device: Option<Arc<eframe::wgpu::Device>>,
    queue: Option<Arc<eframe::wgpu::Queue>>,
    commands: mpsc::Receiver<CpuCommand>,
    error: Arc<Mutex<Option<String>>>,
) {
    let mut manager = OutputManager::new();
    let mut config = CpuOutputConfig::default();
    let mut texture = None;
    let mut seq = 0;
    loop {
        loop {
            match commands.try_recv() {
                Ok(CpuCommand::Configure(next)) => {
                    apply_output_config(&mut manager, &config, &next, &hub, &error);
                    config = next;
                }
                Ok(CpuCommand::Stop) | Err(mpsc::TryRecvError::Disconnected) => {
                    manager.shutdown();
                    if let Some(device) = &device {
                        manager.drain_readback(device);
                    }
                    return;
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        let (next_seq, frame) = hub.wait_newer(seq);
        if next_seq == seq {
            continue;
        }
        seq = next_seq;
        let Some(frame) = frame else { continue };
        if config == CpuOutputConfig::default() {
            continue;
        }
        let (Some(device), Some(queue)) = (device.as_ref(), queue.as_ref()) else {
            *lock(&error) = Some("Live video output needs the wgpu renderer".into());
            continue;
        };
        let size = eframe::wgpu::Extent3d {
            width: frame.width,
            height: frame.height,
            depth_or_array_layers: 1,
        };
        let size_changed = texture.as_ref().is_some_and(|t: &eframe::wgpu::Texture| {
            t.width() != frame.width || t.height() != frame.height
        });
        #[cfg(target_os = "linux")]
        if size_changed {
            if let Some(path) = &config.v4l2 {
                manager.stop_v4l2();
                if let Err(e) = manager.start_v4l2(path, frame.width, frame.height) {
                    *lock(&error) = Some(format!("V4L2 output: {e}"));
                }
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = size_changed;
        if texture.as_ref().is_none_or(|t: &eframe::wgpu::Texture| {
            t.width() != frame.width || t.height() != frame.height
        }) {
            texture = Some(device.create_texture(&eframe::wgpu::TextureDescriptor {
                label: Some("NTSC Synth live output"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: eframe::wgpu::TextureDimension::D2,
                format: eframe::wgpu::TextureFormat::Bgra8Unorm,
                usage: eframe::wgpu::TextureUsages::TEXTURE_BINDING
                    | eframe::wgpu::TextureUsages::COPY_DST
                    | eframe::wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            }));
        }
        queue.write_texture(
            eframe::wgpu::TexelCopyTextureInfo {
                texture: texture.as_ref().unwrap(),
                mip_level: 0,
                origin: eframe::wgpu::Origin3d::ZERO,
                aspect: eframe::wgpu::TextureAspect::All,
            },
            &frame.bgra,
            eframe::wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(frame.width * 4),
                rows_per_image: Some(frame.height),
            },
            size,
        );
        manager.submit_frame(texture.as_ref().unwrap(), device, queue);
    }
}

fn apply_output_config(
    manager: &mut OutputManager,
    old: &CpuOutputConfig,
    new: &CpuOutputConfig,
    hub: &FrameHub,
    error: &Arc<Mutex<Option<String>>>,
) {
    *lock(error) = None;
    let (_, frame) = hub.latest();
    let (width, height) = frame.map(|f| (f.width, f.height)).unwrap_or((720, 480));
    if old.ndi != new.ndi {
        manager.stop_ndi();
        if let Some(name) = &new.ndi {
            if let Err(e) = manager.start_ndi(name, width, height, false) {
                *lock(error) = Some(format!("NDI output: {e}"));
            }
        }
    }
    #[cfg(target_os = "windows")]
    if old.spout != new.spout {
        manager.stop_spout();
        if let Some(name) = &new.spout {
            if let Err(e) = manager.start_spout(name) {
                *lock(error) = Some(format!("Spout output: {e}"));
            }
        }
    }
    #[cfg(target_os = "linux")]
    if old.v4l2 != new.v4l2 {
        manager.stop_v4l2();
        if let Some(path) = &new.v4l2 {
            if let Err(e) = manager.start_v4l2(path, width, height) {
                *lock(error) = Some(format!("V4L2 output: {e}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_specs_round_trip() {
        let specs = [
            SourceSpec::Ndi("Studio (camera 1)".into()),
            SourceSpec::Syphon {
                uuid: "abc-123".into(),
                name: "VJ output".into(),
            },
            SourceSpec::Spout("Sender".into()),
            SourceSpec::Webcam(2),
            SourceSpec::V4l2(10),
        ];
        for spec in specs {
            assert_eq!(SourceSpec::parse(&spec.encode()), Some(spec));
        }
        assert_eq!(SourceSpec::parse("video.mp4"), None);
        assert_eq!(SourceSpec::parse("ndi:"), None);
    }

    #[test]
    fn bgra_becomes_rgb() {
        let rgb = bgra_to_rgb(&[30, 20, 10, 255, 60, 50, 40, 128], 2, 1).unwrap();
        assert_eq!(rgb, [10, 20, 30, 40, 50, 60]);
        assert!(bgra_to_rgb(&[0; 3], 1, 1).is_err());
    }

    #[test]
    fn uyvy_black_and_white_become_rgb() {
        let rgb = uyvy_to_rgb(&[128, 16, 128, 235], 2, 1).unwrap();
        assert_eq!(&rgb[..3], &[0, 0, 0]);
        assert!(rgb[3..].iter().all(|&v| (254..=255).contains(&v)));
        assert!(uyvy_to_rgb(&[0; 4], 1, 1).is_err());
    }

    #[test]
    #[ignore = "requires the NDI 6 runtime"]
    fn ndi_runtime_loads() {
        let mut output = OutputManager::new();
        let result = output.start_ndi("NTSC Synth runtime probe", 16, 16, false);
        output.shutdown();
        assert!(result.is_ok(), "NDI runtime failed to load: {}", result.unwrap_err());
    }

    #[test]
    fn output_hub_keeps_only_the_latest_bgra_frame() {
        let hub = FrameHub::new();
        hub.set_enabled(true);
        hub.publish_rgba(&[10, 20, 30, 255], 1, 1);
        hub.publish_rgba(&[40, 50, 60, 255], 1, 1);
        let (seq, frame) = hub.latest();
        assert_eq!(seq, 2);
        assert_eq!(frame.unwrap().bgra, [60, 50, 40, 255]);
    }
}

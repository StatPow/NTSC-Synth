# NTSC Synth — architecture guide

Read this first when picking the project up in a new session.

## Goal
A **video synthesizer** built on a real-time simulation of the analog
composite video waveform. Every picture becomes the complete analog waveform (sampled
voltages), goes through physically-modelled devices, and a receiver model
rebuilds the picture from the waveform alone. Later: an analog **circuit
simulator** module. The **patch bay** (free routing between modules,
feedback, modulation) is the core of the program since v0.7.0.

Target machine: Windows, Ryzen 7 7800X3D (Zen 4, AVX-512, 16 threads),
RTX 4070. Must run live at the field rate, frame-perfect.

## Data flow (one frame)
```
patch (patch/mod.rs: nodes + cables)  ──►  Engine (patch/engine.rs)
   Source ─┐                              every module = Box<dyn Module>
   Osc ────┼─► … any graph, loops …  ─►  TV module's inputs = the "screen" wires
   VCR ◄───┘     (standards converters split the patch into   ▼
                  standards, each on its own frame clock)
             receiver (decoder.rs) ──► capture card (rate) ──► display queue ──► presenter (vsync-locked) ──► screen
                                   └─► recorder (record.rs, ffmpeg MP4)
programme audio (stereo) ──► follows each module's main input; the TV's
                             audio goes to speakers / recorder
```

## Threads
1. **generator thread** (`pipeline::run`): runs the patch engine once per
   frame (`Sim`). Not timed — paced by back-pressure: the display takes 2
   fields per frame from the queue. The pacer always supplies them (held
   or, before the first decoded field, black), so a receiver that never
   locks (no sync, e.g. an FM demodulator fed AM) can't leave the
   simulation running flat out (fixed in v0.8.28).
2. **receiver thread** (`pipeline::receiver_loop`): decoder, audio out,
   recording, publishing stats/scope, pushes decoded **fields** to the
   display queue (blocks when full → paces everything).
3. **UI thread** (`main.rs` + `present.rs`): runs once per monitor refresh
   (FIFO vsync), shows a new field every k refreshes (genlock to the monitor)
   or, off a multiple of the field rate, beam scan (v0.8.97).
   The TV windows (every TV after the first) are immediate viewports drawn
   in the same pass, each with its own `Crt` and `Presenter`.
4. **live video threads** (`external_io`, DECISIONS 438): one per live input a Source plays
   (`live-video-input`), Refresh's search while it runs, and `live-video-output`, which waits for
   the main TV's pictures (waking every 50 ms) and sends them to the outputs switched on.
Heavy loops use rayon (one core kept free for the UI thread).

## Workspace crates (v0.8.103, DECISIONS 294)
A Cargo workspace; profiles in the root `Cargo.toml` (release: fat LTO, 1 CGU — unchanged).
Arrows = "depends on" (acyclic; taken from the `use crate::…` graph of v0.8.102):
```
            ntsc_synth (root package, src/)
            ├─ bin ntsc_synth  (main.rs, patch_ui.rs, patch_faces.rs, rf_face.rs, catv_face.rs, vcr_face.rs, ld_face.rs, sat_face.rs, tbc_face.rs, mixer_face.rs, coax_face.rs, rflink_face.rs, present.rs, screen.rs, crtx_ui.rs, help/)
            ├─ bin simtest     (bin/simtest.rs)
            └─ lib ntsc_core   (patch engine + modules, rf radio-waves, image_stages, feeder /
                  │             framing / source / media / audio, pipeline, preset, record,
                  │             hiccup, perflog, autocrop, fonts)
        ┌─────────┼──────────────┐
        ▼         ▼              │
  ntsc_signal   ntsc_stages      │      encoder, vbi, decoder  |  cable, catv, rf (RF stage),
        │         │              │      satellite, switcher, tbc, filt, vcr/, laserdisc/
        └────┬────┘              │
             ▼                   ▼
          ntsc_base  ◄───────────┘      dsp, standard, stage, prof, pattern
```
`ntsc_core` re-exports the lower crates' modules under the old paths (`ntsc_core::dsp`,
`::standard`, `::stage`, `::prof`, `::pattern`, `::encoder`, `::vbi`, `::decoder`, `::stages`),
so code in `src/` still writes `crate::decoder::…`. Inside the lower crates paths are direct
(`ntsc_base::dsp::…`; in `ntsc_stages` the stages are the crate root: `crate::filt::…`).
Rebuild cost after an edit: own crate + every crate above it (+ link). Not split yet: rf and
patch are mutually dependent (TODO 20).

v0.8.104 (CRTX, DECISIONS 295) adds, beside them: `ntsc_crtx` (the host; depends on
`ntsc_signal` for `DriveField`) → `crt_gpu` → `crt_core`, `crt_audio` (the CRT Simulator's crates,
imported unmodified); the root package depends on `ntsc_crtx` (pipeline: the drive queue; bin:
`crtx_ui.rs`).

## CRTX data flow (v0.8.104, DECISIONS 295)
```
receiver thread (pipeline::receiver_loop)                 tube thread "crtx tube" (ntsc_crtx)
  Decoder (want_drive; picture off unless recording)        own Vulkan device (crt_gpu::Gpu)
  close_field → DriveField {hdrive, vdrive, lines, end}     Stream::take: packets as the cursor needs
  DriveClock: stream clock only forward                     Crt::push_* → Crt::advance(from, to)
  push into ntsc_crtx::DriveQueue (8 fields) ──────────►     FrameClock: k frames a field; to − from =
    full: wait (back-pressure, paces the simulation)          the slots passed × speed (≤ 2 fields, the
    tube not taking (start-up, rebuild, stall):               rest skipped); power sequence → LiveParams
      a field per period by the clock, oldest dropped       (that CPU part while the GPU draws the last
                                                              frame) → fence → Governor → split
                                                              submissions, record_frame + readback
                                                            take_readback → Shared::frame (RGBA16F)
                                                            virtual camera: second view's passes,
                                                              its readback → vcam::FEED → patch
                                                              module "CRTX camera" (R, G, B)
                                                            tube camera (the source's REQUEST):
                                                              prep (setup + landing tables, own
                                                              thread) → TubeCam::record after the
                                                              frame: optics (ray queries) → resolve
                                                              → target (every element, the stream's
                                                              clock) → field readback → FIELDS →
                                                              "CRTX camera" electronics; debug lines
                                                              into the picture before present
UI thread (crtx_ui.rs): Settings (camera, size, speed,               │
  live params, power) → Shared::settings every frame ◄──────────────┘
  newest Frame → egui_wgpu paint callback: write_texture (Rgba16Float), WGSL tone map (SDR)
```
The 2D presenter, slow-motion beam scan and the display queue rest while CRTX is open; the TV
windows (the other TVs) keep their 2D screens.
v0.8.105 (DECISIONS 296): with "Draw straight to the display (HDR)" (Windows) the UI keeps a child
window over the video rectangle (`crtx_ui.rs` `native`, `HTTRANSPARENT`) and passes its HWND in
`Settings::window`; the tube thread presents there (`ntsc_crtx::present::Presenter`: scRGB / HDR10 /
SDR swapchain, `present.frag`) instead of reading back. RTX sound: `ntsc_crtx::sound` — `Ears` (speaker,
case, bass, binaural, limiter) in NTSC Synth's audio output callback (`audio.rs` → `sound::process`),
`Room` (heads, wave-solver link, the responses' worker) in the tube thread; `DriveQueue::extra` delays
the picture by the sound path's delay.

## Key files
| File | Role |
|---|---|
| `crates/ntsc_base/src/standard.rs` | 10 broadcast standards: timing, levels, subcarrier rationals, line table, RF plan |
| `crates/ntsc_base/src/stage.rs` | Module framework: `Stage`, `ImageStage`, `Block` (wires), ports, `ParamSet` |
| `crates/ntsc_signal/src/encoder.rs` | Generator: field images → composite (+ S-Video / component / RGB wires), VBI hook |
| `crates/ntsc_signal/src/vbi.rs`, `crates/ntsc_signal/src/vbi/` | VITS/ITS, closed captions (+ decoder), teletext, WSS |
| `crates/ntsc_crtx/src/lib.rs`, `orbit.rs`, `sound.rs`, `present.rs`, `vcam.rs` | CRTX host: drive queue, tube thread (calibration, renderer, governor, power sequence, readback or presenting to its own window with HDR), RTX sound, orbit camera and power key hit test, virtual camera (second view) and its feed to the patch |
| `src/patch/modules/crtx_cam.rs` | "CRTX camera" source: the pickup (lens picture, or three Saticon / vidicon tubes: the request to CRTX, the fields it reads back through the camera's electronics, auto iris) → R, G, B; the tubes' frames (fields 2m, 2m + 1) each once and in order, one in reserve (`pick_frame`, v0.8.113) |
| `crates/ntsc_crtx/src/tubecam/` | The tube camera (DECISIONS 300; v0.8.125, DECISIONS 339: `tube_target` one invocation an element for the three tubes — the beam's crossings, spot and density found once, the acceptance's table step kept across a sub-step, bit-identical output, `dump_camera_fields`, `bench_camera_cost`): `spec` (the four tubes' data and fits), `fields` / `trace` (fields, Boris electrons, setup, landing tables; CPU), `prep` (a tube set up on its own thread, kept), `target` (the layer's CPU reference), `optics` (surfaces for the rays, the debug view's parts), `plane` (v0.8.116: the CRTX camera's Video in picture, `vcam::PLANE`, uploaded as an RGBA16F image bound where the lens image goes: the picture in front of the lens, DECISIONS 314), `gpu` (TubeCam: buffers, the frame's dispatches, field readback, debug lines; v0.8.124, DECISIONS 336: `CamClock` / `frame_fields` — the camera's clock, its fields begun `CLOCK_PHASE` off the CRT's frames, which fields a frame touches, starts and ends from one boundary expression), `shaders/` (`tube_optics`, `tube_resolve`, `tube_target`, `tube_overlay`; SPIR-V checked in, `compile.sh`) |
| `src/crtx_ui.rs` | CRTX view (wgpu paint callback, SDR tone map), mouse, the CRTX tab; (v0.8.156, DECISIONS 428) `CrtxUi::uncover`, called at the end of the frame of the window the view is in (`main.rs`: the main window's `ui`, the detached video window's closure): `overlays` (every layer above the panels that painted something this frame — menus, popups, drop-down lists, tooltips, windows — whose area meets the view, with the style's corner radius), `holes` (in the child window's pixels), `native::cut` (Windows: `SetWindowRgn` with the child's rectangle less the rounded holes — the program's window shows there; none: the whole child), set only when the holes or the child's size change; two tests |
| `crates/crt_core`, `crt_gpu`, `crt_audio` | The CRT Simulator's crates (copies; their own README / INTEGRATION.md are in the CRT Simulator's folder). `crt_gpu/src/renderer.rs` carries this program's changes for the virtual camera (camera roll, second view: DECISIONS 299a) and the tube camera (the second view's image and how many fields' light it holds, a ray share taken, public acceleration-structure builders: 300h, 300m) and v0.8.119's frame light (DECISIONS 325: `eye_weights` → `Globals::eye_w`, the window by drawn tube time; `ntsc_crtx::exposure_time` the drawn time; camera.comp / resolve.comp / common.glsl, SPIR-V rebuilt) and v0.8.165's slow motion (DECISIONS 437: `RenderInput::speed` — the host's speed — and `slow_look`, in place of v0.8.119's smoothed drawn-time ratio; `SLOW_EXPOSURE`; the eye's held light kept as a rate in resolve.comp, shown at `phos.z`; the CPU mirror `slowing_down_does_not_flash`; SPIR-V rebuilt with glslang 15.1, which reproduces the other binaries byte for byte) — a fresh copy needs them again |
| `crates/ntsc_signal/src/decoder.rs` | Receiver: sync separator, H/V oscillators, clamp, AGC, burst PLL, Y/C, demod, SECAM, input connectors |
| `crates/ntsc_stages/src/*` | Signal modules (see `stages/mod.rs` `ORDER` / `make`) |
| `src/image_stages/*` | Picture modules (camera, telecine) |
| `src/feeder.rs` | Source timing: frame / field-rate / film 3:2 pulldown; seek (`open_at`), position |
| `src/source.rs`, `src/framing.rs` | ffmpeg video canvas + probe (aspect, duration); live crop/zoom/pan into the 4:3 raster |
| `src/external_io.rs` | Live video in and out (pull request #2, DECISIONS 438) through `rustjay-io` (copied in `external/rustjay`): `SourceSpec` (a Source's live input as its module data: `ndi:`, `spout:`, `syphon:`, `webcam:`, `v4l2:`), `LiveInput` (a thread per input, its latest picture), `InputCatalog` (the Refresh search), `FrameHub` / `ExternalVideo` (the main TV's picture to the NDI, Spout, Syphon and V4L2 outputs; `apply` / `errors` for the Audio / record tab, which draws them). Their controls: `patch_ui::live_inputs` and `App::live_outputs` (the *Live inputs* and *Live outputs* sections) |
| `crates/ntsc_stages/src/filt.rs` | Streaming filter kit shared by the VCR and LaserDisc models |
| `crates/ntsc_stages/src/vcr/` | VCR: `deck.rs` (record → tape → playback signal path, geometry, transport), `decks.rs` (deck types, tape colour systems), `mech.rs` (tape condition / edits / servos / head clogs), `format.rs` (v0.8.124: `time_scaled` — the playback figures restated for a tape played r× fast), `speed.rs` (v0.8.124, DECISIONS 338: `TimeScale` / `AudioScale`, a tape played by a deck of the other field rate: r× fast, whole-frame jumps for live input), `audio.rs` (v0.8.119: record ALC; `Lin` the linear track — saturation, transport W&F at a 1 kHz control rate, one FIR of the losses × the deck's EQ, hiss table; `HiFi` the AFM channel — compressor, the carrier per FM sample from the head geometry, the discriminator at 384 kHz as noise phase steps around the clean modulation, hold, decimators, expander; the output select); `mod.rs` also has what the panel shows (v0.8.116: `figures`, `rf_envelope` — the envelope off the heads as `deck::geom_tape` computes it with the servo settled) and `Systems` (v0.8.124, DECISIONS 338: the record / playback decks' TV systems — the record deck's tracks when its drum cannot lock (`Deck::set_tracks`), the colour kept or killed, the control track usable, the tape's speed r) |
| `crates/ntsc_stages/src/laserdisc/` | LaserDisc (DECISIONS 343 for v0.8.127): `mod.rs` (the stage: strips of 128 lines — mastering, the player's readout, the sound feed —, the CLV still from the frame memory or the pause, NTSC colour framing of repeated frames, the CD master; `figures` / `live` / `picture_number` / `clv_time` for the face; (v0.8.130) the RF scope gone), `spec.rs` (carrier plan, emphasis, levels, the optics' MTF with tilt as coma), `disc.rs` (mastering: FM, sound carriers with CX, EFM, the hard-limited pit pattern; the disc ring; defects as disc objects; laser rot's patch map), `player.rs` (geometry by mode, readout with crosstalk, the RF noise model, equaliser, FM demodulator, DOC, time base), `audio.rs` (the FM sound receiver: CIC, discriminator, de-emphasis, 48 kHz), `cx.rs` (CX encoder / expander), `vbi.rs` (the disc's codes: status, picture number, time, chapter, white flag); `examples/ld_bench.rs` times the stage alone (profiling) |
| `crates/ntsc_signal/src/vbi/copyprot.rs`, `vitc.rs`, `monitor.rs` | Copy-protection pulses, VITC generator/reader, VBI reception statistics |
| `src/patch/mod.rs` | Patch data model (`Patch`, `Node`, `Cable`, `Jack`), `Module` trait, `Io` (block I/O + parameter modulation `PV`), `Tick` (1-sample I/O) |
| `src/patch/engine.rs` | Graph engine: Tarjan SCCs, dependency levels (parallel), loops (1-sample / 1-frame), sync protection, physical cables, timing |
| `src/patch/raster.rs` | Raster geometry (line / active area / blanking / sync masks), RGB fields <-> raster planes |
| `src/patch/wrap.rs` | Analog / picture devices (`Stage`, `ImageStage`) wrapped as modules; the audio jacks of the devices whose sound shares the picture's channel (RF link, satellite, LaserDisc, cable plant: L / R; the cable plant also mono, v0.8.115); `SOUND_ON_DEMAND` (cable plant, VCR, (v0.8.127) LaserDisc): their sound made only when something takes it |
| `src/patch/modules/*` | Synth modules; most are a `Kernel` (one sample) run by `Simple` |
| `src/patch/modules/sdr.rs` | SDR: complex baseband band at 2–4× the video rate, transmitters, band artefacts, waterfall rows, two receivers (face: `PatchUi::sdr_face`) |
| `src/patch_ui.rs` | Patch bay UI: canvas (egui `Scene`), knobs, jacks, cables, inspector (its Help tab: `help::show`, the state `PatchUi::help`; a setting's i button in the Settings tab: `help_click` → `HelpUi::open_setting`) |
| `src/help/mod.rs` | (v0.8.161, DECISIONS 433) The inspector's Help tab. A page is data (`Page`: a tagline, sections of blocks `B` — paragraphs with \*\*bold\*\*, \*italic\*, \`code\` marks (`rich`), lists, terms, figures `Fig`, notes —, per-group blocks, a `Setting` per key: what it does, what it is, its choices, figures; `page(kind)`), drawn by `show`: the contents column (`contents_of` / `contents`, from 860 points), the article (`article`; at most `ARTICLE_W`) with each section and setting an `anchor` (scrolled to when `HelpUi::go` names it, lit for `FLASH` s); a setting's range, default and value now as chips (`facts`, `chips`). A module without a page: its short description, jacks and settings with their ranges. Figures painted (`fig_*`), the test patterns as `pattern::test_image` draws them, shrunk once on a thread (`pattern_pics`) and kept as textures (`HelpUi::thumbs`) |
| `src/help/source.rs` | (v0.8.161) The Source's page |
| `src/help/figs.rs` | (v0.8.162) The pages' general figures, all data: `Chain` (boxes and arrows, loops back under them), `Plot` (curves of `fn(x, &ParamSet)`: one graph with a key, small graphs side by side, or stacked against one time axis; a NaN breaks a line), `Pics` (small pictures from `fn(u, v, &ParamSet) -> RGB`, made again when a setting changes — `HelpUi::pics` keeps them by function, settings' fingerprint and size —, with an optional ring at a point the settings give) |
| `src/help/gen.rs` | (v0.8.162) The Generators' pages (their figures' functions mirror the modules' own arithmetic: `ramp_of` ← `syncgen_ramp`, `shape_at` ← `ShapeC::at`, `wfg_at` ← `WfgC::at`, `pol_at` ← `PolC::at`, `adsr_at` ← `Adsr::step`) |
| `src/help/colmix.rs`, `process.rs`, `spacetime.rs`, `digital.rs`, `textviz.rs`, `motion.rs`, `iopic.rs`, `devices.rs`, `devices2.rs` | (v0.8.163, DECISIONS 435) The pages of the Colour and Mixers, Processors, Spatial and Time, Digital FX, Text and Visualisers, Motion graphics, I/O (but the TV and Decoder) and picture devices, the line devices (Proc amp, Line, Coax, the archived four), the Time-base corrector and the Vision mixer (`devices2.rs`: its wipe figures through `switcher::WipeFig`, kept per settings in a thread-local while a picture's pixels are drawn; its mixes and keys by the mixer's sums on RGB pictures). Shared tables by `Page::also` (`process::FX_TIME`: the audio effects' time base; `motion::BEAM`: the scan processor's beam; `motion::GRATING`) |
| `src/help/devices3.rs`, `rflink.rs`, `vcr.rs`, `rx.rs`, `radio.rs` | (v0.8.164, DECISIONS 436) The pages of the LaserDisc, Satellite and CATV (`devices3.rs`; the CATV's operating window drawn by `catv::figures_at`), the RF link (`rflink.rs`: its channel figure by `rf::link_curves`, its C/N by `rf::ktb_dbuv`), the VCR (`vcr.rs`), the TV and the Decoder (`rx.rs`: the receiver's 113 settings in one table, `RECEIVER`, both pages' `also`), the SDR and the RF field (`radio.rs`; the environment noise from `rf::worker::ENV_NOISE`, the colour scales from `viz::grad_rgb`) |
| `src/help/figs.rs` (v0.8.163) | `chain` sizes each box to its words (`chain_row`: at least the longest word — a label wraps only between words —, then the whole label, then the gaps to 40 points and the boxes to 150), the type down to 10 points, then two rows joined by an arrow under the first (chains without loops back). Two more figures that let the module draw itself: `Fx` (a new module of the type made with `modules::make`, its `PicFx` effect taken by `PicFx::effect_mut` and run on a 720 × 480 picture from a source function — `pm5544`, `pattern_px`, gradients, a moving disc — `frames` times, its main or `Img::more` planes shown) and `Run` (the module's `process` run on a whole raster frame, `frames` times, the picture put on inputs 1–3 / 4–6 as raster signals, read back from outputs 1–3: for the sample-by-sample modules). Both kept as textures by settings fingerprint, as `Pics` |
| `src/patch_browser.rs` | (v0.8.152, DECISIONS 424) The module browser (`PatchUi::browser`, the left strip; `WIDTH` its starting width): the Digital / Analog tabs as a switch in a well (`browser_tabs`), the headings (a click folds one, each tab's own, `heading`), the rows (`browser_row`: the name in Inter SemiBold and what its parenthesis says, dim, one line, cut short with "…" and whole on hover; (v0.8.156) no mastered dot), a click adds at the view's centre, a drag carries the module id as a drag-and-drop payload (`browser_act`) |
| `src/patch_theme.rs` | (v0.8.144, DECISIONS 400–404; v0.8.145, 405–410; v0.8.147, 419) The patch bay's look, a child module (`theme`) of `patch_ui`: the palette (canvas, body, text, category colours `cat`, metro colours `CABLES`); the module titles — `title` (the name in Inter SemiBold, the words in its brackets in Inter Regular, quieter, one size, one laid-out line so they keep one baseline at every zoom; `split_title`; both fonts in `assets/fonts`, families "title_name" / "title_desc", the patch font after them for missing glyphs; placed by Inter's capital height, `mid_pos_cap`); the fonts — `FONTS` (Hack built in, four in `assets/fonts` with their licences), `install_fonts` (an egui family "patch": the chosen font, then egui's monospace fallbacks; made in `App::new` before the first frame), `text_options` (hinting, sub-pixel binning), `mono` / `face` (a nominal size scaled to Hack's x-height), `value_size`; text placement (`text_mid` / `mid_pos`: by the middle of the capitals), fitting (`fit`, the faces' sentences `prose` / `say` / `say_n`: one size per place, never per text); `sharpen_text` (the canvas's text laid out again at the zoom); the metro cables (`metro_corners`, `bundle`, `cable_casing` / `cable_line`), jacks, arc knobs, switches, crosses, fields and chevrons. The faces call it as `super::theme` |
| `src/logo.rs` | (v0.8.148, DECISIONS 420) The program's logo (`assets/logo`, the owner's package): `Lockup` (the top bar's logo with its lettering: the SVG drawn by resvg at the pixel size it shows at — its height given (v0.8.151: the top bar's, 20 points scaled with the window; 24 in v0.8.150, 20 before), its capitals on the row's middle, its pixels on the screen's — again when the scale changes); `icon` (the 256 px app icon as eframe's `IconData`, every viewport); `win_icons` (Windows, every frame: each of the thread's winit windows — class "Window Class" — gets the .exe's icon resource at its DPI's small and big icon sizes, `LoadImageW` picking the .ico's picture of that size; set only when a window's small icon is not already it) |
| `src/build.rs` | (v0.8.148) The build script (`build = "src/build.rs"`, under src/ so the backups keep it): for a Windows target it writes `1 ICON ".../assets/logo/NTSC_Synth.ico"`, compiles it with MinGW's `windres` and links the object into `ntsc_synth.exe` (Explorer's, shortcuts', Start's icon); other targets: nothing |
| `src/ui_kit.rs` | (v0.8.146, DECISIONS 411–418) The program's panels in the patch bay's look ("Continuation"): `style` (egui's visuals, spacing and text sizes for every panel, menu and tooltip; text at the patch font's x-height); `Slider` (in place of `egui::Slider`, the same builder calls: in a list the name, a track and the value in a field — the field drawn here, the value fitted to it by `fit_number`, every row's field the list's width, kept under the list's id; in a row of widgets track, value, name); `toggle` / `Toggle` (a switch and its words, in place of `checkbox` / `Checkbox`; (v0.8.151) `toggle_k` its switch scaled); `Slider::scale` ((v0.8.151) a row-of-widgets slider's height, field, track and thumb scaled; its field's remembered width kept at scale 1); `Slider::widest` ((v0.8.155) a row-of-widgets slider's field as wide as the given values from the start); `Slider::glide` ((v0.8.165) the value glides after the hand — the track's press and drag, the value field's drag — on the knobs' critically damped spring, `SliderGlide`, kept in egui's memory under the slider's id; a value typed in or changed elsewhere takes at once); `switch_row` (a field with the name and a switch); `named_row` (a name, then any control where the tracks start); `choice_row` (a drop-down in place of radio buttons; in a menu a sub-menu); `group_heading`; `chevron` (every drop-down's mark); `row_width` / `list_width` (a row never takes a scroll area's endless width, and stops short of its scroll bar) |
| `src/settings_ui.rs` | (v0.8.153, DECISIONS 425) The settings lists' look: the inspector (`inspector_head` — the Settings / Help tabs (v0.8.161: *Module* before), the title, Bypass, the sync drop-down, Reset / Duplicate / Delete right-aligned; a wrapped row: in a narrow panel what does not fit goes on to the next line, the buttons on a line of their own —; `action_row` a module's own buttons and what they hold; `rows` with `Extra`: the pins (v0.8.161: and beside each the i button, `info`, when `Extra::help` is given: the key clicked), the modulation depth and colour trio column, the words a fixed knob shows), the receiver (`receiver_head`, `random_row`, `rows`, `rows_cols` for the TV windows and the grid) and the right column's tabs (`tab_row`): each group in a recessed well (`open_well` / `close_well`: the well drawn under its rows once their height is known), its title on a tinted strip (`heading`); rows 24 points tall — `number` (a groove filled in the accent, the value a drag value in a child `Ui` with no frame: plain words, a field under the pointer), `choice` / `dropdown` (a raised field, its list a `Popup::menu`: a click on the field again closes it; the list in Inter), `boolean` (Off \| On in a small well), `pin`; `tabs` (a switch in a well, the chosen tab in the accent), `buttons` (together in a well), `toggle`, `note`. Every colour that follows the accent takes it as an argument: the inspector passes the module's category colour, the receiver `RX_ACCENT` (pale grey) |
| `src/topbar.rs` | (v0.8.150, DECISIONS 422; v0.8.151, DECISIONS 423) The top bar: `scale` (the window's size over the default window's — 1880 × 1040 points, the smaller ratio — 0.6 … 1.6 in steps of 0.05: every size in the file is the default window's times it); `frame` (its panel); `App::top_bar` (the row: logo and presets left; the centre group — `standard_and_speed` — centred unless the groups beside it would cover it; `readouts` and `view_buttons` right, the view buttons always at the end; the groups' widths kept from the frame before; in a narrow window the groups follow one another, cut short before the view buttons); `well` (a recessed group: allocated as one block centred on the row, painted, its group laid in it — egui puts a frame at the top of the room left); `button` (a bar button drawn here: Inter SemiBold and / or an icon, a fill under the pointer, pressed, open or on); `readouts` (on one line: words dim, numbers coloured, each number the width of its widest; (v0.8.154) each digit the widest digit's room); (v0.8.155, DECISIONS 427) while a press that began on the centre group is held, the group keeps the controls it had (`slowed`, kept in egui's memory with the group's rect) — re-centring it as they changed while its slider was dragged moved the track under the pointer; a group whose width changed (the centre group, the readouts) is laid out where its width the frame before put it, then what it painted is moved before drawing to where its width now puts it (`next_shape`, `shift_since`; places on whole pixels); `well` paints the well as wide as its group is now; the beam's place drawn in the width of its longer form, the phosphor fade's time in that of "50.00 ms", the speed's field in that of its widest values; `message` (cut short with "…", the whole under the pointer); `patch_settings_menu` (the Patch settings menu, as before); the words in Inter (`inter`, the module titles' families); the speed group's slider, switch and fields scaled through `ui_kit::Slider::scale`, `ui_kit::toggle_k` and a scoped style; (v0.8.165, DECISIONS 437) `SPEED_LEN` (the speed slider's length: the CRT app's Tube speed rate along its track), the slider gliding by the knobs' *Knob glide*, `speed_text` (its value, the divisor in three figures) |
| `src/catv_face.rs` | The Cable TV plant's face (v0.8.114, DECISIONS 306): `layout` places every setting along the chain (the editor draws the knobs and lines there), `draw` the blocks, the flow, the glyphs, the figures at the tap, the operating window (drag: output level) and the channel spectrum (drag: fine tune), from `ntsc_stages::catv::{figures, figures_at, response, envelope, cso_offset, cso_075}` |
| `src/vcr_face.rs` | The VCR's face (v0.8.116, DECISIONS 316, 318): `layout` places every setting along the signal chain, `draw` the blocks and flow, the RF envelope (drag: tracking) and the recorded spectrum, from `ntsc_stages::vcr::{figures, rf_envelope}`; shares `catv_face`'s `panel` / `arrow`. (v0.8.120, DECISIONS 327) The status strip from the stage's live values (`Stage::readout` → `DeviceM::take_viz` → `Viz::Values`, layout `vcr::live`); `dim` (called by `patch_ui` after the knobs) darkens the settings the state does not use; `choice_text` words the speed fields by the format |
| `src/ld_face.rs` | The LaserDisc's face (v0.8.127, DECISIONS 343a; v0.8.129 controls only, DECISIONS 345): `layout` places the 24 settings along DISC → CONDITION → PICKUP & SERVOS → PLAYER (the sound's two settings with the player's), `draw` the blocks, the status strip (the live values: mode, the disc's code where the pickup reads, the sound heard; layout `laserdisc::live`; (v0.8.130) the RF spectrum gone); `figures_text` the figures (`ld::figures`, the live values) for the inspector's Module tab; `dim` darkens the settings the state does not use; shares `catv_face`'s `panel` / `arrow` |
| `src/sat_face.rs` | The satellite FM link's face (v0.8.130, DECISIONS 346): `layout` places the 31 settings along UPLINK → SATELLITE → DOWNLINK → DISH & LNB → RECEIVER (two lines and two rows of knobs a block; controls only), `draw` the blocks and the flow, `dim` darkens the settings with nothing to act on, `figures_text` the figures (`satellite::figures`, the live C/N estimate and mute: `satellite::live`) for the inspector's Module tab; shares `catv_face`'s `panel` / `arrow` |
| `crates/ntsc_stages/src/satellite.rs` | Satellite FM link: uplink (CCIR 405, dispersal, FM sound subcarriers), transponder (IMUX/OMUX, TWTA, interferer), downlink (C/N in 27 MHz, rain, scintillation, terrestrial and impulse interference), dish & LNB (band, sway, phase noise, offset / drift), TVRO receiver (IF, discriminator, polarity, clamp, sound, mute) in complex baseband at R = U·fs, overlap-save FFTs; `figures` / `live` for the face's Module tab |
| `src/tbc_face.rs` | The time-base corrector's face (v0.8.131, DECISIONS 347): `layout` places the 30 settings in one grid — thirteen choice / switch lines in pairs, three rows of knobs, no blocks (controls only) —, `short_label` / `value_text` / `choice_text` its captions (Auto's input names the jack it took, from the live values), `dim` darkens the settings with nothing to act on (a cable on *RF dropout in* / from *Advanced sync out* counts), `figures_text` the figures for the inspector's Module tab (the reference measured, the store's delay, slips, patched lines, the colour path, the converter: `tbc::adc_figures`, `tbc::live`) |
| `crates/ntsc_stages/src/tbc.rs` | Time-base corrector and frame synchroniser (v0.8.131 remaster, DECISIONS 347): the sync slicer and line tracker (write jobs per input line), the write side (resample to the store's grid, clamp, burst, dropout detection, the converter `Adc`: anti-alias filter, 4·fsc / 3·fsc / 13.5 MHz clocks, 8 / 10-bit codes), the 5-frame store (luma and a chroma plane for Y/C inputs) and its line records, the reference measured on the Ref input (`measure_ref`), the synchroniser's pick (`choose`) and the holds (freeze / strobe / film), the read side in three passes (decode into `cache`, the adaptive comb into `cache2`, the Y/C delays, noise reduction, proc amp, the output's subcarrier and converters), the post-delay (`post_delay`), the advanced sync; `live` values for the face; `examples/tbc_bench.rs` times it (hash of the output) |
| `src/mixer_face.rs` | The vision mixer's face (v0.8.133, DECISIONS 349): `layout` places the 41 settings in one grid — eleven choice / switch lines in pairs, five rows of six knobs, no blocks (controls only) —, `short_label` / `value_text` (the T-bar's words from the live T) / `choice_text` its captions, `dim` darkens the settings with nothing to act on (a cable on B's jack counts), `figures_text` the Module tab's figures (`switcher::live`) |
| `src/rflink_face.rs` | The RF link's face (v0.8.136, DECISIONS 356): `layout` places the 69 settings — eighteen lines in threes, six rows of nine knobs along the signal —, `short_label` / `value_text` ("off", "never") / `choice_text` (Auto's sound system and mains named, a system the standard cannot carry) its captions, `dim` darkens what has nothing to act on, `figures_text` the Module tab (`rf::tx_figures`, `rf::front_end_cnr`, the live values `rf::live`) |
| `src/coax_face.rs` | The coax cable's face (v0.8.135, DECISIONS 351): `layout` places the 7 settings — the cable, Source · Load, Mains on lines, three knobs (length, the equaliser's metres, the ground loop's mA) —, `short_label` / `value_text` (the knobs' "off") / `choice_text` its captions (the types' `cable::COAX_SHORT`; the mains' auto from the live values), `dim` darkens the mains without a ground loop, `figures_text` the Module tab's figures (`cable::coax_live`, the ends' level from `cable::coax_ends`) |
| `crates/ntsc_stages/src/switcher.rs` | Vision mixer / keyer (v0.8.133 remaster, DECISIONS 349): the transitions' state (`advance_state`: the lever, the take, the direction; `Xs::flipped` the bus flip), B's re-timing (the 3-frame ring; fixed delays one interpolation phase, free-running per sample), the inputs' bursts and colour framing (`analyse_bursts`, `framing`), the chroma pass and frame filter, the wipe generator (`Wg`: per-frame tables, a loop per pattern; (v0.8.163) `WipeFig`: the same generator, wipe and key mask asked place by place, for the help's figures — the stage does not use it), the key mask (`Mask`), the line renderer (`Rc`: the reference, the blend, `mix_into`, `wipe`, the data lines), the switching points (RP 168, hot cut), the live values (`live`, `aim`) |
| `crates/ntsc_stages/src/rf.rs` | RF link (v0.8.136 remaster, DECISIONS 356): transmitter (clamp, clipper, levels, PA, VSB with group-delay pre-correction, ICPM, sound carriers), channel, tuner (phase-continuous: fine tune, drift, AFT), IF (SAW roll-off, coils, group delay), detectors (envelope; `pll_run`: the PLL and the QSS mixer's narrow loop; the quasi-sync tank, `tank_chunk`), noise inverter, AGC, video amplifier; sound (`sound_rx`, `mc_post`); `front_end_cnr`, `tx_figures`, `live` for the face's Module tab. `rf/chan.rs`: fractional delays (`frac_taps`), the aircraft (`Flyover`), impulse clusters (`Impulses`), fading, `PhaseAcc`; `rf/stereo.rs`: BTSC (pilot band-pass, the coherent-cancelling noise detector), A2 ident, EIAJ, dbx-TV; `rf/nicam.rs`: EN 300 163; `rf/tests_rx.rs`: the receiver's and the link's tests ((v0.8.164) `link_curves`: the VSB and IF curves for the help's figure, not used by the stage) |
| `crates/ntsc_stages/src/catv.rs` | Cable TV plant: headend (VSB AM, scramblers), amplifier cascade (noise, CTB / CSO / XMOD clusters, hum), cable (tilt, echoes, ingress), set-top (LO, IF, PLL detector with a frequency aid, AGC, descrambler); one complex FIR by FFT overlap-save with the IF-shaped noise added in its hops; the plant's figures as functions the face shares (DECISIONS 305–307) |
| `crates/ntsc_stages/src/catv_sound.rs` | (v0.8.115, `catv::sound`) The cable channel's sound: BTSC / mono FM / SECAM-L AM on the aural carrier at fs/32, the plant's tilt, echoes, hum and noise on it, the set-top's intercarrier or quasi-split beat against the vision carrier `catv.rs` hands it (the IF's unit phasor averaged per 32 samples), discriminator, the RF link's BTSC decoder (`rf::stereo`, now `pub(crate)`), de-emphasis, 48 kHz (DECISIONS 308) |
| `src/pipeline.rs` | `Controls` (patch + receiver/display settings), `Sim` (engine + receiver per frame), threads |
| `src/present.rs` | Field presentation (whole fields / beam scan), slow-motion beam, bob; (v0.8.126) the fields due after a stall shown one a refresh (`debt`), counted when lost (`count`) |
| `src/lost.rs` | (v0.8.126, DECISIONS 342) Lost and repeated pictures by `Place` (atomic counters), `frame_log.txt` in the `logs` folder beside the program (episodes: the first event at once, the rest in one line) |
| `src/record.rs` | MP4 recording (NVENC / x264 + AAC) |
| `src/audio.rs` | Programme audio in (ffmpeg) / out (cpal) |
| `src/preset.rs` | JSON presets v2 (the patch); v1 chain presets converted |
| `crates/ntsc_base/src/dsp.rs` | Shared DSP kit (FIR/IIR/complex FIR, min-phase design, oscillators…) |
| `src/bin/simtest.rs` | Headless test/benchmark harness (`--list`, `--enable`, `--set`, `--live`) |

## Patch bay internals
* **Signals** are `f32` streams, one value per composite sample, frame
  aligned (sample k of the frame = line k / spl, x = k % spl). Synth range
  0…1 V; composite in volts. `Raster` maps (line, x) <-> picture (u, v).
* **Module trait** (`patch/mod.rs`): `process(&mut Io)` gets whole blocks
  (`io.ins`, `io.outs`, `io.pv(params, i)` = parameter value per sample with
  the modulation jack applied, `io.used` = which outputs are patched,
  programme audio). Optional `tick()` = one sample (needed for 1-sample
  loops); `latency()`; `set_data()` (e.g. Source file path).
* **Kernel / Simple** (`modules/mod.rs`): write one `sample()` function; the
  driver runs blocks and ticks. A kernel that carries no state across lines
  for the current settings returns `line_parallel() = true` and is split
  across threads (bit-identical output). (v0.8.123) A kernel whose `sample`
  keeps nothing from one sample to the next returns `pure() = true`:
  `Module::tick_fork` then hands out copies of it (`TickFork`) for the
  1-sample loops' parallel pieces (below). The `pxk!` kernels (lumafx,
  mograph) are pure; `pxk!(…, cached)` keeps `prep`'s result in a
  `Prepped<Q>` field while the knobs (bits) stay the same.
* **Engine** per frame: wiring (cables -> per-node sources), Tarjan SCCs ->
  groups. Groups run as a dependency graph on rayon (`run_group`): a group
  starts as soon as the groups it reads from have finished, no level
  barriers. (v0.8.124, DECISIONS 337) The groups with no predecessors are
  listed before any starts (a group started first can finish and start its
  successors while a starting loop still runs — that started them twice);
  `FrameRun::started` panics on a second start of a group in a frame. A cyclic group runs sequentially inside its task: per sample
  (all members `can_tick`) or per frame (a frame-only device or a physical
  cable inside); its back edges read the previous step's value. Tasks share
  the instances through raw tables (`Cx`): a task owns its group's
  instances and only reads finished groups' outputs.
* **Modulation**: only modules with `Desc::modulatable` (Kernel / Simple
  modules, spatial) read their jacks; whole-frame modules (Source, Encoder,
  Decoder, TV, devices) have none — the UI draws no jack and the engine
  ignores old cables to them. `PMod` per parameter (signal + depth). Linear params:
  value + depth·(max−min)·signal; log params: value·exp(depth·ln(max/min)·signal);
  clamped to the range.
* **Sync protection** per node (`Node::sync`): 0 affect all, 1 keep samples
  of the main input < −0.1 V (±2 samples), 2 also keep the raster blanking
  interval. Only with the main input patched, never on converters; the
  1-sample tick path does the same (looking ahead only when the main
  source is outside the loop).
* **Devices** (`wrap.rs`): a `Stage` runs on a `Block` built from its
  composite input; its latency is padded to whole lines. `frame_only`
  modules force frame steps inside loops — (v0.8.135) not the coax: its
  `Stage::tick_begin` / `tick` / `tick_end` run it sample by sample in a
  1-sample loop (`DeviceM::can_tick`; a run of 1-sample blocks too).
* **Physical cables** (`Cable::phys`): the `coax` stage (its travel time in
  it: the cable type's velocity, to a fraction of a sample), run before the
  consuming node (in the consumer's standard, also for a cable from another
  standard; not on a converter's native input). (v0.8.135) Inside a loop
  in 1-sample steps it is ticked before the node it feeds (`CabTick`,
  `tick_cables`; such a loop runs in sequence), a feedback path's taking the
  loop's sample off its travel (`Coax::set_link`); the physical cables on one
  output share it as through a T-piece (`CableRt::split`).
* **Feedback hygiene**: a non-finite sample on a back edge re-enters as 0;
  a NaN modulator leaves the knob's value (`PV::at`); devices see
  non-finite input samples as 0 (`wrap.rs`).
* **Cross-standard programme audio**: one FIFO per (source, reader)
  (`Engine::audio_fifo`; the speakers are reader `u32::MAX`).
* **Standards (domains)**: every instance runs in a `System` (`Engine::dom_of`,
  assigned in `schedule()`): converters (`Desc::native_in`, param 0 = target)
  fix theirs; others follow their main / first signal input, or (no signal
  inputs) their consumers when those agree, else the starting standard.
  Each standard has a `Domain` (standard, raster, frame clock). `run()` runs
  the TV's standard exactly one frame and the others until their clocks
  pass the TV's frame end + 0.05 s per standard change on the way to the TV
  (`run_domain_frame`; standards that don't lead to the TV get no lead;
  order: most lead first, then producers before consumers). Same-standard cables are graph edges; cross-standard ones are not
  (`Src::cross` 1: resampled from `hist` into `xbuf` at the frame's sample
  times; 2: a converter's native input, `Io::native` + `Io::t0`). History
  is kept ~0.3 s per output read across standards. `node_sys` goes to the
  UI (badges); `tv_system` decides the receiver's standard (`Sim::tv_std`).
* **Capture card** (`pipeline::Capture`): decoded fields at the TV's field
  rate → pictures at the capture rate (drop / repeat or blend) for the
  display queue and the recorder; the display presents them with
  `FieldImg::field_rate` = that rate.
* **Visualisers** (`modules/viz.rs`, `Desc::viz`): pass-through modules
  that also produce a `Viz` (scope lines / waterfall rows) through
  `Module::take_viz()`. The engine collects them after each domain frame
  (`Engine::viz`, merged with `merge_viz`: waterfall rows accumulate), the
  job carries them to the UI thread (`Output::viz`), and `PatchUi::feed_viz`
  keeps the display state. The waterfall's rows are FFTs computed in
  parallel on the sim threads (u8 levels); the UI keeps a 512-row ring
  texture, uploads only new rows (`set_partial`) and scrolls by moving the
  texture coordinates of one quad, consuming rows at their own rate so it
  scrolls smoothly at the display rate. The scope's trace (`draw_viz`,
  v0.8.137) is one polyline: every sample while there are at most two per
  physical pixel, else per pixel column its lowest and highest sample in
  time order.
* **Modulation rate** (`Patch::mod_rate`, `MOD_RATES`, `mod_hold`): the
  engine passes samples-per-update (`Io::hold`, `Cx::hold`) to every call;
  `PV::at(i)` reads the modulating signal at `PV::held(i)` (the start of
  i's hold group: groups start at each line start and every `hold`
  samples), so every module follows the rate without changes. `Simple`
  kernels with modulation run hold group by hold group through their block
  fast path (`run_groups`; bit-identical to per sample for the held
  values); 1-sample loops (`run_loop_1`) update tick parameters at group
  starts. A constant 0 V modulation gives the unmodulated output at every
  rate (tested with the EQ and the oscillator).
* **Graphical EQ** (`modules/eq.rs`): `design()` turns a band into biquad
  sections (RBJ cookbook, f64); the patch bay draws the curve from the same
  function. `process()` runs the unmodulated bands' biquads (TDF II) as one
  cascade over the whole block. Modulated bands leave that cascade and run
  after it as state-variable filters (`Svf`, `design_svf`, `svf_run`: TPT
  form, same response as the biquad — tested — but stable under per-sample
  coefficient changes, which a biquad is not: an oscillator at MHz rates on
  a bell's frequency made the biquad diverge to infinity). They work in
  chunks of 1024 samples: every hold group's coefficients are designed in
  parallel into a compact table (per-band `DCache`: only what changed is
  recomputed; `sincos` = fast sin/cos on 0…π), then the filters run group
  by group (a band whose section count changes — on/off, type, slope —
  restarts at rest). Then a per-line gate (lines / part of line, switching
  edge) mixes it in; a non-finite output sample is replaced by the input.
  The cascade: per section count a
  fixed-size version (states in registers), and from 5 to 16 sections an
  AVX-512 wavefront (`wave512`: section k on sample m − k, all sections in
  one vector step), bit-identical to the plain loop (separate multiply and
  add in the same order; tested). The face (`PatchUi::eq_face`) takes the
  mouse wheel before the canvas zooms / pans when it is over a graph.
* **Raster line numbering** (`raster.rs`): `field_first` (where a field
  begins — in 525 the second field runs over the frame boundary, so it
  starts near line 266, not at line 1), `line_in_field` (index from that
  start), `field_line_no` (per-field numbering as broadcast engineers use
  it: 283 ↔ 21, 336 ↔ 23) and `y_of_line` (screen position). Modules use
  these, never `line − field_first` (it underflows for 525's lines 1–3).
* **Reverb** (v0.8.160, DECISIONS 432): `modules/reverb.rs` (tests in `reverb/tests.rs`). A
  `Verb` = pre-delay and bandwidth (one-pole) → an `Engine` (`Fdn`: early reflections from
  `early_taps` + 16 lines, `fwht16` feedback, `Shelf` per line; `Plate`: Dattorro; `SpringTank`:
  two `Way`s per spring, stretched all-passes `SPRING_M` × z⁻ᴷ; `Conv`: direct head `B1` taps,
  stage 1 `B1`-blocks to `T1`, stage 2 `B2`-blocks, complex IR = left + i·right) → low cut,
  width; knobs once per `BLK` samples; a change of type, size or impulse response fades the old
  engine out over 50 ms. Wires in real time go down to 48 kHz (mean over each audio sample's
  span: `fx::jx`), run, come back up (linear, one audio sample late); databend runs at the
  Audio rate on the wire's own samples. Impulse responses (`room_ir`, `load_ir_file` /
  `read_wav` / `resample`) are built on their own thread into a cache keyed by name and rate
  (`ir_get`; silent until ready; `ir_error` for the inspector). `migrate_old` (called by
  `preset::patch_from_json_warn`) turns a pre-v0.8.160 reverb into the same plate in real time.
* **Audio effects** (v0.8.140, `Category::New`; DECISIONS 374–377): `modules/fx.rs` — Flanger,
  Chorus, Phaser, Echo ((v0.8.160) the reverb moved to `reverb.rs`; `fx_desc`, `wires`, `jx`,
  `TIMEBASES` shared with it). Frame-only modules (they alter the programme
  audio) with In 1–3 / Out 1–3 sharing port keys (`ch1`…`ch3`: bypass and sync protection pair
  them). Per frame: the wires' rate (`frame_setup`: the "As audio at" knob in databend mode, the
  standard's fs in real time), the per-sample control shared by every wire computed once
  (`fl_delays`, `ch_delays`, `ph_coefs`, `echo_ctl`: delays in samples, all-pass coefficients,
  the tape transport's wow), then each patched wire with its own state in parallel
  (`run_wires`), then the sound's two sides (`run_sound`, 48 kHz, its own LFO phase and
  states). Delay lines are `Ring`s sized for the knob's longest delay at the wires' rate (real
  time at 17.7 MHz: up to ~120 MB a wire for the plate at Size 2); a change of time base or
  standard rebuilds them. Knob values are read per sample (`PV::at`), once when they do not
  move; the sound reads each knob at its sample's place in the frame (`jx`).
  (v0.8.141, DECISIONS 391) The control signals: the LFO phases (and the tape transport's
  drift) in order (`lfo_phases`), their libm values in parallel chunks (`par_fill`). The plate
  runs in blocks (`Plate::block`, `block_max`): every stage over a block no longer than its
  shortest loop delay — all-passes, delays and output taps as runs of their rings (`run_of`,
  `push_all`), the recursions as scans — the per-sample `tick` kept for the sound and for
  modulated knobs; the echo likewise (blocks no longer than the shortest echo). Tests hold both
  to their per-sample versions bit for bit.
* **Audio codec** (v0.8.140, `Category::New`; DECISIONS 378–384): `modules/codec/` — `mod.rs`
  (the module, the `Engine` trait, the alignment `Stream`, G.711, IMA ADPCM, NICAM with J.17,
  the `Rerate` resampler wrapper), `pqmf.rs` (the MPEG-1 polyphase filterbank, from the
  standard's window), `psy.rs` (psychoacoustic model 2), `mp2.rs`, `mp3.rs` + `mp3tab.rs`,
  `aac.rs` + `aactab.rs`, `mdct.rs` (FFT-based MDCT), `mpegtab.rs`. An `Engine` takes the
  call's samples (16-bit units) and appends the decoded samples aligned with the input (its own
  delay dropped at the start); `lag` bounds how far the decoded stream trails the input after
  any call (v0.8.142: exact bounds — MP3 349 + 576 × granules a frame + 1057, AAC 531 + 2048;
  a test holds every engine to its bound under random call sizes); `Stream` gives out each
  call's samples `delay` late (frame-aligned: whole frames; the engine's `lag`: codec delay).
  (v0.8.142, DECISIONS 392–397) `process` builds the engines, then the frames late: the wire's
  (one; a slow coder in real time more) and the sound's (at least the wire's, more when the
  coder's delay on 48 kHz sound needs it); the sound not coded goes through a sample FIFO
  (`Delay`) of the same whole frames. `Key` holds the coder's own rate when it is not the
  stream's (`coder_rate`: NICAM's 32 kHz; MP3 at `mp3::lame_out_rate`, LAME's default for the
  knob's bitrate); `engine_at` wraps such a coder in `Rerate`. `Resampler`: polyphase
  windowed sinc 64 samples of the lower rate long, the outputs in parallel (`dot`, eight lanes);
  `Rerate` puts the way back's outputs `phi` along the shared up-sampled grid so that the two
  filters' delay is whole samples (exact alignment). `RtPath` (Time base "Real time"): wire →
  means over each 192 kHz sample's span → FIR to 48 kHz → `Stream` (the coder at its rate) →
  FIR to 192 kHz → linear at the wire's samples, the output read `dw` wire samples late
  (P = (i − dw − (r − 1) / 2) / r + the path's delay in 192 kHz samples). `mp3.rs` codes
  MPEG-2 / 2.5 Layer III too (rate index 3–8 in `mp3tab::SFB_L`/`SFB_S`: one granule a frame —
  `Fr::gr` a Vec, `model_frame`/`code_frame` over the frame's granules — side information
  9 / 17 bytes, frames of 72 slots × bitrate / rate, `part2` by the four scalefactor partitions,
  a short granule's region 0 = 3 × its band 3, each frame's bitrate snapped to its version's
  list). The perceptual coders split the call's codec
  frames into contiguous groups run on rayon: (1) analysis — each group's filterbank / MDCT and
  model warmed on the two frames before it (their state is a function of the input: exact);
  the block types (MP3) / window sequences (AAC) are fixed first in order (a tiny state machine
  on the attack flags); (2) rate control — (v0.8.141, DECISIONS 387) the bit reservoir runs in
  chunks of 32 frames (`mp3::CHUNK`, by the stream's frame index): a model of the reservoir in
  which every granule spends its whole allowance is run in order (targets only, no coding:
  `model_frame`); each chunk starts from the model's level and every frame keeps its level
  after it at or above the model's (`code_frame`'s floor), so the groups (`chunk_groups`: whole
  chunks) code in parallel and a stream split anywhere gives the same frames; (3) decoding —
  each group's IMDCT overlap and synthesis filterbank warmed on the two granules / one frame
  before. The output is the same bit for bit whatever the calls and the thread count.
  Inside the rate control (DECISIONS 388–389): the gain searched as LAME's outer loop, the
  quantiser one pass with exponent tables, LAME's packed Huffman lengths with an early stop,
  each band's noise kept by its step exponent; short granules held in coding order. The
  analysis keeps tables made once (`ath_l`/`ath_s`, `psy::BandMap`, the low-pass `tapers`),
  `Psy::spectrum` for blocks whose thresholds are not needed, and a minimal group warm-up
  (`warm`). `codec::tests::codec_ref` (ignored) writes reference outputs for such work.
* **The v0.8.139 modules** (DECISIONS 362–371; placed by the owner in v0.8.140, DECISIONS 373):
  `modules/newproc.rs` (Slew limiter, Differentiator / integrator, Divider / logic: Processors;
  Sequential switch: Mixers), `modules/newfreq.rs` (Frequency shifter: Processors; Phase-locked
  loop: Generators), `modules/newchroma.rs` (Chroma demodulator: I/O), `modules/ccd.rs` (CCD /
  BBD delay line: Time). Each kernel's `block` is its `sample`'s
  arithmetic (tests compare them bit for bit). Notes:
  * Divider / logic and Sequential switch run their state machines only on the samples where a
    Schmitt input crosses its band (`moves`), filling or copying the outputs between.
  * Frequency shifter: the block path is pipelined — at step m section k takes sample m − k
    (from the last section down, each reads the output its neighbour stored the step before), so
    a step's sections are independent; blocks under 32 samples run sample by sample; tiny states
    are zeroed every 4096 samples at each section's own sample (the serial path's schedule).
  * PLL: the input's crossing and the divided VCO's edge are found inside each sample interval;
    the detector's output is time-weighted; outputs are interval averages (`low_half`,
    `saw_int`).
  * Chroma demodulator: `prep` (filters, hue) once per block, `step` per sample; the burst
    gate from `syncsep::{TipClamp, SyncSep}` or the Gate input; the luma delay from a 12.5T
    pulse through copies of the filters (`filters`, `peak`).
  * CCD: its own f64 biquad (`Bq`); the filters designed in `begin` from the clock knob's
    value (not the modulated clock).
* **Kernel hooks** (v0.8.139): `Kernel::tick_modded` (via `Module::tick_modded`, called by
  `run_loop_1` after `tick_begin`, before `run_spec` asks for `tick_fork`): the modulated knobs
  of a 1-sample loop's module — Math is stateful when its hysteresis knob or its modulation can
  be above 0. `Kernel::set_salt` (via `Module::set_salt`): a kernel's noise seed per instance
  (the CCD).
* **Sync protection** (v0.8.139, `engine::protect` and the 1-sample loop's): each output keeps
  the sync of the input with its own port key (`bypass_in`), else the main input's — as bypass.
* **Colour generator** (`modules/colorgen.rs`, v0.8.138): the Encoder's
  chroma arithmetic per sample — the line's subcarrier phase from the stream
  sample count of its first sample (`Standard::sc_phase`), the in-line phase
  from `carrier_tables`, NTSC I / Q rotated onto U / V, PAL's `pal_vswitch`,
  the burst and picture envelopes (`rc_step` with the standard's rise
  times); SECAM's FM per line (`secam_step`: pre-emphasis, phase, the
  0 / 0 / 180° sequence, anti-bell, envelope). The colour and the phase's
  sin / cos are cached from the knobs; the line state is made from the
  sample's stream index (`at`), so each sample stands alone (NTSC / PAL:
  `pure`, line-parallel). SECAM's carrier runs along the line: the sample
  path steps it (catching up from the carrier's start when a block starts
  mid-line); with the knobs held (the block path) each kind of line (Db /
  Dr, start phase, gate) is made once and reused (`secam_held`; the same
  values: `secam_held_lines_are_the_stepped_ones`). Test against the
  Encoder: `colour_generator_is_the_encoders_colour` (≤ 0.1 mV).
* **Module browser tabs** (`PatchUi::browser`, `src/patch_browser.rs` since v0.8.152; v0.8.138): Digital /
  Analog by `modules::domains` (outputs: `rgb_io`'s "out" is digital,
  everything else analog; both when both); the sections per tab from
  `Category::ALL`, empty ones hidden.
* **Sync separator** (`modules/syncsep.rs`): H sync (leading edges ≥ ¾ line
  apart), V sync (pulse-width discriminator: a pulse > 2 × H-sync width),
  field (half-line position of V sync), burst gate — integer counting per
  sample. The Sync splitter's input (v0.8.137, `TipClamp`) is an LM1881's:
  an optional one-pole 500 kHz filter (620 Ω, 510 pF), then a sync-tip clamp
  — the coupling capacitor (0.1 µF) charged up to 0.8 mA below the clamp
  level and discharged by 11 µA, kept as its voltage at the last charge and
  the samples since (`c0 − leak · since`: no sample waits on the one before)
  — and a comparator 70 mV above the tips (or a fixed level). One sequential
  pass makes each sample's gates (bytes: bit 0 the split's, from the
  unfiltered input clamped; bit 1 the separator's, from the filtered one),
  then the split runs in parallel chunks while the separator runs along the
  gates (`rayon::join`; the separator skipped when none of its outputs is
  patched: `Kernel::outputs_used`; line-parallel only with a fixed level and
  no separator). The filter settles 10⁻¹⁸ V above its input (subnormal
  floats otherwise). The Sync generator precomputes the separator over its
  composite sync (`csync_table`: the Encoder's pulse templates at video
  level, per frame) sliced at half depth (`raster_table`): H at 0H. Its H /
  V sync are 0 / 1 or × the standard's sync level ("Sync pulses").
* **Picture devices** (`wrap.rs` `PictureM`): the raster is sampled into
  two field images (`Raster::to_fields`, rows in parallel; both images get
  the whole frame, since a device processes its field's rows but may read
  between them), processed per field, and written straight into the module
  outputs (`Raster::rasterize_into`, per-sample taps computed once).
* **Stepped knobs** (v0.8.143, DECISIONS 399): `modules::knob_steps(kind, params, key)` gives
  the values a knob stops at by the module's other settings (the audio codec's Bitrate: its
  codec's bitrates, `codec::kbps_steps`); the face's knob snaps as it turns (`snap_to`, log
  distance), the inspector and `Patch::sanitize` put the value on its step (`snap_params`);
  `modules::knob_text` gives the words a knob shows where a setting fixes it (the codec's fixed
  rates). A jack's modulation is snapped by the module itself.
* **Cable routing** (`patch_ui.rs`, `route_cable`): signal cables are routed
  on an orthogonal visibility grid (module edges + clearance, jack stubs)
  with A* (length + bend penalty, no U-turns, enters the input from the
  left); only modules within 260 px of the ends are obstacles. A route is
  cached per cable, keyed by its ends and the nearby module rectangles. If
  the plain Max-style route is already clear it is kept; if no route
  exists it is the fallback (over modules). (v0.8.144) One clearance (12) for
  every cable, so cables through one gap share its corridor.
* **Cable drawing** (v0.8.144, `contents`): two passes. First every visible cable's corners
  (routed, or `plain_route`); then `theme::bundle` lays the middle runs that share a line
  (within two lanes, 12 units, of each other) and overlap side by side, `PITCH` (6) apart round
  their mean, lanes ordered by where each line enters so that they do not cross; corners move
  with their runs, a jack's stub keeps its direction. Then `theme::metro_corners` (45°
  chamfers, eased joints), the SDR's audio tail, the colour (`src_color`: an R, G, B or Y, Pb,
  Pr output its channel's via `trio_color`, any other a hashed one of five), and the drawing:
  sorted by source jack, each jack's cables' casings, then their lines (no slivers where they
  part); the labels on a backing; then the jacks (`jack_vis`, `pjack_vis`: painted over the
  cables' ends, except where a later module covers them).
* **Sharp text on the canvas** (v0.8.145, `theme::sharpen_text`, called by `canvas` round
  `contents` inside the `Scene`): egui lays text out at the screen's pixel density and the
  scene's transform then scales the tessellated glyphs, so zoomed-in text was a stretched
  bitmap. After `contents`, every `Shape::Text` added to the scene's layer since the frame's
  first shape (`graphics_mut`, taken out of the layer and put back: laying out locks the context
  as the layer does) is laid out again from its `LayoutJob` with every size × k — k the zoom in
  steps of 2^(1/8), 0.25…16 — and scaled back by 1 / k (`TextShape::transform` about its own
  position). The glyphs are then rasterized at the size they show at; the font atlas holds one
  set per step and egui empties it when it is 80 % full. Cost measured on the Linux test build:
  0.25–0.4 ms a frame for 832 shapes.
* **Knob words** (v0.8.145, `knob_value_text`): a face's own words, the words a module's
  settings fix, an integer, a stepped knob's step as a whole number, else `fmt_val_fit` (≤ 10
  characters: `fmt_val_p`, then a decimal fewer, then the number without its unit;
  `scale_unit` gives kHz / MHz, ms / µs / ns, mV, kHz/V, MHz/V). Test `knob_values_fit_their_cells`
  checks every face knob of every module at its ends, default, seven points between (stepped:
  every step) against the cell in the font in use.
* **Choice drop-downs** (v0.8.145, `open_choice`): every field that opens the list goes
  through it; clicking the open list's own field closes it.
* **The program's panels** (v0.8.146, `ui_kit`): `ui_kit::style` runs in `App::new` after the
  fonts (and again when the font changes), so every egui widget, menu and tooltip takes the
  look; the settings lists (`param_rows` in main.rs — the Display tab —, the Audio tab, the Patch
  settings menu, the CRTX tab) use `ui_kit`'s rows; (v0.8.153) the inspector's, the Receiver
  tab's and the TV windows' use `settings_ui`'s. Layout rules that
  keep the panels still: a row takes `row_width` (what is left of the visible line, less a
  scroll area's bar), never `available_width` alone (a scroll area's content can be wider than
  its panel: the right column grew to the whole window); a value field never widens its row (the
  drag value sits in a child `Ui` clipped to the field; a list's fields widen together, by the
  widest value seen, kept in egui's memory under the list's `scope_id`); a narrow row narrows its
  name column first (`list_name_w`: the track keeps 40 points); controls are placed in
  child `Ui`s (`new_child`) so they do not move the parent's cursor (`Ui::put` moved it back
  to the value field's bottom: the next row overlapped a two-line row). Menus: egui 0.37 closes a
  menu on any click inside unless told otherwise (`MenuConfig::close_behavior`, set to
  `CloseOnClickOutside` on Patch settings) and keeps one popup open at a time (a `ComboBox`
  opened in a menu replaced it): `choice_row` gives a sub-menu there (`SubMenuButton`, which
  egui nests). A `Ui` stack marked `UiKind::Menu` makes `menu_button` a sub-menu: the *Add
  module* menu is an `Area` so marked.
* Adding a module: write a `Kernel` (or implement `Module`), add it to
  `modules::list()` and `modules::make()`. Browser, inspector, presets and
  modulation work automatically.

## Conventions
* Units: volts (75 Ω), seconds, Hz. Blanking = 0 V.
* Blocks are frame aligned: line L (1-based) starts at `(L-1)*spl`; 0H at `+lead`.
* **Line alignment:** a module's output must keep H sync at `lead` + k·spl.
  Report constant filter / look-ahead delay via `Stage::latency()` (samples);
  `Sim::run_chain` pads it up to whole lines on every output wire. Modules
  that gate on line positions rely on this (CATV/RF keyed AGC, clamps, TBC).
* Signals are continuous streams: keep history across blocks.
* Performance: SoA f32, vectorisable loops, rayon, no per-sample trig /
  allocation in hot loops; the CPU budget meter (status panel) must stay < 100 %.
* Build for Windows from Linux: see README "Build".

## Several TVs (v0.8.36)
* **Which TV is main**: `Patch::tv_ids` — TV nodes by node id (oldest
  first), not the node list's order (that is the canvas stacking order; a
  click brings a node to the front). The engine sorts its TVs the same way.
* **Engine** (`run_domain_frame`): every TV keeps its inputs alive for the
  frame. The main TV's inputs become `Engine::tv` as before; each other TV
  in the domain that ran gets a `TvIn` pushed to `Engine::tv_extra` (per TV:
  node id, standard, frames since the pipeline last took them, ≤ 4):
  `Main` when wired exactly as the main TV (same (instance, port) into each
  input, no physical cable / standard change of its own), `Same(id)` when
  wired as an earlier TV this frame, else `Own(Block)` (video wires only).
  So a monitor wall on one feed copies nothing.
* **Pipeline**: `Job::screens` (`ScreenJob`: frames + the TV node's
  params + hidden flag) and `screen_ids` (TVs to keep). The receiver thread
  keeps a `ScreenRx` per TV (`Decoder`, `Pacer`, weave state) and publishes
  `Shared::screens` (`Screen`: a `DisplayQueue` of capacity 8 that drops
  the oldest instead of blocking — only the main screen paces the
  simulation — and the last `DecoderStatus`). Per step: `sig_of` resolves
  every frame to its storage; a TV whose frames and settings equal the main
  TV's (or an earlier TV's that decodes itself) is a follower and copies
  those fields; the others decode in one `rayon::scope` alongside the main
  decoder; then weave + pacing + queueing run in parallel (followers first,
  while the leaders still hold their fields). A closed window
  (`Controls::tv_hidden`) decodes nothing. `Stats::screen_ms`: decode time
  per TV window (0 for followers).
* **Grid** (`App::tv_grid`, `grid_window`): one immediate viewport with
  every TV's `Crt` (the main one's too, so the main window and the
  detached video window draw none meanwhile; each `Crt` is painted in one
  viewport only — its GPU state is per instance). `grid_tiles` picks the
  column count giving the largest picture of aspect `ASPECT` in the
  central rect minus the caption strips, every frame (so resizing just
  works; the CRT pass sizes its mask / targets from the paint rect).
  `grid_sel` = TV whose settings show (0 = main: `Controls::dec`).
  In the grid no TV counts as hidden.
* **UI**: `crt::Crt` instances share the renderer: `CrtGpus` (in the
  callback resources) maps `Crt::id` → `CrtGpu`; `Drop` removes it.
  `Presenter::tick` takes a `DisplayQueue` (main or a window's).
* Measured (2-core container, test pattern, `simtest --live`): 1 TV load
  74 %; 8 TVs on one feed 91 % (all fields delivered); 2 TVs with
  different settings 139 %, 4 → 231 % (over the 2 cores: fields dropped).

## Receiver / converter performance notes (v0.8.0)
Code-only; every test case gives a bit-identical TV signal and decoded
picture (`check.sh`, `check2.sh`: all standards, comb, peaking, PAL-D,
analog sync, S-Video / component / RGB inputs, converter patches).
* `dsp::fir`: outputs accumulated in registers in blocks of 32 across all
  taps, each output still summed in tap order from 0.0 (= `fir_ref`, unit
  test). 2-3× faster; helps every FIR user (encoder, decoder, VCR…).
* Decoder line demodulation runs with denormals flushed to zero
  (`dsp::flush_denormals`, per thread, restored after): dark lines made the
  chroma low-pass tails subnormal (~100 cycles per op). The values involved
  are < 1e-38, far below one 8-bit step: the picture is unchanged.
* `dsp::lerp_many`: `lerp_at` over an array of positions; decoder pixel
  resampling and encoder plane loading use it. (v0.8.29: a plain loop again;
  the gather version measured 1.6× slower than scalar on the dev
  container's Intel Xeon.)
* Decoder RGB rows: per colour path branch-free loops, pixels packed as u32,
  written straight into the frame in parallel; the APL sum keeps its order.
* Slice / sync separator loop: state in locals, direct buffer indexing.
  Its remaining cost is the vertical integrator's serial dependency chain.
* Converter: equal-width rows skip the horizontal interpolation (weight 0:
  same arithmetic).
* Measured single-thread (container): converter 43.6 -> 28.4 ms per step,
  receiver 27 -> 18 ms, Encoder 11.0 -> 9.9 ms (PAL-converter patch).
* Not moved to the GPU: shader compilers may fuse multiply-adds and use
  other sin / cos, so the output would no longer be bit-identical; the
  parallel parts already spread over all cores, and the remaining serial
  part (sync separation) cannot run on a GPU.

## Source / Encoder / SECAM performance notes (v0.8.29)
Code-only; the 212 regression patches, plus S-Video / component / RGB
patches for all three colour systems, give a bit-identical TV signal and
decoded picture against v0.8.28.
* Source: a still test pattern (`Feeder::still_pattern`) is rendered and
  rasterised once; later frames only advance the feeder's clock
  (`Feeder::skip_frame`). Moving patterns are redrawn in place
  (`pattern::update_image`: rows in parallel, no fresh 4 MB image per frame;
  PM5544 only redraws the band with its clock and moving bar), and with one
  picture for both fields the raster is made straight from the feeder's
  image (`Feeder::next_pattern_frame`, no field copies). Files and other
  timings go through `Feeder::next_frame_into`, whose field images keep
  their buffers (`FieldImage::clone_from` reuses the allocation). The luma
  output is computed only when patched (cached while the picture is still).
  `Raster::rasterize_into` splits each row into R / G / B planes first
  (contiguous reads). A pattern regression (22 patterns × 3 timings × 3
  colour systems) is identical to v0.8.28.
* Encoder module: encodes straight into the module's output buffers
  (`Encoder::encode_slices`); no per-frame `Block`, zero input or
  parameter-set copy. S-Video C = composite − Y written in place.
* Encoder: plane loading converts with the colour system chosen once per
  chunk (straight loops), raster planes are slice copies, and the NTSC /
  PAL modulation loop has no per-sample subcarrier branch.
* SECAM encoder (`secam_chroma`): two passes. Serial: LF pre-emphasis
  (first-order, the zero z2 term left out — it changes at most the sign of
  a zero, which `f0 + df·dp` absorbs) and phase accumulation in one loop.
  Vectorised: bell gain and carrier, with `dsp::cos_acc` (fdlibm-kernel f64
  cosine, ≤ 1 ulp from libm, unit test; the same on every platform, where
  libm's differ) instead of libm's scalar cos. The bell gain is rewritten
  with one division instead of three (ff = u/v): algebraically equal, may
  differ from the old form in the last bit of an f64, which the f32 output
  absorbs (identical on every regression patch).
* SECAM decoder (`decode_lines_secam`): lines are decoded two at a time;
  their serial filters (bell + local oscillator, de-emphasis) run
  interleaved in one loop (`secam_chroma::<K>`), so the CPU overlaps the
  dependency chains. The mix and the phase discriminator are array passes
  (`atan2_sel`: a polynomial atan2 with selects); the bell and
  de-emphasis IIRs skip their zero coefficients (a 12- instead of
  16-cycle chain).
* Moving patterns, NTSC Source single-thread: PM5544 9.4 → 3.2, zone
  plate 11.6 → 8.0, APL bounce 6.4 → 4.0 ms per frame (the rest is the
  pattern arithmetic and rasterising).
* Measured single-thread (container, fastdev x86-64-v4, ±15 %), v0.8.28 →
  v0.8.29, ms per frame, Source → Encoder → TV with a still pattern:
  NTSC Source 5.9 → 1.0, Encoder 9.5 → 5.4, decode_line 10.4 → 8.8;
  PAL Source 8.3 → 1.5, Encoder 12.3 → 6.2, decode_line 13.3 → 11.9;
  SECAM Source 11.0 → 1.5, Encoder 27.0 → 13.5, decode_line 22.3 → 14.3.
* Left: the SECAM encoder is still ~2× the PAL one: its FM carrier needs an
  exact f64 cosine per sample (~3 ms/frame) and the pre-emphasis IIR is a
  serial chain one line at a time (~2.5 ms/frame; interleaving two lines,
  as the decoder does, would roughly halve it). Tried without gain: 64-
  sample blocks alternating the serial and the carrier pass.

## SDR inputs, TV modes, pairing (v0.8.30)
* 8 video + 8 audio transmitters (`NV`, `NA`). The face lays the inputs
  out in two columns (`layout`: video at the left edge, audio from the
  middle) with each input's modulation drop-down beside it
  (`sdr_mod_menus`). Cables into the audio column are drawn to a point over
  the module's top edge, then down the gap between the columns.
* Presets store input cables with the port key (`[id, "in", i, key]`) and
  output ends too (`"from": [id, port, key]`, since v0.8.90; older
  presets by index) and load them by key; cables saved without one into an SDR use the old
  layout (Video 1–3, Audio 1–6: `sdr::legacy_input`). Unit test.
* AM TV modes are one code path (`TvShape`: VSB, inverted VSB, DSB) with
  the polarity: the TX's overlap-save sideband filter and the RX's IF
  filter only change shape, the carrier sits at −1.75 / +1.75 / 0 MHz at
  the video rate (the channel inside the ±4.5 MHz flat part of the
  interpolation / decimation filters), the inverted sound carrier is
  mirrored. No mode costs more than AM-VSB. DSB at ×2 NTSC: the sound
  carrier's image 9.8 MHz away is ~−41 dB (VSB keeps its images < −70 dB).
* Mode indices are stored in patches: new modes are appended (RX 11–13,
  TX 3–5).
* RX 2 pairing: the engine tunes RX 2 to RX 1's frequency (with its
  modulation) + `rx_pair_off`; the UI writes the same into `rx2_f` each
  frame (inspector / display), and dragging RX 2 sets the offset.
* Cost (container, 2 threads, NTSC ×3): 3 video + 6 audio TX 30.5 ms per
  frame, 8 + 8 50.9 ms (each patched TX adds its own work; unpatched ones
  cost nothing).

## SDR stereo, RX 3 (v0.8.31)
* RX 3 (`rx: [Rx; 3]`) runs only for two streams (`aout` = 1); pairing
  chains RX 1 → RX 2 → RX 3 (engine with modulation; the UI mirrors the
  frequencies into the params).
* Stereo TX: L and R pre-emphasised, low-passed (95 taps, 15.5 kHz, at
  48 kHz), interpolated ×32 together as one complex signal (L = re, R =
  im: the cost of a mono one), then the multiplex and FM. The R input's
  transmitter is skipped.
* Stereo RX (`stereo_pilot`): the discriminator output keeps its own pass
  (the de-emphasis after it: same arithmetic as before for mono); a PLL
  (30 Hz loop, 300 Hz I / Q low-pass) on the pilot; stereo when the pilot's
  slow (5 Hz) in-phase level passes 3 % (off under 2 %: noise alone stays
  under it — mono WFM output is bit-identical to v0.8.28, tested with noise
  and with a station); L − R = d × 2 sin 2φ, both de-emphasised, a 383-tap
  15.8 kHz low-pass (pilot −70 dB), then L / R. The 38 kHz path loses ~5.5 %
  against 0 Hz (the first decimation filter's slope on the FM sidebands,
  the discriminator's sinc, the band mixer's 64-sample interpolation):
  computed from those filters and made up (otherwise ~31 dB separation).
* The face always shows `SDR_FACE_KEYS` (old patches' pins notwithstanding),
  choice lines two per row.

## SDR face interaction (v0.8.32)
* Drags / clicks on the band set a target per parameter (`Glide`, f64,
  in `sdr_glide`); `glide_step` moves the parameter after it with the
  knobs' spring (`knob_smooth`) at the end of `sdr_face`. A change made
  elsewhere (inspector, knob, mode default) ends the glide. Shift 1/100,
  Ctrl + Shift 1/1000.
* Parameters are f32: a frequency near 70 MHz lands on a 7.6 Hz grid; TX
  and RX on the same value are exactly 0 Hz apart (double-click a TX
  marker sets the selected RX to it).
* No programme audio from the SDR (`io.audio` silent); RX 2 / 3 run only
  for patched audio outputs.

## Analog motion graphics (v0.8.39–)
New category `Category::Motion`; files `scanproc.rs`, `phosphor.rs`,
`lumafx.rs`, `vfeedback.rs`, `mograph.rs` (each with `list` / `make` /
`rgb_io`, chained from `modules/mod.rs`). Picture effects use
`digital::picfx_with`; `FxCtx` now carries each row's scan time in the
frame (`row_t`, from the raster's line order), the frame rate and whether
output 4 is patched (`aux_used`).
* **Phosphor** (`phosphor.rs`): state = one plane per component (per gun on
  a colour screen). Per row the frame splits at the scan time te and the
  shutter opening into ≤ 4 pieces. Exponential components: per-row
  factors. Power-law components (dn/dt = −nᵏ/τ): with y = x^(−a), a = k − 1,
  y grows linearly (y += a·d/τ), so a decay is one add and two powers
  (`fast_pow` = `fast_exp2(y·fast_log2(x))`, ~1e-5 relative; std `powf` was
  slower). Component times: t10 (to 10 %) → τ (exp: t10 / ln 10; power law:
  t10·a / (10^(1/m) − 1)). Gamma via a 4096-step table (`GammaLut`; the
  encode side indexed by √l). Halation: Gaussian at half resolution.
  Cost (2-core container, AVX-512 build, 720 × 486): P1 ≈ 14 ms, P7 + halation
  ≈ 27 ms per frame.
* **Scan processor** (`scanproc.rs`): `Beam::draw(pass, map, …)`: `n` lines
  (rows or columns, moved by `Pass::off` of a spacing: scrolling lines carry
  the picture where they are), one point per picture pixel along a line,
  `map(u, v)` → pixel position. The lines are split into groups (one per
  thread, ≤ 16); a group first sweeps its points' positions for the band of
  rows it reaches, then computes each line's points (position + the light it
  carries) and splats them into its own interleaved RGB band (`splat3`,
  bilinear, a fast path without per-tap checks inside; a segment longer
  than a pixel is cut into pixel steps, energy per picture sample kept);
  the bands are summed row by row into `acc` (a group costs only its rows:
  more groups scale on many cores). Bend tables everything per line
  (twist sin / cos, ripple X) and per column (bend, ripple Y). The small
  spot's column pass writes the encoded video directly. Linear
  light via `phosphor::GammaLut`. Spot: a 3-tap kernel up to σ 1.2 px, else
  `Blur::gauss`. Cost (same machine, 2 cores): bend, all 486 lines ≈ 22 ms (was 27);
  Rutt/Etra 96 lines ≈ 17 ms (was 22).
* **Luma processors / matte / wipe** (`lumafx.rs`): per-sample `Kernel`s
  written as `prep` (parameters → hoisted values, e.g. the band colours, the
  wipe's sin / cos and extent) + `px` (one sample); the `pxk!` macro makes
  `sample` (prep per sample: modulated) and `block` (prep once). Doing the
  parameter work per sample cost 10–25 ms per frame here; hoisted: matte
  2 ms, bands 4, fold 5, solarize 6–8, wipe (star) 12. Avoid `f32::round`
  and `rem_euclid` per sample (library calls): `ix`, `cnt`, `wrap`.
  Animations use the frame's time (`frame_time`).
* **Feedback / echo / shadow** (`vfeedback.rs`): picture effects; PicFx now
  samples picture inputs beyond the third into `Img::ext` (the trigger port
  left out; empty when unpatched) — the shadow module's matte and
  background. Feedback keeps `delay` monitor frames (f32), the camera view a
  homography (pan, roll, zoom, then x / (1 + a·x + b·y) for yaw / pitch).
  Echo keeps `delay` output frames at 16 bits (u16, 0…1.6) — 30 frames ≈
  63 MB. The border = the key blurred (σ ≈ 0.6·width) and cut low (round
  corners), never below the key; the extrusion = the shape moved in steps,
  near over far.
* **Generators** (`mograph.rs`): `Pen` draws polylines as a beam (points
  with colour × energy; segments cut into pixel steps; ≤ 4 thread groups, one
  per ~20 000 points; spot: 3-tap up to σ 1.2 px). Lissajous: one point per
  frame-time step. Starfield: stateless — every star a function of its hash
  and the time (streak = the segment from where it was a moment ago).
  Moiré / tunnel: per-sample kernels (`pxk!`). PicFx no longer samples
  unpatched inputs (zeros): generators skip that pass.
* **Speeds are integrated** (v0.8.45): spin °/s, drift, scroll, flight speed,
  wind, ripple / wobble / fading Hz are never "speed × stream time" (a knob
  turn after a few minutes leapt by Δspeed × time). Per-frame effects keep a
  `modules::Phase` per speed (`at(frame, speed, dt)`: + speed × frame
  period per new frame). Per-sample kernels list their speed parameters in
  `Kernel::rates`; `Simple::process` integrates them at every frame start a
  block touches (the value there, modulation included) and hands the
  amounts to `Kernel::phases` (`Phases` keeps the last two frames;
  `pxk!(ni, no, [i…])` wires it, `prep(p, &ph)`). The older Spatial
  transform / mirror / scroll keeps per-sample motion: `Travel` (amount at
  the block start + speed × time into the block, carried with the last
  sample's speed). Angles are reduced in double (`turn_rad`).

* **Composite inside picture effects** (v0.8.46, `compsim.rs`): `FxCtx`
  carries the standard, each row's frame line and `RawIn` (the inputs as
  raster blocks, with stream sample indices and the column table), so an
  effect can model or decode the signal itself. `Loop`: a composite round
  trip at picture resolution (13.5 MHz columns; subcarrier phase from
  fsc / fh per line and an 8-frame sequence; QAM with the PAL switch; notch
  or line-comb decoder with a band-pass = x − LP(1.5 MHz) scaled to unity
  at fsc, so luma DC never leaks into the demodulators; PAL delay-line
  averaging; SECAM: no subcarrier, colour averaged over two lines).
  `decode_raw`: burst phasors per line in an absolute reference (exact
  sc_num / sc_den per stream sample: NTSC's burst is then constant, PAL's
  swings ±45° — two lines averaged give −U, the side gives the V switch).
  Video feedback's Dirty mode runs `Loop` on the camera picture each pass.
* **Picture in picture** (`pip`, `vfeedback.rs`, category Mix): analytic
  signed distances (rect / rounded / ellipse / diamond) per pixel give the
  box, border and shadow coverages; the inset sampled bilinearly (PicFx
  inputs 4–6 → `Img::ext`).

## Files in RAM, this release's speed-ups (v0.8.47–)

* `media.rs` (v0.8.52: raster form): `open(path, probe, RasterFmt, start)`
  → a shared `Clip` per (file, framing filter). `framing::raster_fmt` turns
  the framing (`place`: displayed size / centre in raster units, the same
  as the framer) into an ffmpeg filter: scale (Lanczos, BT.601 limited)
  → yuv444p crop (exact) → pad onto `w` = the active picture's raster
  samples (pixels 8…712 on the sample grid, from `k0`) × `h` rows →
  yuv420p. Pictures are slots (`Vec<Option<Arc<[u8]>>>`): pass 1 from the
  start position (`base`) to the end (sets `end`), pass 2 from 0 to base;
  `Clip::wait_frame` (condvar) for a player ahead of the loader. The sound
  is a separate `AudioClip` per file (shared across framings).
  Admission: decoded size + what other loading clips still need + 2 GB ≤
  free physical memory (another framing of the same file counts as freed).
* `source::VideoSource` RAM backend: `ram_index` (picture showing at play
  time, wrapped once `end` is known). The feeder keeps each field's stored
  picture (`field_pics`); the Source writes each raster line from its
  field's picture row (`media::raster_line`: YUV → RGB, samples outside
  the picture black) straight into its outputs, lines in parallel.
* Framing change while playing from RAM (`Feeder::follow_framing`): after
  0.4 s at rest, the new form is opened from the play position; the old
  clip plays until the new one has the play time and a second more, then
  a new `VideoSource` takes over at the same play time.
* `framing::Framer::render_src(Src::Yuv420)`: luma filtered at full
  resolution, chroma at half (4:2:0 siting: x / 2, (y − 0.5) / 2),
  offsets (16 / 128) taken out first so taps off the picture fade to black,
  converted to RGB at the output; packed fixed-length column kernels. About
  half the RGB24 path's time.
* Source: moving pictures rasterise straight into the output wires. File
  pictures are drawn straight into the two field buffers, each only at its
  own rows (`Framer::render_rows`), and only when the picture / framing
  changed (`Feeder::gen` / `field_gen`); no field copies. The YUV path runs
  per output row: vertical kernel over whole source rows (vectorises), then
  the packed horizontal kernel over that one row — rows not drawn cost
  nothing (v0.8.51).
* Scan processors: `Beam::draw` is generic over the map (inlined) and
  computes each point once (the band from the lit points).
* SDR: the spurs come from one periodic table (2^16 band samples, each
  spur's frequency on that grid) — one multiply-add per sample instead of
  one per spur; multipath runs in place per chunk (each chunk keeps the d
  raw samples before it, runs backwards) fused with impulses and the front
  end (no full-band copy, one pass less).

## v0.8.55: converter cost, channel glide, Source crop / size

* Engine, several standards: `run` steps each standard in turn (producers
  first). A converter in another standard than its source (`Desc::native_in`,
  cable `cross == 2`) gets `Module::prefeed` with the source's history while
  the source standard's first frame of the step runs (`rayon::join`;
  `take_prefeeds` takes the module and the history out of the engine,
  `put_prefeeds` merges what the run appended). The converter then skips
  decoding in `process` (`prefed`): it works on frames made before, as it
  does inside one standard (where the native edge does not order it).
  `resample` (cross-standard cables, `cross == 1`): per 8192-sample chunk
  in parallel, the history stretch copied out contiguously, positions
  u0 + i·step (was one serial loop with a frame lookup per tap).
* SDR channel change (`PatchUi::sdr_apply_channel`): the continuous
  receiver settings (`f`, `bw`, `tv_opp`, `tv_in`, pairing offsets) get UI
  glides with their own time constant (`Glide::tau`, the SDR's `ch_glide`),
  stepped every frame for every SDR (`canvas_inner`, drawn or not).
* Framing: `crop_l/r/t/b`, `hsize`, `vsize` (`framing_params`; the Source
  copies its framing settings by key). `place` works on the cropped
  picture's aspect and scales by H / V size; `Framer::design` maps into the
  crop window; `raster_fmt` prefixes an ffmpeg `crop` (only when cropping:
  unchanged filters otherwise).

## v0.8.61: VCR tape history / snags / picture controls; SDR tuner; SDR speed-ups

* Engine: `Desc::audio_in2` / `Io::audio2` — a second input's programme
  audio (same standard only, read-only); `Block::audio2` carries it into a
  stage. `DeviceM` maps the `old_video` wire to *Old recording in* and sets
  `audio_in2` to it.
* VCR: `Vcr::inputs` = video, old_video. The last generation's deck owns
  `old: Option<Box<Deck>>`, a deck that only records (`record_only`, same
  geometry and ring; events / dropouts off) the old programme at its own
  input time (tape position t holds input time t + d_rec on both tapes).
  `geom_tape` adds a track at the main track's offset read from the old
  tape (`Seg::old` bit; FM gain 0.3·left, colour-under 0.9·left; NTR 5).
* Snags: `mech::snag` — stateless hashed events in stream time (one per
  1 s slot at most), speed deficit d·sin 2πu (∫ = 0: the capstan catches
  up), lag = d·T/2π·(1 − cos 2πu). The deck adds lag × field rate to the
  tracking offset (`tbe.trk`) and a drum-rate bend to the time base
  (`tbe.cont`); the audio deck delays the linear track by the lag (history
  65536 samples while snags or wrong speed are on); the Hi-Fi heads leave
  their tracks by the same lag × field rate and read fields late.
* (v0.8.123) The Hi-Fi heads' output: the carrier level per sample is the
  head geometry's × the reading head's gain — `AudioCfg::head_gain` (`rf_fac`
  of the tape's age and head wear, as the picture's RF) × (1 − its clog). The
  clog: on formats whose AFM rides the video heads (`hifi_head_um` = 0:
  Betamax, Video8) the video heads' (`Deck::clog_now`, from the servo,
  interpolated from the last block's across the block); on VHS / S-VHS the
  Hi-Fi's own heads' random clogs (`HiFi::step_clogs`, the servo's process
  at the 1 ms control rate, `deck::clog_rate`; their own RNG, so a deck
  without clogs keeps its noise sequence).
* VCR sound's FM channel (v0.8.119): the received sample is e^{jφ}(A + n')
  with n' rotation-invariant noise, so the discriminator's phase step is
  the clean step Δφ (the modulation held over 8 samples, its droop undone
  by an 11-tap FIR before) plus the step of arg(A + n') — no oscillator,
  no sincos: arg by a third-order series while the carrier dominates,
  atan2 otherwise; wrapped to ±π (the threshold's clicks). The old
  recording's carrier is a phasor turning at the two modulations'
  difference. Decimation 384 → 96 → 48 kHz in eight-lane dot products.
* Picture controls: after the DOC, on the playback luma: a 2.5 MHz
  band-pass (`Biquad`) added × 1.5·sharp, and a frame-recursive NR: each
  sample moves towards the previous frame's output at the same raster
  position (ring of 2·fl, NaN until written) by nr · clamp(diff, ±thr).
* Audio deck: old programme sound, print-through ring (power of two, the
  post-echo low-passed at 2.5 kHz), azimuth box filter by prefix sums of
  the read buffer (length w·tanθ / v · 48 kHz), clog low-pass and gain,
  hashed drop-outs per 10 ms slot (`drop_gain`).
* SDR tuner: `ftx` gives every transmitter its cycles / band sample (LO
  error and drift added; Real anti-alias: unclamped, wraps) and its
  anti-alias attenuation. Phase noise: an AR(1) phase per 64-sample block
  (`pn_tab`), applied with the front end (`fe_run`: impulses, × phasor,
  front end; the front end without / with the LNA's x/(1 + |x|²/A²)
  chosen outside the loops). Moving multipath: a complex echo gain per
  64-sample block (`mp_tab`), the backwards echo pass in whole blocks.
* SDR speed-ups (outputs bit-identical, checked on 13 SDR patches): the FM
  video transmitter no longer builds a band-rate complex buffer — its
  phases (a serial sum per 64-sample block) and carrier are made in the
  band mixer (`Sig::Fm`; its band-rate video kept from frame to frame);
  `stepped_phases` computes the steps serially and the phases in parallel
  chunks; the TV and FM sound carriers' loops run in parallel chunks; the
  TV receiver's per-line sync-tip search and picture run in parallel (only
  the AGC is serial); the audio inputs are converted in parallel (segment
  means in parallel, the high-pass serial).

## v0.8.60: fixes to the v0.8.59 modules

* `envf`: `set_data` takes an empty / non-tap data as count 0 (a new
  module's first face TAP counts); the gate closes below max(thr − hyst/2,
  10⁻⁴); `Follow::shape` divides by max(peak, 10^(−Auto-gain max / 20));
  `tap` restarts the bar only at a run's first tap (Tap mode); a changed
  ADSR trigger source releases (`a_src_prev`); Detect mode keeps
  `last_clock` / `last_bar` current but fires nothing, and Ramp / BPM give
  0, until `bpm_det` is set. The face values ONSET / BEAT / BAR are pulse
  counts (mod 2²⁴); the face lights a lamp when its count changes.
* Corner pin face: one clamped delta for all held corners (limits per
  corner: the view, or −1…2 for a corner already beyond it).
* `shape3d`: `cube` and `convex` fall back to the exit face (t1) when the
  entry is behind the camera; the torus traces −sdf from inside its tube.

## v0.8.59: envelope follower, corner pin, 3D shape, quad fader

* `modules/envf.rs` (`EnvF`, frame-only, `Desc::audio_in = Some(0)`: the
  programme audio carried by the cable into In arrives in `Io::audio`).
  Per audio sample: channel → biquads (bass LP, mids HP + LP, highs HP,
  custom BP; RBJ, coefficients per frame, state kept) → `Follow` (detector,
  ballistics, `shape`: gain / dB / auto-gain / floor / curve) per band →
  gate. Onsets: band power smoothed by two 5 ms one-poles, per 128-sample
  hop the amplitude rise over a 30 ms reference relative to the long-term
  level, ln(1 + 10·x) (`hist`, 8 s); peak picking one hop late against
  mean + kσ + δ of the last 0.4 s. Tempo (`analyse_tempo`, every 0.5 s): the
  autocorrelation of the onset strength at half rate, score =
  prior × (AC(L) + ½AC(2L) + ½AC(L/2)) (prior: log-Gaussian, one octave, at
  the range's geometric middle), parabolic refinement; the beat phase from
  a comb over the history (recent beats weighted 0.85ᵏ); a phase error is
  applied over ~¼ s (`pending`). The beat clock `beats` (f64) runs at the
  current BPM; clock / bar pulses fire when ⌊(beats + offset)·ratio⌋ passes
  the last one fired (corrections back never fire twice). Outputs: levels
  through `lerp_audio`, pulses / ramps held (`hold_audio`). Face values via
  `Viz::Values` (`envf::viz` indices); the face's TAP writes `tap:N` to the
  node data (`set_data`: a new N = a tap at the next frame start).
* `audio_src` lost its Envelope output (port 3) and attack / release;
  `preset::migrate_envelope` replaces it on load (one `envf` per audio
  source, Mono → In, the cable from the follower's Env).
* `modules/cornerpin.rs`: a `PicFx` effect. `Homography::square_to_quad`
  (Heckbert) and its adjugate for the way back (points with w·det ≤ 0 are
  behind the horizon); `inv_bilinear` (quadratic, the root inside the
  patch). Convex shapes: coverage from the signed distances to the four
  edge lines (soft edges); others: the (s, t) range. Grid lines from (s, t)
  with the local scale from the neighbouring samples. Output buffers are
  the previous frame's input planes (no allocation per frame).
* `modules/shape3d.rs`: a `PicFx` effect, one ray per sample (or 2×2), the
  ray taken into object space (Rᵀ, 1 / scale), a bounding-sphere test, then
  the shape: plane, cube (slabs), sphere / cylinder (quadrics), pyramid
  (convex half-spaces), torus (sphere tracing, ≤ 160 steps, inside its
  bounding sphere). Rotation Rz·Rx·Ry (turntable); spins and texture scroll
  integrated per frame (`Phase`). Light in world space (Lambert + Blinn).
* `modules/quadfade.rs`: a `Simple` kernel (12 inputs, 7 outputs; block
  fast path, line-parallel). Glide stepped once per frame in `begin`;
  motion from the integrated speed (`rates` / `phases`). `Kernel::viz` (new,
  default None; `Simple::take_viz` returns it) reports the last position.
* `Effect::viz` (new, default None) → `PicFx::take_viz`. `Viz::Values`: a
  face's live values; the UI keeps them as `VizState::Values`.
* Engine: modules may have up to 32 inputs (`MAX_IN`; the 3D shape has
  21). Per-sample (`Tick`) modules stay at 16.
* UI: `patch_faces.rs` (a submodule of `patch_ui`) draws the three faces;
  sizes in `picker_size`, pins in `default_pins`. Face positions come
  from the response (`interact_pointer_pos`, `hover_pos`): the canvas is a
  zoomed layer, `ui.input` pointer positions are screen positions.

## v0.8.56

* RAM loading is a patch setting (`Patch::ram_load`, preset `ram_load`,
  off by default) → `media::RAM_LOAD`, set by the engine each step; the
  Source's own `ram` parameter is gone.
* SDR FM video transmitters: the video is interpolated to the band rate as
  a real signal (`InterpR`, the up chain's filter) — the complex chain
  filtered a zero imaginary part as well.
* Decoder `decode_line`: positions, interpolations, hue rotation and gain
  in one pass per pixel (no position / plane arrays; same arithmetic).
* SDR face: a passband narrower than 10 px gets its edge handles outside it.

## SDR channels (v0.8.38)
`sdr::Channels` (JSON in the SDR node's `data`; the module ignores it):
`cur` + `ch[]` of `Channel { name, vals: key → value }` over
`sdr::channel_keys()` (RX 1–3 settings, pairing, `aout`). Values are
stored clamped to each control's range (`in_range`: a stored value out of
range — some defaults are — would otherwise show as changed once a
control clamps it). Switching is UI-side (`PatchUi::sdr_apply_channel`):
the values go into the node's params at once; the node's glides and knob
animations are dropped and `sdr_mode_seen` is updated, so the mode change
does not reset the filter width (`sync_presets` gives a hand-picked mode
its usual width). Face: `sdr_channels` (strip above the chips);
inspector: the *Channels* list.

## SDR notes (v0.8.27)
* One complex `Vec<C>` per frame holds the whole band (n × R samples, R =
  2…4), kept from frame to frame.
* **Transmitters.** Video AM-VSB: the envelope is mapped while the VSB
  filter reads the composite (`Ols::process_real_shift`): two real blocks
  share one forward FFT, only the bins the response passes are processed,
  and the move of the carrier to fv is a rotation of the spectrum (fv on
  the 4096-bin grid) plus one phase per block. The sound carrier is added
  at its moved frequency: phases per sound sample as straight lines
  (`stepped_phases`), the carrier by `cis_fast` (half-angle polynomials,
  branch-free: vectorises). The single interpolation stage to the band
  rate (23 / 37 / 47 taps for ×2 / ×3 / ×4) is deferred: the mixer runs it
  per chunk (`Interp::block`, register-tiled taps per phase, then a u64
  interleave). Sound TX: modulation at 1.536 MHz, FM by `fm_phases` +
  `cis_fast`.
* **Mixer.** One pass per chunk (32760 samples: a multiple of 12, so the
  deferred interpolations start on whole groups): per 64-sample block
  everything is summed in a stack buffer (noise table, video × carrier,
  sound ramps × carrier, spurs), then impulses and the front end (clip,
  quantise with ties-to-even, no division), one store. With multipath on,
  the echo, impulses and front end are separate passes.
* **Receivers.** `Fir::decim_with`: each task copies (and shifts to
  baseband: block phasor × table) just the input window its outputs need,
  no full-rate copy. D ≤ 7: phase streams (const-generic deinterleave)
  and `fir_tiles` (64-float tiles accumulated over all taps, stored once);
  D ≥ 8 (sound receivers, ↓~100): one dot product per output over its
  window (`dot_long`, 64 lanes). A receiver whose outputs are unpatched is
  skipped. TV AGC: box sums by shifted adds (no serial running sum).
  TV FM (v0.8.28): the discriminator runs in parallel over shifted slices
  with `atan2_fast` (the libm atan2 took ~20 ms a frame at twice the video
  rate) and its output goes down to the video rate as a real signal
  (`decim2_real`); the ×2 band's full shift is one parallel copy-and-shift
  pass. TV FM now costs about what TV AM does (one thread, ×2 / ×3 / ×4,
  both receivers: 31 → 16, 21 → 14, 41 → 25 ms).
* **Memory.** Large per-frame buffers are reused (persistent fields,
  per-thread scratch: `scratch`, FFT scratch for rustfft's
  `process_with_scratch`), and the app uses mimalloc (`main.rs`,
  `simtest.rs`): freed blocks are kept for reuse instead of returning to
  the OS and coming back as fresh zeroed pages each frame (on Windows
  every large block was a VirtualAlloc / VirtualFree).
* Filters: images of a carrier through the up stage are > 60 dB down (unit
  test, all three band widths).
* TV AGC: per line, the envelope's 16-sample average peak locates the sync
  tip, the 48-sample mean around it is the level, averaged over ~20 lines
  (a max of noisy samples would read high and squash the picture).
* Cost, 2-core dev container (fastdev, x86-64-v4; timing ±15 %), v0.8.26 →
  v0.8.27. Whole patch (source + encoder + SDR + TV), 2 threads, ms per
  frame: 1 video + 1 audio TX, 2 RX: ×2 80 → 42, ×3 91 → 42, ×4 103 → 47;
  3 video (with sound carriers) + 6 audio TX: ×2 115 → 51, ×3 144 → 62,
  ×4 159 → 65. SDR alone, one thread, ×3: 75 → 30 ms (1 + 1 TX), 172 →
  52 ms (3 + 6 TX). Not measured on the target machine.

## Optimisation pass, v0.8.157 (DECISIONS 429)
Every change bit-identical, proved by the golden check (`golden_dump` in `src/patch/engine.rs`'s
tests, `tools/golden_cmp.py`, `tools/golden_sim.sh`; README *Tools*). Where things now are:
* `PicFx` (`modules/digital.rs`): raster → picture per row (`row_in`: the line's block index
  once, the line as a slice; per-sample `at` only when a line runs over the block's end), picture
  → raster by runs of a line in 8-line chunks; outputs with `!io.used[c]` not made.
* `DeviceM` (`wrap.rs`): `bufs` (the wires' buffers kept from frame to frame, filled by
  `fin_into` in parallel chunks); the line delay merged with the copy out (`delay_by` only for
  pad 0 / other lengths). `patch::zeros(n)`: one shared frame of zeros for unpatched inputs.
* `Blk` carries its first sample's (line, x) (`Blk::new`, `lx`): `each` and held modulation
  (`run_groups`) without divisions.
* Engine: `protect` with a kept mask per instance and a parallel select; back edges and the
  TV's input block from slices; `ParamSet::copy_values` by index first.
* Pipeline: the pacer clones once per call; mirroring TV windows share their fields
  (`Arc`); the receiver's 2nd / 3rd scopes only with TV windows; `Framer::h_gen` (the
  horizontal pass kept for the second field of the same picture); the ffmpeg reader reads into
  an unfilled buffer; `lost.rs` writes from its own thread; the beam presenter pops under the
  lock and works outside it.
* `dsp::fir` / `fir_sym`: 64-output blocks with AVX-512 / AVX2 (32 otherwise), the tail as one
  overlapping last block. Decoder: `slice_sync`'s ordinary samples in a tight loop; demod / luma
  loops on slices (the notch only where read); rgb rows on slices with row sums 4 at a time;
  `want_pictures` (false: no screen pictures — the Decoder module, a TV not shown);
  `feed_wires` (the Decoder module's wires without copies); `shift_row` in blocks. Encoder: a
  line whose Y / C1 / C2 windows repeat the previous line's bit for bit reuses its filtered
  planes; each line converts its own window (no whole-frame planes); the subcarrier offset's
  sin/cos only where read.

### v0.8.159 (DECISIONS 431)
* Goldens: `engine.rs` `KEEP_OUTPUTS` (tests only) keeps every output to the end of the frame,
  so `golden_dump` / `golden_params` read the modules' outputs (freed after their last reader
  otherwise). Branch `verify-base`: v0.8.156 with the same goldens, the reference.
* Picture: `color.rs` (selects for the HSV sector, per-mode loops), `stat.rs` (generic fold,
  running rank bin), `shape3d.rs` (`frac1`, ray slope tables), `vfeedback.rs` (borrows, tables),
  `lumafx.rs` `pxk!` by line segments, `scanproc.rs` (drawn points decoded alone), kept buffers
  in `convert.rs`, `text.rs`, `digital.rs`; `sdr.rs` (`fkey` table, `kix` per frame).
* UI: `screen.rs` (`set_partial`, reused `ColorImage`, `fill_px`), `patch_browser.rs`
  (`browser_mine`), `patch_theme.rs` (`TRACK_DIRS`, `SHARP` / `FITS` caches keyed by the galley
  held), `patch_ui.rs` (`knob_caption`, `hover_with`, heatmap `set_partial`), `catv_face.rs`
  (`Curves`), `vcr_face.rs` (figures once, borrowed settings), `rf_face.rs` (`src` text, `TRIS`),
  `main.rs` `scope_ui` (copied out of the lock); `settings_ui.rs` `SKIP_OUT_OF_VIEW` (off).

### v0.8.158 (DECISIONS 430)
* Modules: `gen.rs` LFO / Osc two passes (phase, then waveform); the codec's quantisers truncate
  without `floor`; `Stream::run` takes the gain as runs; sync generator `outputs_used`; ADSR
  settings per block; stop motion per stretch; `patch/mod.rs` log knobs memo; echo at Wow 0.
* Picture: `phosphor.rs` (rows on slices, no `em` plane, halation tables, `GammaLut` fixed-size),
  `digital.rs` blur (`box_rows4`, swapped buffers), JPEG (`ct` transposed DCT table, kept
  planes), mosaic (cell averages, kept distances), dither (error rows), chem, conv3, `text.rs`
  canvas bounds.
* Mastered (owner-approved, bit-identical): `filt.rs` (`mag` once per frequency point in
  `analytic_taps` / `real_taps`, `CDec`'s two outputs in one pass with `run_chunks`, `iir1`'s
  fused tap pass, `SFir` decimating history), LaserDisc (kept white noise, fused `demod`, kept
  flag stream), coax (one pass for hum / peak / rails), Cable TV plant (parallel AGC means,
  direct output), satellite (`hop_scratch`). `golden_params` (engine tests): the golden for chosen
  settings.

## Patch bay performance notes (v0.7.4)
Code-only; every test patch gives a bit-identical TV signal (chain hash).
* **Buffers follow the patch width:** a patched output gets a pooled frame
  buffer when its module runs and returns it after its last reader; only
  outputs read through back edges (or by the TV / a physical cable inside
  its own loop) live to the frame end, and only back-edge sources keep a
  previous frame (`prev`, swapped not copied). Unpatched outputs write into
  pooled scratch (`sinks`). 387-module test patch: 4.0 GB -> 0.57 GB.
* **Kernels:** `Kernel::block` = whole-block fast path when no parameter is
  modulated (same arithmetic as `sample`, constants hoisted, tight loops),
  run on whole lines across threads when `line_parallel`; the last chunk's
  kernel clone carries the state on. `sample` and `block` share one inline
  function per kernel so they cannot drift apart.
* **Spatial:** constant settings -> the read position of every raster
  sample is cached (`MapCache`; Scroll is separable: per-column and per-line
  tables) and reused every frame; the store is a ring memcpy; channels that
  read the same position share its computation.
* **Engine bookkeeping** is O(nodes + cables) (id maps, per-node cable
  lists), and the patch-bay canvas only draws / hit-tests modules and cables
  in view.
* 1-sample feedback loops are latency-bound (each sample waits for the one
  before through the whole loop): ~10–15 ns per module per sample.
* (v0.8.123) **1-sample loops in pieces** (`run_loop_1` → `run_spec`): when
  every module of the loop is pure (`tick_fork`, or bypassed), the frame is
  cut into ~4 pieces per rayon thread (whole lines, ≥ 4 lines each); each
  piece runs on its own copies from a guessed state (the feedback paths read
  the frame before at the piece's first sample: `S::rd` with `g` = the
  piece's start) and records the loop state (`Lp::key`: the patched outputs,
  the modulated knob values held between updates, the sync protection) every
  `SPEC_CK` = 64 samples. Then the true run (the original modules) goes on
  from the end of the previous piece and compares its state at the same
  points: equal bits → the piece's later samples are the sequential run's
  (same arithmetic from the same state), and its end state is taken. A piece
  not caught up is simply run through (exact either way). A frame where
  fewer than half the pieces caught up makes the loop wait 1, 2, 4 … 32
  frames before trying again (`SpecState`). `Engine::speculate` (simtest
  `SPEC=0`) turns it off for checks; `Engine::spec_pieces` counts pieces
  caught up / tried. `Lp::step` is the one per-sample body of both runs.
* (v0.8.123) The graphic EQ ticks (`Eq::tick`: `process` on a 1-sample
  block step for step, with `Tick::modded` telling which knobs are
  modulated, as `PV::is_const`; the per-knob work skipped while the knobs'
  bits stay the same). `TICK_P` is 48 (the EQ has 42 knobs). The spatial
  modules' tick maps and locates the position once for all channels (as
  their block path) and keeps the rotation's sine / cosine while its angle
  stays.

## VCR performance notes (v0.6.2)
Result-preserving optimisation (output bit-identical to v0.6.1, checked with
the simtest `chain hash` over formats / transport modes / tape damage):
* Luma and chroma paths run concurrently (`rayon::join`) in record and in
  playback; dubbing generations are pipelined across strips (deck k works on
  strip t − k).
* Fused passes, each computing exactly the same per-sample operations:
  chroma band-pass + luma separation (`SFir::run_pair`), pre-emphasis + FM
  increments (`Iir1::run_with`), RF band-pass + discriminator + envelope per
  chunk (`CFir::run_chunks`, no full analytic-RF arrays), colour-under
  low-pass + up-conversion (`SFir::run_aligned_with`), tape noise inside the
  tape read, gain vector inside the final sum; zero-length alignment delay
  skipped; sparse dropout-compensator flag list.
* Kernels: complex analytic FIR loads each folded input pair once
  (`cfir_kernel`); index-slip / dropout / 2× oversampled tape reads use
  contiguous vector kernels (`fm_read_ff*`) instead of per-sample scalar
  loops; FM increment chunk sums use 8 accumulators where every partial sum
  is provably exact (`EXACT_MIN`); dropout envelope search only redone where
  a dropout end is crossed.
* Things that define the result bit for bit: the order of every
  floating-point operation inside a kernel, and (at rounding level only,
  since v0.6.3) the chunk / strip boundaries.

v0.6.3 (result changes at rounding level, ~1e-6 V, no visible change):
* The VCR's emphasis IIRs are exact (`Iir1::exact`: zero-state chunks plus
  the carried state, no pre-roll approximation); the heterodyne / up-
  conversion oscillators are anchored at half-line / segment positions with
  the exact phase there; the FM phase chunk offsets stay below one cycle.
  The output no longer depends on where parallel chunks start, so the deck
  uses smaller chunks (`deck::CHUNK` = 4096: ~36 tasks per strip instead of
  18, better spread over 16 threads). Filters take their chunk size from
  `with_chunk` (LaserDisc keeps the default 8192).
* Tried and dropped: lower-degree cos/atan polynomials (no measurable gain).

v0.8.116 (DECISIONS 317; `vcr::tests::bench_vcr`: the stage alone, per
section, with a hash of its output — unchanged by all three):
* Colour killer gain (`kill_g`) snapped to 0 below 1e-12: it decayed
  geometrically into subnormals after ~800 lines of a picture without
  burst, and the final sum's `g · chroma` then cost ~100 cycles a sample
  (burst/ACC/sum 1.5 → 0.4 ms a frame here on a black-and-white input).
* Sharpness peaking biquad in parallel chunks, each pre-rolled 256 samples
  from rest (pole radius ≤ 0.68: the start-up dies by > 1e-40); the first
  chunk continues the carried state, the next strip's state is pre-rolled
  the same way (3.2 → 1.6 ms a frame on 2 threads; it was one sequential
  recurrence).
* The playback burst gate's sync search goes outward from the expected
  edge (first qualifying edge found = the nearest; the earlier on a tie, as
  before): a line with its sync in place costs a few samples, not a line.
* Tried, not kept: the record FM phase run as four interleaved quarter-runs
  from their exact start phases (bit-identical, no faster: the loop is
  bound by the tape ring's cache misses, not by its f64 add chain).

v0.8.117 (DECISIONS 320, 321):
* The dropout compensator's detector is a sequential state machine
  (hysteresis, reaction time, hold) over the RF envelope, skipping chunks
  with nothing under the off threshold while no dropout runs (a parallel
  scan finds them); its flags feed the same look-ahead window as before.
* The sharpness peaking band is a causal FIR (the biquad's impulse
  response cut at 1e-6, 24–40 taps) summed tap by tap over each chunk
  (vectorised), with the previous block's last inputs as history: the
  biquad's response, 2× less work than its parallel pre-rolled recurrence.
* RF noise: `noise_tilt_into` (t[k] − 0.7 t[k−1] from the shared Gaussian
  table, level kept at the FM carrier's mid frequency); the colour-under's
  noise stays white.
* Time-base flutter: two one-pole low-passes (1 kHz, 40 Hz) of white noise
  per half-line, their difference, in `tbe_ensure`.

## v0.8.62: still images and GIFs in the Source

* `source::Probe` gains `still` (ffmpeg's reader is `image2` or a `*_pipe`
  one: PNG, JPEG, BMP, TIFF, WebP, …) and `gif` (reader `gif`), parsed from
  the banner's "Input #0, <reader>, from" line. A GIF's `fps` is its `tbr`
  (the common grid of its per-picture delays), not the average rate.
  `Probe::held()`: a still as a one-picture clip 1/`STILL_FPS` (25) s long.
  `VIDEO_EXTS` / `IMAGE_EXTS`: the file dialog's filters.
* `Feeder::open_at`: a still is opened with the held probe, looped, from 0,
  always through `media::open` (one picture in memory); a GIF goes through
  `media::open` whatever `RAM_LOAD` says (streamed when it does not fit or
  its length is unknown). Fallback for a still that did not fit: streamed
  without `-stream_loop` (its one picture stays on screen). Before, a still
  was streamed with `-stream_loop -1`: a JPEG (image2 reader, timestamps
  restarting at 0 every loop) made the fps filter output nothing (no
  picture, the Source never started), a PNG was decoded and scaled again
  for every picture.
* A still decoding to several pictures (an animated WebP with an ffmpeg
  that decodes those) plays them looped (`end` = pictures decoded);
  the name then says "animated image, N pictures" (not tested: the Linux
  ffmpeg 6.1 decodes none — the clip error is now the Source's error,
  `io::Source::error`).
* `SourceInfo::still` (`Feeder::is_still`): the transport bar shows
  "still image" instead of the time and seek bar.

## v0.8.93: receiver fixes, second pass
Batch 1 (sync / deflection; findings items 4–7, 24–31):
* Sync separator levels (items 4, 24; `slice_sync`, `measure_levels`,
  `sep_clamp`, `slice_k`). Before, the slicing level and hysteresis were
  taken once per block (a frame): 60 Hz hum or slow DC wander of a third
  of the sync amplitude put whole stretches of lines on the wrong side
  (black rows, broad pulses, lost V; slice_sync's cost tripled from the
  extra crossings). Now:
  * `measure_levels` (per H pulse): the keyed black level `blank` follows
    at `slice_k` per pulse (1 − e^(−1/`sync_tau`); in noise — porch noise
    5 → 15 % of the sync amplitude — blended down to 0.1, the old rate),
    slew-limited to 15 % of the sync amplitude per pulse (an impulse on
    the porch); the sync amplitude (`blank − tip`) still at 0.1 per pulse;
    `tip = blank − span`. `porch_sd` is measured always.
  * `slice` (new state, TDA2579 pin 6): the slicing level, moved once per
    line-long stretch toward (tip + blank) / 2 at `slice_k`; `thr`, `hyst`,
    `deep` are re-derived (`lv`) after every pulse and stretch. A level
    re-seed sets `slice` directly. `slice_log` keeps (time, slice) per
    stretch for `clamp_pass`'s V-interval gate (it compared with the
    block-end levels).
  * `sep_clamp` (per stretch of `spl` samples, on a 0.5 µs box — the
    slicer's own when as long; the cheap set's 1-sample slicer filter
    would clamp on the burst): minima over two stretches (one always holds
    a tip) into an 8-entry history; acts only when no H pulse was measured
    over those two stretches (`h_chunk`) and the 8 minima are steady
    (range < min(10 % span, 20 mV): noise peaks are not tips). Attack: both
    pair minima below tip − 3σ − 0.3 span − 2σ → tip, blank, slice shift by
    0.7 × the excess (coupling capacitor recharged). Release: the less
    extreme pair minimum above tip − 3σ + 0.15 span + 2σ and below
    blank − 50 mV → tip only, at `slice_k`, never above blank − max(6σ,
    50 mV). σ = max(porch_sd / √n, range / 1.1).
  * `sync_tau` (new param, 0 = by quality: 10 − 14q lines below 0.5, 3 −
    2(q − 0.5) above): cheap 10 lines (300 mV hum with harmonics still
    tears it), typical 3, studio 2.
  * Measured (NTSC 50 % grey, hum 150 mV 60 Hz): 63 black rows, h 0.966,
    slice_sync 10.5 ms → 0 rows, h 1.0, 3.3–5 ms (clean 4.4). Analog edge
    test 100 / 150 / 200 mV: h 0.85 / 0.67 / 0.61, top bend 4 / 20 / 36 px
    → 1.0, ≤ 0.5 px. ±100 mV 30 Hz square: 318 black rows → 7 (the luma
    clamp's settling after each step). Weak sync 0.2–0.64×: lock at frame
    1 in every quality (cheap was 32, typical 2–5). Tests
    `separator_follows_hum_and_dc_wander`, `weak_sync_is_sliced_at_once`.
  * Remaining: a 200 mV step exactly on a V sync (a 30 Hz square in phase
    with the frame) loses that field in both sync modes, before and after
    (TODO).
* Screen light (items 5, 6; `close_field`, `FieldLight`, `light`): every
  valid line is rendered once into the field's own buffer (`cur.px`, one
  row per line in `valid` order; the woven `frame` rows are copied from
  it) and lists what it lit: (row, line, weight). Lines between rows
  (analog V + `sub_line`): each line lights its row with 1 − |φ| and the
  neighbour it leans to with |φ| (|φ| ≤ 0.04: 1); all lines of the field
  add. Otherwise the row's last line (and the gap fill, now only in this
  mode). The snapshot sums this field's and the previous field's
  contributions per row (u32, weight × 256, clamped); rows lit by neither
  keep the weave, faded by age on a screen as before. Without sub-line, a
  row lit by both fields whose neighbours are lit too keeps only this
  field's line (an off-rate slip, not pairing). Replaces `own_w`, `spill`,
  `spill_w`, `spill_par`, `pair_active` (one spill per row, not
  normalised: 0.5 / 1.5 bands at every off-rate). il_pair 100: mean 65 →
  127 (rows 0 / 255); 240p 58 → 117; off-rate rows 0.49–1.55 → 0.94–1.07
  (NTSC / PAL, ±0.2 … ±3 %). APL is now the mean over the field's lines.
  Tests `paired_lines_keep_the_screen_brightness`,
  `off_rate_line_spacing_leaves_no_gap_rows` (6 rates × 3 modes).
* φ1 loop (`run_h_afc`; items 7, 27, 28, 29):
  * fast = Fast switch, or the coincidence detector out of lock (`afc_auto`)
    in every mode (was Normal only: Slow −3.5 % took 34 frames, ±4 % never;
    now 0–1 frame). Gated window only when Slow and in lock.
  * `afc_vbl` (new, default on): Normal uses the fast gain from 3 lines
    before each separated V sync (`vbl_trig`, pushed by the integrator
    with its delay, trimmed per line) to the first picture line
    (`row_base_half` half lines), with the normal static gain, unless the
    porch noise exceeds 28 % of the sync amplitude (TDA2579: S/N ≤ 19 dB
    after its input filter → slow / gated, no blanking switch). VCR 2 µs
    skew + 1.5 µs flag: top hook 4.9 → 2.2 px.
  * Static gain per constant: `afc_sens` (normal, 5), `afc_sens_slow` (2),
    `afc_sens_fast` (3 kHz/µs; TDA2579). Steady phase error 1 % off:
    normal : slow : fast = 1 : 2.5 : 1.67.
  * A gain switch re-shares the integrator so the frequency is continuous
    (`h_kp`: h_int += (kp0 − kp)·h_int / (kdc0 − kp0)); without it every
    return from the blanking switch left a 0.4 px slow transient at the
    top with the default 0.5 % H hold.
  * Causality: the line is emitted at the oscillator's own `t`; the
    correction `step` moves the next flyback (`h_t = t + step + period`).
  * Tests `slow_afc_catches_fast_while_out_of_lock`,
    `afc_fast_in_vertical_blanking_straightens_the_top`,
    `afc_corrects_from_the_next_line`, `afc_static_gain_per_time_constant`
    (helper `afc_lines`: synthetic pulses into `run_h_afc`;
    `stretched_run`: a time-stretched encoder signal).
* V oscillator (item 30): `v_free` param (97 % of the field rate at hold
  0, TDA1170 48.5 Hz for 50); `Cfg::v_free = v_free − v_hold`; `v_range`
  default 25 → 15 % (acceptance window at 0.89 of a field as before; 25 %
  with the higher free-run let noise trigger it from 0.82). Lock zone of
  the hold −3 … +12 %; `v_hold` range −15 … 40. A signal without V sync
  rolls at ~1.8 Hz (NTSC; was 7.5). Pull-in from a random phase takes up
  to ~30 fields (the slow roll into lock of a real set). Test
  `v_hold_pulls_in_on_both_sides` (80 frames: −2 / 0 / +8 lock, −5 / +20
  roll).
* Mains (item 25; `mains_at`, `mains`, `mrng`): random start phase and a
  frequency wandering by `il_mains_dev` (new, 0.1 Hz) rms, OU walk with
  60 s correlation. PAL il_hum 100: retrace spread 0 → > 20 samples. Test
  `mains_hum_moves_a_625_line_picture`.
* Separator quality's studio half (item 26): `inv_depth` (q > 0.5: 3 → 1
  sync amplitudes below the tip, never within 5σ porch noise; above:
  1.2 V over black or the same depth) — a noise gate holding the last good
  sample, 0.3 µs tail, through a power-of-two ring of gated samples (the
  box sums stay consistent; default quality: no ring, no cost);
  `vint_gate` (0 → 1 µs: the V integrator charges only after the pulse
  lasted that long; its trigger time takes it off). `min_w` stays 0.8 µs
  above 0.5 and the digital `miss_max` 8 (both made quality 1 worse in
  noise). Measured: white-noise jitter q 0.5 = q 1 (physics-limited);
  RF impulses 8000/s amp 8: h 0.952 / 0.932, 1 V loss → 0.967 / 0.950,
  none (digital / analog). Test `studio_separator_gates_impulse_bursts`.
* Labels (item 31): il_pair, il_noise, il_hum, sub_line say "analog V";
  afc_sens says "normal"; v_hold / v_range describe the new meaning.
  The v0.8.92 note on `count_h_pulses` said every 4th sample: every 2nd.
* `clamp_memory_removes_noise_streaks`: the adaptive clamp's step bound
  is 50 lines for now (findings item 10, clamp batch): it passed before
  only because the separator lost the sync after the test's 0.1 V step
  and the misplaced porch windows kept its step detector firing (and
  threw the clamp to 0.15–0.18 V).

Batch 2 (luma path, input clamp, AGC; findings items 10–12, 23, 32–37):
* Back-porch gate (item 35; `clamp_window`, used by `clamp_pass`,
  `clamp_level`, `decode_line_rgb_like`): keyed by the sandcastle burst
  key (from 2.7 µs after the sync's middle, 3.65 µs: TDA2579C; TDA3565
  clamps on that pulse), the clamp pulse from 1 µs into it (TDA4670's
  clamping-pulse delay; clear of the sync's trailing edge and ringing) to
  its end: 6.05 µs → whole subcarrier cycles (NTSC 9 = 2.51 µs, PAL 12 =
  2.71 µs: the burst inside sums to zero; US4811087 also samples over
  the burst; SECAM unrounded, its porch carrier is zero-mean), ending
  ≥ 0.3 µs before `active_start`. Before: after the burst only, NTSC
  0.8 µs, PAL 1.55 µs. The separator (`measure_levels`, `porch_sd`) keeps
  `porch_window` (its noise must not contain the burst), and so does the
  adaptive clamp's noise variance. A first try with the whole burst key
  (from 5.05 µs) read the tail of the sync edge on a slow / ringing
  porch. RF 20 dB streak SD (row means): NTSC 7.45 → 4.29 (τ 3) / 3.56
  (τ 5), PAL 3.64 → 3.62 / 3.02.
* `clamp_tau` default 5 → 3 lines (item 36): a keyed first-order loop
  attenuates hum by ~1 / (2π f τ): 60 Hz −18 → −23 dB, 50 Hz −20 → −24 dB
  (0.2 V p-p hum: 8.8 → 5.6 codes p-p NTSC, 6.5 → 4.0 PAL); with the
  wider gate the snow streaks stay at the old level on PAL and drop on
  NTSC (2 lines: hum 3.8 / 2.2 but PAL streaks 4.27, worse than before).
  No datasheet gives a consumer clamp's loop time constant; US4811087 (a
  transmission clamp) aims at 40 dB of hum reduction and calls a hard
  clamp's streaks at 20 dB S/N "clearly visible".
* Adaptive clamp (item 10; `clamp_pass`, `ClampState::hold`, `duty`):
  US4516042's transient detector only blocks the noise detector's input
  for a short fixed time (here 2 lines) and its duty-cycle override passes
  it when it fires on > 25 % of the last 16 lines; the clamp's time
  constant is always the noise-set one (before: a "step" — any reading
  4σ/√(n/2) + 3 % sync off — took the fast constant: single noisy lines
  threw the clamp, the rest of a real step then decayed at the slow one).
  RF 20 dB, clamp_nf 1: mean 109.1 → 122.9 (fixed 123.3), 8-row blocks
  > 8 codes off 188/240 → 0, streak SD 7.50 → 2.24; RF impulses 1000/s:
  rows > 8 off 104/1440 → 2 (default 32 → 18). A 0.1 V step in 0.02 V
  noise now takes ~58 lines (20 → 90 %; τ = 3 + 97 × 0.28): that is the
  patent's trade-off, so `clamp_memory_removes_noise_streaks` asserts
  40–85 lines for that case and ≤ 16 lines without noise (11; TODO 8
  resolved: the 16-line bound holds where the noise lets the clamp be
  fast). Test `adaptive_clamp_is_not_thrown_by_one_line` (+0.3 V on every
  37th line's porch: fixed clamp's largest excursion ~0.1 V, adaptive
  < 0.01; before the adaptive one jumped like the fixed one).
* Sync-tip clamp (items 11, 23; `tip_self`): self-keyed — the lowest 1 µs
  box mean (and its variance, the adaptive clamp's noise) over [picture
  start − 1.25 lines, picture start): at any line rate within ±25 % it
  holds a sync tip, locked or not (a 1 µs running sum over 4-sample block
  sums, refined to the sample within ±4: ~0.6 ms per PAL frame, only with
  clamp = 1; a per-sample running sum cost 1.6 ms). The clamp level is `tip − sync_level / agc_at(t)`:
  decode is (x − clamp)·agc, so the AGC'd tip lands at the nominal depth
  (before: `tip − sync_level`, black moved by (1 − 1/agc)·sync). Grey
  scale with AGC, gain 0.5 / 1.5 / 2: 0/0/0/45/96/147, 39/90/…,
  58/109/… → 3/54/105/156/207/255 at every gain. Torn picture (line
  rate −7 %, `SYNC/syn_m7.json`): mean 0.5 → 146 (locked 175: the
  blanking bars cross the picture; back porch 46 → 57, AC 102). Test `sync_tip_clamp_holds_without_h_lock`.
* Video AGC (item 12; `agc_span`, `agc_log`, `agc_gain`, `agc_at`,
  `LineParams::agc`, new param `agc_tau`, 10 ms): `measure_levels` feeds
  every H pulse's porch − tip into an RC of `agc_tau` (a reading limited to
  ½…2× the stored one; the first pulse charges it) and logs (time, gain);
  each line takes the gain after the last H pulse before its 0H (decode,
  burst / ACC `gk`, SECAM ident, VIR, VBI white). `agc()` (the current
  state) is left for the adaptive clamp's noise reference. Before, every
  use read `blank − tip` at the block's end. NTSC flat 50 % with AGC pulses
  + end-of-field back-porch pulses: 130 → 106.7 (−18 %) → 128.8 (−1 %;
  top of the field 128.0, bottom 129.9); PAL 111.5 → 129.1. A 0.8 / 1.2
  gain square at the field rate (`LUMA/gainstep.json`): one gain per
  field → a gradient through each field. Not frozen in the vertical
  interval (the SAA7114's digital AGC is; a keyed analog AGC is not —
  copy-protection pulses act on it, gradually). Test
  `sync_agc_keeps_black_and_moves_gradually`.
* Luma anti-alias (item 32; `dsp::sinc_cut`, `build_sinc`,
  `Decoder::sinc_y`): the luma (and component / RGB) resampler to the
  13.5 MHz pixels is the 10-tap Kaiser sinc time-scaled to cut at
  `pix_rate / fs` of the source Nyquist (tables leaked once per cut-off,
  same cost). PAL 4fsc: 5 MHz −0.5 dB, 6.75 −6, 8.5 −26 dB; NTSC 4fsc
  (c 0.943): 5 MHz −0.13 dB, 6.75 −3…−10 dB. PAL S-Video sine 7.5 / 8.0
  / 8.5 MHz → alias amplitude 22.7 / 21.1 / 17.9 → 6.5 / 3.6 / 1.5 codes;
  NTSC 7.0 MHz 15.3 → 10.7 (a 10-tap kernel has no room for a steeper
  edge 0.4 MHz below 4fsc's Nyquist). Test
  `sinc_cut_does_not_fold_above_the_output_nyquist`; the 4 MHz flatness
  test still within 0.6 dB.
* Component peaking (item 33; `decode_line_rgb_like`): Y is fetched with
  the peaking filter's margin and peaked (the detail has no DC: before
  the clamp = after). RGB: no peaking (inserted after the picture
  improvement, TDA3505 / TDA4580). `y_delay`: no effect on either,
  documented. Test `peaking_on_component_not_rgb`.
* Labels / groups (item 34; keys unchanged): `clamp`, `clamp_tau`,
  `clamp_nf`, `clamp_tau_max`, `ac_tau` moved (in the list too, so the
  editor shows them under one heading) to *DC restore / ABL* and say
  "input clamp" / "Input coupling … (DC restore: None)"; `dc_ratio` "(to
  the tube)", `dc_tau` "Tube coupling time constant (DC transmission <
  100 %)", `dc_ref` names both couplings it sets.
* AC coupling start (item 37): the first field charges the capacitor to
  the wires' mean over the field-long stretch ending at its last line
  (`win_stats`, from `buf_start` at the latest), V sync included; before,
  the timebase lines' means (no broad pulses): 100.7 at frame 2 vs 103.0
  steady → 102.4 (τ 100 ms: the field-to-field ripple), ac_tau 3 s 103.0
  from frame 2 (was 100.8, 102.4 after 120 frames). Test
  `ac_coupling_starts_charged`.
* Regression (212 patches, 13 SDR): 208 + 13 pictures change (the gate,
  τ 3, the anti-alias on every system); the chain hash changes only
  where a Decoder module or a standards converter sits in the chain;
  no lock / colour status changed; median mean-abs difference 0.17
  codes. Largest: `eq_r_*` (a strong EQ tilts and rings across the porch:
  the earlier gate reads a different black, PAL +24 codes) and the SDR's
  FM-TV demo patches (RX 1 with a 0.1 MHz opposite-band cutoff leaves a
  porch rising 0.13 → 0.33 V: ~27 codes brighter), `vcr_r_*` in search
  (torn fragments; PSNR unchanged). Decode time unchanged within the
  machine's noise (default path).

Batch 3 (colour path; findings items 1–3, 13–22, 39, 44, 45):
* Burst PLL (items 3, 15; `apc_coeffs`, `Cfg::apc_kp/ki/eps/g`,
  `line_params`): a passive lag-lead fed by a gated voltage-output
  detector, per line: the capacitor W (rad / line) charges toward G·pd
  (W' = (1 − eps)W + ki·pd, G = ki / eps = `apc_dc`), the R2 drop steps the
  phase by kp·(pd − W/G), between bursts the VCO runs at W. Locked off
  frequency the capacitor holds it: static error Δω·T/G and no hue ramp
  (the old form stepped kp·pd every line and ran the VCO off by that:
  3.3° ramp at 100 ppm, gain 1). Characteristic z² − (2 − eps − kp − ki)z
  + (1 − eps − kp); `apc_coeffs` places its poles where a continuous loop
  of damping ζ maps, radius √(1 − burst_lock) (ζ ≥ 1: two real poles);
  if the static gain is too low for that speed (kp' < 0) a plain lag
  filter (kp' 0, eps = kp, ki = kp·G), still stable. Before, ki = (kp/2ζ)²
  went unstable above ki = 4 − 2kp (gain 1, ζ 0.3: colour killed, or a
  ±14° line-alternating hue; now row hue SD 0.68° as default) and ki ≥ G −
  kp dropped the integrator (gain 0.5, 20 Hz/°, 100 ppm: −11.9° with a
  5.3° ramp → −17.6°, no ramp; label 17.9°). Tests
  `burst_loop_is_stable_at_every_setting`,
  `burst_loop_static_gain_without_ramp`.
* PAL APC (item 1): the detector's reference is switched ±45° with the
  V-switch flip-flop (`pi`, `pq`), so the loop sees the mean burst phase.
  Real sets (US4133002) feed the swinging burst to the detector and the
  loop filter averages its fH/2 component (that component is the ident);
  a per-line loop cannot average within the line, and its proportional
  step followed each line's own burst (the line's reference taken after
  its own update): a fixed hue / saturation error the delay line cannot
  cancel. The switched reference gives the averaged loop's result (same
  mean, no ripple). EBU bars PSNR 25.5 / 21.4 / 16.4 (gain 0.1 / 0.3 / 1)
  → 26.0 at every gain; hbars at gain 0.5 sat 103–128 % / hue up to +14° →
  99.6–100.3 %, ±0.4°. Only while the ident confirms the flip-flop
  (`pal_id > PAL_ID_FLIP`, `pal_sw_ref`); otherwise the loop reads the
  plain burst, swing included (the averaging loop, as before): a first
  version switched always, and a flip-flop out of phase then saw the
  burst ±90° alternating — zero mean at any oscillator phase — so the
  oscillator could rest 90° off with the ident at 0: `procamp_*_PALBG`
  came up with the colour killed for good. Tests
  `pal_burst_loop_ignores_the_swinging_burst`, `pal_loop_locks_from_any_start`.
* Missing burst (item 13): `PD_OFFSET` is the detector's phase imbalance,
  a share of the burst (`PD_OFFSET · |burst|`), not a DC integrated on
  burst-less keyed lines; no swing half is left in the integrator.
  `PALS/nob_ntsc.json`: −4° (default) / −20° (gain 0.5) → 0 / 0; PAL-M
  gain 0.5 jump ~160° → 0. `PALS/nob_pal.json` (PAL-B/G) still drifts
  +30° in the lower half: there the syncgen's burst flag ends ~0.5 µs
  (since v0.8.137, its H at 0H: ~0.2 µs) before the encoder's 10-cycle
  burst, and the gate reads that cut tail
  (7 % of the burst, its phase +31° off from the hard cut's spectrum);
  the loop follows the only burst it gets, as a real one would (gain
  0.01: 2°). With the burst fully removed (test
  `missing_burst_holds_oscillator_and_ident`) PAL holds within 0.5°.
* PAL ident (items 2, 14; `pal_id_tau`, new param 10 ms, was the fixed
  0.5 ms; `PAL_ID_FLIP` 0.02 → 0.05): the flip-flop toggles every line
  unless the ident reads below −0.05: then it is held for that line (the
  next correct reading lifts it back over the level: the step up from
  −0.05 is larger than the step down). The ident is no longer negated on
  a flip (that rectified a slow beat: |cos| ≈ 0.64, colour on with beat
  colours). Unheld oscillator (100 ppm, hold 300 / 50 Hz; sc_off 300 /
  hold 250; PAL-M): burst 40–65 mV colour on → colour off every field.
  No burst + 0.1 / 0.2 V noise (`chroma_avg` 0): 26–49 V-inverted rows a
  field → 0. In noise without burst the detector's noise output random-
  walks the oscillator (a fast loop far): realistic, the killer is the
  set's answer. Test `unheld_oscillator_kills_the_colour`.
* ACC alignment (item 17; `Track::acc_r`, `acc_cal`, `burst_nom`): the
  averaging ACC's nominal reading is the same filter run on the
  standard's burst pattern (`burst_nom`, per line number, Bruch blanking
  averaged over the frame parities; the line number from the half-line
  count since the first broad pulse, as `VbiMonitor`) on the lines keyed
  here, its mean over the last field's picture lines (fixed for the
  field: the ACC still ripples through the V interval). Before, the share
  of lines with burst (`burst_share`, now only the first alignment):
  coincidence keying holds the broad / equalising lines instead of
  averaging them as 0. NTSC analog sync + coincidence keying 0.988 →
  1.004 (others 1.004–1.005), acc_tau 0.1 ms after a ×0.5 burst / chroma
  step 0.965 → 1.002. Test `acc_alignment_follows_keying_and_speed`.
* Phase-blind ACC (item 22; `env`): the *Average* / *Peak* detectors read
  the burst's envelope cycle by cycle (each cycle's vector magnitude,
  averaged), not the vector over the gate. Colorstripe (encoder: the burst
  inverted from cycle 2.5 of 9 on 2 of 17 / 4 of 21 lines; the gate reads
  those bursts at −0.67) moves only the synchronous ACC: ×1.24 / ×1.45
  (kept: US7545937 — synchronous ACC loops are gain-modulated by
  colorstripe, "horizontal stripes of oversaturated chrominance", a long
  ACC time constant leaves a mean over-saturation; US6327422: "a
  conventional television receiver produces a normal color picture" —
  i.e. no hue bands; the hue is unchanged here); average detector 1.061 →
  1.010, peak 1.003 → 1.003. Test `colorstripe_moves_only_a_synchronous_acc`.
* VIR (item 16; `vir_range` ±6 dB, `vir_hue_range` ±45°, new params;
  `vir_update` clamps to them; was 0.25…4 / any hue): US4344083 gives a
  ~90° phase correction range; no source gives the gain range (±6 dB = a
  colour control's span). US4400742: a VCR's playback comb has no line
  correlation on the VIR line and leaves its chroma −6 dB ("a color
  television receiver with VIR control cannot reproduce the correct
  saturation and hue"; US4199779 the same from the VTR side). So VHS + VIR
  stays ×1.95 (within ±6 dB: realistic); a −12 dB reference now gives ×2
  (was ×4). Test `vir_correction_is_limited_to_its_range`. (TODO 8: VCR-
  side VIR re-insertion.)
* SECAM chroma bandwidth (item 18; `set_params`): the 41-tap colour-
  difference low-pass's cut-off is bisected until `fir_mag` is −3 dB at
  `chroma_bw` (a windowed sinc is −6 dB at its cut-off). End-to-end at
  0.82 / 1.09 / 1.36 MHz: 0.68 / 0.38 / 0.14 → 0.75 / 0.48 / 0.21 (PAL
  0.84 / 0.59 / 0.27; both include the encoders' own low-passes). Test
  `secam_chroma_bandwidth_is_minus_3_db`.
* Luma delay line (item 19; `luma_comp`, `y_comp`, `y_net`): the
  composite luma path's delay — a smooth step (tanh, 0.2 µs) through the
  causal notch FIR, or the ceramic trap + roll-off resonators, where it
  crosses ½ — recomputed when the luma path changes (`y_comp_key`); combs
  have none (luma = composite − zero-phase chroma). Subtracted from
  `y_delay` on composite (S-Video: none). Chroma − luma (ns, `ptim.py`,
  mean): PAL composite −31 → −14 (S-Video −5), SECAM −32 → −2, PAL yc 2 /
  3 −73 / −85 → −2 / −8. Unit test (edge vs S-Video): within 7 ns on PAL,
  SECAM, NTSC, notch / no-trap / ceramic trap. Test
  `luma_delay_line_matches_the_luma_filters`.
* Fast killer status (item 20; `color_share`, new status field): colour
  on when any picture line is coloured, the share of those lines (status
  text "on (93 % of lines)"). PAL fast killer at 90 %, 0.05 V noise:
  "off" with 568 / 576 rows coloured → on, share ~0.93. Test
  `fast_killer_status_reports_the_coloured_share`.
* Killer defaults (item 21): `killer_hyst` 0 → 3 dB (TDA3565 colour off
  3.2 V / on 3.5 V on the ACC / killer pin), `killer_delay` 0 → 2 fields
  (US4133002's RC killer, ~500 ms, never passes a single field). Grey in
  0.3 V noise: one field colour on in 10 → none (burst −0.013…+0.016 V
  per field). Test `killer_ignores_noise_fields`.
* Component / RGB colour present (item 39): 16-pixel blocks with mean
  |U, V| > 1 % of white, at least 4 and 0.2 % of the blocks (40 × 40 red
  logo on grey: none → present; grey: none). Test
  `component_colour_presence_finds_small_areas`.
* Status burst (items 44, 45; `burst_amp`, new `burst_phase`): the
  magnitude of the burst's vector average over the field's picture lines
  against the oscillator (PAL: against the switched reference) and its
  phase; `burst_text` adds the phase when > 20° off. SECAM: the rest
  carrier unlimited, signed by the ident (phase 0 / 180). NTSC hold 200 /
  sc_off 205: −130 mV → 44–142 mV; SECAM ×0.5 / ×1 / ×2: 42 / 81 / 83 →
  41 / 81 / 163 mV. Test `burst_status_is_a_magnitude`.
* `colour_text` returns a `String` (the share).
* Regression (212 patches, 13 SDR): 208 + 13 pictures change (the luma
  delay line moves every composite edge by 0.3–0.5 px; PAL / NTSC loop and
  ACC alignment); the chain hash changes only where a Decoder module or a
  standards converter sits in the chain (12); no NOPIC / NOHASH, no lock
  lost. Median mean-abs difference 1.6 codes (NTSC 1.4, PAL 3.0, SECAM
  2.4); the largest are fine-detail pictures where the half-pixel luma
  shift shows (`noise_d_NTSCM` 13.6 codes, mean unchanged; `vcr_r_*`
  7–12; `osc_*_SECAML` 6.4). `rf_r_PALBG` (30 µs echoes with phase, ICPM):
  colour +15 %, PSNR 12.09 → 12.58 dB (the ACC reads the mean-phase
  burst). Colour status: `eq_r_SECAML` (a strong EQ leaves the SECAM ident
  at ~16 % of nominal, near the threshold) is still off at frame 6 with the
  3 dB / 2-field killer (on from frame 7). Decode time unchanged within
  the machine's noise (PAL 16.3–16.9 → 15.9–17.7 ms, NTSC 10.9–13.0 →
  10.3–10.5, SECAM 18.0–18.8 → 16.9–18.9).

Batch 4 (VBI presence, inputs, presets, harness; findings items 8, 9, 38,
40–43, 46, 47, and the SDR demo black level):
* Captions (item 8; `vbi/cc.rs` `slice_line`, `feed_line` takes the
  nominal white). The run-in qualification of a line-21 decoder: the
  6-cycle 32·fH least-squares fit must hold ≥ `RUNIN_COH` (0.15) of the
  window's AC power (white noise ≈ 0.01, 20 dB CNR captions 0.3–0.5,
  clean 0.9), the two halves' fits agree in phase within `RUNIN_DPH`
  (±60°), amplitude ≥ `RUNIN_MIN` (0.08 of nominal white, −10 dB) and the
  pedestal (mean − blank) 0.4–2 tone amplitudes; start bits 0, 0, 1
  (7.25 T added). Only a pair with both parities good resets `since_wave`
  (valid data holds off the 1.5 s erase). Before, any line with a fitted
  amplitude ≥ 10 mV passed and 1 in 8 of plain noise reached the
  roll-up memory. NTSC + RF without captions: CC "0 %" / noise characters
  at CNR 30 / 20 / 10 → None; with captions CC 100 / 81 / 50 % at 30 / 20
  / 15 dB as before (10 dB: 0 %, was 21 %). Test `cc_noise_not_data`.
* Teletext (item 9; `TtxLine::NoFraming`, `VbiMonitor::feed_line`): a
  run-in without framing code 0x27 is no packet (as no data); `ttx_hits`
  counts framing-confirmed frames; a line's packets count once it is ≥ 2
  (a framing code in this and a recent frame: a chance 0x27 in noise is
  1 in 256 run-in look-alikes). PAL-B/G / I / N, SECAM-L + RF without
  teletext, CNR 35: "Teletext 0 %" in 44 / 25 / 54 / 26 of 60 frames → 0;
  with teletext CNR 20: 28 % → 46 % (false lines gone). Test
  `teletext_noise_is_no_service`.
* TV Composite out "VBI data" (item 38): `Decoder::want_vbi` /
  `vbi_pass` (per frame line: field stamp, one line resampled onto the
  sample grid with 0H at `lead`, band-limited sinc, `(x − clamp)·agc`),
  filled by `store_vbi` from every row < 0 (and 625 line 23) in
  `close_field` (its own list: `sel` stops 2 rows above the picture).
  `Encoder::vbi_pass` + `splice_vbi`: normal blanked lines (HSync + no
  pulse, no picture; 625 line 23 up to its picture gate at H/2 + 6.6 µs)
  between burst end + 0.5 µs and the front porch (H − 1.5 µs), 0.2 µs
  raised-cosine fades: sync and burst stay the encoder's. `Tv::process`
  turns the encoder's own VBI generators off always and hands over the
  lines received in the last 4 fields. A real set's CVBS / monitor out is
  the demodulated video (SCART pin 19 feeds the VCR: teletext, VPS, WSS
  are recorded); the patch's TV re-encodes its decoded picture, so the
  VBI is passed the way a frame synchroniser's "VBI pass" does. The
  inner-TV preset (`tvout_vbi.json`): main TV caption "NTSC SYNTH - REAL
  TIME COMPOSITE VIDEO" (the encoder default) → "HELLO WORLD" (the
  source's); PAL teletext 100 %, VITC passes. Test
  `vbi_passed_on_to_composite_out`.
* Presets (items 40, 41; `preset::apply_json` now returns the warnings):
  `c.dec` starts from `decoder_params()` and the display set from its
  defaults (a preset defines them fully); saves carry
  `"tv_settings_in_nodes": true` — then the TV node wins and "receiver"
  is ignored for it; without it (older presets) only the keys
  "receiver" names override the main TV's node (`lvy2.json`,
  `"receiver": {}` with the node at input 1: input 0, black → input 1,
  locked). `"system"` goes through `System::parse`; an unknown one keeps
  the system and returns a warning (app: in the load message; simtest:
  `warning:`). Test `receiver_keys_and_system_names` (the old-preset test
  removes the mark).
* Open Composite jack (item 42): `Block::video_open` (set by the engine
  for the main TV / other TVs / no TV, and `DecoderM::decode_io`);
  `feed_block` reports bit 0 for Composite; `open_pins` names
  "Composite: Video not connected". Test `open_composite_jack_reported`.
* Receiver-tab hint (item 43, main.rs): per case — composite open: no
  signal; sync pin open: free-running, torn rolling picture of the other
  pins; Y alone: monochrome; colour pins open: colour absent.
* simtest (item 46): the PSNR is computed from the picture written to
  `--out` (the screen with `--screen`).
* Source framing for still images (item 47): the framing settings are
  copied before the file opens (`Source::process`; with the auto-crop
  size found so far), so `--set src.mode` / a preset's node opens in that
  framing (720×480 white: rows 27–453 in Fit / Fill / Stretch → 27–453 /
  0–479 / 0–479). `Feeder::follow_framing` reloads a still at once (no
  0.4 s rest), from 0 s (a later position gave "ffmpeg decoded no
  pictures": stills never re-framed after the first second) and waits
  ≤ 1 s for it: `--at 3 src.mode=1` shows on frame 4.
* SDR positive-modulation AGC (extra item 54; `TV_AGC`, per-RX
  `rx{r}_tv_agc`, appended after the stereo settings, in the channel
  keys). The demo presets (the user's SDR showcase: RX 1 L′, 0.1 MHz
  opposite band, tuned 129 kHz above V1's carrier) decoded 27 codes
  brighter after batch B's clamp gate, but the cause was the SDR: its
  positive AGC took each line's white peak over ~20 lines as white, so a
  50 % grey field came out at 0.72 V (white) with the porch lifted to
  0.4 V, and a dark picture was lifted further (the TV's gate then read a
  tilted porch). Real positive-modulation IFs use a gated back-porch
  (black-level) detector, fast, picture-independent (US 5272531; TDA9812
  black-level detector) or a peak-white detector with a very long time
  constant. Default now "Black level": per line the lowest 16-sample box
  is the sync tip, the porch 0.5–4 µs after its end (from the whole
  envelope: a sync near the line chunk's end reads into the next) gives
  white = porch / (0.02 + 0.98·x_blank); lines whose porch is not > 4×
  the tip (broad pulses) hold. "Peak white": the old detector with a
  0.5 s decay. Negative modulation unchanged. The 0.1 MHz opposite-band
  cutoff is a software-SDR choice (no analog IF had so steep a Nyquist
  flank), kept: with the carrier just outside the slope the porch still
  tilts ~0.1 V (realistic for that mistuning); retuning to 3.956 MHz or
  0.75 MHz lets the AM station 0.37 MHz above in. The presets are left as
  they are. SDR patches (PSNR / mean, flat 50 % field reference 130):
  show_bars & co. 10.5 dB / 204 → 34.2 dB / 131; nospur 36.8, v_clean
  37.0; bars (lite_m) mean 117 → 96 (reference 96).

Batch 5 (other modules; findings items 48–53):
* Encoder colour-difference pre-filters (item 48; `encoder.rs`
  `chroma_firs`, `dsp::lowpass_kaiser`). The windowed-sinc `lowpass(fc)`
  is −6 dB at fc, so `lowpass(1.3e6)` / `lowpass(0.5e6)` were 6 dB down at
  the band edges the standards protect (I −4.2 dB @ 1.2, −6.0 @ 1.3 MHz vs
  FCC 73.682(a)(20)(iii) "< 2 dB at 1.3"; Q −2.8 @ 0.4 vs "< 2"; PAL /
  SECAM −6 dB @ 1.3 vs BT.470 "< 3 dB" / "≤ 3 dB"). Now: NTSC I and the
  525-line PAL-M U/V 1.7 MHz Blackman 41 taps (−1.0 dB @ 1.3, −85 @ 3.6);
  Q Kaiser β 5, 0.55 MHz, 81 taps (−1.1 / −3.8 / −9.1 dB @ 0.4 / 0.5 /
  0.6; a Blackman of that length is too gradual for the 200 kHz-wide
  mask); 625-line PAL U/V and SECAM Dr/Db 1.65 MHz (−1.95 dB @ 1.3, ≈ −80
  @ 3.5–4). Same tap counts (no cost). `Standard::chroma_bw_wide` (the
  nominal 1.3 MHz, also used by the cable model) is unchanged. Test
  `encoder::tests::chroma_prefilters_meet_the_standards`.
* TBC velocity compensation (item 49; `tbc.rs` `Tbc::render`). A
  colour-under deck's playback chroma is crystal-stable while its line
  rate follows the tape / drum speed, so after the line-locked write side
  the burst phase steps steadily from line to line (measured on a VHS
  deck: mean +0.69 rad ≈ 40°/line, ±0.30 rad). The compensator refused
  steps over 1.2 rad (3.8 % of the lines) and rotated those lines by
  their own burst only: the full step remained as a hue ramp to the
  line's right end (up to 60–80°), which a comb decoder turns into
  hanging dots. Now the step is taken whatever its size (wrapped ±π), as
  a velocity compensator interpolates between successive bursts; a line
  whose next burst is unusable (last line before the equalising pulses,
  dropout) carries the previous line's velocity instead of none. VCR +
  TBC, EBU bars, `ebu.py` Ydots: comb 0.040 → 0.018, notch 0.021 →
  0.018 (VCR alone 0.017 / 0.019); `linephase.py` on field100.png: lines
  with picture chroma > 10° off their burst 25 → 6 (VCR alone 5), hue of
  the bars +0.7…+1.6° → −0.1…+0.3°. Test
  `tbc::tests::velocity_compensation_takes_large_steps`.
* VCR tape colour "Same as output standard" (item 50; `decks.rs`
  `TapeColour::from_choice(i, std, rec_div4)`, `Vcr::ensure` and the old-
  recording deck). Choice 0 meant `native(std, false)` = MESECAM on SECAM
  whatever the record deck, while a single-standard play deck decodes its
  own native system (deck type has priority): a ÷4 deck pair (rec = play
  = "SECAM ÷4 deck") recorded MESECAM and played ÷4 → no colour. Choice
  0 is now the record deck's native system (`secam_div4`: the French ÷4
  deck and the multi-standard deck record ÷4). SECAM-L mg_576.png,
  rec = play = 7: colour off → on (identical to tape_colour = 4). The
  regression patch `vcr_r_SECAML` (rec multi-standard, play ÷4) now has
  colour. Test `vcr::tests::same_as_output_follows_the_record_deck`.
* Switcher vertical-interval data (item 51, confirmed; `switcher.rs`
  `Rc::line` / `line_av`, `vbi_win`, new choice `vbi_mode`). In studio
  mode the blanked lines were copied whole from A, so with B on air A's
  captions / teletext / VITC / WSS went out. Vision mixers replace the
  whole blanking interval from the reference ("VBI information will not
  normally pass through a vision mixer", videokarma.org thread on
  production switchers), and black burst carries no data; VI-pass /
  master-control switchers pass the programme source's lines. New
  parameter "Vertical-interval data (studio mixer)" (appended):
  *Programme source* (default) — the data window (0.5 µs after the burst
  to 1.5 µs before the line end of H-sync-only lines, and 625-line line
  23 up to its picture half, 0.2 µs raised-cosine edges, as
  `Encoder::splice_vbi`) comes from B once a cut is taken or a mix /
  wipe / NAM has completed (T = 1), from A under a key; *Blanked* — 0 V
  in that window (A's sync and burst stay). Mode "A (bypass)" stays a
  true bypass. cchello.json, mode B: CC "NTSC SYNTH - REAL TIME…" (A's)
  → "HELLO WORLD" (B's, as in pass-through mode); Blanked: no CC. Test
  `switcher::tests::vbi_data_follows_the_programme_source`.
* U-matic low band teletext (item 52, confirmed; `format.rs`). Re-measured
  after batch 4: the receiver still counted 96–97 % packets, an
  independent slicer (run-in, framing, Hamming, odd parity of bytes
  13–44) 199/219 good addresses and 0.10 parity errors per byte. The
  format's luma bandwidth was 3.5 MHz, out of scale with its resolution
  (250 TV lines: Sencore format table, Sony VO-9600 low band; VHS 240
  lines is 3.0 MHz here) — teletext needs ≈ 3.5–4 MHz (EP0123959). Now
  3.2 MHz (≈ 78 TVL/MHz): no teletext (like VHS and Betamax), S-VHS
  still 100 % (2 % of lines with a parity error).
* VCR search VITC (item 53, not changed). Forward Search is the
  constant-lag model (`deck.rs` `geom_tape`: field s reads tracks s−N …
  s−1): the deck records live and has no tape ahead of the record head,
  so a true ×N forward read is impossible (Shuttle +3, the moving-tape
  model, runs into the recording point and averages 1× in a ±3-frame
  zigzag). In the constant-lag model every band of the picture plays at
  1× with its own lag; the VITC on the top lines reads track s−N and
  advancing at 1× is consistent with that, reading cleanly because the
  head starts each field on track centre. Reverse search shows the VITC
  running backwards at ×N with cut-backs. Documented (README, TODO 12).
* Regression (212 patches vs batch 4): 203 changed, all through the new
  encoder pre-filters (every coloured composite); no lock / colour-on /
  H-lock status changed anywhere; lowest picture PSNR vcr_r_SECAML 15 dB
  (now records ÷4: different tape content; still unlocked, reverse search)
  and sync_split_* 28–29 dB (sync-derived pattern whose edges move with
  the encoder output); the rest ≥ 35 dB. All 13 SDR patches changed
  (encoder). Decode / patch time unchanged.

### Notch width default (after release, owner report)

* Hard hanging dots (a line-alternating checkerboard ~10 px wide) at
  every colour edge on the default Notch, e.g. yellow → cyan on the bars;
  v0.8.91 had none. Cause: v0.8.92's 4th-order band-stop at `notch_bw`
  0.6 MHz is only −5 dB at ±0.5 MHz, so the chroma sidebands of a colour
  edge stay in the luma; batch 5's wider encoder I / U / V filters
  (1.7 / 1.65 MHz) added more sideband energy. Line-alternating energy
  over ±12 px of that edge (simtest bars, NTSC): v0.8.91 90, v0.8.92 236,
  batch 4 267, batch 5 299; `notch_bw` 1.0 → 189, 1.2 → 149, 1.5 → 103.
* Default `notch_bw` 0.6 → 1.0 MHz: ±0.5 MHz ≥ 12 dB down (US4677462's
  trapped band), chroma extracted over ~2.6–4.6 MHz as a notch set's
  2.5–4.5 MHz (AN9644); luma −3 dB at ~2.6 MHz NTSC. Some residue at a
  sharp colour edge stays: a real notch set shows it too.

## v0.8.92: receiver fixes
* Input connector (item 17): `Decoder::feed_block` always decodes the
  selected connector; a pin with no cable is fed as 0 V (missing
  sync-carrying wire: zeros through `feed`; missing auxiliary wire: zeros
  appended to its `aux` buffer). No fallback to the Composite jack.
  `DecoderStatus::input_fallback` is replaced by `input` (the selected
  connector) and `input_open` (bitmask: bit 0 the sync-carrying pin,
  bits 1, 2 the others); `DecoderStatus::open_pins()` gives the text the
  Receiver tab shows ("S-Video: C not connected"). The TV module, the
  Decoder module (`DecoderM::decode_io`) and the pipeline all go through
  `feed_block`. An input change also erases the caption memories.
* Teletext monitor (item 18): `teletext::check_line` no longer gates on
  absolute levels (mean / σ / near-blanking / above-white against the
  nominal white). A line carries data when the least-squares Rb/2 tone
  over the run-in holds ≥ `RUNIN_COH` (0.5) of the window's AC power and
  is above `RUNIN_MIN` (0.03 of nominal white); then framing code +
  Hamming decide Ok / Bad. `VbiMonitor::ttx_hits` (per line, +1 per frame
  with a run-in, −1 without, 0..=4): a line with ≥ 2 that shows no run-in
  counts as a lost packet. The receiver feeds VBI lines only with V
  locked (`VbiMonitor::unlocked` forgets the history). VITC presence
  threshold 0.3 → 0.1 of white (the sync-pair check decides).
* Captions (item 30): `CcDecoder` erase rules (47 CFR 15.119(f); times of
  the Zilog Z86229): `since_wave` (no valid line-21 waveform) ≥ `loss_s`
  (param `cc_loss`, 1.5 s) or `since_data` (no non-null pair for data
  channel 1) ≥ `erase_s` (param `cc_erase`, 16 s, 0 off) erase both
  memories; `erase()` on an input change. `end_field(dt)` runs from
  `close_field` for every field before the `sel.len() < 4` early return,
  with the field's own duration.
* simtest (items 39–42): PSNR against `pattern::test_image(src.pattern)`
  (still patterns, Source without a file); `Standard` built after the
  preset is loaded; `--sys` via `System::parse` (labels, short forms,
  unique prefixes; error lists names) and overrides a preset's system;
  linear patch without devices cables `--enc outputs` into the TV;
  `--screen`: `Sim::want_screen` makes the receiver a screen
  (`dec.screen`) and keeps the last `fields_out` picture after
  `weave_frames` in `Sim::screen` (live: the last field the stand-in
  display took). TV Composite out / Decoder R, G, B stay on `dec.frame`
  (decoded picture through a frame store, no phosphor fade; documented).
* Sync / deflection (items 3, 4, 19, 20, 27, 28, 29, 34, 35):
  * `run_h` starts the timebase, then `run_h_ideal` (digital: nearest
    pulse within ±6 % of a line, the line starts on it, period += ¼ of the
    error, snap to the next H sync after `miss_max` empty windows; no AFC
    params) or `run_h_afc` (analog φ1 loop). `run_h_afc`: per line the
    error e = Σ over the pulses within ±½ line (±`PD_GATE`/2 = 3.75 µs in
    Slow while in lock) of min(w/hsync_w, 1) · saw(d), saw = linear
    ±`PD_LIN` (6 µs) then back to 0 at ±½ line; broad pulses skipped.
    kp = h_lock × (afc_slow_x | 1 | afc_fast_x; fast also in Normal while
    `h_fast` with `afc_auto`), ki = kp²/4 (double pole 1 − kp/2: time
    constant 2/kp lines), leak = ki / (kdc − kp) with kdc = afc_sens ·
    T_line² (static gain); `h_int` (integral, period offset) and the
    phase step kp·e together within ±`h_range` · period. Coincidence:
    nearest non-broad pulse within ±hsync_w/2; `h_coin` += (c − h_coin)/64;
    `h_fast` below `COIN_LOST` 0.5, cleared above `COIN_LOCK` 0.8. The
    line list's flag (status `h_lock_ratio`, killer keying) is that
    coincidence in analog, "started on a pulse in the window" in digital.
    `SyncPulse::w` (width at the slicing level) added.
  * New params (defaults): `h_range` 5 %, `afc_sens` 5 kHz/µs, `afc_auto`
    on, `v_range` 25 %, `il_mains` Auto. Changed defaults: `h_lock` 1 →
    0.14, `h_hold` 0 → 0.5 % (range ±5 → ±10 %), `v_hold` 2 → 0 with a new
    meaning (`Cfg::v_free` = 1 − v_range/2 − v_hold of the field rate; the
    analog V's acceptance window opens at v_free/(v_free + v_range) of the
    free period instead of a fixed 0.82). `Cfg::il_hum_hz` = 60 / 50 by
    `Scan` unless `il_mains` = Manual.
  * `line_params`: `keyed` = ≥ half of the field's lines in coincidence;
    otherwise the killer sees burst 0 (SECAM only since the colour
    rework below; NTSC / PAL detect the burst synchronously; SECAM too
    since `line_params_secam`, below: this stand-in is gone).
  * Slicer: `scarce` (H pulses < ¾ of lines) computes the median-step
    noise always; `bad` also when scarce and not noisy. Re-seed:
    `count_h_pulses` tries (present levels), (median tip, mean capped),
    (tip, tip + f · nominal) for f 0.15 … 1.3 on the block (H-width pulses,
    every 2nd sample) and keeps the present / mean pair unless another
    gives > 10 % more pulses (then the largest height with the most).
    `nbox` no longer grows above quality 0.5; `ntime` (0.15 µs × noise
    boost, ≤ `nbox`) times the falling edge (`edge_time`: the crossing on
    the short filter nearest the noise filter's estimate).
  * `close_field`: rows not reached for two fields with rows ±1 and ±2
    on at least one side drawn (this field or the one before; not inside
    a run of alternate empty rows: paired interlace) take this field's
    nearest line
    (`filled`; no sub-line spill for them; APL count corrected).
  * `VINT_DELAY` = ln 2.5 · τ (was 0.81 τ).
* NTSC / PAL colour path (items 1, 2, 5, 9, 14, 15, 21, 22, 24, 31, 32, 33,
  37, 38; SECAM untouched):
  * `close_field` collects `all` (every popped timebase line: 0H, is it a
    picture line in `sel`, sync in coincidence); `line_params(sel, all,
    drift)` runs the burst loop over `all` (VBI lines too) and emits
    `LineParams` for `sel` only. `burst_key` 1 (default, `Cfg::burst_coin`):
    a line without coincidence is not keyed: the loop, the ACC detector
    and the PAL ident filter hold, the killer sees 0 — replaces the per-field `keyed` stand-in
    for NTSC / PAL; 0: every line keyed.
  * Burst gate: from `burst_start` + 1.5 cycles, floor(cycles − 2.5) whole
    cycles (DC rejected), measured against the nominal grid
    (`lo_phase` = `Standard::sc_phase` only; the crystal error moved into
    the oscillator). Oscillator state `pll_ph` (rad vs nominal) at
    `pll_n` (sample of the last burst) and `pll_w` (integral path, rad /
    sample); free-run `Cfg::xtal_w`. Per line: predicted phase, burst
    rotated into it → (bi, bq) on / across the −U axis; pd = bq·agc/a_nom
    · acc + `PD_OFFSET` (2e-3: multiplier imbalance, so a 180° step does not
    sit on the unstable null), clamped ±`PD_MAX` 1.5; phase step kp·pd
    (limited so step/spl + pll_w stays within ±`apc_hold`); pll_w =
    (pll_w·spl·(1 − eps) + ki·pd)/spl within ±hold. kp = `burst_lock`, ki =
    (kp/2ζ)² (`apc_damp`), eps = ki/(kdc − kp) with kdc = 2π·T·`apc_dc`·180/π
    (no integrator if kdc − kp ≤ ki). `LineParams::ph` (oscillator phase at
    0H) and `dw` (rad / sample) replace the burst angle in `rot` (now hue +
    drift + VIR only); `decode_line` turns the LO by them (the fixed
    phase at the line's middle, or LO arrays `los` / `loc` by a recursive
    rotation when dw turns it by ≥ 2e-3 rad over the line). `osc_log` keeps (0H, ph, dw) of the field's
    lines for `vir_update`.
  * PAL: `pal_sw` toggles every line; ident idv = −bq·agc/a_nom·√2·pal_sw,
    `pal_id` low-passed (`PAL_ID_TAU` 0.5 ms); below −`PAL_ID_FLIP` (0.02)
    the flip-flop is corrected (and `pal_id` negated). Killer input kd:
    NTSC bi·agc/a_nom, PAL idv. Per field: mean kd over rows ≥ 0 against
    `killer_thr` (default 30 → 10 %; SECAM's own threshold was then
    0.03·killer_thr/10 %; since `line_params_secam` it is `killer_thr` on
    the SECAM ident); fast:
    kd low-passed per line. `status.burst_amp` = mean kd · a_nom.
  * ACC: `trk.acc_d` (fraction of nominal) low-passed with `acc_tau` on
    every line: synchronous bi·√2 (PAL) / bi (NTSC), or the envelope
    |b| (average), or the peak detector (`acc_attack` up, `acc_tau` down);
    the averaging ones divide by `burst_share` (share of the standard's
    lines with burst, the alignment on a normal signal). Gain over the full
    `acc_range`. Removed: `theta`, `bref`, the 30 % gate.
  * Comb: `Cfg::comb_d` = round(2·fsc/fH·comb_lines)/2 cycles × fs/fsc +
    `comb_err` (ns); `decode_line` fetches ±comb_d with 4-point Lagrange
    for the fraction (`DlScratch::xt`); the per-line periods are no longer
    passed. `Cfg::yc_fallback` → `status.yc_fallback`, `yc_note()`.
  * Filters: `Decoder::chroma_filters(std, demod, p)` → (band-pass, ideal
    low-pass, demodulator low-passes), keyed by `flt_key`: symmetric
    band-pass (41 taps from 0.8 MHz up, else 61) whose half-width is
    bisected for −1 dB at the widest channel; I/Q: `design_from_response`
    (81 taps) of the VSB shape (upper side 1 → 0, lower 1 → 2 over
    [q_bw, q_bw + 0.2 MHz], lower edge raised-cosine from i_bw over
    0.6 MHz); each low-pass's cut-off bisected so band-pass (mean of both
    sides) × low-pass = −3 dB at its bandwidth. SECAM keeps `secam_lpf`
    (chroma_bw, 41 taps). `dsp::fir_mag`. Notch: `Biquad::bandstop4`
    (4th-order Butterworth band-stop, pre-warped bilinear, two sections),
    `notch_bw`; `Decoder::notch` is its impulse response (cut once below
    1e-3 for a subcarrier cycle: 35–43 taps at ±0.6 MHz), reversed, run as
    a causal FIR (`fir`, vectorised; the serial IIR cost 3× more) on a
    fetch that starts len − 1 samples earlier.
  * Flesh whole circle: across-axis component × (1 − 0.7·ft_strength),
    saturation weight sin² of the angle from the axis.
  * `chroma_avg` default on, applied in `close_field` only for PAL with
    composite / S-Video. Component / RGB: `status.no_burst`, `color_on` =
    mean |U, V| > 0.01 over the picture lines; `colour_text()`,
    `burst_text()` for the UI.
  * New params: `burst_key` 1, `notch_bw` 0.6 MHz, `comb_err` 0 ns, `apc_damp` 0.7,
    `apc_dc` 80 Hz/°, `apc_hold` 800 Hz. Changed defaults: `burst_lock`
    0.5 → 0.1, `killer_thr` 30 → 10 %, `chroma_avg` off → on. Labels: `yc`
    1 / 4 "Comb 2-line (NTSC 1H · PAL 2H delay)" / "Comb 3-line (NTSC ±1H
    · PAL ±2H)", `acc_det` 0 "Synchronous (burst axis)".
* SECAM colour path (items 6, 7, 16, 36; TODO 7):
  * Line ident / killer: `Decoder::line_params_secam` (called from
    `line_params`), per line of the timebase (`all`) like NTSC / PAL. The
    Db / Dr switch is `pal_sw` (toggled every flyback, +1 = Db expected),
    the ident capacitor `pal_id` (`secam_id_tau`, default 2 ms ≈ 31
    lines). On a keyed line (`burst_key`: only with the sync in
    coincidence) the porch from burst_start − 0.4 µs goes through the bell
    and `secam_porch`: frequency over the gate burst_start + 1.5 µs …
    active_start − 0.3 µs from cos ω = Σx(k)(x(k−1)+x(k+1)) / 2Σx(k)²
    (amplitude-independent; noise reads the bell centre), amplitude
    √(2·mean x²). Reading r = pal_sw · d · min(1, amp/a_ref), d = (f − fc)
    / fk: fc, fk, a_ref from the same estimator on a synthetic nominal
    porch (rest carrier through `Biquad::secam_antibell`, the encoder's
    rise), so a standard signal reads ±1. `pal_id` < −`SECAM_ID_FLIP`
    (0.02): `pal_sw` flips (the next toggle skipped; the line itself keeps
    the state it was decoded with — re-signing its reading biased the
    killer positive in noise). Killer: the per-field / fast killer of the
    NTSC / PAL path on r (0 on unkeyed lines), `killer_thr` directly (10 %
    ≈ −20 dB carrier; was 0.03 V × killer_thr / 10 % on the unfiltered
    porch peak, with the per-field "half the lines in coincidence"
    stand-in). `status.burst_amp` = mean r · a_nom (a_nom = `SECAM_REST`
    0.115 × black-to-white). Every picture line gets `secam_db` from the
    flip-flop (no per-line "has carrier" decision any more).
  * Bell: `Biquad::secam_bell(SECAM_BELL_F 4.286 MHz, SECAM_BELL_Q 16)`
    = RBJ band-pass with Q / `bell_warp` (ω0T / sin ω0T = 1.52 at fs
    17.75 MHz: the pre-warped bilinear stretched F, so the old Q-16 bell
    was 176 kHz wide, not 268 kHz), in `secam_chroma` and the ident.
  * Encoder (`secam_chroma_jobs`): the HF pre-emphasis is now
    `Biquad::secam_antibell` (BT.470 G = (1 + j16F)/(1 + j1.26F), its Q's
    also / `bell_warp`), run serially on the carrier m0·cos(phase) of the
    two lines of a pair interleaved, then × the burst / picture envelope
    (was the amplitude |G(f_inst)| alone: no phase, so the receiver bell's
    delay — 1.11 µs at Db, 0.66 at Dr, ~0.4 on saturated swings — stayed;
    the decoder's fixed 2Q/ω0 = 1.19 µs luma delay over-compensated).
  * Luma / chroma timing: `secam_chroma_delay(fs, fob, for)` = group
    delay of the pair's net 1/(1 + j1.26F) at each rest carrier (≈ 0.09
    µs), per line type (`SecamGeom::bell_gd: [Db, Dr]`).
  * Luma path (`secam_front`): the `yc` modes as `decode_line` — notch
    (`Decoder::notch`, centre `trap_centre()` = 4.286 MHz for SECAM, width
    `secam_trap_bw`), no trap, ceramic trap (`trap_bq` at 4.286 MHz +
    detune) with `y_roll`; combs fall back to the notch
    (`status.yc_fallback`, new `status.yc_secam` picks the SECAM text of
    `yc_note()`). `y_delay` in `secam_back` (margins in `secam_geom`).
    The 41-tap FIR trap (`secam_bpf`, 4.33 ± 0.75 MHz) is removed; the
    SECAM fetch margin `mb` is 0.
  * New params: `secam_id_tau` 2 ms (Killer / ACC), `secam_trap_bw` 1.0
    MHz (Luma / chroma). Label: `notch_bw` "… (NTSC / PAL)".
  * Tests: `secam_ident_holds_in_noise`, `secam_killer_noise_and_level`,
    `secam_chroma_luma_aligned` (also the anti-bell / bell responses),
    `secam_luma_settings_act`; helper `secam_feed(_x)` (B&W + k × colour
    part + seeded noise, optional sync clip).
* Input clamp with memory, AC coupling (items 8, 13, 23):
  `Decoder::clamp_pass` (called in `close_field` before `line_params`)
  runs over every line of the timebase (`all`) in order with state
  `ClampState` kept from field to field, and fills `clamps` (0H, [main,
  aux 0, aux 1] levels); `clamp_level(t)` / `clamp_of(t)` look a line up
  (binary search; a line the pass did not see falls back to its own
  porch). Keyed clamps (back porch / sync tip): level += a·(sample −
  level), a = 1 − e^(−1/`clamp_tau`) per line; `clamp_nf` (US4516042):
  porch noise power smoothed over ~16 lines, τ from `clamp_tau` to
  `clamp_tau_max` linearly up to a porch noise of 25 % of the sync at the
  wire, a step > 4σ/√(n/2) + 3 % sync keeps the fast τ (and does not
  count as noise). Back porch on a broad pulse — a line from ½ line before
  to 4 lines after the field's V sync (`clamp_pass(all, v.t)`) whose
  window is below the separator's slice (tip + blank)/2 (its own levels,
  not the clamp's: a hold keyed on the clamp level could lock itself) —
  holds (an edge-keyed gate samples the serration). Sync tip: window
  0.6–2.0 µs (inside equalising pulses too), less `sync_level()`
  (−0.3 V for component / RGB, `std.v_sync` otherwise; item 13).
  Component / RGB aux wires: back porch with the same memory
  (`decode_line_rgb_like` reads `clamp_of`). `clamp` 2 = AC coupling:
  per wire the whole-line mean low-passed with `ac_tau` (real time), less
  `ac_ref()` — the frame average of a standard signal (sync pulses from
  `line_table`, active picture at `dc_ref`); first field: the capacitor
  starts charged to that field's average. New params (Sync /
  deflection): `clamp_tau` 5 lines (log 0.3–300), `clamp_nf` choice
  [Fixed, Slower in noise] 0, `clamp_tau_max` 100 lines, `ac_tau` 100 ms.
* Beam pass (items 11, 12): line means (APL and beam drive) over the
  active pixels only (`active_start..active_end`); DC restore and ABL
  update only on picture lines (row ≥ 0), each with dt = field time /
  picture lines (real-time τ, no gap weight). ABL beam = bnom·yg +
  br·(1 − yg) + yo·ct·yg + yb (the displayed drive; before the brightness
  term ×(1 − yg) vanished at abl_bright 1). φ2 (`fb`) decays over a gap
  between decoded lines (beam blanked), then the line's own update.
* Peaking (item 10): `peaking_detail(f0, fs)` builds the detail FIR
  ½L(n) − ¼L(n − τ) − ¼L(n + τ), τ = fs / (2 f0), L a Kaiser (β 3)
  windowed sinc at min(2.2 f0, 0.48 fs), each shift normalised to sum 1
  (no DC); `peak()` adds k × detail (field `peak_d`, was `peak_lp`).
  Response 1 + k(1 − cos 2πfτ)/2 up to ~2 f0, ≤ 12 % of the 3 f0 lobe.
* Band-limited resampling (item 26): `dsp::Sinc` — 10-tap Kaiser (β 4)
  windowed sinc, 512 phases (+ phase 1.0), each phase summing to 1;
  `Sinc::line` / `line3` interpolate an arithmetic run of positions in
  32.32 fixed point (no float work per sample; `dot10` with four partial
  sums), `at_edge` repeats the edge samples. Used by the decoder's luma
  (`decode_line` via the scratch `yi`, `secam_back`), all three wires of
  `decode_line_rgb_like`, `shift_row`, the encoder's luma plane and its
  component path, and `Raster::rasterize_into` / `to_fields`. The colour
  planes (≤ 1.5 MHz) stay linear. Line fetch margins are 6 samples
  (`i0 = floor(p0) − 6`, `n + 12`). Cost (2-core SSE2 test box): 3.5
  ns/px vs 2.9 for `lerp_many`; decode time unchanged, the Source's
  rasterisation of a moving PAL picture 3.1 → 4.4 ms per frame.
  `simtest` BENCHFIR prints `sinc line` and `rasterize PAL frame`.
  * Tests: `clamp_memory_removes_noise_streaks`,
    `ac_coupled_input_blocks_dc_and_floats_with_apl`,
    `zero_dc_transmission_shows_every_flat_field_at_dc_ref`,
    `abl_measures_its_own_reduction`, `sync_tip_clamp_on_component_and_rgb`,
    `peaking_is_a_band_boost`, `luma_resampling_is_flat_to_5_mhz`
    (decoder); `sinc_interpolator_is_flat_and_exact` (dsp); helpers
    `trip_with`, `streak_sd`.

## v0.8.91: comment review, dead code removed

* Every comment in src/ checked against the code (wrong ones corrected,
  redundant / stale ones removed; misplaced doc comments moved to their
  items). No behaviour change: regression identical.
* Removed (no callers): `Stage::id / name / kind / outputs`, `StageKind`,
  `ImageStage::id / name`, `Module::latency`, `stages::{ORDER, registry}`,
  `image_stages::{ORDER, make, registry}`, dsp `fast_atan2`, `cfir`,
  `par_cfir`, `complex_bandpass`, `Biquad::{allpass, peaking,
  process_lean}`, `OnePole`, `SinLut`, `par_resample`; `Block::{wire_mut,
  wire_or_new, remove_wire}`, `StageState`, `Patch::disconnect`,
  `PV::hold()`, `Engine::latency_of`, `Group::level`, `Raster::pos`,
  `Standard::{chroma_bw_narrow, is_pal}`, `pattern::hbars`, `Delay::tap`,
  `AudioOut::push`, `Controls::main_tv_to_dec`, write-only fields
  (`Stats::encode_ms`, `Output::{last_field, apl}`, `Sim::frame`, the
  kernels' `fs`, `Osc::fs`, `SampleHold::count`, `DeviceM::{std_name,
  spl}`, TBC `sync_ok` / `clamp_lvl`, satellite `vbw`, `A2Ident::dt`,
  feeder `prev`) and unused parameters. The VCR format table's `cu_k8`,
  `rot_q`, `comb_lines` are 0 there: `Deck::new` sets them.
* Suspected bugs found: TODO 6.

## v0.8.90: every TV its own settings, single decode, bypass, frame-rate modulation

* Every TV's receiver settings are its node's params, the main TV's too:
  `Engine::main_tv_params` (the Receiver tab copied over the main TV every
  frame) is gone. The Receiver tab and the grid window's tile 0 edit the
  main TV node (`Controls::dec` is only the fallback with no TV in the
  patch). `Controls::main_rx` = the main TV's params; the pipeline's
  main decoder and `same_params` use them (a TV set like the main one now
  shares its pictures: both sides compare the same full TV param set).
  Presets: `"receiver"` is still written (the main TV's values, for older
  versions) and on load copied into the main TV node
  (`Controls::dec_to_main_tv`); simtest's `--dec` likewise.
  `reset_rx` (main.rs) resets the receiver settings, not the TV's own
  switches (`io::TV_OWN`).
* Single decode for a shown TV with its Composite out patched: the
  `TvOut` receiver runs as a screen (`Decoder::screen`, `want_raw` for the
  main TV — `Tv::main`, set in `sync_nodes`) and keeps its fields
  (`DecoderM::keep`); `Tv::pre` (`TvPre`: fields, raws, status, captions)
  is taken by the engine after the TV's standard ran: the main TV's as
  `Engine::tv_pre` → `Job::main_pre` (the pipeline puts them in the main
  decoder's `fields_out` / `fields_raw` / `status` instead of
  `feed_block`), the others' as `TvIn::Decoded` (the pipeline's `pre` /
  lead `PRE`: no `ScreenRx::decode`). A decoded TV is not offered to
  later TVs as a shared signal (they build their own block).
* Bypass (`patch::bypass_in`): output o carries the input with the same
  port key when patched, else the main input, else silence (block and
  tick paths). Before, input n went to output n (an Encoder's R went to
  Composite).
* Whole-frame modules (`!Desc::modulatable`) take Param cables: `exec`
  sets each modulated knob from the modulator's mean over the call (base
  = the node's value; same linear / log formula as `Io::pv`), stores the
  result in `Inst::mod_params` (`Engine::mod_params`): the TVs' screens
  decode with it (`Sim::main_rx`, `ScreenJob::dec`). The UI draws their
  jacks; old presets' cables to them are kept (were deleted on load).

## v0.8.89: TV Composite out, Show picture

* `io::Tv`: params = `decoder_params` + `show`, `out_vbi`, `out_color`
  (group TV); output `Composite out`. When patched, `TvOut` (a `DecoderM`
  — its decoding moved into `DecoderM::decode_io`, shared with the
  Decoder module's process — and an `Encoder` with VBI off by default)
  decodes the TV's inputs and encodes the R, G, B planes again; unpatched,
  dropped (no cost). (Until v0.8.90 `Engine::main_tv_params` copied the
  Receiver tab over the main TV's node params.)
* Show picture: windows — `ScreenJob::hidden` also when `show` is off (no
  decode; main.rs skips the window); main TV — `Job::main_show` off: no
  `feed_block`, a black field per frame (pacing goes on), and no window
  takes the main TV's pictures. Face `tv_face` (patch_faces.rs), main TV
  inspector checkboxes (its receiver settings stay in the Receiver tab).
* Test `tv_composite_out_reencodes_its_picture`. Regression identical.

## v0.8.88: TODO batch: audio analysis, noise salts, zoomed FFT, sync in noise, print-through, receiver limits, speed

* Display tab: the GPU CRT model (`crt.rs`, `crt.wgsl`: phosphor energy
  store, beam, halation, mask, geometry, EHT sag — `enabled` off by
  default since early development) is removed. `screen.rs`: `Screen`
  (egui texture, bilinear; what the CRT path's plain mode drew) and
  `display_params` (deint, cap_rate, cap_mode; presets keep the
  "display" set, old CRT keys are ignored). `App::rs` (render state) gone.
* `patch/modules/spectrum.rs`: `Spectrum` (8 RBJ band-pass / low / high
  sections, optionally cascaded, per band a follower; loudest band,
  centroid, flux; Viz::Values for the face) and `Pitch` (anti-alias 2×
  low-pass, ÷4 to 12 kHz, YIN on a window of ≥ 2 periods of the lowest
  pitch every 128 decimated samples: difference function, CMNDF, first
  dip under the threshold, parabolic interpolation; glide in log
  frequency; scale quantisation; note-on after `note_min` of a stable
  note). `envf::listen` / `hold_audio` shared (the follower's input code
  moved into `listen`, same arithmetic). Faces: `spectrum_face`,
  `pitch_face` (patch_faces.rs).
* (v0.8.121) Interface outputs: `Stage::outputs` (default `[video]`) lists a stage's output
  wires; `Stage::set_outputs_used` tells it which are patched (`patch::wrap` from `IF_OUT`), so
  it makes only those (the VCR: S-Video Y/C, component, RGB; `vcr::ycconv` the transcoder and
  decoder, `Deck::process` takes and gives the Y/C split; DECISIONS 329). (v0.8.122) `ycconv`:
  `raster` (whole-line lag from the V sync, each line's H edge sub-sample) places the gates;
  `DecState` (in `Vcr`, reset with the standard) holds the output decoder's loops (ACC, APC,
  killer, PAL flip-flop, SECAM identification); lines run in parallel (per-line phasor tables).
  `PrintThrough::process` takes the Y/C pair (`yc`) through its delay and ghost. `DeviceM`'s
  outputs: video, the interface ones, then audio (as the inputs); `patch_ui::face_layout` puts the
  VCR's interface jacks in a second column. CRTX: the tube camera's descriptor set is written
  every frame, after the fence wait (DECISIONS 328).
* (v0.8.120) Live values: `Stage::readout` (default None) is taken by `DeviceM::take_viz` after
  each block and reaches a face as `Viz::Values` (the VCR: `vcr::live` — servos locked, what
  is heard or −1 when no sound is made, the old-recording input, the RF edge, the loop).
* Noise salts: `Stage::set_salt` / `ImageStage::set_salt` /
  `Module::set_salt` (default no-op); `engine::sync_nodes` gives each
  instance `dsp::instance_salt(id, lowest id of its kind)` (0 for the
  lowest: the reference noise) when it changes; `dsp::salted(c, salt)` is
  `c` for salt 0. Salted: basic, switcher, rf (rng + VideoAmp, rebuild),
  satellite (`Engine::new(.., salt)`), catv (rng, seed, noise table,
  clusters, ingress), vcr (noise table, deck / audio deck seeds, snag and
  drop-out seeds now fields: `Deck::snag_seed`, `AudioDeck::{snag_seed,
  drop_seed}`), laserdisc (disc, player, audio noise, scratch hashes),
  camera (noise tables, PRNU / DSNU maps, per-field noise offsets),
  telecine (noise table, fixed pattern, grain tile, film-frame rng,
  per-field offsets), SDR (phase-noise rng, noise-table offsets, impulses).
  Test `identical_devices_make_their_own_noise`.
* SDR zoomed FFT (`zoom_fft`): `zoom_plan` (D = 2^k · (2…4) ≈ zoom / 1.25,
  nfft · D ≤ frame), `zoom_decimate` (mixing by a per-block exact phasor
  table — a serial phasor recurrence was the slowest part —, streamed
  through the ÷2 binomial cascade in 4096-sample blocks, then the ÷2…4
  FIR), `zoom_droop` (divided out per bin), every (row, average) FFT in
  parallel. `Viz::Sdr` carries `covs` (per row: the band fractions it
  covers) and `spec_cov`; the UI keeps a coverage per texture row
  (`Wf::cov`, `fifo_cov`) and draws the waterfall as one quad per row
  when any row in view is not whole-band. Test
  `zoom_fft_resolves_close_tones`. 1 M samples: 4.7 ms per FFT.
* Decoder sync in noise: `nbox_base` × `nboost` (`set_boost`); per block
  `noisy` = scarce H pulses (< 3/4 of the lines), no DC-shift evidence,
  plausible levels and raw noise (median |Δx| / (0.6745·√2)) above
  `sync_nf_thr` × the sync amplitude; after `noisy_run` ≥ 3 such blocks
  (the levels' re-seeding first) the filter widens ×1.5 up to
  `sync_nf_max`; it narrows ÷1.25 when H pulses are back (> 90 %) and the
  porch rms (`porch_sd`, measured in `measure_levels`) is below 8 % of the
  sync. Changes the regression's noisy random patches (hum_r, rf_r,
  satellite_r, vcr_r, SDR v_fm: there sync is now kept more often).
  Test `sync_survives_heavy_noise`.
* VCR print-through (`stages/vcr/print.rs`, `PrintThrough`): the pre-echo
  delays the decks' output by whole lines ≈ one reel turn (16-bit ring)
  and makes both echoes from a 2-turn sound ring (the audio deck's own
  post-echo is off then); the picture ghost keeps the input luma (4-sample
  box at half rate: nulls the subcarrier at 4 fsc) as 8-bit for 2 (3)
  turns, and per fragment run (field / fragments, in parallel) adds
  ghost · (Y_i − Y_s) · cos φ, φ += 2π·dev·(Y_i − Y_s) / (fs/2) (dev =
  1 MHz per sync-to-white), low-passed 2.5 MHz, back to the full rate.
  `Vcr::pt_delay` adds to `latency`. Tests `pre_echo_comes_a_turn_early`,
  `ghost_only_where_pictures_differ`.
* Receiver limits: (1) `close_field` keeps per line its offset from its
  row's centre (`phis`); analog V with `sub_line`: |φ| > 0.04 → own
  weight 1 − |φ|, the row's pixels copied into the neighbour's spill layer
  (`spill`, `spill_w`, `spill_par`: cleared when that parity redraws);
  snapshots compose own · w + spill · w' (`pair_active`). Test
  `gradual_pairing_shows_line_structure`. (2) `beam_pass` runs after
  `decode_line` on `LineOut` (mean Y for the AC coupling, mean clipped
  (R + G + B) / 3 for the beam), the φ2 shift is `shift_row` on the
  row's Y / U / V (no longer the decode window). (3) SECAM killer:
  `0.03 · killer_thr / 0.3`, hysteresis, delay, fast mode per line on the
  ident amplitude (`line_amp`). (4) `afc_mode`: re-acquisition after
  `miss_max` lines ÷4 (Fast, ≥ 2) / ×4 (Slow).
* Speed: `DlScratch` (per rayon worker, `map_init`) for `decode_line`'s
  buffers and `RowScratch` for the row conversion (no allocations per
  line / row; no measurable change on the 2-core box: mimalloc already
  reuses the blocks). SECAM encoder: lines in pairs (`par_chunks_mut(2 ·
  spl)`, a scratch per line), `secam_chroma_jobs` runs both lines' serial
  pre-emphasis / phase chains in one loop (same arithmetic, identical
  output); the serial part is ~20 % of the SECAM chroma work, measured
  ~8 % faster on that function, within the noise for the whole encoder.
  3D torus: `torus_hit` solves the quartic (Ferrari: `quartic_roots`,
  `cubic_max_root`) from the bounding-sphere entry, two Newton steps:
  33 → 25.6 ms per frame (cube 16.6) in `bench_shapes`; test
  `torus_quartic_matches_sphere_tracing` (825 / 825 rays agree to 1e-6).

## v0.8.87: receiver signal interpretation

All in `decoder.rs` (+ VIR in the generator); every new parameter's
default is the old behaviour (regression and SDR regression identical).
* `Cfg::from` builds the cached configuration (was inline in
  `set_params`; `new` uses it too). `set_params` designs the non-ideal
  demodulator's two channel low-passes (`dm_lp`, both
  `2.2·fs / narrowest band` taps, 41…121: a 41-tap filter cannot make
  0.5 MHz at 4 fsc), the ceramic trap resonator (`trap_bq`, an RBJ
  band-pass at fsc + detune, Q = f0 / 2·width; luma = x − (1 − 10^(−depth/20))
  × it) and the no-trap / trap luma roll-off (`y_roll`, 2nd-order low-pass).
* `decode_line(l, prev_period, next_period)`: Y/C modes (`Cfg::yc`, the
  `yc` choice; combs fall back to the notch where `comb_lines` is 0);
  3-line comb `½x − ¼(prev + next)` before the band-pass; adaptive comb:
  band-passes of the three lines, per sample the weight of the upper /
  lower 2-line comb from the mismatch |c + c_prev| / |c + c_next|
  summed over one subcarrier cycle (equal → the 3-line comb). Non-ideal
  demodulator: the hue rotation and PAL V-switch are folded into the two
  detectors' mix of the sin / cos products in the demodulation loop
  (no extra pass), each channel low-passed by its own filter, then the
  2×2 matrix (`dm_mat`: exact inverse for I/Q, equiband and custom with
  matrix; identity for wide-angle). Luma delay: the luma read at
  `pos − y_delay`. The original per-pixel path is kept as it was
  (`plain`) for the defaults.
* `Flesh::apply`: branch-free, in its own pass over the line (vectorises):
  hue from the axis by `atan2_sel`, the change toward the axis (window:
  k·w·|d|, w = 1 − |d|/range; whole circle: k·|d| in front, k·(π − |d|)
  behind), rotation by polynomial sin / cos (|r| ≤ π/2), saturation × (1 +
  sat·w). Was 4–8 ms per frame with atan2 / sin_cos / sqrt per pixel.
* `line_params`: ACC detector (`acc_det`: the burst PLL magnitude as
  before, or `Track::acc_d` average / peak), `(a_nom/det)^strength` within
  1/range…range; the fast killer per line (own filter, hysteresis);
  per-field killer with hysteresis (`killer_h` = 10^(dB/40) each way) and
  delay (`killer_cnt`); the VIR correction (`Track::vir_rot`, `vir_g`)
  added to rot / acc while a VIR line is received.
* `vir_update`: the VIR lines (line 19 / 282 via
  `VbiMonitor::line_of_row`, collected in `close_field`): pedestal check
  (0.5…0.9 of white), demodulation over 14–34 µs (whole cycles, pedestal
  removed) rotated as the picture is, error from the burst phase / amplitude;
  first-order loop per field (time constant `vir_tau`); target hue 0, or
  the knob with *preference*; the colour knob is bypassed while locked
  (`vir_locked`).
* `beam_pass` (after `line_params`, when `Cfg::beam_on`): per line the
  mean luma from the composite (every 3rd sample, lines in parallel), then
  sequentially: AC-coupled APL → luma offset `yo`; ABL feedback (beam =
  displayed level with the current ABL factor; attack / release filter →
  factor g → `yg` = 1 − (1−g)(1−share), `yb` = −(1−g)·share); φ2 residual:
  beam current low-passed (`afc2_tau`) × `afc2_dx` → `LineParams::dx`
  (pixel placement `p0 − dx` in all three line decoders). The row
  conversion applies `(y + yo)·contrast·yg + bright + yb` and the colour ×
  yg (identity values give the old arithmetic exactly).
* `run_h`: `k × afc_x` (speed switch). `run_v` (analog): a triggered
  retrace moves by `v_jitter` (pairing offset when the trigger is mid-line
  against the H oscillator, Gaussian noise from its own `vrng`, mains hum
  sine of the stream time), in units of half a line.
* Generator: `vits::build_vir`, `VbiSettings::vir`, encoder param `vir`.
* Cost (2-core box, PM5544, 60 frames, decoder sections): unchanged at
  the defaults; adaptive comb ≈ +2.5 ms per frame, I/Q ≈ +1 ms, the rest
  within the noise of the measurement.
* Tests: `flesh_correction_pulls_toward_the_axis`, `demodulator_types`,
  `luma_traps_and_combs`, `adaptive_comb_reduces_hanging_dots`,
  `luma_delay_moves_the_luma`, `vir_corrects_hue`,
  `killer_hysteresis_and_delay`, `dc_abl_and_flyback`, `interlace_pairing`
  (encoder → receiver round trips).

## v0.8.86: RF link receiver: IF alignment, video amplifier, supply ripple

* `rf.rs`, new receiver controls (groups *Receiver: IF alignment / video
  amplifier / power supply*), all 0 by default (regression unchanged):
  - IF coils 1–4 (`if_c1…4`, ±1.5 MHz): `if_align` multiplies the nominal
    IF curve by, per coil, a single-tuned stage at its detuned centre over
    the same at its aligned one ((1 + jx₀)/(1 + jx₁), centres 0.05 / 0.35 /
    0.65 / 0.85 × the sound offset, width 0.22 × it: with 0.36 the effect
    was barely visible); exactly 1 aligned. The IF design moved to
    `design_if` (+ `vision_bw`), called by `build` and alone when a coil
    moves (no state reset).
  - Video amplifier (`VideoAmp`; `va_loss`, `va_tau_us`, `va_drift`): signal
    minus loss × its low-pass, on the picture part of each line only (reset
    to blanking every line: applied to the whole composite it tilted sync
    and rolled the picture at loss 0.6, 40 µs); own random walk (±30 %) for
    the drift, with its own Rng (the link's drives the noise).
  - Supply ripple (`ps_ripple`, `ps_mains`, `ps_rect`): sawtooth-like ripple
    (`ripple_wave`, `ripple_int`) at 2× / 1× mains from the stream time:
    LO frequency modulation (20 kHz at 1), IF gain (1.5 %: 12 % and 4 %
    broke the sync in bands), video stage gain (10 %: hum bars; an added
    offset was removed by the decoder's clamp), sound hum (0.06).
* Tests: `if_coils_aligned_is_identity`, `video_amp_streaks_picture_not_sync`,
  `ripple_hums`.

## v0.8.85: the SDR Server removed

* Removed: the `sdr_server` module (`sdrserver.rs`), the SDR's session hub
  (`sdr_sess.rs`: `Hub`, `SessRx`, `SessFrame`, `BandInfo`; the SDR's `hub`,
  `sess`, `run_sessions`, band / parameter publishing), the link protocol
  (`sdrnet.rs`), the relay server and web page (`server/`), the SDR
  Server's face and inspector (patch_faces / patch_ui back to v0.8.63 plus
  the Source's *Open folder* button), the Windows pipe features of
  windows-sys. The previous build is kept as `backups/v0.8.84_server`
  (and in git, v0.8.68 … v0.8.84).
* Kept from that period: the SDR's `run_rx_set` (its three receivers in
  one function; the same output), squelch, filter-change crossfade, the
  digital TV's no-signal noise, the display-stall pacing, clipboard,
  folder playlists, auto-crop, ahead-of-time file opening, bicubic canvas.
  The history sections below still describe the removed parts as they were.

## v0.8.84: a folder's next file opened ahead of time; lighter auto-crop and canvas

* Source: `prep` — the list's next file (`Playlist::next_file`, which now
  decides the next round on the last file: `next_cycle`) is opened in a
  `source-prepare` thread: `Feeder::new` + framing + `open_at`, `Feeder::
  prime` (first picture decoded: the 3 s start-up wait), `AudioIn::open_at`
  + `AudioIn::prime` (first sound chunk). When the list moves to that file
  (same timing, RAM loading off) the feeder and sound reader are swapped in
  and `opened` set, so `process` does not open anything; old ones are
  dropped in a thread (`drop_aside`: killing ffmpeg waits for it). Test
  `folder_file_change_does_not_stall` (three 1.5 s 720p clips, real-time
  pacing): file changes 237–266 ms of patch time without it (median frame
  20 ms; ~8 frame periods: the "800 %" peaks), 36–50 ms with it.
* `autocrop::grab`: keyframes only (`-skip_frame nokey -noaccurate_seek`;
  ordinary frames at a point with no keyframe after it), one decoding and
  one filter thread, below-normal priority on Windows: it runs while files
  play.
* `source.rs` canvas scale: bicubic instead of lanczos (the framer resamples
  again; 20 vs 25 ms per 1080p picture on one core).

## v0.8.83: auto-crop finds noisy bars; fills the screen with Fit

* `autocrop::detect`: no more cropdetect (one bright pixel in a bar — tape
  noise, a head-switching line along the bottom — made it keep the bar).
  ffmpeg gives `FRAMES` frames per point as 320×240 grey; per column / row
  the share of pixels above `BRIGHT` (38, video levels) over all frames;
  ≥ `CONTENT` (4 %) is picture; `edges` takes, from each end, the first run
  of `RUN` (2 %) picture columns / rows. Test: the 25 % bars of a noisy file
  with a white line at its bottom edge found as 25 %.
* Source, auto-crop on, Framing Fit: after the crop, `hsize` ×= max(1,
  (4/3)/dar) and `vsize` ×= max(1, dar/(4/3)) (dar of what is left, with the
  Source aspect setting) — the picture fills the raster (`auto_size`, shown
  in the transport bar). simtest: a 16:9 picture letterboxed in a 4:3 file,
  Fit: top / bottom lines black without auto-crop, the picture with it.

## v0.8.82: the synth never stops for its window; page refill; folder lists; auto-crop

* `pipeline.rs`: the main window's display queue full (it paces the
  simulation) and nothing taken for `DISPLAY_STALL` (250 ms) — the
  presenter runs on the UI thread, which a modal file dialog, a window
  move or resize on Windows, or minimising stops — the decoder thread
  paces itself by the clock at the picture rate (`free_run`) and drops the
  window's oldest field; back to normal when the window takes fields. Before:
  the whole synth, its sound, the recorder and the SDR Server's web
  sessions stopped while e.g. the Source's file dialog was open (the page
  showed "no frame from the SDR for 12672 ms"). Test
  `stalled_window_does_not_stop_the_simulation` (0 frames/s before, 29.7
  after).
* Page player: speed with hysteresis (`player.rate`; changes only on
  crossing LOW_S / HIGH_S / FAST_S, back to 1× at TARGET_S), refill pause
  under EMPTY_S (0.12 s) up to TARGET_S. Checked with a paced fake host and
  a 6 s stall: one refill (5.9 s), straight to 1×, no further speed changes
  (before: 1 ↔ 0.96 every ~0.6 s around lead 0.4 s, each an audio glitch).
* Source: node data a directory → `Playlist` (video files by name,
  `order` param In order / Shuffle with Fisher–Yates, `pos`); a file played
  to its end (`Feeder::ended`, new) moves to the next (at most every 0.5 s:
  a folder of broken files must not spawn ffmpeg every frame); Loop wraps
  (the folder scanned again, reshuffled, not starting with the file that
  just played); files of a list never loop on their own. ⏮ / ⏭ from the
  transport bar: `Shared::steps` → `Engine::steps` → `Source::step`.
  `SourceInfo::playlist`, `SourceInfo::autocrop`. Checked with simtest on a
  folder of three 1.5 s clips (red, green, blue): frames 20 / 65 / 110 / 150
  show red / green / blue / red.
* `autocrop.rs`: `request` / `result` (a background thread per file, results
  kept), `detect` = cropdetect (`limit` 0.094, `reset=0`) on 4 frames at 8
  points between 8 % and 92 % of the file, the union; < 0.3 % on a side is
  no bar; less than 20 % left is no crop. Source param `autocrop` (Framing):
  the result replaces crop_l / r / t / b. The next list file is looked at in
  advance. Test `finds_bars_on_all_sides` (25 % bars found as 25 %, a file
  without bars gives none); simtest: the list's top lines black without,
  the picture's colour with.

## v0.8.81: copy and paste

* `Cargo.toml`: eframe gets its `clipboard` feature (egui-winit's arboard /
  smithay clipboard). With `default-features = false` it had been left out
  since the start: no text field in the program could copy or paste
  (Ctrl+C / Ctrl+V did nothing), e.g. the SDR Server module's token.

## v0.8.80: page wall

* The v0.8.79 wall (`--ribs`) is gone: back to the concrete layers
  (`--concrete` mottling, `--concrete-fine` grain and pits) under a
  translucent rib shading (`repeating-linear-gradient`, 58 px: a 22 px
  rounded groove in the shadow of the rib to its left, a 36 px rib with a
  lit flank, face and shadowed flank; sharp rib / groove edges). The
  grooves keep the concrete's texture.

## v0.8.79: SDR Server sessions in the SDR's standard; page fits the window

* `sdrserver.rs`: the sessions (TV receiver, picture size, ffmpeg frame
  rate, HELLO's `video`) take the SDR's standard, read from its band info
  (`Hub::band().system`, `std_named`), not the module's own `io.std`. The
  SDR Server has no inputs, so the engine puts it in the starting standard,
  while an SDR fed by a standards converter runs in the converter's target.
  Before: an NTSC-M patch with converter → SECAM-L → SDR gave sessions that
  decoded SECAM frames as NTSC (scrambled) and stamped 25 frames/s as 29.97
  (the stream fell behind real time: sound 0.77 s ahead of the picture
  after ~25 s, growing, until the page's player ran dry). Checked in the
  browser test: before 720×480 59.94 fps scrambled, after 720×576 50 fps,
  correct, no drift. The desktop TV path was already right.
* Page: `html.fit` (windows ≥ 980 px): the cabinet laid out 1400 px wide
  and scaled with a transform (`fitCabinet`, on resize and on the cabinet's
  size changes) so all of it shows with equal space above and below. The
  band's pointer maths use `getBoundingClientRect` and `clientX`, both in
  screen pixels, so they need no change. Wall: `--ribs`, one SVG tile
  (580 px, 10 ribs): bars displaced sideways by noise (broken edges),
  faces lit from a noise height map (`feDiffuseLighting`), darker at the
  edges (eroded, blurred mask; across only, no tile seam), grooves near
  black with a blurred grey edge; a vignette.

## v0.8.78: no-signal noise, SDR filter changes without clicks, page diagnostics

* `decoder.rs`, digital sync: with no H sync anywhere in a field of input
  the H oscillator starts free-running (as the analog one already did), and
  with no vertical sync ever, once the line timing runs and 1.25 fields
  came in, the flywheel starts unlocked at the buffer start. Before, a
  digital set that never had sync emitted no field: the desktop screen
  (`Pacer`) and an SDR Server session (which starts its TV receiver fresh
  when somebody joins) stayed black; a set that once had sync flywheeled
  and showed the noise. Test `digital_set_shows_noise_without_sync`
  (fails on v0.8.77). Regression: only `laserdisc_r_PALBG` /
  `laserdisc_r_SECAML` change (their 6 frames have no sync: black → the
  flat input level).
* `sdr.rs`, sound receivers: a new channel filter (width, mode, CW pitch:
  the `Ols` key) takes over the old one's input history, and the block's
  output crossfades (`xfade`, linear over the block) from the old response
  to the new; the audio low-pass (`alp`, cutoff step 500 Hz) the same
  (history and decimation phase carried over, crossfade; not on its first
  build). NFM's discriminator scale (full scale = half the filter width)
  ramps over the block (`Rx::kd`). Before, each new filter started from an
  empty history: the output dropped to nothing and came back — a click on
  every width change, every frame while an edge was dragged or a glide ran
  (test `filter_width_change_does_not_click`: max second difference while
  the width alternates every frame vs steady; NFM 0.86 vs 0.017 before,
  0.0164 vs 0.0166 now). SDR regression unchanged (no width changes in it).
* SDR Server diagnostics: `Levels` gains per-report extremes (`pend_max`,
  `a_min_db`, `wr_ms`, `gap_ms`; `new_window` after each LEVELS) and
  totals (`drift_ms`, `frames`); LEVELS carries them as `diag` with the
  link's dropped fragments. The relay server adds each viewer's own
  counters to the LEVELS it forwards (`you`: sent, dropped, skipped —
  fragments not sent while waiting for a keyframe, new `Viewer::skipped` —,
  queued).
* Page: `diag.js` (`DIAG`, only with `?debug`): parses the init segment
  (tracks, timescales, `trex` defaults) and every fragment's `moof`
  (`tfhd` / `tfdt` / `trun` durations) to check each track's continuity;
  a Web Audio analyser on the video element (set up on the first click)
  detects sound drop-outs every 20 ms; `webkitAudioDecodedByteCount` vs
  video frames as a hint; player events; LEVELS diffs. The player's jump
  (seek) threshold went from 3 s to 8 s ahead, with a 10 % speed-up past
  2 s: a seek silences Chrome's sound for ~0.4 s (measured here: 380 ms).
* Page: the Stereo tab is gone; `aout` is the *STEREO* key above the RX 2 /
  RX 3 tabs (`stereoKey`, registered in `controls` after `buildPanel` so
  it follows the session's value like any control). `#who` removed.
  Concrete wall (`--concrete`, `--concrete-fine`: SVG noise with
  `color-interpolation-filters="sRGB"` — the default linearRGB made the
  matrix offsets unpredictable), black screen opening with a grey falloff.

## v0.8.74: SDR squelch as real receivers do it

Before: once per frame (33 ms) the frame's channel power was compared with
the level, and the sound faded in / out (one-pole, ~2 ms) — it chopped at
frame steps, chattered on a signal near the level, had no tail; with the
squelch off the sound also faded in over the first ~10 ms.

Now (`sdr::Squelch`, every receiver's sound path, the module and the SDR
Server sessions alike), after how software SDRs (SDR#, SDR++, GNU Radio's
`pwr_squelch`: channel power against a dB level, averaged, ramped) and FM
radios (Motorola MSF noise squelch: opens in 5–10 ms; closes after a tail
of ~30 ms on a strong signal to ~150–200 ms near the threshold; US patent
4991227: tail inversely proportional to the strength before the fade,
hysteresis) work:
* channel power averaged continuously (one-pole, 4 ms), per channel sample;
* opens at the level, closes 3 dB below it (hysteresis);
* tail 30–200 ms, from how far above the level the signal was just before
  it went (follows rises at once, falls with τ 100 ms; 20 dB above → the
  shortest): the burst of noise at the end of a transmission;
* raised-cosine gain ramp of 4 ms, applied before the audio low-pass.
Test `squelch_opens_fast_and_has_a_tail`: strong carrier opens in 2 ms,
tail 62 ms (with the power average's decay); 4 dB above the level: 4 ms,
tail 175 ms; shut on noise; off = open. Pictures unchanged; the sound of
the SDR regression patches differs only by the removed start fade.

## v0.8.73: page handles the band like the SDR module; sound never breaks; levels

* Page (`server/www/app.js`), as the SDR module's face: a receiver is
  dragged anywhere in its passband (narrow ones: ±6 px around the line)
  and moves by as much as the mouse (Shift 1/100) — it never jumps to the
  pointer; a click on the empty band does nothing; a TV receiver's edges
  set its cutoffs / deviation; a sound receiver's filter width is the
  wheel over it (×1.1 a notch); elsewhere the wheel zooms around the
  mouse (1–64×), right / middle drag pans; the MHz axis follows the view;
  the frequency under the mouse is shown. Labels: level (dB), SQL while
  the squelch is shut, ST for stereo. The tab's receiver: level, squelch
  state and threshold, lost frames / skipped pictures (`#lvl`).
* `sdrserver.rs`: the session thread keeps the sound going when it falls
  behind (3 frames or more waiting: the frame's sound is passed on, the
  last picture repeated, the TV receiver not run) — before, the SDR's
  queue overflowed and whole frames (sound too) were lost. Queue 8 → 30
  frames (`sdr_sess::SESS_QUEUE`). LEVELS (`sdrnet`, 7): per running
  session 5 / s: receivers' levels, stereo, frames lost / pictures
  skipped; the server sends them to the session's viewers only.

## v0.8.71: sessions follow the band width; page: drag filter edges, sessions in the header

* `sdr.rs`: a session's receivers were always made for a ×3 band
  (`Rx::new(3)`: the down-conversion chain depends on the band rate), so
  at ×2 / ×4 they received garbage. `Rx::three(r)`; `SessRx` keeps its `r`
  and is remade when the band width changes (`reset` also drops the
  sessions). Test `session_matches_module_receivers`: a session with the
  module's settings gives Video out exactly, at ×2, then ×4.
* Page: the band draws gliding values (`disp`: τ 60 ms toward the
  session's settings, the viewer's own drag on top at once for 1.5 s);
  passband edges are draggable as in the SDR module (`passband` gives each
  edge's setting: TV cutoffs, FM deviation, filter width, SSB / CW widths;
  clamped to the parameter's range), the centre tunes; cursor shows what a
  drag does. Sessions in one row in the header.

## v0.8.68: SDR sessions and the SDR Server (web viewers)

(v0.8.64–0.8.67, the IQ-band relay and the WebAssembly receiver, were
withdrawn; this builds on v0.8.63. Their code is on git branch
`sdr-server-work`.)

* `sdr.rs`: the receiver block is `run_rx_set` (three receivers, pairing,
  Audio L / R choice) for the module's own receivers and for every
  session. `run_sessions` runs the hub's open sessions in parallel
  (rayon) on the frame's band after the module's receivers; each session's
  settings glide to their targets (`SessRx::glide`: critically damped,
  time constant = Channel change glide; numeric only, choices jump). The
  waterfall rows, the band and the parameters are published on the hub.
* `sdr_sess.rs`: `Hub` (one per SDR module, listed process-wide): open /
  close / set / set_all sessions (targets = channel keys, clamped to the
  parameters' ranges), frames out through a bounded channel per session
  (`SessFrame`: composite, Audio L / R, levels; dropped when the reader is
  behind), waterfall rows with sequence numbers, band info, stats.
* `sdrserver.rs` (module `sdr_server`):
  - Link thread: TCP to the server (`sdrnet`), hello (token, sessions,
    receiver parameters (channel keys), RX modes, TV parameters
    (`decoder_params` without the input + Display weave / bob), band, video
    format), writer thread fed by a bounded queue (fragments dropped when
    full), reads VOTE / VIEWERS. Reconnects (0.5 → 10 s).
  - Votes: per session, per viewer, per key (value, time); `combine`:
    floats = mean, others = most common (tie: latest), only viewers present;
    no votes = keep. Receivers → `Hub::set` (the SDR glides); TV → the
    session thread (applied with `Decoder::set_params`).
  - Ticker (33 ms): starts a session's pipeline when it has viewers, stops
    it after `IDLE_S` without; waterfall rows narrowed to *Waterfall
    columns* (peak per column); BAND on change; STATE per dirty session
    (≤ 10/s); upload rate.
  - Session thread: `Decoder` (screen) → the frame's last two fields
    (weave: the woven snapshot; bob: line-doubled; fewer: repeat) → 2
    pictures per frame, always, so sound and picture stay in step →
    ffmpeg (pictures as rgb0 on stdin; sound f32 stereo through a named
    pipe on Windows / FIFO elsewhere — `AudioPipe`; a TCP input made ffmpeg
    buffer seconds; `-probesize 32 -analyzeduration 0` before each input
    for the same reason) → AV1 (`av1_nvenc -tune ll -rc vbr -bf 0
    -forced-idr`, or `libsvtav1` low-delay) + Opus → fMP4 (`frag_keyframe
    +empty_moov+default_base_moof`, 100 ms fragments) on stdout →
    `read_mp4` (ftyp + moov = init, moof + mdat = fragment;
    `moof_starts_with_key` reads trun / tfhd sample flags).
* `sdrnet.rs`: the host ↔ server protocol (u32 length, u8 type, payload).
* `server/` (`sdr-server`, tokio): host port (one host; a newer replaces
  it), web port (built-in page or `--www`, `/status`, `/ws`). Per session:
  init segment, fragments since the last keyframe (`GOP_MAX`), state,
  viewers. Per viewer: bounded queue; a full queue → skip to the next
  keyframe. Votes rate-limited (40/s), forwarded with the viewer id;
  VIEWERS sent to the host on every join / leave.
* `server/www`: page. MSE player (one SourceBuffer, AV1 + Opus), buffer
  held at 0.7–1.1 s by playbackRate 0.96 / 1.0 / 1.04, jump when > 3 s
  behind; waterfall + spectrum from the rows, passbands from the session's
  state, drag / click tunes (a paired receiver moves its offset); controls
  built from the host's parameter lists, showing the session's combined
  values except one the viewer touched in the last 1.5 s; a setting is
  sent at most every 50 ms while dragged (the last value always).
* Tested on Linux: unit tests (glide, vote combining, field rates); end to
  end with simtest `--live` + sdr-server + headless Chromium: sessions
  start on join, AV1 + Opus play in the page (720×480), two viewers' votes
  combine (10 + 20 MHz → 15; mode tie → latest; TV h_hold averaged) and
  one leaving leaves the other's; the player held 40 s of a real-time test
  stream with no stall (one buffered range, ~1 s ahead). The 2-core test
  machine runs the synth at ~14 fps, so the synth's own sessions played
  slower than real time there. NVENC and Windows: not run here.

## v0.8.63: Envelope follower whole-frame pulses; ADSR module; random Constant

* `envf`: the Onset / Beat sync / Bar outputs were audio-time pulses
  (20 ms default: a band of ~60 % of a frame's lines). A reader that looks
  at one moment of the frame (Oscilloscope line, `io.pv(..).at(0)` of a
  frame-only module…) missed every pulse whose band lay elsewhere; the
  face (pulse counts) lit each. New param `pulse_t` (after `pulse`;
  `ix` shifted, presets match params by key): Whole frames (default) —
  `frame_pulses` after `run`: this frame's events (pulse-count deltas)
  feed a `FramePulse` per output (w = width in frames ≥ 1; an event while
  high → one low frame, then its pulse; ≤ 2 waiting) and the frame's
  audio-rate buffer is filled with 0 or 1 (held to the video rate).
  Exact: the old audio-time pulses. The ADSR output and the face still
  use the exact events.
* `adsr.rs`: the envelope core (`Stage`, `Adsr`, `AdsrK`) moved out of
  `envf`; `AdsrK::new` makes the exponential coefficients once (envf's
  arithmetic unchanged: the same expressions, hoisted). `adsr()`: a
  `Simple` kernel at the video rate — trigger edge through the threshold
  every sample, Trigger (gate samples counted down) or Gate mode, velocity
  input, coefficients remade only when A / D / S / R / curve / retrigger /
  fs change; a mode change releases a held gate. Outputs Env, Inverted.
* `gen::Constant`: Mode, Min, Max, Steps, Glide, Auto rate, Seed (after
  Value) and a Sync in input. Fixed: as before (line-parallel, block
  fill). Random: serial; a draw on a rising edge through 0.5 V, on an
  auto-rate slot change (`abs · rate / fs`), and at the first sample;
  value = `hash01(seed, n)`; Steps picks a level ≠ the current one;
  one-pole glide (coefficient cached by (ms, fs)).

## v0.8.95: receiver randomiser

* `main.rs`: `random_rx(ps, damage, rng)` and `random_rx_ui` (button +
  *Damage* slider), in `receiver_tab`, each TV window's settings panel
  and the grid's (for the selected tile). App state `rx_damage` (0.3) and
  `rx_rng` (`dsp::Rng`, seeded from the clock). Bool / Choice: uniform.
  Float / Int: slider position u = default's position + N(0, 0.35·d), or
  with probability d² uniform; log sliders in log scale; Int rounded.
  Skipped: `input`, `TV_OWN`.
* Checked (Linux): 27 runs of simtest with every receiver parameter drawn
  as at damage 1 (NTSC-M, PAL-B/G, SECAM-L, PAL-M): no panic, decode
  11–30 ms; the app's button redraws the settings and the picture.


## v0.8.96: screen pictures by time

Report: a rolling / off-rate V (analog sync, V hold far off, H unlocked)
updated "choppy, laggy, not analog" while the rest ran smoothly. Measured
(simtest live, `DISPRAW`): 41 of 73 displayed pictures identical to the one
before (issue preset); the default bars, locked, 36 of 73 with *Weave
(frame pairs)*. Two causes: (1) the receiver made one screen picture per
field of the *set* (`close_field`, at its V retraces) and the pacer filled
the display's 2 per frame by repeating the last one (slow V) or dropping
(fast V): the roll moved in an irregular stutter; (2) the default *Weave
(frame pairs)* shows the field that does not end a frame as the previous
whole frame: the picture changes 29.97 / 25 times a second.

* `decoder.rs`: `Decoder::by_time` (pub, default true; only with
  `screen`). Pictures at instants exactly one nominal field period apart
  (`samples_per_field`: 2 per frame, the pacer's rate), each built by
  `screen_pic(Some(T))` from the lines drawn in [T − 2 field periods, T).
  `pictures_by_time(t0, t1)` runs at each field close: a picture at T needs
  every line before T, and the next field's picture rows start
  `row_base_half` half-lines after its retrace (t1), so instants up to
  t1 + (rbh − 1.5)/2 lines are emitted now (at most one set field late).
  In step with the signal (this field and the one before within 3 lines of
  the nominal field period, together within 2) the instant snaps to
  t1 + 4 lines: the window is then exactly this field and the one before
  (their vertical intervals on both edges: no picture line near them) —
  the old per-field pictures. Off-rate, the instants run on (no snapping):
  one picture per field period whatever the set's V does.
* `FieldLight` gained per-slot line times (`lt`), the row → slot map of
  the woven frame (`own`), per row the 0H of the last line that lit it
  (weight ≥ 0.04, `lit_t`) and the light it got (`lit_w`, sum of weights
  ≤ 1), its set-field number, retrace / end, parity and APL. `light` is a
  deque (2 fields per set field; by time, those the next window can
  reach, ≤ 8) with spare buffers; fields leaving it are folded into
  `scr_base` / `scr_base_t` / `scr_base_w` (`fold_light`: what rows no
  newer field reached show).
* `screen_pic` (shared by both modes): per row only the newest two fields
  whose beam *passed* over it before the instant count (a field passed the
  rows from its first to its latest line before T): a fast V scans a row a
  third time within two field periods — the same scan position redrawn —
  and that pass replaces the oldest instead of adding light (also where
  the passes' lines fall between rows: without it a 12 % fast V lit the
  screen ~18 % brighter every few pictures). Of those fields, the lines
  inside the window; the old "both fields and neighbours lit → the latest
  line" rule for rows without lines between rows; weighted sums as before.
  A row nothing lit: per set field the woven frame's row (as before); by
  time the last line drawn on it before T (`light`, then `scr_base`).
  Fading (screens): per set field as before (`row_age`, (age − 1)·field
  period); by time `lit_w · exp(−(T − 2P − t)/τ)`, t = when one of the
  row's newest two passes last lit it — its afterglow in the window,
  continuous across the window's edge (a slow V's gap rows glow on from
  the pass just before), where the old step was a whole field's fade; a
  row the newest passes went over without lighting (lines between rows,
  lost interlace) stays dark, as before. Parity / APL: the newest field
  with a line before T.
* Slow motion keeps one picture per set field (the beam follows each of
  the set's fields, `fields_raw` 1:1): `receiver_loop` sets
  `d.by_time = speed >= 1`; the main TV's own receiver (Composite out
  patched, `TvPre`) gets it through `Engine::slow` → `Tv::slow`
  (`Sim::run_patch` sets it from `Controls::speed`). By time, `fields_raw`
  stays per set field (normal speed uses only the latest). The TV windows
  (`ScreenRx`) are by time (no slow-motion beam there).
* `Pacer`: unchanged — the safety net (start-up, no signal, show-picture
  off, slow motion, late pictures); in steady state it passes 1:1.
* Display default: *Weave (every field)* (index 2) in `screen.rs` and
  `Controls::new` (choice list and indices unchanged; presets that store
  `deint` keep theirs).
* Profiling section 38 "dec screen pictures" (the composition).
* Checked (simtest live 1.5 s, `DISPRAW`, identical consecutive displayed
  pictures of ~73, before → after): issue preset (analog, V hold +35 %, H
  unlocked) Weave (frame pairs) 41 → 0, every field 31 → 0; PAL analog V
  hold +30 % (slow, unlocked) 20 → 0; NTSC analog V 6 % fast 0 → 0 (a
  drop every ~33 pictures before — a jump in the roll — none now); default
  bars locked: every field 0 → 0, frame pairs 36 → 36 (that mode updates
  once a frame by design). Decode time (simtest, 60 frames, `--screen`,
  3 runs): no change beyond the run-to-run noise (±1–2 ms on the 2-core
  test machine); the composition itself ("dec screen pictures") 0.6–1.4
  ms/frame, as before.
* Regression: `/tmp/reg/run.sh` and `sdr_run.sh` (chain hash + `dec.frame`
  + audio): 212 / 13 patches unchanged (`dec.frame` and the chain do not
  depend on the screen pictures). The same 212 patches with `--screen`:
  208 identical; 4 differ, none with a locked V — `rf_r_PALBG` (V
  disturbed: a field 70 lines short breaks the step, the last picture's
  instant falls in the next field, not yet closed) and `vcr_r_NTSCM /
  PALBG / SECAML` (H and V unlocked, the flywheel in step: rows not lit
  for two fields fade by time instead of by field count).
* Tests: `screen_by_time_locked_is_per_field` (NTSC / PAL, digital and
  analog sync, with / without lines between rows: by time = per set
  field, byte for byte, same parity and count),
  `screen_by_time_off_rate_v` (hold +30 % / −10 %: 72 pictures in 36
  frames, none equal to the one before; per set field the count differs),
  `rolling_picture_is_not_repeated` (pipeline: through the pacer, 2 per
  frame, no repeats; the slowest V the knobs allow, 2.5 field periods per
  field: no repeat from the pacer), `headless_screen_snapshot_fades`
  rewritten (a flat field: the rolling window pattern's content moved
  with the picture instant; checks the undrawn bottom rows are black and
  the 12 % fast V is no brighter than locked).


## v0.8.97: beam-scan presentation

Report (Windows, 165.449 Hz monitor, issue preset: analog sync, V hold
+35 %, H unlocked; CPU 18 % avg): "choppy and laggy; after slow motion it
is fluid for a second, then choppy again". Status: 2.76 refreshes per
field, not integer-locked, queue 8, missed refreshes 301 / 4292 fields.
Two causes, both confirmed with a synthetic clock (old code):
(1) the unlocked branch of `Presenter::tick` showed whole fields at the
nearest refresh: 3,3,3,2 refreshes (18.1 / 12.1 ms), a fast roll / tear
jerked at ~15 Hz. (2) Back from slow motion `main.rs` built a new
`Presenter` (refresh 0 → 60 Hz assumed: k = 1, "locked"): one field per
refresh at 165 Hz, 75 fields in its first 100 refreshes against 36 — the
simulation ran 2.1–2.76× for ~0.4 s (61 refreshes) until the estimate came.
Also: the preset stores `deint` 0 (frame pairs: 29.97 updates a second by
design), which no presentation changes.

* `decoder.rs`: `pub type ScreenPic = (Vec<u8>, u8, f32, Vec<f32>)` —
  `fields_out` and everything carrying screen pictures (`Pacer`,
  `Capture`, `weave_frames`, `ScreenRx`, `TvPre::fields`, `convert.rs`)
  gained the 4th member, the **row ages**: per picture row, field periods
  before the picture's instant it last changed — the newest line that lit
  it (0H, weight ≥ 0.04; `screen_pic`), or by time a line leaving the
  window (`t_out` + 2P: a rolling V's rows have 2–3 passes in the window,
  and the oldest leaving changes the row with no new line on it; without
  this, ~230 of 480 rows of a V hold +30 % picture changed on one refresh
  in three). 2 = nothing lit in the window. Per set field (`at` None):
  from the newest field's end. Empty = not known: `weave_frames` (frame
  pairs) and the capture card's output clear them, black / Show picture
  off pictures have none.
* `pipeline.rs`: `FieldImg::row_age`; `field_img(…, row_age, …)`.
  Recording (`receiver_loop`, `r.push_video` from `d.fields_out`) and the
  capture card are before the display queue: unchanged.
* `present.rs`: `PresMode` (Auto / Whole / Beam, choice index), `Shown`
  (`Field(FieldImg)` whole; `Rows{rgba, w, h, runs}` the beam's screen and
  the changed row ranges). `Presenter::tick` returns `Option<Shown>`.
  Beam path `beam_tick`: phase (field periods, 0..1 within the picture
  being drawn) += steps · field_rate / refresh (refreshes counted, as the
  whole-field cadence: even steps under call-time jitter); rows go in when
  phase ≥ 1 − age (`load` sorts the rows by that moment, `reveal` copies
  those passed, skipping rows already equal); at phase ≥ 1 the next field
  is popped (phase −= 1, a place freed: the simulation is paced at the
  field rate as before); queue empty → the beam waits at phase 1 (`wait`:
  late fields = field periods waited, rounded up; a stall's excess is not
  late; after a stall at most `capacity` fields). Rows nothing lit (age 2)
  take the moment of the nearest lit rows within 4 (gap rows of paired
  lines, lost interlace; their fade still changes them). Bob (`bob`): the
  presenter bobs the picture; rows between the field's lines go in when
  both neighbours have. A new screen / size, or no ages: the whole picture
  at once (= the nearest-refresh cadence). `follow` (TV windows: their
  queues are fed at the main pace and drop the oldest): queue ≥ capacity
  − 1 → 1 % faster. The main queue is not chased: the simulation keeps it
  full by design (8 fields, ~133 ms); speeding up to drain it would only
  run the simulation fast. Auto: beam when not locked, at real time
  (`speed` ≥ 0.999; TV windows in slow motion keep whole fields) and the
  queued pictures have ages (`q_times`); locked needs a measured refresh.
  Whole fields: as before (k cadence locked, nearest refresh unlocked);
  switching between the two carries the phase on (the first beam picture
  goes in whole).
* Refresh estimate: `restart()` (back from slow motion) resets the cadence
  and the beam and clears the measuring window, keeps `refresh`; before a
  first measurement (61 refreshes) the pace uses the average interval of
  ≥ 4 refreshes seen (`refresh_now`), not 60 Hz; `with_refresh` seeds a
  new TV window with the main presenter's estimate. Stats keep counting
  across a restart (`measured`, `beam`, `line_times` added).
* `screen.rs`: Display param `scan_pres` "Field presentation" (Auto /
  Whole fields / Beam scan, default 0) appended — presets without it load
  Auto; `display_hover` (hover texts of the Display tab, `param_rows` with
  salt "display"); `Screen::upload_rows` (`TextureHandle::set_partial` per
  run; a whole upload when the texture is new or another size).
* `main.rs`: `show_on` (whole picture, bobbed, or rows) for the main
  screen and every TV window (the grid paints their screens);
  `presenter.restart()` instead of `Presenter::new()`; `TvWin::new(refresh)`
  (`follow` on); status line: refresh (measuring), refresh/field ratio and
  which presentation, with the frame pairs / capture rate case named.
* Tests (`--bin ntsc_synth present`): `beam_scan_is_even_at_165` (±1.8 ms
  call jitter: the moment shown — newest row's picture minus its age —
  steps 0.362 field per refresh within 0.089, the vertical interval's 22.5
  lines; fields at 59.91 /s; whole fields 0.638, more than a refresh
  period), `restart_keeps_the_refresh` (Auto / Whole: 72 fields in 199
  refreshes after `restart`, 76 in the first 200 of a new presenter, a new
  window 72), `auto_stays_whole_when_locked` (120 Hz NTSC, 100 Hz PAL: k = 2,
  every field 2 refreshes, no beam), `cadence_is_exact_under_jitter`
  (240 Hz, unchanged), `beam_waits_for_a_late_field`,
  `beam_whole_pictures_and_bob`, `beam_scan_receiver_pictures` (the
  decoder's own pictures at 165 Hz, locked: 95 / 73 rows per refresh, none
  idle — whole fields 240 on one refresh in 2.76; rolling V hold +30 %:
  every refresh but a few while the set's beam is off the screen). Lib:
  `screen_row_ages` (locked NTSC / PAL: own rows top to bottom, ~0.94 →
  ~0.03; the other field ≥ 1; rolling: the newest row moves with the roll),
  `capture_rate_conversion` (the capture card's pictures carry no ages).
* UI-thread cost (`ui_cost`, ignored test, 720×480, the presenter + the
  `ColorImage` conversion, 165.449 Hz, fastdev, 2-core container): whole
  fields 62.5 ms per second, beam scan 67.2 ms per second (+7 %; the
  conversion of ~83 MB/s dominates both, the same bytes: only changed rows
  are uploaded, 2–3 `set_partial` per field). The GPU side (wgpu
  `write_texture` per run) was not measurable here.
* Smoke test (Xvfb, software GL): issue preset with Weave (every field) and
  Beam scan, bob with a second TV in its window and in the grid: pictures,
  status and hover text as expected, no panic.


## v0.8.98: receiver fixes, third pass
Batch 1 (sync / screen; rx_findings3 items 1–10, 30; DECISIONS 147–157):
* Item 1, noise dead zone (525 lines): white noise of 0.6–0.8 × the sync
  amplitude cuts the broad V pulses into H-wide pieces; `measure_levels`
  keyed them (porch read at sync level): each field's pieces pulled
  `blank` 15 % and the amplitude 10 % down per piece, the hysteresis
  shrank with it, more pieces — a runaway to a third of the amplitude and
  no recovery (the levels then looked implausible to the noise-filter
  widening, and the re-seed kept the collapsed span). Now no H pulse is
  keyed or counted (`nh`, `h_chunk`) through the vertical sync: `key_off`
  = 6 lines after the V integrator's trigger or a broad pulse (TDA2579:
  the key comes from the line oscillator and is inhibited in V). (A first
  version refused pulses whose porch reading lay below the slicing level;
  it also refused real syncs whose porch a strong EQ's undershoot pulled
  down — `eq_r_NTSCM` lost lock — and lost sync at 0.7 V rms noise.)
  Measured (`basic.noise` 0.15…0.7 / RF C/N 12…22 dB, NTSC, final h lock):
  0.2 / 0.21 V 0.01 / 0.00 → 1.00, 0.7 V 0.90 → 0.97, 17.5–19 dB 0.00 →
  1.00; 40 → 18 dB step 0.00 → 1.00; NTSC-J, analog, q 1 at 18 dB 0.00 →
  1.00; Fixed filter lost ≤ 19 dB → ≤ 15 dB (as labelled); PAL / SECAM
  unchanged. Captions at 18 dB come back (58–64 %). (Item 6's level
  following alone also prevents the runaway here; both stay.)
* Item 4, studio separator with impulses: the noise gate held the last
  good sample through an impulse; an impulse just before a sync edge
  delayed the edge by the hold, one inside stretched the pulse, and those
  displaced pulses were timed. `imp_last` (the gate's last impulse sample);
  a non-broad pulse whose leading edge had gated samples within
  tail + 2 × the filter is dropped (the AFC / digital timebase coast).
  Rows > 3 px off (edge picture, RF impulses, 13 runs of 12…39 frames,
  q 0.5 / 0.75 / 1): NTSC 1000/s amp 6 analog 188 / 291 / 257 → 185 / 78
  / 34, digital 65 / 73 / 86 → 54 / 40 / 38; 3000/s amp 3 analog 103 /
  322 / 289 → 98 / 48 / 43, digital 115 / 108 / 114 → 99 / 61 / 46; PAL
  1000/s amp 6 analog 68 / 267 / 225 → 63 / 21 / 21, digital 81 / 58 /
  60 → 54 / 27 / 23 (digital with item 5).
* Item 5, digital false pulse: `run_h_ideal` put the whole error of a
  far pulse into the next expectation and a quarter into the period: the
  next real pulses fell outside ±6 % and up to 8 lines slid ~12 px per
  line until the re-snap. Now (line still on its pulse) an error > 1 % of
  a line moves the next expectation by half, the period by ≤ 2 % of a
  line / 4. Impulse amp 4: rows 429–443 −49…−136 px → row 429 only.
* Item 6, level following: (a) `measure_levels` moves `slice` by the same
  shift as `blank` (a level shift moves the whole coupled signal: one
  time constant; the slice's own RC handles the amplitude); (b)
  `sep_clamp` tests the scatter of the minima's steps (a smooth ramp —
  hum — is a tip; before, any 8-line range over 20 mV froze the clamp,
  i.e. through the whole vertical interval of a strong hum), σ from the
  steps (range ≈ 1.6σ) (a first version also followed a drop at 10 % of
  the sync instead of 30 %: not needed, and a strong EQ's undershoot then
  shifted the levels — `eq_r_SECAML` h lock 1.0 → 0.77); (c) with the minima rising over the 8 lines a keyed separator
  (q ≥ 0.5) moves `blank` and `slice` with the rising tip (TDA2579: keyed
  by the line oscillator through the V interval); the cheap one does not
  (entry 25 still tears it, h 0.83 with (c) at q 0 — kept below 0.8).
  200 mV NTSC with harmonics q 0.5: digital h 0.968 V lost → 1.0 V
  locked, analog 0.79 → 1.0; PAL 300 mV: digital 225 black rows V lost →
  locked, analog h 0.12 → 1.0.
* Item 8, `sync_min` (new, 50 mV): the slicer's hysteresis ≥ 0.45
  `sync_min` (`lv`, `count_h_pulses`), and `too_weak`: an H pulse less
  than 0.9 `sync_min` (less 3σ) below its porch window and less than
  twice that below its front porch is not passed on (a 14–29 mV sync on
  a picture with setup was sliced as the whole ~11 µs blanking interval
  against the black: sync + setup below the front; a sync deep below its
  front porch is kept — a strong EQ's undershoot or tilt can pull its
  porch window down: `eq_r_NTSCM` lost lock with the porch test alone,
  `eq_r_PALBG` partly with a width rule). Pattern 14, procamp.sync 0.05 /
  0.1 / 0.15 / 0.17: h lock 1.0 → 0.25 / 0.25 / 0.0 / 0.0 (digital; analog
  0.0); 0.2 (57 mV) still 1.0. The V of a sub-minimum
  sync can still trigger on the vertical blanking (TODO 13).
* Item 7, torn picture standing still (H hold beyond the hold range):
  kept. The out-of-lock fast φ1 (afc_auto) re-phases on the equalising
  pulses each field; a real set shows "a more-or-less stable torn
  picture" (repairfaq TV FAQ: incorrect lock). DECISIONS 154.
* Items 2 / 30, screen as the eye sees it (rule 4): `screen_pic(at,
  smooth)`; `pictures_by_time` passes smooth = not in step (and two field
  lengths known). Per row sg = Σ wt · g(T − t) · ρ over every field in
  `light`, g(τ) = (min(τ, D) − max(0, τ − 2P))⁺ / D, D = this field + the
  previous (a V near its pull-in edge alternates long and short fields),
  ρ = min(1, P_v / P) (a fast V not brighter: entry 115). The box's
  contributions (newest two passes) give the detail, scaled by sg / their
  sum; rows the box misses take the g-weighted lines. `light` is kept to
  T − 2P − 2 P_v. Measured (`live.sh`, flat 50 %, analog, 3 s): hold +30 %
  median row-pair step 64.5 → 0.5, rows jumping > 30 % 64 → 14 % (the
  moving VBI bar), picture mean 61–99 → 76–96 (bar coverage); +13 %:
  bands gone, 15 → 9 %; 625/50 on 525: 109.5–114.2 → 95.0 steady (the
  10 Hz beat gone; 50/60 of the rate); locked: identical. `persist_ms`
  default 15 → 1 ms (P22): rolling ±13 / +30 / slowest (2.5 P) unchanged by
  it.
* Item 3: a row's sum above 255 keeps its excess (`ovf`, per pixel and
  channel), spread half to each neighbour row after the fade pass. White,
  il_pair 100 / 50 / 240p: 127.5 / 191 / 127.5 → 255 / 254 / 252.5.
* Item 9: `scr_last` (last instant) — entering the step, a snapped instant
  ≤ last + ½ P moves one field on; in-step tolerance 3 → 4 lines while in
  step (`scr_step`).
* Item 10: `il_mains_dev` label "(rms)".
* Decode time (simtest, fastdev, `PROF=1`): locked NTSC 11.1 / 11.4 /
  11.8 → 12.1 / 11.3 / 11.9 ms (noise; slice_sync 3.1–3.4 → 3.3–3.7 ms);
  rolling (hold +30 %) with the screen 13.1 → 13.5 ms, its screen
  pictures 2.8 → 3.7 ms (the eye integral; the row accumulation now sums
  RGBA at one stride, which the compiler vectorises — locked pictures
  0.77 → 0.82 ms).
* Regression (212 + 13 SDR patches, against v0.8.97): 113 + 13 pictures
  changed, 8 + 3 chain hashes (TV Composite out / Decoder chains carry the
  decoded picture). No NOPIC / NOHASH, no lock lost: 118 locked patches
  stay locked with h 1.0, mostly ±1–2 codes (the slicing level now riding
  with the keyed black level, no keying for 6 lines after V: sub-sample
  edge timing of the first lines); `rf_r_PALBG` / `rf_r_SECAML` h 0.98 /
  0.97 → 1.0; `eq_r_PALBG` / `eq_r_SECAML` (a random, extreme EQ that
  differentiates the sync) stay locked but anchor the lines on another
  edge of the distorted sync (29–90 px, a different clamp level); V
  unlocked in both (VCR reverse shuttle `vcr_r_*`, SDR `v_fm`,
  `vhs_bars`): different chaotic rolling (mean h over 40 frames
  0.63 / 0.61 → 0.75 / 0.66).
* Tests: `noise_split_broad_pulses_do_not_key_the_levels`,
  `impulse_hit_pulses_are_not_timed`, `separator_follows_strong_hum_with_harmonics`,
  `sync_below_the_chip_minimum_is_not_separated`, `paired_white_keeps_its_brightness`,
  `rolling_picture_is_even_to_the_eye`, `screen_instants_never_go_back`
  (each but the last failed with the old behaviour).

Batch 2 (colour; rx_findings3 items 11–21, 23; DECISIONS 158–168):
* Items 11 / 13, PAL V-switch sticking: `line_params` held the flip-flop
  on every line while `pal_id < −PAL_ID_FLIP`; with it held the ident
  (−bq · sw, sw frozen) read −sin of the static phase error (≈ −0.11 at
  4.5–6.5°) and stayed below the level for ever. Now `held` = `pal_id ·
  acc < −PAL_ID_FLIP` (the ident after the ACC: the ident detector is fed
  with the regulated burst) and a held line feeds the ident 0 (US4133002:
  while disabled the detector "samples every pulse", the capacitor
  charges toward their mean): it relaxes to neutral, releases the
  flip-flop in a few lines, and repeats if the phase came out wrong. The
  killer still reads the ident before the ACC (`kd`, 0 on held lines).
  PAL-M field100 100 ppm: colour off every frame → on; PAL-B/G ±100 / 90 /
  150 ppm, 90 ppm burst outage, `dl.json` slip + apc_dc 20 + 50 ppm, sc_off
  300 + slip: killed → on, hue 118.6° (ref 118.6), sat 0.1623–0.1629 (ref
  0.1624); killer + PAL-D off: 278 → 0 V-inverted rows. 5 % burst + chroma,
  killer_thr 2, acc_range 16: off 60 frames → on, hue 118.2°, sat 0.1297
  (= 16 / 20 of nominal: the ACC range); killer_thr 5 / 8 off (burst 4.8 %).
* Item 12, ident error dragging loop and ACC: the v0.8.93 switched
  reference (`pal_sw_ref`) followed the flip-flop; with it out of phase
  the detector saw the burst ±90° alternating until the slow ident
  re-phased it. Now (DECISIONS 159) the switched reference takes its swing
  from the burst itself when that contradicts the flip-flop: `pal_ff`, the
  line pair's cross product against the flip-flop (oscillator-independent),
  regulated, over 3 lines, wrong below −0.7 — only with the oscillator
  within 90° (the pair's in-phase part > 0); beyond it, and while the ident
  does not confirm the flip-flop, the plain detector averaged over the
  line and the previous keyed line (`pal_apc`; bursts within ±50 %, else
  no step). `dl.json` delay step (frames 4 / 5 / 6 / 8 / 12, sat ref
  0.1625): rows at hue 62° and colour → 0, sat 0.134 / 0.205 / 0.182 /
  0.168 / 0.163 → frame 4: V inverted to the ident's re-phase (~110 lines
  a field), U and |V| unchanged; then 0.170 / 0.166 / 0.164 / 0.163 (the
  remaining +5 % is the synchronous ACC after the step's own −90° burst
  phase jump); pal_id_tau 100: killed frames 6–10 → back by frame 8. A
  first version used the line pair alone: its walk in burst-less noise
  was larger than before (rms 62° vs 40° at 0.2 V: each noise sample in
  two consecutive steps, and the plain burst's signal is cos 45° of the
  switched one); now equal to batch A (`nob_pal.json`, frames 6–24, 0.12 /
  0.16 / 0.2 / 0.24 V: 27.5 / 35.9 / 40.5 / 46.7° vs 27.5 / 35.9 / 39.8 /
  43.9°; the reviewer's frame-8 case 0 / 0 V-inverted rows in the
  burst-less half, as batch A).
* Item 14, PAL VCR trick play: kept (DECISIONS 160). Still / search /
  slow sat 0.238 / 0.009 / 0.200 → 0.171 / 0.000 / 0.166 (ref 0.162; search
  is mostly killed by the deck's noise bars as before); V-inverted rows
  162 / 25 / 34 → 159 / 6 / 37: each field's top ~110 lines until the
  ident re-phases (US4258384: special playback breaks the PAL sequence;
  professional VTRs correct it with a 1H delay / V inversion).
* Item 15, VIR on an unlocked V: `want_vir` needs `v.locked`;
  `vir_update` also checks the 50 IRE luminance (37–47 µs, 0.4–0.6 of
  white) and 7.5 IRE black (49–59 µs, −0.05…0.15) references;
  `vir_seen` (5-field history): present after 2 of 5, absent after 4
  missing fields (was 30). field100, no VIR sent, analog v_hold −12: hue
  +45.5° pinned, sat ×1.28 → identical to VIR off (L/M/R +0.2 / +0.4 /
  +0.5°).
* Item 16, VIR hue knob: `rot` drops `c.hue` while VIR is in control
  without preference, and the VIR measurement too. Hue 40 / 60 / 90 / 180:
  +0.5 / +15.4 / +45.4 / +135.5° → +0.5° at every setting.
* Item 17, fast killer: `killer_r`, the killer filter run on `nomb` on
  every line; the killer compares `killer_f / killer_r`. Burst stepped
  down from 1: off at 0.09–0.11 → on at 0.09, off at 0.08; up from 0: on at
  0.13, off at 0.11 (thresholds 8.4 / 11.9 %), NTSC and PAL. SECAM the
  same (`line_params_secam` takes `nomb`; its ident reads ~1.15 × the
  procamp level): down off at ≤ 0.10 → on to 0.07, off at 0.065; up bands
  (0.79) at 0.11 → off to 0.095, on at 0.10.
* Item 18, comb_err: the fetch uses `dsp::sinc_row(mu)` (one row of the
  10-tap Kaiser β 4 interpolator; `build_sinc` now builds its table from
  the same function, bit for bit). 3-line comb, EBU bars: 10 ns sat 0.966
  → 0.986 (phase-error loss 0.987), 40 ns 0.77 → 0.806 (0.811).
* Item 19, y_roll: `Biquad::lowpass_3db` (bisection on the digital
  response, Q 0.6). yc 2 tones (NTSC): 3 MHz setting 2.98 MHz −4.4 → −2.9
  dB; 2 MHz setting 2 MHz −4.4 → −3.0 dB. `luma_comp` follows.
* Item 20, apc_damp at gain 1: label "Burst PLL damping (below gain 1)"
  and comments (dead-beat: both poles at 0). No behaviour change.
* Item 21, hue drift: two OU stages of τ = `hue_drift_tau` (new, 60 s)
  per field (σ 0.4 √2, x clamped ±1). field100, hue_drift 30: field
  difference 1.5 / 0.6° → 0.00°, frames 60 → 90 +0.6 → +10.5° → +0.45 →
  +0.47°.
* Item 23, VCR + TBC hue jitter: kept (DECISIONS 168): a direct-colour
  TBC corrects each line from its own burst, whose measurement tape noise
  degrades (US4780770).
* Regression (212 + 13 patches against batch A): 49 + 1 changed, no
  NOPIC / NOHASH, no change of lock or colour status: PAL patches (the
  line-pair loop: start-up only — `procamp_d_PALBG` mean diff 1.7 codes at
  frame 6, 0.04 at 12, 0 at 20), the standards converter (PAL-B/G target),
  `decoder_r_NTSCM` and `vhs_bars` (hue drift on, item 21). Decode time
  unchanged (NTSC 10.2–11.0 → 10.2–10.5 ms, PAL 17.4–17.6 → 15.1–15.4,
  yc 4 / 5 with comb_err 10.4–19.0 → 10.5–19.7).
* Tests: `pal_v_switch_never_sticks`, `pal_v_switch_break_leaves_the_loop_alone`,
  `fast_killer_keeps_its_hysteresis`, `comb_delay_error_costs_only_its_phase_error`,
  `luma_roll_off_is_minus_3_db_at_its_setting`,
  `vir_needs_a_locked_v_and_bypasses_the_hue_knob`, `hue_drift_is_slow`.

Batch 3 (luma / clamp / AGC; rx_findings3 items 24–29, 31–33; DECISIONS 169–178):
* Item 24, sync AGC and chroma: `line_params` read the burst × the line's
  AGC gain (`gk`), the ACC regulated that, but `decode_line` scaled the raw
  chroma by `acc / span` only. Now `cg = acc · agc / span` on composite (the
  AGC is ahead of the Y/C split); S-Video's C does not pass the Y wire's
  AGC (`agc_c`: `gk = gk0`; SECAM's ident amplitude likewise). Red field,
  AGC on, NTSC / PAL, signal ×0.5 / 1 / 1.5: (127, 31, 31) / (194, 2, 3) /
  (255, 0, 0) → (194, 2, 3) at every gain; S-Video Y ×0.5 (128, 31, 31) →
  (194, 2, 3). SECAM unchanged (limiter).
* Item 25, AC coupling with the AGC: `clamp_pass` (clamp 2) subtracts
  `ac_ref / agc_at(t)` (the bias after the AGC). NTSC steps ×0.5 / 1 / 1.5:
  66…255 / 0…237 / 2…209 → 0, 33, 84, 135, 186, 237 at all three; PAL /
  SECAM 48… / 0… / 0, 9… → within 1 code of ×1.
* Item 26, adaptive clamp and teletext: the noise update (`st.nse`) skips
  the lines above the picture (row < 0 by the set's V, computed in
  `clamp_pass` from `v_t`). PAL, 100 mV hum, `clamp_nf` 1 − 0, rows 0–50:
  +2.2…2.6 → 0.0 codes (NTSC 0 → 0). The EN 300 706 run-in starts ~9.9 µs
  nominal (the encoder's at 10.3 µs, within +0.4), so a porch window to
  10.1 µs reads real teletext; the separator's porch reading moves the
  picture < 0.01 code with teletext on / off (left).
* Item 27, tube coupling: `Track::dc_apl` is an Option, charged with the
  first field's picture-line mean. 50 % field, `dc_ratio` 0: dc_tau 100 ms
  frames 2 / 3 / 6 196 / 170 / 129 → 105 / 105 / 105 (steady 105); 3 s
  frames 2 / 30 / 120 230 / 197 / 139 → 105.
* Item 28, saturation on RGB: `sat_knob()` (VIR in control or RGB without
  `rgb_sat` → 1) in the row conversion and the ABL's beam current; new
  choice `rgb_sat` ("No (RGB inserted after the colour control)" default,
  "Yes (RGB matrixed to YUV)"). RGB bars, saturation 0 / 2: grey /
  over-saturated → identical to 1; component unchanged (0 grey).
* Item 29, CRT driver: `crt_bw` (new, 5 MHz; 0 = ideal), `CRT_Q` 0.64,
  `Biquad::lowpass_matched` / `lowpass_matched_3db` (dsp.rs; Vicanek's
  matched 2nd-order: impulse-invariant poles, zeros fitted to the analog
  magnitude — no bilinear zero at 6.75 MHz; falls back to `lowpass_3db`
  past its reach, f3 > ~0.39 fs). Run as its impulse response (`crt_h`,
  tail < 1e-3, DC gain 1: 4 taps at 5 MHz) inside `row_px` on the clipped
  R, G, B planes, settled on each line's first pixel. Only with
  `dec.screen`: `cur.px` (the light) is the driven line, `raw_px` the one
  before it, from which `frame` is woven (the set's outputs); `scr_frame`
  is the screen's woven frame (`screen_pic` per set field starts from it).
  S-Video screen / frame (`LU/fr1.py ... --screen`): before 0.0 dB at every
  frequency; now NTSC 1 / 2 / 3 / 4 / 5 / 6 MHz −0.1 / −0.35 / −1.0 / −1.9 /
  −3.0 / −4.0 dB, PAL 4 / 5 MHz −1.9 / −3.0; NTSC's 7 MHz fold at 6.5 MHz
  15.4 → 9.5 codes. `--out` / `dec.frame` unchanged (flat to 5 MHz). (A
  bilinear biquad gave −14 dB at 6 MHz; a separate pass over the finished
  rows cost +1.7 ms per frame here, in `row_px` +0.75.)
* Item 31, SECAM AGC porch: `level_window()` = `clamp_window()` for SECAM
  (black level in `measure_levels`, `too_weak`); `porch_window()` stays the
  noise window (SECAM: around its own mean). SECAM-L grey, AGC on, sync
  rise 250 / 500 / 1000 ns: 130 / 132 / 143 → 130 / 130 / 130. NTSC / PAL at
  1000 ns −5 / −3 codes kept (DECISIONS 176: the porch window reads the
  out-of-spec slow blanking edge).
* Item 32: `clamp_tau_max` label "(at least the normal one)", README.
* Item 33: README brightness sentence (the lift is since v0.8.46).
* Regression (212 + 13 patches against batch B): 47 + 0 changed, all
  SECAM (item 31's black-level window: sub-sample timing, mean 0.05–0.10
  codes, no row off by > 1 code), no NOPIC / NOHASH, no lost lock
  (`vcr_r_SECAML`, unlocked before and after: h lock 0.71 → 0.85). Items
  24–28 act only off the defaults (AGC, AC coupling, `clamp_nf`, DC
  transmission, RGB input); item 29 only on the screen (`--screen`, the
  app). Decode time (60 frames, 3 runs): `--out` unchanged (NTSC 11.4 /
  11.5, PAL 16.5 / 16.7, SECAM 17.2 / 16.9 ms); screen +0.6–1.4 ms (NTSC
  12.1 → 12.9, PAL 16.6 → 18.0, SECAM 19.7 → 20.4; this build is SSE2 only,
  the Windows build targets znver4).
* Tests: `sync_agc_acts_on_the_chroma_too`, `ac_coupling_keeps_black_at_any_agc_gain`,
  `adaptive_clamp_ignores_vbi_data`, `tube_coupling_starts_charged`,
  `saturation_knob_not_on_rgb`, `crt_driver_rolls_off_the_screen_only`,
  `secam_agc_reads_the_porch_not_the_sync_edge`, dsp
  `matched_lowpass_follows_the_analog_stage`.

Batch D (inputs / VBI / presets / modules; rx_findings3 items 34–46; DECISIONS 179–191):
* Item 34, frame store: `Decoder::want_pair` (set by `DecoderM::decode_io`,
  the TV Composite out's receiver and the Decoder module) snapshots the
  woven frame (`pair_frame`) and the VBI lines (`pair_vbi`) in
  `close_field` when a frame's second field is complete (`last_field` 1,
  or every field when two in a row have the same parity: non-interlaced).
  The outputs use the snapshot: both fields of frame n − 1 after block n,
  in order, the VBI delayed with them. Before, the woven frame at the
  block end carried field 1 of n and field 2 of n − 1 (field 2 of frame n
  closes in block n + 1). AV-sync flash (odd / even rows lit at frame N):
  direct 31 / 32; one TV 31 / 33 → 32 / 33; three TVs 31 / 35 → 34 / 35;
  Decoder + Encoder 31 / 33 → 32 / 33; PAL one TV 26 / 28 → 27 / 28. VITC
  through one / three TVs: 1:09 (as direct) → 1:08 / 1:06 (with the
  picture).
* Item 35, VBI chroma: `Encoder::rephase_vbi` (in `encode_slices`, colour
  on, not SECAM) re-phases each passed line's chroma from the burst it was
  received with to the output line's subcarrier: the received burst
  against the output line's phase gives Δ (NTSC: −A e^{jΔ}; PAL: (A/√2)
  (−1 + j·alt) e^{jΔ}, the swing alt from the neighbouring passed line,
  whose burst turns +90°·alt); the line is demodulated against the
  received subcarrier (two one-cycle boxes: nulls at fsc multiples, −3 dB
  ≈ 1.1 MHz), w = 2j·LPF, and its chroma Im{w e^{j(θ+Δ)}} replaced by
  Im{w′ e^{jθ}} (PAL: V inverted when the swings differ) from the splice
  start to the line end. Lines without coherent chroma (data: |Σw| <
  ½Σ|w| or mean |w| < 0.1 burst), already in phase (< 1°, same swing), or
  without a received burst pass sample for sample. vsch0 + VIR, the
  downstream set's bars: yellow 253/153/74 → 196/196/4 (direct 194/194/2);
  teletext / captions / VITC through the TV out 100 % as before.
* Item 36, converter: `enc_params` with vits, cc, teletext, wss, vitc,
  vir, cp_mode off — the output VBI blanked (conv_N2M default captions →
  none, P2P / N2P teletext 100 % → none). New `vbi` (appended, off): the
  received lines (`want_vbi` + `want_pair` on its decoder) go out when the
  source and target share lines, colour system and line length.
* Item 37, ranges: `Param::clamp_value` in `ParamSet::set` (simtest
  `--set` / `--dec` / `--at`, every internal set), `copy_values` and the
  preset loader's `apply_set`; `peaking_detail` clamps its centre to
  1–4 MHz. pre_bad_peak_freq / `--dec peak_freq=0.02`: panic → runs;
  contrast −5 → 0.2, killer_delay 1e9 → 60 (colour back after 60 fields),
  input 7 → 3 (RGB).
* Item 38, VITC: `VbiMonitor::feed_line` resets the presence age only on a
  CRC-good word; a sync-paired line is a (damaged) VITC line only while
  VITC is present, else it goes on to the teletext check. 625-line VCR
  playback, VITC off: `vitc_ok` Some(0.0) → None; VITC on: 100 %.
* Item 39, SDR black-level AGC (positive modulation): pass 1 gives each
  line's tip centre (the run of 16-sample boxes below a fifth of the way
  from the lowest box to the line's mean, around the lowest box); pass 2,
  a flywheel (`Rx::gate`, gain 0.1, capture ±hsync/2; cold start: the
  median) keys the gate; pass 3 reads the porch 0.5–4 µs after the sync
  at the gate. `IN/rowsd.py`, sdr_pos (SECAM-L) black AGC: −100 / −55 /
  −45 / −35 dBFS mean 126.1 / 132.7 / 132.2 / 122.1 → 126.2 / 126.1 / 125.6
  / 120.0, row SD 0.40 / 2.15 / 2.41 / 2.47 → 0.24 / 0.36 / 0.85 / 2.06;
  sdr_posN (NTSC) clean row SD 1.69 → 0.08 (mean 124.8 → 121.0: the gate
  no longer reaches into the tip; the SSB burst's envelope lifts the porch
  a little). A first version (half-way threshold) ran the low run into the
  demo presets' tilted porch (gate 1 µs late, v_clean 131 → 111); at a
  fifth: v_clean 131.1 → 131.0. Peak-white and negative modulation
  unchanged.
* Item 40: `preset::patch_from_json_warn` names an unknown module kind,
  its node id and cable count; `apply_json` returns it as a warning.
* Item 41: Receiver-tab hint for S-Video C alone (killer on: black screen).
* Item 42: `DecoderStatus::v_div` (set with `v_locked` from the set field's
  length in signal field periods), `v_text()`; v_free 80 / hold 38 /
  range 24: `v_div` 2, "locked to every 2nd field (half rate)".
* Item 43: `main.rs` `random_rx` swaps crossed `RX_ORDERED` pairs after the
  draw. 2000 draws at damage 0.3 / 1: no pair crossed, every value in
  range, toggles still ~50 %.
* Item 44: switcher `drift` default 0.05 → 0.003 Hz (sw_unl with B: burst
  0.027 / colour killed at 0.05, 0.141 / colour on at 0.003).
* Item 45: Delay `delay_of` from 0; tap 0 = the input (block and sample
  paths).
* Item 46 KEPT (DECISIONS 191): a mismatched tape colour system kills the
  colour on every PAL system (B/G 0.018 V burst, I 0.017, N 0.018, M 0.128
  without the swing), NTSC with PAL rotation 0.138 killed.

## v0.8.99: sync protection by pulse width

* Owner report: a Mixer at level −0.03 with *Keep sync + blanking* still
  showed the red and blue bars (and the blue castellation). `protect` and
  the per-sample loop path kept every sample of the main input below
  `SYNC_THR` (−0.1 V); saturated blue / red chroma dips below that for half
  a subcarrier cycle, so those troughs came through from the input.
* Now a sync pulse is a run below the threshold at least `sync_min_run`
  (spl / 64 ≈ 1 µs; the narrowest sync, the equalising pulse, is 2.3 µs)
  long, widened by 2 samples each side. Block path: runs measured in the
  block; a run cut by the block edge counts when it lies in the raster's
  blanking. Loop (per-sample) path: run so far + the run ahead when the
  source is readable ahead; inside a loop with nothing ahead, a short run
  counts only in the raster's blanking.
* Test `keep_sync_ignores_chroma_troughs` (bars → Mixer level 0, modes 1
  and 2: active line < 0.01 V, sync tip kept).


## v0.9.x: radio-waves module

Design: `scratchpad/rf/RF_DESIGN.md` (owner decisions §I binding). A true 2D, top-down radio
world feeding the SDR through band cables; vertical polarisation only (TMz). Built in phases
P1–P7; decisions with their guard tests are DECISIONS 193–279 (the whole module: *The module as
built*, after P7).

### P1: physics core (CPU, f64, no UI)

`src/rf/` (`pub mod rf` in lib.rs; nothing else in the app uses it yet — no engine, SDR or UI
change, regression patches unchanged).

* `physics.rs` — constants, `wavenumber`, `Pol` (only `V`), `hankel2_0` (series ≤ 12 /
  Hankel expansion), `free_space` = ½H0 (2D Friis) and its delay-free / leading-order forms;
  `fresnel_cs`, `utd_f_exact`, `utd_f` (GPU-shared piecewise: small form < 0.01, 256-entry log
  table, asymptotic > 20); `Material` (P.2040-3 Table 3 + water + custom; `key` / `from_key`
  strings for scene JSON), `gamma` (TMz), `slab_rt_faces` / `slab_rt_eff` (centre-line
  referenced), `Surface` {Slab, HalfSpace}; `utd_wedge` (KP + Luebbers, ISB terms × (1 − T),
  boundary-side override), `LossyWedge` {Luebbers, Reciprocal (default)}, `Wedge` {n, faces,
  kind Block / WallEnd / Junction}, `boundary_eps`.
* `antenna.rs` — `Mom` (elements = line currents, `SelfZ` Resonant / Wire, optional crossed
  `Feeder`), `solve_dense`, `Solution` (currents per unit forward wave, Z_in, accepted power);
  `AntennaType` Isotropic, Dipole, Yagi, Lpda, Corner (corner / panel), Array (steered, squints),
  Horn (H-plane sectoral, aperture integration, guide cut-off), Custom (`CustomPattern::parse`
  CSV); `Antenna` {kind, z0 75, balun, eff, ld 200} with `pattern`, `zin`, `lut_grid`, `lut` →
  `PatternLut` (complex [freq × angle], angles from the array size, frequencies refined).
* `scene.rs` — `Scene` {walls, blocks, regions, t_junctions}; `Geometry::build` compiles walls
  (two-sided slabs) and block edges (one-sided, outward normals) to `Prim`s, finds diffracting
  `Vertex`es (free wall ends n = 2, L-junctions in their sector > π, convex block corners; T
  junctions and wall / block contacts skipped), `cast` (closest hit, brute force),
  `leg_crossings` (all hits, opaque → blocked), `lossy_db` (region crossing lengths).
* `trace_cpu.rs` — `trace_tree`: wavefront SBR by depth (rayon per level), R and T children
  within `max_refl` / `max_trans` / amplitude cutoff, `next` adjacency (cyclic TX fan, open vertex
  fan; next(child) = child(next(parent))), exact boundary rays (`insert_boundaries`), unique
  reflection sequences with collision check. `refine`: exact image method + side checks + leg
  validation. `trace`: TX trees → specular paths; vertices validated as targets (≤ 2 reflections),
  lit vertices shoot fans (2^11 rays over their exterior sector); order 1 and 2 paths joined per
  chain; boundary sides from the GO paths; exact cutoff; `TraceStats`. `beam_field`: field at a
  point from the beam quads (TX: a·½H0(k|x − x_v|); fans: Σ E_i D_i e^{−jks}/√s), the CPU form
  of P5's fragment shader.
* `channel.rs` — `Band` {fc, fs} (`from_start`, `bin_freq`, `coarse` 33 points, `grid` with the
  LUTs' points), `path_coef` C_p(f) (everything but the delay), `coefs`, `h_at` (exact),
  `synth_h` (H on the N-bin grid, delay phasor by recurrence re-seeded every 64 bins), `TimeLimit`
  {ir_us 20, pre 32, guard 64, taper 32} and `time_limit` → `Taps` (L = next pow2 ≥ span + pre,
  N = 4L, `h_fft` in rustfft order with the `pre`-sample bulk delay, `h_band` without it).
* `reference.rs` (tests only) — real-order Bessel J / Y (series / Schläfli), the wedge eigen-series,
  Fresnel–Kirchhoff, characteristic-matrix slab. `tests.rs` — the `rf_` tests.

Measured here (2-core Xeon, fastdev, CPU f64):
* office floor 6 × 4 rooms (58 primitives, 24 diffracting vertices), 1 TX, 4 probes, refl 4,
  trans 4, diff 1: 2^12 rays 1.8 s (SBR 0.33 s, 0.41 M TX records; incident + 19 fans 1.4 s,
  1.43 M fan records), 15 106 paths; 2^14 rays 2.4 s. Channel for the 4 probes (C_p at 33
  points, H on 8192 bins, taps) 0.8 s.
* corridor, 2 walls, 2^16 rays, 16 reflections: 1.1 M records, 0.4 s.
* antenna LUTs: Yagi-6 19 ms (150 frequencies), LPDA 0.23 s (309 frequencies × 2193 angles,
  10.8 MB).
The CPU tracer is the test reference; the fallback for machines without a GPU (P3 / P4) needs the
grid traversal and lower defaults (TODO).

### P2: band cables, SDR Band in / Band out

A second cable type, `PortKind::Band` (`patch/mod.rs`: `Port.kind`, `band_port()`,
`kinds_match`; `modules::port_kinds` caches each module type's kinds). Everything else is
`Signal` and takes none of the new paths: the 212 + 13 regression patches are bit-identical.

* `patch/band.rs` — `BandFrame` {centre_hz, fs, r, data: Vec<Complex32>} (one per video
  frame, n · R samples; empty = silence). Units: complex envelope in √mW, rms-normalised, mean
  |x|² = power in mW (`dbm_amp`, `centre_of`). `Align` brings a cable's band into a reader's
  (`run(src, n, spl, fsv, r2, c2, Aa, out) -> Aligned {None, Direct{res_hz}, Buffer{res_hz}}`):
  same rate, centre within ½ bin and an ideal anti-alias filter → `Direct` (the cable's own
  samples, no copy); otherwise a fast-convolution resampler: one block per TV line (hop spl·R,
  overlap p·R with p = `block_p(spl)`, the smallest even p ≥ 12 % of a line with spl + p 7-smooth:
  114 in 525, 144 in 625), FFT at the cable's rate, bin map (integer-bin shift s by the centre
  difference, gain of a Kaiser-windowed (80 dB) kernel designed on the faster rate's grid,
  time-limited to p video samples; ideal: cut 0.3 MHz inside both bands' edges; real: the SDR's
  anti-alias response at the true frequency, out-of-band bins fold mod N2), inverse FFT at the
  reader's rate, block phase e^{j2πs·B/N1} from the stream index (exact integers), samples
  [p·R2/2, p·R2/2 + hop) kept. Delay `delay_s` = p/2 video samples (3.98 µs NTSC, 4.06 µs
  PAL). The residual offset (≤ ½ bin = fsv/(spl + p) ≈ 14 kHz / 2) is the reader's carrier
  rotation. Another standard (src.fs ≠ R·fsv) or a wrong length → `None`.
* Engine (`engine.rs`) — `Inst` {in_band, out_band, bands, bands_prev}: band frames are owned
  per output, reused, never pooled; `run_group` gives band outputs no pool buffer, the
  readers' bookkeeping keeps them alive (still ordering the groups), the end of a frame swaps
  `bands` / `bands_prev` for back edges and drops the frames of unpatched band outputs.
  `jack_ok` / `wiring` accept a cable only between ports of the same kind (a band never into a
  modulation jack); `band_cable` per cable keeps band cables out of the cross-standard
  resampling / history and of `prepare_phys`. `exec` hands a band input in place (`Cx::band`,
  previous frame on a back edge, None across standards) as `Io::band_in`, a patched band output
  as `Io::band_out` (unpatched / signal slots None; band outputs get an empty `outs` slice), and
  under bypass copies the same-key band input (else silence). A module with band ports must be
  frame-only (debug assertion). The domain rule is unchanged: band inputs count as inputs.
* `Patch::connect` refuses kind mismatches; `Patch::sanitize` drops them and clears a coax model
  from band cables. Presets need nothing new: cables are saved by port key ("band" on both
  SDR ports; input 16 and output 3 are appended).
* SDR (`modules/sdr.rs`) — `BAND_IN` = input 16 ("band", Band in), `BAND_OUT` = output 3
  ("band", Band out); params appended (group *Antenna*): `ant_fs_dbm` −10 dBm (−80…20),
  `ant_db` 0 dB (−40…40), `tx_fs_dbm` −10 dBm (−80…20), `band_out` choice (0 the transmitters,
  1 the ADC band). Band in: `bin_align.run` before the mixer, then per 64-sample block
  `acc += x · 10^((ant_db − ant_fs_dbm)/20)` rotated by `Osc(res/fs + lo_shift)` (a plain add
  when both are 0) after the transmitters, before spurs / impulses / multipath / phase noise /
  LNA / ADC. Band out 0: a second accumulator `acc2` with each transmitter's clean carrier
  (`VOut` / `AOut` {fcl, phc, ac}: `fband` without the tuner error, its own phase
  `ph_band_c` / `ph_fm_c`, level without fading or anti-alias attenuation), × `tx_fs_dbm`; when
  every transmitter's received carrier equals its clean one (`same_v` / `same_a`: no fading,
  ideal filter, no tuner error) the received sum less the noise is taken instead (no second
  mix). Band out 1: `self.band` × `tx_fs_dbm` after the artefacts. Metadata: centre = start +
  fs/2, fs = R·std.fs, r = R.
* UI (`patch_ui.rs`) — band jacks are violet-rimmed hexagons, band cables violet and 5 px (red
  across standards), a drop lands only on a jack of the cable's kind; the cable's label says what
  the reader does (`band_link_text`: "×3 → ×4, −4.16 MHz · 4 µs", "real anti-alias", "different
  standards: no band"); the cable window has no coax option for band cables. The SDR layout puts
  Band in under Video 8 (9 rows). `simtest --list` marks band ports "[band]".

Measured here (2-core Xeon, fastdev, NTSC ×3, `SDRPROF=1`, mixer stage "band", 30 frames):
unpatched v_clean 42.3 ms per SDR frame (before P2: 43.6; decode 10.9 vs 12.0 ms: noise);
Band out patched, fast path +1.8 ms (24.0 → 25.8), with fading (second mix of 5 transmitters)
+12 ms (→ 36.8); a reader SDR with no transmitters 9.6 ms (direct), 15.0 ms with the real
anti-alias filter (resampler ≈ 5.4 ms per frame on 2 cores), ×3 → ×4 shifted 18.7 ms.

### P3: the RF field module on the CPU reference tracer

Module `rf_field` (*RF field (radio waves)*, Analog devices; `rf` is the RF link's id). Decisions
217–227.

* `patch/modules/rf_tx.rs` (D3) — the SDR's transmitters, moved out of `sdr.rs` unchanged:
  `VideoTx` / `AudioTx` (state), `VSet` / `ASet` (a frame's settings: carrier as received / as
  sent, level, fading, deviation…), `prepare_video` / `prepare_audio` → `VOut` / `AOut` (VSB OLS,
  sound carrier, deferred interpolation `Sig::Up`, FM video `Sig::Fm`; sound at 1.536 MHz),
  `Mixer::new(vouts, aouts, clean, nb)` (carrier tables; `clean` = also Band out's clean carriers)
  → `Mixer::chunk(ci, len, scratch, Sel)` → `Chunk::block(acc, acc2, m, bi, bl, tfrac)` (one
  64-sample block of the selected transmitters: `Sel::All` in the SDR's mixer loop, `Video(k)` /
  `Audio(k)` for an RF feed), `recycle`. The SDR's helpers they use (`Fir`, `Interp`, `InterpR`,
  `Ols`, `Osc`, `mix_block`, `mix_ramp`, `cis64`, `cis_fast`, `stepped_phases`, `fm_phases`,
  `preemph`, `scratch` / `SCR_A`, `sig_to_audio_fast`, `key` / `label` / `group`, `CH`, `SB`,
  `TA_MUL`, `R_CHOICES`, `EMPH`) are `pub(crate)`. SDR output bit-identical (212 + 13 patches).
* `rf/scene_json.rs` — `Data` {v, scene, presets, cur, extra} (node data), `SceneJ` {world, walls,
  blocks, regions, ants, mats, t_junctions, extra}, `WallJ`, `BlockJ`, `RegionJ`, `MatJ`, `AntJ`
  {id, role, type, pos, az, pol, f0, p, feed, dbm, amp_db, ph, out, gain, name, extra};
  `AntJ::antenna(f_auto)` → P1 `Antenna`, `feed_index` (0–3 video, 4–7 sound, 8–11 band);
  `SceneJ::geometry` → P1 `Scene`; `examples()` (ghost from a building = default, free space
  100 m, metal wall, knife edge, office floor). `Data::parse` never fails (default + error).
* `rf/worker.rs` — `Job` {version, scene, band, tp, tl, cal_m, env, feed_hz}, `ChannelSet`
  {band, l, n, pre, pairs: `Pair` {feed, out, h: N bins /N, rustfft order}, noise per jack
  (amplitude per bin), noise_dbm, `Stats`}, `Shared` (job mailbox + condvar, newest set, done
  version, busy, stop), `spawn` (thread `rf-worker`), `pool()` (rayon, threads/4 ≥ 1, `rf-trace-k`),
  `set_synchronous`. `compute`: antennas → `PatternLut`s (cached by type / params / f0 / band) →
  trace (`trace_cpu::trace`, cached by geometry + positions + patterns + tracer settings) → per
  (TX, probe) `coefs` × K(f) = √(λ/4·cal_m) → `time_limit` (guard = room the longest path
  leaves) → H summed per (feed, probe jack) with the TX weight √mW·e^{jφ} (band feeds: amp gain)
  and the probe gain; noise per jack from `fa_db` (P.372 Table 1 + galactic) × mean pattern
  gain. `ENV_NOISE`, `ENV_CHOICES`, `KT0_DBM_HZ`.
* `rf/conv.rs` — `Conv` (plans, per-feed history of L − 1 samples, block counter, salt):
  `run(feeds, nb, set, old, outs)`: blocks of hop = N − L + 1 new samples in parallel (rayon
  over the output segments, per-thread scratch): forward FFT per active feed, per patched jack
  Σ H ⊙ X + noise bins (2^18 Gaussian table, hashed offset per block / jack), inverse FFT, the
  block's samples; with `old`, the same with the old pairs and a linear crossfade across the
  frame. No latency beyond the channel's (+ the common 32-sample bulk delay).
* `rf/module.rs` — `Rf`: params (Band: `start`, `rate`; Display: `size`; Video TX 1–4 / Audio TX
  1–4: the SDR's keys; Tracer: `tracer` (P4: all CPU now), `rays_log2`, `refl`, `trans`, `diff`,
  `diff_rays_log2`, `cutoff`, `ir_us`, `cpu_rays_log2` 12, `cpu_refl` 4; Environment:
  `env_noise` Residential, `cal_m` 100 m). `process`: job key (FNV over the scene version and
  every setting the channel depends on) → `Shared::send` (+ wait in synchronous mode) → newest
  set (the previous one becomes `old` for this frame) → feeds the patched jacks need: modulators
  (`rf_tx`, no fading / tuner / anti-alias), band inputs (`band::Align` ideal, residual offset
  rotated) → `Conv::run` into the patched `Io::band_out` frames (centre = start + fs/2, fs = R·fsv,
  r = R) → `Viz::Values` (`module::vals`: state, paths, trace / channel ms, counts, busy, frame
  ms, warnings, per jack output and noise dBm). Profile slots 64–66 (`prof::N` 72). `face_size`.
* UI — `patch_faces::rf_face`: the scene drawn north up (grid, scale bar, walls by material and
  thickness, blocks, regions, TX triangles with their feed, probes with their jack, beam ticks),
  status lines from the values (the scene parsed once per data change, egui temp memory).
  Inspector (`patch_ui`, "rf_field"): example scenes, warnings (materials, feeds, antenna types),
  *Scene (JSON)* editor with Apply / Reload. Face pins: start, rate, size, env_noise.
* simtest — RF modules run synchronously; a `cpu … % of the machine` line (process CPU time from
  /proc/self/stat between the warm-up frame and the end, per second of signal, per thread).

Measured here (2-core Xeon, fastdev, NTSC ×3 unless noted; `PROF=1`):
* chain Source → Encoder → RF field (1 VSB TX, 1 probe) → SDR → TV: RF stage 11.0 ms per frame
  (modulator 4.2, convolution 6.2 of it, 5.2 without noise), PAL ×3 19.9 ms (6.9 + 11.6); the
  office floor with both probes into two SDRs 17.9 ms (convolution 11.4). Whole patch, CPU
  share at real time: office 1 probe 103 % of this 2-thread machine vs 74 % for the same chain
  without the RF field (encoder straight into the SDR's V1); 2 probes 137 %. So the module takes
  ≈ 0.6 core (1 TX, 1 probe) to ≈ 1 core (2 probes) here.
* `Conv::run` alone (PAL ×3, N 8192, 1 feed → 1 jack): 9.4 ms per frame on 2 threads, the cost of
  one thread's bare FFT pairs (9.1 ms): memory bound here.
* channel update (1 tracer thread, CPU defaults 2^12 rays, 4 reflections, diffraction 1): ghost
  / free / metal / knife scenes 3–6 ms; office floor (4 × 3 rooms, 1 TX, 2 probes, 6 396 paths)
  trace 846 ms + channel 606 ms = 1.5 s (in the app here, sharing 2 cores with the engine and
  the software renderer: 4.2 + 1.0 s).

### P4: the GPU tracer

`src/rf/gpu/` (design C1–C4, C6.2, D6; decisions 228–235). Ray trees, their dedup and the path
validation run on a GPU device of the tracer's own, in two variants that share every kernel and
differ only in the cast; the H kernel turns the paths into H(f) on each pair's band grid. Both
plug into the CPU reference's path search, so everything exact stays one f64 code path.

* `trace_cpu.rs` (refactor, results bit-identical to P3: compared path by path, tree by tree on
  7 scenes before the comparison copy was removed) — `Engine` trait {`trees(roots)` → `RayTree`s
  with their unique reflection sequences, `legs(legs)` → `LegOut` {Blocked, Cross(prims)}},
  `CpuEngine`, `TreeRoot`, `Leg`, `launch_angles`, `refine_images` (the image method alone),
  `trace_with(engine, …)` (TX trees → candidates → `refine_batch`: images on the CPU, every leg
  of every candidate through the engine in one batch, the same checks in the same order;
  incident fields, vertex fans (one `trees` call per order), joins, dedup, boundary sides, exact
  cutoff). `trace` = `trace_with(&CpuEngine, …)`. `RayTree::n_records` (GPU trees keep their
  records on the device: `recs` empty).
* `scene.rs` — `Geometry::leg_crossings_in` (the exact leg test over a subset of primitives;
  `leg_crossings` calls it with all of them). `channel.rs` — `time_limit` split into `tl_keep`
  (paths the window holds, N) → H (`synth_h` or the GPU) → `tl_finish` (unchanged arithmetic).
* `gpu/ctx.rs` — `Ctx` (own `wgpu::Instance` Vulkan | DX12 | Metal, adapter ranked discrete →
  integrated, ray query first, Vulkan → DX12 → Metal; software adapters only for forced backends
  / tests; device with EXPERIMENTAL_RAY_QUERY + the adapter's acceleration-structure limits when
  offered, storage bindings up to 1 GiB; device-lost callback and uncaptured-error handler into
  flags), `Variant` {Rt, Grid}, `Pipes` per variant (bind group layouts, `k_ctl k_cast k_adj k_bnd
  k_spawn k_coll k_seqs k_legs`), `HPipe`, built inside validation + internal error scopes, then
  self-tested (`selftest`: a 512-ray tree on `selftest_geometry()` — gapped concrete room, glass
  and plasterboard partitions, a metal block — vs `CpuEngine`, sequence sets within max(3, 3 %);
  600 legs exactly; H kernel `hk::selftest` within 1e-5 of the peak). `usable / disable / check /
  mark_lost`, `buffer_init`, `read` (staging copy, map, poll with a 30 s timeout: a hang = lost),
  `describe`. `block_on` (no pollster in the library).
* `gpu/engine.rs` — `GpuEngine::new(ctx, variant, geo, f_ref)`: scene words (one read-only
  `array<u32>`: primitives 12 words {a, b, normal, length, flags (opaque, one-sided, bits 2..
  reserved for facet chains, owner I.11), surface, chain id}, R/T tables per surface at f_ref
  (257 points in |cos θ|), lossy regions, the CSR grid), f32 coordinates relative to the scene's
  centre; RT: one triangle per primitive (design C1's extrusion, lengthened by 1e-4·(extent +
  100) m), BLAS + 1-instance TLAS built once per trace. `trees`: launch fans on the CPU (angles,
  pattern amplitudes, fan levels), batches of trees as one wavefront (records ≤ 2^21 × 104 B,
  hash slots ≤ 2^21; a batch that overflows is split), per level: `k_ctl` (ranges, indirect
  arguments) → `k_cast` → `k_adj` (next(child) = child(next(parent))) → `k_bnd` (exact boundary
  rays: bisection, snap to the endpoint, the ray built through it) → `k_ctl` → `k_spawn` (R / T
  children, pruning as the CPU, new sequences into the hash set) — one submission per level, no
  waits; then `k_coll`, `k_seqs`, two readbacks (header + per-tree stats, the unique sequences).
  `legs` (≥ 128 per call, else the CPU): `k_legs` lists every primitive within an f32 error band
  of each leg (or reports a certain opaque crossing, or overflow > 16 → the CPU), the CPU's exact
  test runs on those (`leg_crossings_in`).
* WGSL (`common.wgsl` + `cast_rt.wgsl` | `cast_grid.wgsl` + `trace.wgsl`; `… legs_rt.wgsl |
  legs_grid.wgsl + legs.wgsl`; `h.wgsl`), joined as strings: the RT cast is a non-opaque ray query
  loop (every candidate through the exact f32 segment test, confirmed when closer; queries
  declared at function top: naga 30's loop bug), the grid cast brute force ≤ 64 primitives else
  Amanatides–Woo over ≈ 2 m cells (≤ 512 across). Dedup: open addressing on a 32-bit fingerprint
  of (tree, hash lanes) with the slot from another mix; the entry keeps the representative's
  parent record, the sequence is read from its parent chain.
* `gpu/hk.rs` — `HJob` {grid, kept paths, N}, `synth`: all pairs in one dispatch (bins × pairs),
  per bin the interval / weight as `synth_h`, per path the delay phase as 48-bit fixed-point turns
  (−τ·f_0, −τ·Δf reduced in f64), sin / cos by octant + polynomial, f32 C_p.
* `gpu/mod.rs` — `Backend` {Cpu, Rt, Compute} (label, `code` for `Viz::Values`), `Choice`
  (`tracer` index: Auto, GPU ray query, GPU compute, CPU reference) and its order, the shared
  contexts (`context(soft)`: [hardware only, software allowed]; lost → recreated after 10 s; no
  adapter → not retried), `trace_paths` / `trace_on` (the chain; a failed variant is disabled on
  that device; notes), `synth_pairs` (GPU H or `synth_h`), `status_text` (inspector), `Traced`.
* `worker.rs` — `Job` {+ `tracer`, `cpu_rays_log2`, `cpu_refl`; `tp` now the GPU settings},
  `Stats` {+ `backend`, `fallback`, `gpu_h`}; the trace through `gpu::trace_paths` (a fallback
  trace is not cached), C_p per pair on the CPU, H for all pairs through `gpu::synth_pairs`,
  `tl_finish`. `module.rs` — the job key includes the tracer settings; `vals::BACKEND / FALLBACK
  / GPU_H` (LEN 21). Face: "GPU ray query / GPU compute / CPU tracer" (+ "fallback: see
  inspector"); inspector: the GPU line(s).

Measured here (2-core Xeon, lavapipe = Mesa llvmpipe on the same 2 cores, ×3 NTSC, residential
noise; `rf_gpu_update_time_of_the_examples`, ignored; per update, trace + channel):

| Scene | CPU (2^12, 4 refl.) | compute 2^16, 6 | ray query 2^16, 6 | compute 2^12, 4 | ray query 2^12, 4 |
|---|---|---|---|---|---|
| ghost / free / metal / knife | 2–6 ms | 103–120 ms | 111–119 ms | 13–18 ms | 13–22 ms |
| office floor (6 396 paths) | 1.59 s | 2.21 s | 2.35 s | 1.88 s | 1.86 s |

On lavapipe the GPU is the same two cores, so these are no speed-up figures: what remains of
the office update at equal settings is the CPU part of the path search (the f64 image method of
≈ 10^5 candidates, vertex fans' incident fields, joins) and C_p (0.4–0.6 s: per path × grid point
× event, f64). The ray trees and legs are a small share. The RTX 4070 numbers come from the owner's
machine. Device start with both self-tests: 0.45 s here (in the app's first trace: "trace
2702 ms" on the face, with the app sharing the cores).

### P5: the field heatmap

`src/rf/heatmap.rs`, `src/rf/gpu/heat.rs` + `heat.wgsl` + `heat_flags.wgsl` (design C5, owner I.4;
decisions 236–248; v0.8.113: `src/rf/fantab.rs`, `heat_fn.wgsl`, `fantab.wgsl`, see *v0.8.113*
below). The heatmap is display only: the channel, its job key and the regression
patches are untouched.

* `heatmap.rs` — `HmGrid` {x0, y1, cell, w, h} (`for_bounds(SceneJ::bounds(), res)`: res cells
  across the larger side, shifted by `GRID_SHIFT` (irrational ~0.2 / 0.37 cell), `rescale`, `centre`,
  `cell_of`, `rect`); `Raster` {e: per TX complex field per cell, cover: beams per cell, quads,
  frags}; `far_end` (an escaping ray's segment drawn beyond the grid); `raster_cpu` (every beam quad
  of every tree — TX trees index = TX, then vertex fans with their incident fields — scanline over
  the cell centres, half-open; TX beams a·lf·½H0(k|p − x_v|), fan beams a·lf·Σ_i E_i·D·e^{−jks}/√s
  per incident's TX, D by `wedge_d_tab` from the faces' 257-point R / T tables `SurfTab`; rows in
  bands of 8 on the tracer pool, f64); `count_cpu`, `CpuBudget` {secs, ns_per_frag}, `cpu_grid`
  (resolution lowered from `hm_cpu_res` so trace + raster fit `hm_cpu_s`); `Field` {grid, f_hz,
  raster, backend, fixed, notes, ms}; `ImgSet` {q, src, db_lo, db_hi, grad, wave_s}; `RfImage`
  {version, w, h, rect, rgba, db (hover), wave (a·(cos, sin) of the phase, i8), omega, set, f_hz,
  backend, fallback, fixed, ms_field / trace / raster, notes} with `wave_frame(t, lut)`; `make_image`
  (TX weights √mW·e^{jφ}·√K(f) applied here: coherent per feed, power across feeds; views Power /
  |E| / Phase (hue) / Wave), `grad_lut` (the SDR's gradients, `viz::grad_rgb`, now in the library);
  the worker: `HeatJob` {version, job (the channel's `Job`), f_hz, res, cpu_res, img, rate, cpu_s},
  `HeatShared` (mailbox, newest image, done, busy, stop), `spawn_heat` (thread `rf-heatmap`: waits
  while the module's channel job is pending, `hm_rate` limit for new fields, synchronous mode as
  the channel's), `HeatCache` {LUTs, field key, field, last start, measured ns per CPU cell},
  `compute_heat` (field again only when `field_key` changed — geometry, TX positions / patterns /
  feeds, tracer, band, f, grids — then `make_image`), `field_on` / `tx_weights`, `hm_freq`.
* `gpu/mod.rs` — `heat_on(ctx, choice, geo, txs, tp, tp_cpu, grid, grid_cpu, cpu)` → `HeatTraced`:
  the backend chain of the channel's trace (`trace_with(engine, geo, txs, &[], tp)` at f_ref =
  f_hm), GPU: `GpuEngine::keep_records` + `heat::render` (first use per device: `heat::selftest`,
  64 × 48 cells of a wall with a free end vs the CPU, 95 % within 0.1 dB; a raster failure
  disables the heatmap on that device, a trace failure the variant); CPU: `trace_with(CpuEngine)` +
  `cpu_grid` + `raster_cpu`. A software adapter rasters at the CPU grid.
* `gpu/engine.rs` — `Kept` {recs, n, trees (global tree index per batch tree)}; `keep_records`,
  `take_kept`, `origin`, `variant`, `f_ref`, `base_cfg`, `geo_static`, `surface_index` (the wedge
  faces' tables are added to the surface tables); record buffers COPY_SRC; per-batch escape range
  `cast_range` (also `trace_cpu::trace_tree`: decision 242).
* `gpu/heat.rs` — `HeatPipe` {bgl, p32 (RGBA32F, additive), pfix (fixed-point atomics, R8 dummy
  target), fbgl, k_flags}, built at device creation (`Ctx::heat`, `blend32`, `timestamps`,
  `heat_usable / disable_heat / heat_tested`); `render(_with)`: words `hx` (F(X) table, fans {vertex,
  θ0, n, kind, face tables, incident fields (E, φ', s', TX)}, per-batch tree tables {kind, TX / fan
  offset, TX mask}), per batch `k_flags` (records with a quad on their left), per TX one render pass
  over every batch (draw 6 vertices × records), readback (16 B per cell, or the i32 sums).
  `heat.wgsl`: `vs` (quad corners from a record and its `next`; culled: not a quad, another TX's
  tree, slivers < 1e-3 cell; the beam's own edges widened by a cell, flagged), `beam_field` (exact
  inside test of flagged edges and the far / origin edges; interpolation weight as `quad_weight`;
  lossy regions; ½H0 by A&S 9.4.1–9.4.3 with the phase from the distance in wavelengths; fans:
  departure angle by the beam's reflection parity, `wedge_d` = `Wedge::d` on the surface tables,
  `cot_f` with KP's boundary form below |ε| = 2e-4), `fs` (Re, Im, 1, 0), `fs_fix` (atomics, 2^24).
* `module.rs` — params appended (group *Heatmap*): `hm` on, `hm_f` 1.25 MHz (offset in the band),
  `hm_q` Power (dBm) / |E| (linear) / Phase / Wave (animated), `hm_src` All TX (coherent per feed) /
  All TX power sum / TX 1–8, `hm_db_lo` −90, `hm_db_hi` −10 dBm, `hm_grad` (the SDR's 6), `hm_res`
  640, `hm_rate` 5 /s, `hm_alpha` 0.85, `hm_wave_s` 3 s, `hm_cpu_res` 256, `hm_cpu_s` 2 s; the heat
  job key (the channel's key + every heatmap setting), `vals::HM` / `HM_BUSY` (LEN 23); output
  `Viz::Rf {vals, map}` (appended variant; `merge_viz` keeps an image not yet taken). Face pins:
  + `hm`, `hm_q`.
* UI — `VizState::Rf` {vals, map, tex, tex_ver, wave_t}; `PatchUi::rf_heat_tex` (texture uploaded
  per new image; Wave: recoloured from the stored phases at ~30 frames/s, repaint requested);
  `faces::rf_face(…, heat)` draws the texture at the image's world rectangle with `hm_alpha` under
  the scene, `rf_heat_overlay`: label (view, source, frequency, backend, size, update ms,
  fallback, "feeds drawn as locked carriers"), colour bar, level under the pointer.
* Scene: `SceneJ::bounds` (the face and the grid share it); example 6 "Two-element array".

Measured here (2-core Xeon; 1 tracer-pool thread; NTSC ×3 at 54 MHz; GPU = lavapipe, forced only;
`rf_heatmap_update_time`, ignored, module defaults: GPU 2^16 rays / 6 reflections, CPU 2^12 / 4,
CPU budget 2 s; per field update, trace + raster; a change of view / TX power alone 1–9 ms):

| Scene | CPU (256 cells across) | GPU compute, lavapipe (256 across) | GPU ray query, lavapipe |
|---|---|---|---|
| ghost from a building | 96 ms | 234 ms | 234 ms |
| free space | 28 ms | 179 ms | 191 ms |
| metal wall | 63 ms | 232 ms | 233 ms |
| knife edge | 60 ms | 242 ms | 245 ms |
| office floor | 3.1–3.2 s (64 × 51: budget-reduced to the floor; trace 0.9–1.0 s) | 23.5 s | 23.3 s |
| two-element array | 48 ms | 389 ms | 342 ms |

The office floor is the heavy case: ~250 beams per cell (19 vertex fans of ~50 000 records with
~9 incident fields each, transmissions through up to 4 walls): 13 M cell evaluations at 256 cells
across, ~2.3 µs each on the CPU (UTD per incident field), 84 M at 640 on the GPU. lavapipe is the
same two CPU cores, so the GPU numbers are no RTX figures (design F estimates < 1 ms for the
heatmap on the RTX 4070; to be logged on the owner's machine).

### P5b: curved reflectors

Owner decision I.11 (RF_DESIGN §O; decisions 249–260). A curved reflector is a chain of short
straight facets; the GPU / RT path still sees segments (one triangle each), and every facet
re-radiates by physical optics, summed coherently with everything else. The shape lives only in
the generator: nothing downstream knows a focal point (guard test `rf_po_solver_has_no_shape_logic`).

* `shapes.rs` — the only shape code: `Curve` {Parabola {aperture, focal}, Arc {aperture, radius}}
  (local frame: vertex at the origin, axis +x), `points(n)`, `max_sag(n)`, `facets_for_sag(tol)`,
  `sag_limit(f_top)` = λ/16 at the band's top, `chain_points(id, shape, pos, az, aperture, focal,
  radius, facets, pts, f_top, warn)` (facets 0 = the fewest meeting λ/16; fewer set by the user:
  kept and warned; "poly" = the given points).
* `scene_json.rs` — `SceneJ::chains: Vec<ChainJ>` {id, shape "parabola", pos, az, aperture, focal,
  radius, facets 0, pts, mat "metal", t 0.01, extra} (skipped when empty: old scenes save as
  before), `ChainJ::points(f_top, warn)`, `SceneJ::geometry_band(f_top, warn)` (the worker and
  the heatmap pass start + width; `geometry` = `DEFAULT_F_TOP`, the module's default band, for
  the face before the first channel and the inspector), `bounds` includes the chains; example 7
  "Parabolic dish".
* `scene.rs` — `FacetChain {pts, mat, t}`, `Scene::chains`; facets compiled after the blocks
  (`PrimSrc::Facet(chain, i)`, `Prim::chain`, `is_facet`, `centre`, `NO_CHAIN`); vertex finding over
  walls + facets: a two-facet cluster of one chain is a joint (no vertex), a chain's free end a
  `WedgeKind::Rim`; `Geometry::chain_of(prim)`.
* `physics.rs` — `WedgeKind::Rim` (ISB terms × (1 − T) only), `hankel2_1`, `free_space_nodelay_d`
  (½H0 and −j½H1, delay-free).
* `po.rs` — `Facet` {a, b, nrm, surf}; `facet(f, k, freq, xi, xo)` / `facet_with(…, gam)`: the
  Kirchhoff integral of the reflected field from a (virtual) line source xi to a (virtual)
  observer xo, the centre path's delay removed; `pieces` (phase / distance rule, ≤ 256), the σ
  `splits`, `piece_integral` (quadratic amplitude and phase, moments), `moments`; `unfold` (a beam
  point back into its root's frame); `facet_reference` (tests: Gauss–Legendre).
* `trace_cpu.rs` — `TraceParams::po_rays_log2` (9); `Root::Facet {prim}` (closed fan from the
  facet's centre, its chain skipped on the first leg; `root_pos`); `Incident::xin` (facet trees:
  the virtual source, `e` the incident chain's pattern · R · T · lossy); `Ev::P {prim, xin, xout}`
  (`EV_P` 4 in the hashes); facets spawn no specular child; `po_paths` (after diffraction: facets
  as targets of the TX trees' ≤ 2-reflection sequences, lit facets' fans through the engine, out
  chains to the probes with the probes' virtual positions, joins; `TraceStats::po_facets`,
  `ms_po`); `po_facet(geo, prim)`; `beam_field` facet branch.
* `channel.rs` — `path_coef`: a PO path is P_t·P_r·Π R·Π T·lossy·PO(f) (no ½H0 factor);
  `Band::grid_po(luts, l_max)` (worker: pairs with PO paths).
* `heatmap.rs` — facet trees in `raster_cpu` (cell unfolded, PO per incident with the facet's Γ
  table); `wedge_d_tab` knows `Rim`; the field key includes the chains.
* GPU — `engine.rs`: flag bit 2 (facet), chain id word, `Root::Facet` roots (kind 1 pruning, chain
  skip list); `common.wgsl` `is_facet`; `trace.wgsl` `k_spawn` no R child on facets; `heat.rs`:
  facet words (12 + 6 per incident field), tree-table kind 3, wedge kind 3 = rim; `heat.wgsl`:
  `half_h0_nd`, `half_h1_nd`, `po_at`, `piece_int`, `po_range`, `po_facet` (the CPU's pieces,
  splits and moments in f32), the facet branch of `beam_field`, rims without RSB terms.
* `module.rs` — param `po_rays_log2` (Tracer, 6–12, 9; appended), `vals::F_TOP_MHZ` (LEN 24).
  `patch_faces::rf_face` draws the chains (the facets the tracer uses, joints dotted).

Measured here (2-core Xeon, fastdev, ×3 NTSC from 54 MHz, the module's CPU defaults 2^12 rays /
4 reflections, one tracer-pool thread; `rf_po_dish_update_time`, ignored, run alone): the dish
example (5 facets, 2 probes, 16 paths) channel 16 ms (trace 5 ms, C_p on the refined grid + H
10 ms); CPU heatmap at 256 × 137 cells 1.1 s (275 000 cell evaluations, ~4 µs each); feed off
focus 0.94 s; the "too small" dish 0.18 s; the same dish forced to 64 facets: channel 25 ms (134
paths), heatmap 6.2 s (2.34 M evaluations, 2.6 µs each) — beyond the 3 s lag at 256 cells: the
`hm_cpu_s` budget (2 s) lowers the CPU raster to ~145 cells across once it has measured the cost
(its first-update guess, 2 µs per cell, is low for PO; P7's governor should seed it per tree kind).
In the app on Xvfb (sharing the 2 cores with the engine and the software renderer) the face read
trace 67 ms, channel 24 ms, heatmap 1.6 s. GPU (lavapipe = the same 2 cores, forced): 640 × 341
cells 1.4–1.7 s (no RTX figure).

### P6: the editor on the face

Owner decision I.8 (RF_DESIGN §P; decisions 261–270): the scene is edited on the module's face,
which is resizable (handle at its lower right corner, size in the params). No editor window, no
inspector Scene tab (the inspector keeps P3's examples and JSON editor).

* `rf/editor.rs` (library, no egui; tests `rf/tests_p6.rs`) — `Tool` {Select, Wall, Building,
  Block, Region, Tx, Probe, Parabola, Arc, Measure, Delete} (`name`, `key`, `hint`), `Mods`,
  `Key` {Enter, Escape, Backspace, Delete, Undo, Redo}, `Kind` / `Sel` / `Handle` {Body,
  Vertex(i), Az} / `Hit`; `Editor` {data (`scene_json::Data`), tool, sel, hist, draft (polyline
  in progress), meas, corner, tol / az_len / grid (m, from the face's zoom), f_top, dirty,
  snapped}: `click`, `double_click`, `right_click`, `press` / `drag` / `release` (a private
  `Drag` from the scene at the press: Move(hit) with fine / snap / joined wall ends, Aim(sel),
  Rect, Segment), `key`, `place` (snap, 15°, square), `finish`, `edited` (panel fields,
  coalesced), `load_example`, `load_preset`, `save_preset`, `delete_preset`, `reload`,
  `dragging`, `hint`; `History` (snapshots, cap 200, `push_coalesce` 1 s); scene operations
  `add_walls`, `add_building`, `add_poly`, `add_antenna`, `add_reflector`, `delete`, `translate`,
  `vertices` / `set_vertex`, `az` / `set_az` / `az_handle`, `pick` / `pick_handle`, `snap`,
  `next_id`, `free_jack`, `chain_pts`; helpers `measure` → `Measure` {len, ns, lam, direct,
  excess, excess_ns, excess_lam}, `triangulate` (ear clipping, concave fills), `nice_step`,
  `step15`, `dist_seg`, `inside`, `now_unix`; constants (defaults of new objects, `WORLD_MIN` /
  `MAX`, `ANT_TYPES`, `FEEDS`).
* `scene_json.rs` — `Data::drag_t` (UNIX time of the last drag edit; skipped when 0).
* `module.rs` — params appended: `drag_q` 0.25 (Tracer), `face_w` / `face_h` 0 (Display),
  `show_paths` on (Display; (v0.8.136) replaced by `dbg_paths`, off, in Debug); `face_size_of(params)`, `FACE_MIN` / `FACE_MAX`, `DRAG_HOLD_S`,
  `drag_reduce(tp, cpu_rays, cpu_refl, q)`; `set_data` bumps the scene version only when the
  scene changed; while `drag_t` is younger than 0.3 s (never in synchronous mode) the channel and
  heatmap jobs carry the reduced settings (heatmap res × √q, CPU budget × q; `Job::reduced`);
  `vals` appended (LEN 30): `REDUCED`, `DRAGGING`, `GPU_STARTING`, `TRACER_PCT` (both workers'
  busy time over ~1 s × the tracer pool's threads / cores), `HM_F_MHZ`, `FEEDS_ON` (bit per feed
  with its input patched); `Viz::Rf::ov` = the channel set's overlay once per new set.
* `worker.rs` — `Job::reduced`, `Stats::reduced`, `Shared::busy_us`, `Ant::id`;
  `ChannelSet::ov: Arc<Overlay>` {version, f_lo, fs, pairs: `PairViz` {tx_id, rx_id, dbm,
  f_hz, paths: `PathViz` {pts, dbm, ns, n_refl, n_diff, n_trans, po} (`OV_PATHS` 256 strongest),
  n_paths, h_db (`OV_H` 512 over the band), pdp_db}} built in `compute` from each pair's path
  coefficients (at the TX's carrier) and its time-limited taps. `heatmap.rs`:
  `HeatShared::busy_us`. `gpu/mod.rs`: `starting()` (a device being created).
* `patch/mod.rs` — `Viz::Rf { vals, map, ov }` (`merge_viz` keeps an image or overlay not yet
  taken).
* UI — `src/rf_face.rs` (child module of `patch_ui`: `impl PatchUi { fn rf_face }`), state per
  node `RfEd` {editor, data hash, zoom, centre, pan, pair (TX, probe ids), panel scroll, preset
  name, last size choice, resize}: tool bar (drawn icons, Undo / Redo / Scene… / Fit), map
  (`View` world ↔ face, the world fitted into the map less the colour bar's strip; grid, scale
  bar, heatmap texture, regions / blocks (triangulated fills), walls (dark edge), reflectors'
  facets (+ focus marker), paths, antennas with level chips, selection handles, drawing preview,
  snap marker, measure readout, heatmap label / colour bar / level, pointer readout), panel
  (egui widgets in a clipped child `Ui`, scrolled by the wheel: `panel_ui`, `material_ui`,
  `num`, `pnum`, `pick_str`), |H(f)| / power-delay profile (`plot`), status chips + hint, resize
  handle; writes `node.data` when the editor is dirty (with `drag_t` while dragging). `patch_ui`:
  `rf_ed`, `rf_hover` (the canvas skips Delete / Ctrl+D), `VizState::Rf::ov`, `picker_size` →
  `face_size_of`; the map and panel rects in `eq_rects` (the wheel is the face's). The P5
  `patch_faces::rf_face` is replaced.

Measured here (2-core VM, fastdev, one tracer-pool thread, CPU tracer, ×3 NTSC at 54 MHz;
`rf_drag_update_rate`, ignored: the first TX moved per update, fresh cache, module defaults
GPU 2^16 / 6 refl capped by the CPU's 2^12 / 4, heatmap 256 cells across on the CPU):

| Scene | channel, full | channel, drag 0.25 | heatmap, full | heatmap, drag 0.25 |
|---|---|---|---|---|
| ghost from a building | 5.2 ms | 2.5 ms (390 /s) | 32 ms | 8.3 ms (120 /s) |
| free space | 2.3 ms | 2.0 ms | 16 ms | 5.8 ms |
| metal wall | 4.6 ms | 2.6 ms | 50 ms | 10.5 ms |
| knife edge | 7.5 ms | 3.3 ms | 51 ms | 12.8 ms |
| office floor | 1281 ms (7871 paths) | 196 ms, 5.1 /s (1363 paths) | 2287 ms | 326 ms, 3.1 /s |
| two-element array | 3.4 ms | 2.4 ms | 29 ms | 8.4 ms |
| parabolic dish | 9.7 ms | 8.7 ms | 493 ms | 129 ms, 7.8 /s |

The channel and the heatmap share the one tracer thread here (the heatmap waits for the
channel, and starts at most `hm_rate` 5 field updates per second), so a drag on the office floor
updates the channel ~3 times a second and the heatmap ~2; every other example follows the hand
at the UI's frame rate (in the app on Xvfb: "update 2 ms", heatmap 128 × 79 in 20 ms while
dragging the ghost scene's TX, "update 12 ms" / 256 × 158 after the release). On the owner's
16-thread machine the pool has 4 threads; the RTX ray-query path is P7's to log.

### P7: budget and performance

Design C6.5, C7, D6.5, F, G7 (RF_DESIGN §Q; decisions 271–279): the whole RF module held to its
CPU share by a measured governor, the GPU timed and its submissions cut short, the convolution
optionally on the GPU, and the defaults P5's snapshots showed unrealistic replaced.

* `rf/budget.rs` (new) — thread CPU clocks without a new crate (Linux `clock_gettime` on
  `pthread_getcpuclockid`, Windows `GetThreadTimes` through `kernel32`, elsewhere none: busy
  time × threads), `register_pool_thread` (the tracer pool's start handler), `pool_cpu_ns`,
  `thread_cpu_ns`, `this_thread_clock`; the process-wide `Governor` (`gov()`): engine-side ns
  (`add_engine_ns`: every rayon chunk of the modulators, band feeds and convolution blocks, the GPU
  convolution thread's own CPU), GPU ns (`add_gpu_ns`: timestamps, or the wall time waited),
  pool estimates; `snap()` refills the CPU bucket (cap × cores per second, `BURST_S` 1 s deep)
  and the GPU bucket (`GPU_DUTY` 0.30), takes what was measured, and gives the shares over
  ~2 s (`Snap`); `wait(min_tokens, gpu, max_s, stop)`; `set_cap` (the smallest cap a module
  asked for within 2 s); `prof_gpu` / `report()` (the performance log's and the inspector's RF
  lines: shares, caps, per-kernel GPU ms). `Ctl` per worker: CPU / GPU cost per reduction level
  (EMA, ×2 per level between measured ones), parallel speed-up, the last end; `choose` (the least
  level whose lag fits: continuous updates — the last job ended < `CONT_S` ago — by the steady
  period cost ÷ (budget rate − the engine side's), else by the run time), `choose_fit` (the
  heatmap while continuous: the job must fit 0.8 of the bucket). `reduce(tp, cpu caps, level)`:
  rays / fan rays / the CPU cap halved per level; 1 the depth 20 dB shallower, 2 transmissions ≤ 4
  and reflections ≤ 4, 3 the depth −25 dB and reflections ≤ 3, 4 transmissions ≤ 2 and
  diffraction ≤ 1 (the depth is what costs on the CPU tracer, DECISIONS 275). A job that starts
  with the bucket owed is levelled as a continuous one; the channel's budget wait is 2.5 s in all
  (a newer job replaces the waiting one without restarting it). `RF_GOV_DEBUG=1` prints every
  level decision (channel and heatmap workers).
* `worker.rs` — the tracer pool registers its threads' clocks; `Job` + `sync`, `cpu_cap`
  (`Default`); `next_serial()`; `ChannelSet::serial` (the module takes a set by its serial: a
  full-quality re-trace keeps the job's version); `Stats` + `gov`, `ms_cpu`, `ms_gpu`. The worker
  loop: the CPU / GPU bucket first (≤ `CH_WAIT_S` 2.5 s; a newer job replaces the waiting one),
  the level from its `Ctl`, `reduce` on a copy of the job, the job's pool CPU / GPU time measured
  around it; a reduced job is traced again at full quality once updates stopped (`CONT_S`) and the
  bucket is not owed. Synchronous jobs (simtest, tests) never wait or reduce.
* `heatmap.rs` — the same in `spawn_heat` (after the channel and `hm_rate`: continuous updates
  `choose_fit` and wait for the job's own cost, isolated ones `choose` at half the budget and wait
  for half the bucket, ≤ 20 s), `heat_reduce` (cells across × 2^−L/2, CPU budget × 2^−L, the
  trace as `reduce`), `RfImage::gov`, the image's version a serial; the CPU raster's cost model
  per tree kind (`WORK_NS_TX` / `_INC` / `_PO`, `Raster::work`; `CpuBudget::scale` = measured ÷
  modelled, 1 before the first raster) replaces P5's one ns-per-cell guess; `ImgSet::auto` and
  `image_levels` (Auto levels), the image's `set` carries the levels used.
* Tracer (`trace_cpu.rs`, `trace.wgsl`, `common.wgsl`, `engine.rs`) — `TraceParams::depth_db` (∞
  by default), `DEPTH_MARGIN_DB`, `Rec::att` (GPU: the record's spare word; the tree's floor in
  word 10), the exact chain test in `refine_batch` (now takes the `TraceParams`), `chain_att`;
  `TraceParams::graze`, `Vertex::on_face`, `Ev::D::slope`, `graze_pair`, `SLOPE_SIGN`,
  `Incident::slope` / `Incident::d`; `physics.rs`: `GRAZE_STEP`, `slope_phi`, `Wedge::d_du`,
  `Wedge::d_slope`; `channel.rs`: `path_coef` takes a grazing pair at once, `PRE_DEFAULT` 160;
  `heat.wgsl` `wedge_d_slope` (incident word 5).
* `gpu/ctx.rs` — `Ts` (a query set per GPU job: `cw` / `rw` give a pass its begin / end writes,
  `resolve` into the job's last encoder), `cpass`, `Ctx::ts / collect` (the intervals into the
  context's total, the governor and the per-kernel cost `units_per_submit`, which sizes the parts:
  `budget::SUBMIT_NS` 2 ms; none on a software adapter unless `SPLIT_FOR_TEST`), `gpu_time_ns`,
  `wait_ns` (the duty where there are no timestamps); the convolution pipelines (`conv`,
  `conv_usable`, `disable_conv`, `conv_cache`); `describe` says "convolution" and "timestamps".
  `gpu/engine.rs`: the trace's level / dedup passes timed, legs in measured chunks; `hk.rs`: the
  pairs in parts (`HCfg.p1` = the first pair); `heat.rs`: each TX's draws in parts of records
  (`HU.p2` = the first record), each its own pass and submission; `gpu/mod.rs`: `existing(soft)`
  (a context without making one: the engine thread's `conv` Auto), `log_note`.
* `gpu/conv.rs` + `conv.wgsl` (new) — the overlap-save of `rf::conv` on the GPU: `k_load` (the
  blocks' windows of [history | feed]), radix-2 Stockham passes (`k_fft_ab` / `k_fft_ba`, f64
  twiddles), `k_mac` (Σ H ⊙ X + the noise bins at the CPU's offsets, the old set's Y beside),
  inverse passes, `k_out` (the block's samples, the crossfade); parts of blocks ≤ 2 ms and ≤ one
  binding; 7 storage buffers (H, noise amplitudes and table in one). `rf/conv.rs`: `Conv::state`
  / `advance` / `blocks` / `hist`, `noise_offset`, `last_ns`; `GpuConv` (thread `rf-conv`: frame
  n to the GPU, frame n − 1 out — the GPU's, or the CPU's from the kept state when late; the
  first frame on a device also on the CPU and compared, 1e-4 rms); it runs outside the device's
  run lock, its errors in its own error scopes (`Ctx::scoped_job`, a thread-local flag that makes
  `check` leave the shared uncaptured slot alone); `Ctx::submit` is every RF submission
  (`RF_GPU_DEBUG=2` logs them).
* `module.rs` — params appended: `cpu_cap` 25 %, `depth_db` 40 dB, `pre_taps` 160, `conv` (Auto /
  CPU / GPU, Auto), `graze` on (Tracer), `hm_range` (Fixed / Auto, Auto; Heatmap); `trans` 0–16,
  default 16 (`TRANS_DEF`); every engine-side chunk timed (`timed`); `conv_on_gpu` (the `conv` choice and Auto's
  rule); `vals` appended (LEN 38): `GOV`, `HM_GOV`, `RF_PCT`, `CAP_PCT`, `ENG_PCT`, `GPU_PCT`,
  `CONV_GPU`, `JOB_CPU_MS` (`TRACER_PCT` is now the governor's tracer share); `force_async`
  (tests). Face (`rf_face.rs`): "RF CPU x % of the machine (cap 25 %) · this module's frame",
  "GPU x % (cap 30 %)", "quality reduced (budget)" / "(budget: heatmap)", "convolution on the GPU
  (one frame later)". Inspector: the governor's report under the GPU lines. Performance log
  (`perflog.rs`): an "RF field" section (shares, caps, per-kernel GPU times).
* Tests (`rf/test_cap.rs`, cfg(test)): every `rf_` test holds a `Cap` — a hard time cap (`check`
  at its loop points fails it with the test's name and the cap; a watchdog aborts the process at
  1.5 × the cap if a single call hangs) and a shared hold on the machine; the tests that measure
  the machine (`rf_governor_holds_the_cpu_cap`, `rf_p7_cpu_per_scene`, the GPU convolution
  through the module) take it exclusively, so the suite still runs in parallel. The ignored
  measurement tests run their 2–3 configs that matter by default and check their numbers are
  sane; `RF_BENCH=1` runs the full sweeps (`test_cap::pick` / `bench`).

Measured here (2-core VM, lavapipe; DECISIONS 271–279): office floor's channel 4.1 CPU-s at full
quality (trans 16, depth 40 dB) and 1.6 / 0.68 / 0.42 / 0.10 CPU-s at levels 1–4; its CPU heatmap
~23 CPU-s; governor test (office dragged 10 s, band feed into one probe at ×2): 26.7 % of the
machine twice (cap 25 %, allowed 29.5 %; the engine side alone 17–19 %), 11–12 channel updates at
level 4, full quality 7.9–8.1 s after the release; precursor 160: ≤ 0.12
dB 1.25 MHz from the edges; GPU convolution 2–3e-7 rms against the CPU; grazing pairs vs the MoM
2.2 dB (area means). The `rf_` suite with `--include-ignored` (101 tests, 2 test threads): 238 s, all passing; caps 120 s
per test (300 s for the two GPU-vs-CPU heatmap tests, 150 s `rf_drag_update_rate`, 90 s the
governor and the update-time benchmarks).

### P8: robustness (the field never wedges) and the modulators on the face

Owner report after v0.8.100 and owner I.8 (decisions 280–286).

* The wedge (decision 280): GPU jobs took the device's run lock on a tracer-pool thread and ran
  `par_iter`s under it; a pool thread waiting in a join ran another worker's injected job, which
  waited for the same lock on its own stack. Now `worker::run_gated` (the workers' only way into
  the pool): `worker::job_ctx` resolves the device on the worker's thread (`gpu::context`, which
  makes a device under `MAKE`, on the pool, with no lock pool code waits for), `Ctx::gate` takes
  the run lock there (≤ `GATE_WAIT_S` 10 s, else the job traces on the CPU), `gpu::under_gate`
  marks the pool closure (thread-local `GATED`, restored on exit / unwind); `Ctx::hold` (in
  `trace_on`, `heat_on`, `synth_pairs`) is a no-op under the gate, one `try_lock` on other pool
  code (busy → the next backend, `gpu::BUSY`), a wait elsewhere. `compute` / `compute_heat_on` /
  `trace_field` take the device as an argument; `compute_once` and `compute_heat` (tests) resolve
  it themselves. `gpu::LEGACY_BLOCKING` (tests) restores the v0.8.100 locking.
* `worker.rs` — the pool is renewable (`pool()` → `Arc<ThreadPool>`, `renew_pool`,
  `POOL_RENEW_MAX` 8, `pool_threads`, `in_pool` via the start handler, `RF_POOL_THREADS`); the
  loop: a `diag::Track` per job (stages from `compute`), `catch_unwind`, an abandoned job's result
  dropped and its thread ended; `Shared` + `set_limit` / `limit_s`, `fault` / `fault_note`,
  `abandon` / `is_abandoned` / `abandon_note`; the redo at the latest `REDO_MAX_S` after the
  updates stopped; `Stats::traced`; `Ant::design` (the trace cache key, so a carrier change keeps
  the paths); `lk` (poison-tolerant lock). `heatmap.rs` likewise (`HeatShared`, `compute_heat_on`,
  `done_version`).
* `budget.rs` — `DEBT_MAX_S` 30 (both buckets' floors), `REDO_MAX_S` 10, `TS_MAX_NS` 10 s
  (`Ctx::collect` drops a longer interval), `Governor::reset_debt`; every lock poison-tolerant
  (also `gpu/*`, `conv.rs`).
* `diag.rs` (new) — `event` / `tail` / `flush` / `log_file` (ring of 200, `rf_log.txt` next to
  the program or `RF_LOG`, written by the watchdog thread), `Track` (`begin`, `stage`, `backend`,
  `device`, `on_abandon`, `end`, `forget`), the watchdog thread (250 ms), `abandon` (device lost,
  pool renewed, debt cleared, module told), `ABANDONED`, `panic_msg`, `JOB_LIMIT_S`. The GPU
  convolution thread tracks its frames (an abandoned one: the module back on the CPU).
* `module.rs` — param `job_limit` (Tracer, appended, 120 s); a worker that was abandoned is
  replaced with its heatmap worker (`shared` / `heat` renewed, the job sent again); `vals::FAULT`
  (LEN 39); `SND` public; the description. Face: the fault chip; inspector: the log's path and
  newest events; performance log: 30 events.
* The modulators on the face (decision 286, `rf_face.rs`): `BandMhz` (start, width from
  `F_TOP_MHZ`), `modulator_ui` (one modulator's params, only those its modulation uses, the
  carrier as an absolute frequency stored as the in-band offset), `modulators_ui` (the eight, the
  TX each feeds, input patched or not), `pchoice` / `pdrag` / `pset`, `fed_txs`, `mod_carrier`;
  the tool bar's *Modulators* (`RfEd::mods`; a new selection shows its settings again);
  `panel_ui` takes the params and the band (a TX's panel shows its feed's modulator); `plot`'s
  `ticks` (the fed carriers on |H(f)|). `sdr::EMPH` public.
* Tests (`rf/tests_p8.rs`): the stress tests and the lock test run a child process of the test
  binary (`rf_stress_child`: `RF_STRESS_CHILD` cpu / gpu / lock / lock-legacy) with a 4-thread
  pool, killed at a limit; the watchdog, panic, poisoned-lock, redo and modulator tests in
  process (test hooks: a scene 777.25 m wide hangs its job until `TEST_RELEASE`, 778.25 m panics);
  async tests end with `Rf::quiesce_for_test`. The `rf_` suite with `--include-ignored` (110
  tests, 2 test threads): 282 s here on a clean run, all passing (P7: 238 s for 101; the P8 tests that load the
  machine run exclusively). Regressions (212 + SDR patches) identical to P3's baselines.

### P9: performance (behaviour unchanged)

Owner: make the field update quicker, especially in heavy scenes like the office, without changing
what it computes (decisions 287–292). Every change keeps the channel sets and CPU heatmaps of the
office floor, the array, the dish and the ghost scene bit for bit (`rf_p9_dump`, module defaults,
CPU tracer, fixed heatmap grid, compared with `cmp` against a build of 94ec7e3); regressions
identical.

* `channel.rs` — `coefs` evaluates each distinct (primitive, |cos θ|) reflection / transmission once
  per grid frequency and `path_coef_with` multiplies the tabled values in `path_coef`'s order;
  `synth_h` runs four paths' phasors side by side (same per-bin summation order).
* `physics.rs` — `slab_rt_faces` takes its complex root once (`gamma_s`); `Surface::refl_trans`;
  `Material::eps_c` per-thread cache (256 slots, (material, f) key); `round_ha` (exact `round`),
  `utd_f` truncation instead of `floor`, Hankel |term| without hypot (`term_abs`); `utd_pre` /
  `utd_sum` (`utd_wedge` = their product).
* `trace_cpu.rs` — `RayTree::quad_w` / `QuadW` (a quad's interpolation, angles once); the tree's
  launch amplitudes / levels in parallel; R and T children from one slab evaluation; the cast's
  skip list a slice; the exact cutoff through `coefs`.
* `heatmap.rs` — per quad (at its first cell): `QuadW`, the vertex's face tables and `utd_pre`,
  the facet's PO description; a fan's level-0 cell angle reused. `HeatCache::field_for_test`.
* `gpu/engine.rs` — the launch fans' amplitudes / levels in parallel (`par_iter`, order kept).
* Tests (`rf/tests_p9.rs`): `rf_p9_dump` (`RF_P9_DUMP=dir`, `RF_P9_TRACER`, `RF_P9_NO_HM`),
  `rf_p9_bench` (`RF_BENCH=1`: office / array / dish; `RF_P9_REPS`), `rf_p9_edit_latency`
  (`RF_BENCH=1`; the module as in the app, one edit; `RF_P9_FED`, `RF_P9_EDITS`, `RF_P9_LIMIT`),
  `rf_p9_round_ha_is_round`.

Measured here (2-core VM, fastdev, one tracer-pool thread, CPU tracer, module defaults; the VM's
run-to-run spread is ±10–15 %, ranges are separate runs; before = 94ec7e3):

| Office floor | before | after |
|---|---|---|
| channel update (`rf_p9_bench`, env. noise on) | 3.82–3.92 s, 3.79–3.92 CPU-s | 2.33–2.65 s, 2.29–2.64 CPU-s |
| · trace / C_p + H + taps | 1.65–1.75 s / 2.15–2.16 s | 1.35–1.52 s / 0.95–1.14 s |
| · trace alone: vertex fans stage | 1.35–1.37 s | 1.05–1.27 s |
| channel by governor level 0 / 1 / 2 / 3 / 4 (`rf_budget_levels_cut_the_cost`) | 3.64 / 1.51 / 0.59 / 0.36 / 0.09 CPU-s | 2.15–2.26 / 0.79–0.92 / 0.32–0.40 / 0.25 / 0.07–0.08 CPU-s |
| CPU heatmap, defaults (64 × 51 floor) | 18.9–19.1 s (raster 17.5 s) | 17.6–19.2 s (raster 16.3–17.9 s): within the spread |
| edit → first channel / full-quality channel (`rf_p9_edit_latency`, no feed) | 0.2–0.7 s (L4 / L2) / 5.0–5.3 s | 0.9 s (L1) / 4.2 s |
| edit → first heatmap (L4, 64 × 51) / at full quality | 13.7–15.3 s / none within 100 s | 9.5 s / none within 100 s |
| governor test: full quality after a 10 s drag | 7.9–8.1 s (P7) | 5.3 s (25.9 % of the machine, cap 25 %) |

Two-element array and dish: channel 3–13 ms, heatmaps 0.05 s / 1.0–1.3 s before and after (the
spread). The CPU heatmap raster is the UTD per (cell, beam, incident field): bit-exact work left
little to remove there (decision 292 lists what would). The GPU tracer's results on lavapipe vary
run to run before and after (office: 15 150–15 156 paths, |ΔH| up to 2.4e-2 of the peak between two
runs of the unchanged build); after vs before stays within that spread, the small scenes are bit
identical. Only Linux / lavapipe measured; Windows / RTX never run.

### v0.8.113: the heatmap's fan tables, the junctions' transmission boundaries

Owner: "heavy optimisations to the RF module especially the generation of wave … If it takes a
lot of time for a render or calculation to finish then assume it is just too slow", and the
straight lines in the office floor's heatmap ("if this is true to science then leave it").
Decisions 302–304.

* `fantab.rs` (new) — a vertex fan's Σ_i e_i·D(φ, φ'_i; L_i(s)) per TX on a (φ, s) grid:
  `Layout` (angle nodes: 8 across the narrowest UTD transition √(2/kL) of the farthest incident
  field, plus every incident field's shadow / reflection boundary as a node holding both sides,
  plus a grazing slope term's band edges; buckets for the lookup; levels 0.3 apart in
  u = ln(s·s_ref/(s + s_ref)) from max(cell/4, 0.02 λ) to 20 s_ref), `FanTab` (CPU values, f64,
  built in parallel per node; `at`: the node interval, linear in φ and u).
* `heatmap.rs` — `raster_impl` builds the tables (in parallel) for the fans where a table is
  cheaper than the per-cell sum (cells estimated from the fan's quad areas) and a fan cell looks
  its table up; `raster_cpu_exact` keeps the per-cell sum (the tests' reference); the work model
  counts a table's cost as fixed (`Raster::work_fixed`, `WORK_NS_TAB`; `cpu_grid` takes it off
  the budget before sizing the grid); `fan_s_lo`; `wedge_d_tb_tab`.
* `gpu/heat_fn.wgsl` (split out of `heat.wgsl`: the uniforms, the words and the UTD, shared),
  `gpu/fantab.wgsl` (`k_fantab`: one invocation per node and level, both sides), `gpu/heat.rs`
  (the layouts and headers into the words — the fan header's word 9: its 32 per-TX header
  offsets —, the `ftab` buffer, the compute passes before the draws — in parts of ~2 ms as the
  raster's, "heatmap fan tables" in the GPU profile —, binding 7 in the raster's bind group),
  `heat.wgsl` `fan_tab` (the lookup; the per-incident loop is gone from the fragment).
* `trace_cpu.rs` — the fans' pruning levels on their table's angle nodes (`fan_lvl`); the
  launch fans' face rays (`FACE_RAY`); `Incident::tb` and the transmission-boundary incident
  fields of junctions lit from between their walls (`scene::Vertex::tb_boundary`,
  `physics::Wedge::d_tb`, `heat_fn.wgsl` `wedge_d_tb`, word 5 = 3): fans (also for vertices only
  they light), not channel paths; the channel's out chains skip fans only they light.
* Tests (`rf/tests_p10.rs`): `rf_fan_tables_match_the_exact_sum` (knife edge, ghost scene;
  `RF_BENCH=1` the office floor at 128 cells), by hand `rf_fan_table_scan`, `rf_office_line_jumps`
  (the field along a line right of the building at 5 cm: GO, fans, sum and every step over 1.5 dB),
  `rf_office_beams_at`, `rf_office_fans_at`, `rf_office_vertex_terms`; `tests_p7.rs`
  `rf_office_floor_profile` (trees by kind, timings, a picture; `RF_CELLS`, `RF_DIR`, `RF_DEPTH`,
  `RF_DIFF`, `RF_RAYS`, `RF_DRAYS`, `RF_TAG`), `rf_office_channel_profile` (the trace's stages).

### The module as built (P1–P7)

One node, `rf_field` (Analog devices), whose data is a 2D scene and whose outputs are band cables:

* **Physics** (`physics.rs`, `antenna.rs`, `po.rs`, `shapes.rs`): ½H0 cylindrical propagation
  calibrated to 3D Friis at 100 m; ITU-R P.2040 slabs (reflection and transmission of real
  thicknesses), UTD wedges with lossy faces and (P7) slope diffraction for grazing
  corner-to-corner pairs; physical-optics facets for curved reflectors; antennas as arrays of
  coupled vertical elements; ITU-R P.372 environmental noise.
* **Tracing** (`trace_cpu.rs`, `gpu/`): the CPU reference tracer and the GPU tracer (ray query
  or compute, same paths and coefficients) shoot beams, refine each candidate to the exact path
  between fixed points and end it by its interaction loss (`depth_db`); the GPU runs on a device
  of its own, self-tests and falls back to the next tracer on any error.
* **Channel** (`channel.rs`, `worker.rs`, `conv.rs`): every TX → probe pair's paths become a
  band-limited, time-limited impulse response (precursor `pre_taps`), convolved by overlap-save
  into the probes' band cables (CPU, or the GPU one frame later), with noise, crossfaded between
  channel versions; traced on a worker thread, never the engine.
* **Heatmap** (`heatmap.rs`, `gpu/heat.rs`): the same beams rasterised per cell (exact field,
  absolute dBm), Power / |E| / Phase / Wave views, Auto levels.
* **Editor** (`editor.rs`, `rf_face.rs`): the face is the scene editor (tools, panel, overlays,
  undo), drag quality while editing.
* **Budget** (`budget.rs`): one governor holds every RF module to `cpu_cap` of the machine
  (measured thread CPU, a token bucket, reduction levels, full quality after the edits), GPU
  passes timed and cut to ~2 ms, 30 % GPU duty; the audio / video path is only measured, never
  held.

What was never run: anything on Windows or a hardware GPU (the ray-query tracer on RT cores,
timestamps and split submissions on a real card, `GetThreadTimes`); the owner's performance log
and the inspector's RF lines report those numbers.

## Diagnostics: the hiccup recorder (`src/hiccup.rs`)
Purpose: find why the audio under-runs and the picture lags while another
(GPU-heavy) program runs. One clock for every thread (`hiccup::now_us`, µs
since first use). One global ring (`Recorder`, 32 768 slots × 64 B, ~30 s):
a writer claims a slot with `fetch_add` and stores 8 relaxed atomics under a
sequence number (seqlock; a reader skips a slot being overwritten); no lock,
no allocation, so the audio callback can write. `hiccup::ON` gates
everything (set by `hiccup::start()` in `main`; tests leave it off, or use
their own `Recorder`).

Where each record is made (fields in `hiccup::LEGEND`):
* `ui` — `App::ui` (main.rs, `hiccup_ui_record`): update time, time outside
  the update since the last one (eframe paint + `get_current_texture` +
  submit + present + vsync wait: eframe does these, so they are one
  number), update-to-update interval, the UI thread's CPU, main / TV queue
  depths. Missed vsync = interval > 1.5 × the presenter's refresh.
* `gpu` — `App::hiccup_gpu_probe`: at an update's start
  `queue.on_submitted_work_done` is registered (one in flight) after a
  non-blocking `device.poll`; the callback's delay is this app's GPU queue
  latency (resolution: the next poll, ≤ one update).
* `patch` — `pipeline::run`: patch run wall time, the thread's CPU over it,
  time blocked in `tx.send` (receiver busy / back-pressured).
* `rx`, `freerun` — `receiver_loop`: wait for the job, decode wall and the
  thread's CPU (rayon workers' CPU not included: wall − CPU there is
  preemption or waiting for workers), time blocked on the full display
  queue, queue depth; free-run engaged / released.
* `apush` — `AudioOut::push_stereo`; `acb` — the cpal callback
  (`build_typed`): frames requested, fill before, duration including the
  ring's lock wait, drift ratio, state; `UNDERRUN` / `overflow` / `resume`
  — `OutRing` state changes (only an `OutRing` with `diag` set records:
  `AudioOut`'s).
* `ain` — `AudioIn::fill`: chunks waiting in the ffmpeg channel (an atomic
  count), time waited, frames padded.
* `vcam` — (v0.8.123) the CRTX camera source (`CrtxCam::pick_frame` /
  `pick`): the frame sent, the newest waiting, next / repeated / dropped,
  its age, the feed; `tubecam` — the tube thread after `TubeCam::record`
  (via `ntsc_crtx::HICCUP` kind 2): camera time scanned, fields finished,
  fields read back, rays a cell, GPU time; `crtxgov` — the tube thread after
  `gov.update` (kind 3), on a change of the split / sharing and once a
  second. `vcam_summary` counts the repeats and puts the tube's 300 ms before
  each beside it, with the governor's state and whether it changed.
* `sys`, `athread` — the `ntsc-hiccup` thread (BELOW_NORMAL on Windows),
  4 Hz: process CPU (GetProcessTimes / `/proc/self/stat`); Windows: the
  audio callback thread's CPU (its id registered by the callback, read with
  `QueryThreadCycleTime`), PDH "GPU Engine(*)\Utilization Percentage"
  (3D + Compute, per process the busiest engine; this process vs the
  others) and "GPU Process Memory(*)\Dedicated Usage".
Thread CPU: Linux `CLOCK_THREAD_CPUTIME_ID`; Windows `QueryThreadCycleTime`
÷ cycles per µs calibrated by the sampler at start (3 × 10 ms spin, best).

The same thread writes the dumps (`write_dump`: AFTER_S after an under-run,
≥ AUTO_GAP_S apart; or on the Status button). `stalls()` takes each stage's
worst stall in the 1.5 s before the event (UI interval beyond one refresh,
GPU latency, back-pressure, waits, wall − CPU, callback gap beyond its
median period, input waits) sorted by start; `verdict()` reads the chain:
push gap ← back-pressure ← (GPU latency | UI update | present outside the
update), or ← patch / decode (with preemption), or a callback pause while
pushes went on. Measured cost (this VM): a record 12 ns, a thread-CPU
reading 0.2 µs (≤ 3 per frame per thread), reading the full ring
~1.5 ms (dumps, on the sampler thread); the Status tab's 5 s (4 × / s, read
from the newest back, before the output lock) a fraction of that.

## v0.8.125: CRTX at its frame rate with the tube camera; the sound through changes

* `crates/ntsc_crtx/src/tubecam/shaders/tube_target.comp`: one invocation an element for the
  three tubes (`land` a tube's part of a beam sub-step, `accept_kept`, `light3`, `photo_e`);
  dispatched (nx/8, ny/8, 1). Bit-identical to v0.8.124 (`dump_camera_fields`, ignored: writes
  every field's currents to `CAM_DUMP`); `bench_camera_cost` (ignored) times optics / target /
  reads by TV system and fields a frame (`CAM_BENCH_WINDOW`, `CAM_BENCH_OPTICS`). DECISIONS 339.
* `crates/crt_gpu/src/governor.rs`: `Governor::frame(period, whole GPU work, cut part, late)`
  once a frame before `update`; `split_ms` takes a finer cut only within `FIT` (70 %) of the
  period and the coarsest for `LATE_HOLD_S` after a late frame; `GovernorReading::frame_load` /
  `late_hold`.
* `crates/ntsc_crtx/src/lib.rs`: `frames_per_field` (Auto = 0, the default: ≥ `AUTO_MIN_FPS`
  59.94 a second with whole frames a field), the governor fed the tube camera's GPU time, the
  `tubegpu` hiccup row (id 4).
* `src/pipeline.rs`: `sound_deadline` / `sound_left` — the receiver's waits for the window and
  the tube end while the speakers hold `SOUND_SPARE_MS` (60 ms); a standard switch calls
  `audio::expect_break`; long patch runs to `hiccup::note_long_run`. `bench_standard_switch`
  (ignored).
* `src/audio.rs`: `expect_break` (the speakers' ring registered in `SPEAKERS`; `OutRing::
  break_until`): an announced break's drop-out does not deepen the buffer.
* `src/source.rs`: `read_ahead` — a streaming ffmpeg's channel half a second deep (3–32).
* `src/hiccup.rs`: `kind::TUBE_GPU`, `Rates` over the recorded span, `LONG` / `long_runs`.
* `crates/ntsc_stages/src/vcr`: `bench_vcr` takes `VCR_BENCH_SET` / `VCR_BENCH_AUDIO`;
  `bench_vcr_changes` (each setting moved and back, a reset to the other system); `bench_audio`'s
  Hi-Fi at the owner's worst heads and tracking. DECISIONS 340.

## v0.8.126: VCR dubs to 8, noise suppression off; every picture counted

* `crates/ntsc_stages/src/vcr/mod.rs`: `MAX_GENERATIONS` (8); `strips` — a chain of more than 4
  decks in strips of lines / decks (`STRIP_MIN_LINES` 48 at least; 160 up to 4 decks); `nc` off
  and `nr_mode` Off by default (`comb` on). After the critic: the copies before the last at the
  recorded speed (`specs`, the sound's figures), on tapes and heads without the watched tape's
  condition (`play`), their Hi-Fi drop-out seeds their own; `deck.rs`: a copy's auto-tracking
  deck settled (`Mode::Play`'s track offset), `record_agc` scans past each line chunk. Tests
  `noise_suppression_starts_off`, `eight_generations_play` (PAL, skew 0, the strips).
  DECISIONS 341.
* `src/lost.rs`: `Place` (source rate conversion, source decoder late, receiver pacing, capture
  card, receiver window / CRTX drive stalled, screen, CRTX tube, recorder), `lost` / `repeated`
  (counters + the log), `tick` (the UI each frame: episodes ended), `reset`, `start` (main).
  DECISIONS 342.
* `src/source.rs`: `retime` / `snap_rate` / `rate_of` — a file at the delivery rate's 1000/1001
  or 24/25 neighbour gets `setpts=PTS*K` before ffmpeg's `fps` (every frame passes; `speed`
  = 1/K for the play time); `delivered` counts the rate conversion's drops and repeats.
  `src/media.rs`: `AudioClip::take_at` (fractional position and step, Catmull-Rom); `src/audio.rs`:
  `AudioIn::open_at(…, speed)`, `retime_filter` (the sound slowed or sped up with the pictures);
  `src/patch/modules/io.rs` passes `Feeder::speed`.
* `src/pipeline.rs`: `DisplayQueue::watched` (set by the app: `App::logic` from the windows'
  visibility; a TV window's while open or in the grid) — a drop is counted only in sight;
  `Pacer::run(…, count)`, `Capture::convert(…, count)` count their drops / repeats; the drop sites
  of the window and the CRTX drive call `lost::lost`; `ntsc_crtx::LOST` registered.
* `src/present.rs`: whole fields — the fields due beyond the one shown wait in `debt` and go one
  a refresh (none dropped unless locked at one refresh a field); beam scan — one picture loaded a
  refresh when refreshes are to spare; `Presenter::count` (the app: the window in sight).
* `crates/ntsc_crtx/src/lib.rs`: `Stream::account` (fields passed with less than half drawn:
  lost; frame time owed without drive after the first second: repeated), `Stream::restart`,
  `LOST` (the host's hook).
* `src/main.rs`: `App::logic` (runs minimized too) sets the queues' `watched`; the presenters
  restart when seen again and when CRTX closes; the Status tab's table (`lost_table`) and
  Reset. (v0.8.150) The top bar's *LOST* and *REPEATED* readouts: `src/topbar.rs`
  (`App::readouts`).
* `src/record.rs`: a picture the encoder did not take counts (`Place::Recorder`).
* `src/hiccup.rs`: the summary's "Pictures lost / repeated" line (`lost::counts`).
* `src/patch_ui.rs`: `pick_for` / `apply_picks` (a module's file dialog on its own thread, the
  answer into its node); `src/main.rs`: the preset dialogs the same (`DialogDone`,
  `take_dialogs`, every frame).

## v0.8.127: the LaserDisc's face, codes, CX, frame memory; critics; optimisation

* `src/ld_face.rs` (new; `#[path]` module of `patch_ui.rs` as the other faces): `FACE_W` /
  `FACE_H`, `layout` (`PLACES`: each setting's block, line or knob), `draw`, `dim`,
  `choice_text`, `face_label` / `face_value` arms in `patch_ui.rs`; the test
  `places_cover_every_setting`. The disc map's drag sets `position` through `catv_face::pointer`.
* `crates/ntsc_stages/src/laserdisc/mod.rs`: `live` (the values the face reads: `MODE`,
  `HEARD`, `CX`, `FRAME`, `DROPS`, `REV`, `FLOOR_V` / `FLOOR_S`, the spectrum at `SPEC`, laser
  rot's ring at `RING`, the scratches' angles at `SCRATCHES`); `Figures` adds `v_clv`,
  `cnr_here`, `f_cut`; `snd_cal` (PAL's sound noise calibration); `colour_windows` /
  `invert_chroma` (NTSC colour framing of a repeated frame, burst and picture only, the
  windows the stage's latency late); `paused_screen` (the programme's frame each frame, made
  as late as the output, its picture black over Rec.601's width — `pix_end` —, SECAM's rest
  carrier continued); `CdMaster` (the digital sound: 21 kHz Kaiser low-pass, 16 bits, TPDF dither;
  `keep` while not heard); `rot_patches`, `scratch_angles`. `vbi.rs` (`Status`, `codes`,
  `insert`), `cx.rs`, `rfscope.rs` new.
* `player.rs`: `ELEC` (the electronics' floor), `CNR_BW` (30 kHz); `noise_density`,
  `noise_density_raw`, `cnr_at`; `main_pos`, `noise_pow`; `chroma_band`, `chroma_bp` (the
  colour framing's inversion), `doc_bp` (the PAL DOC's: |H|², its response within [0, 1] — the
  DOC recirculates its substitutes); the DOC 2H, substituting in runs of up to 2H less the
  band-pass's reach through `filt::fir_kernel`; `inv_runs` (a CAV frame's chroma inverted by its
  parity); look-ahead in whole lines; `read_multi` sets its segments (no upfront fill).
* `disc.rs`: `Event { start, len, depth, ramp }`, `cut` (a defect across its tracks),
  `rot_map`; `clampv` / `to_i32` (vectorised clamps and conversions); `write` fuses the phase,
  δ and the readout into the ring; `efm` made on first use; `cx_idle`.
* `src/preset.rs`: `migrate_ld` (`cnr` → `vcnr` + 27 dB), test `ld_cnr_migrates`.
* `src/patch/wrap.rs`: `laserdisc` in `SOUND_ON_DEMAND`.
* `crates/ntsc_stages/examples/ld_bench.rs`: the stage alone, `key=value` settings, ms a frame
  (`cargo build --profile prof -p ntsc_stages --example ld_bench` for `perf`).
* DECISIONS 343; TODO 34.

## v0.8.128: free-running ends when the window takes again; the LaserDisc's sound on demand

* `src/pipeline.rs`: the receiver's free-running (the window stalled: the clock paces, the
  oldest field dropped) ends at the first field that finds its place in the display queue
  without one dropped (`dropped`), as the CRTX tube's drive; it waited for two places free,
  which a window taking at the field rate never leaves. Test
  `free_run_ends_when_the_window_takes_again`.
* `src/patch/engine.rs`: whether a device's sound is taken, for every module in
  `wrap::SOUND_ON_DEMAND` (now `pub(crate)`; the LaserDisc was missing). Test
  `laserdisc_sound_only_when_taken`.
* `laserdisc/player.rs`: `read_frac` vectorises (the slices cut to the segment, the envelope's
  test out of the loop; a macro for the body: a closure is not inlined into the target's
  version). `examples/ld_bench.rs`: `LD_BENCH_AUDIO` (the sound to a file), the picture's hash.
* DECISIONS 344.

## v0.8.129: the LaserDisc's face controls only; VCR and LaserDisc mastered

* `src/ld_face.rs`: the blocks' figure lines, the SOUND block and the disc map (and its drag)
  gone; *Sound out* / *CX decoder* in PLAYER; the spectrum the face's width; `figures_text`
  (the figures for the inspector's Module tab, `patch_ui.rs`). The status strip: mode, code,
  sound.
* `laserdisc/mod.rs`: `live::REV`, `RING`, `SCRATCHES` and `rot_patches` / `scratch_angles`
  (the disc map's) gone; `live::LEN` the values' count.
* `src/patch/modules/mod.rs`: `MASTERED` adds `vcr`, `laserdisc`.
* DECISIONS 345.

## v0.8.130: the LaserDisc's spectrum off; the satellite FM link remastered

* `laserdisc/rfscope.rs` deleted; `laserdisc/mod.rs`: the scope's measurement, `live::SPEC` /
  `FLOOR`, `noise_shape` / `mtf_at` / `rf_channel_at` / `scope_rbw` gone; `src/ld_face.rs`:
  the spectrum panel gone (234 px high).
* `satellite.rs`: `cnr27_db` (C/N in 27 MHz; `noise_gain` = √(B / 27 MHz)); the channel's
  receiver pass rewritten — the IF signal zero-padded to `DISC_OS`·NR (2), the noise table,
  the terrestrial carrier and the impulses at 2R, the discriminator's sub-steps summed per RF
  sample; the interferer through its own IMUX in the receiver's spectrum (shifted by whole
  bins, `src_of`: no wrap); the noise rotated with the LNB offset; the C-band LNB as the
  received signal conjugated (`fill_phase`'s sign), `vid_pol` the receiver's band switch
  (`FKey::neg`); the IMUX's group delay (`imux`, `IMUX_GD_36`); rain's sky noise (`T_RAIN`,
  `T_SYS_C` / `T_SYS_KU`, `hop_fade`'s second factor); `pick_u` covers the IF whole; the
  sound modes `AUDIO_SUBS` (6.20 / 6.50 / 6.60 / 6.65 MHz appended), 50 µs, the modulator's
  droop correction (`SINC2_INV`, `SINC2_DELAY`); `aud_key` / `aud_hold` (a new receive chain
  held silent, faded in), `carry_from` (a new engine at another RF rate carries the stream);
  `figures`, `THRESHOLD_DB`, `live` (C/N estimate, mute) through `Stage::readout`; the
  settings in the face's order and groups; optimisations (`dot8`, the clamp's search, the
  output copy). Tests (the stage had none): the C/N reference, the discriminator's clicks,
  the polarity, every sound mode, the emphasis networks, the latency, switching, the knobs'
  extremes. `examples/sat_bench.rs` times it (hashes of the picture and the sound).
* `src/sat_face.rs` (new, `#[path]` module of `patch_ui.rs`): near-square, the flow snaking
  through five blocks; registered as the other faces (`face_label` / `face_value`, `layout`,
  `draw`, `choice_text`, `dim` with the modulated keys, the Module tab's figures).
  `modules::MASTERED` adds `satellite`. `preset.rs`: `migrate_sat`, `RENAMED` (a key's cables
  and depths follow it).
* DECISIONS 346; TODO 35.

## v0.8.131: the time-base corrector remastered

* `tbc.rs`: the store 5 frames; `choose` (by each input frame's start, `PICK_MARGIN`,
  `PICK_HYST`), `frame_bad` (frames without usable sync not shown); the reference
  (`measure_ref`, `RefMeas`, held / smoothed, `rl_live`) and the delay split into lines and the
  post-delay (`post_delay`, `POST_MIN`); inputs (`INPUTS`: Auto takes the jack with the sync;
  `cbuf` / `cstore` the chroma for Y/C, component through `vcr::ycconv::comp_to_yc`) and the
  S-Video / component / advanced sync outputs (`set_outputs_used`); the converter (`Adc`,
  `Coder`, `adc_line`, `interp_many`, `adc_figures`); `decode` (the three paths, `rotor`),
  pass 2 the adaptive comb (`combed`), pass 3 the Y/C delays, NR (`nr`, `NR_KMAX`), proc amp,
  the converters; DOC from the level detector and / or the RF pulse (`WCfg`, `Ins`); the holds
  (`Hold`, `capture`, `pick_hold`, `complete`); `live` (genlock, delay, input, reference, DOC
  lines, slips, colour path). The slicer: `NBOX` 8, the AGC re-seeded from percentiles,
  `find_cross`. Ten tests (genlock, advanced sync, proc amp, ACC, converter, NR, freeze /
  strobe, the RF pulse, S-Video). `examples/tbc_bench.rs` (new; `REPS`, `PROF`).
* `ntsc_base::dsp::fir_sym` (new): a symmetric FIR's pairs with blocks of outputs in registers,
  zero taps skipped; bit-exact against the paired passes (test `fir_sym_bit_exact`).
  `ntsc_base::stage::wire`: `REF`, `EXT_SYNC`, `ADV_SYNC`, `DROPOUT`.
* `vcr/`: *Ext sync in* (`mod.rs`: the lock point `ext_lines`, `ext_cand`, `ext_off`;
  `deck.rs` `Cfg::ext_ref`; `mech.rs` `ServoCfg::ref_off`, `Servo::ref_now`, `drum_err`, the
  relock) and *RF dropout out* (`deck.rs` `want_do` / `do_out`; `mod.rs` `do_pt` delayed as the
  luma, `do_pad`). Tests `ext_sync_locks_the_playback`, `dropout_pulse_marks_the_dropouts`.
* `src/patch/wrap.rs`: `sync_in_port` / `sync_out_port` (the jacks' names); `engine.rs`: a
  loop's order without its reference cables (`is_ref`; test `tbc_advanced_sync_locks_a_vcr`).
* `src/tbc_face.rs` (new, `#[path]` module of `patch_ui.rs`): registered as the other faces
  (`face_label` / `face_value`, `layout`, `draw`, `choice_text` with the live values, `dim`
  with the modulated keys and the cables on its jacks — `connected_out`, the drawing pass's
  set of the patch's output jacks with a cable —, the Module tab's figures).
  `modules::MASTERED` adds `tbc`.
* DECISIONS 347; TODO 36.

## v0.8.132: the proc amp's face, mastered

* `src/patch/mod.rs`: `default_pins` pins all of `procamp`'s settings (test
  `proc_amp_pins_every_setting`); `patch_ui.rs`: `face_label` / `face_value` its captions and
  the clips' "off"; `modules::MASTERED` adds `procamp`. DECISIONS 348.

## v0.8.133: the vision mixer remastered

* `switcher.rs`: the reference (`ref_lines`, `half_tmpl`, `burst_env`, `Rc::reference`; SECAM's
  blend gates `bgates` from the back porch), the inputs gated into it (`Rc::line`); colour
  framing for A and B (`CFRAMES`, `framing`, `is_identity`; `abuf` / `azr` / `azi`; the burst
  window's Hann weights `burst_w`); the wipe generator (`Wg::new` / `tables` / `line` / `fill`,
  `shape`, `key_filter`), the key mask (`MASKS`, `Mask`), `DIRECTIONS`; the take and the lever
  (`paused`, `attached`, `toward_b`), `Xs::rev` / `flipped` / `b_air`; RP 168's points and the
  hot cut (`patch` in `process_inner`); B's ring (`ring_n`: filled on start) and delays;
  `live` (17 values), `aim` (B's luma range and strongest hue). Fourteen tests.
  `examples/switcher_bench.rs` (new).
* `src/mixer_face.rs` (new, `#[path]` module of `patch_ui.rs`): registered as the other faces;
  the knob words through `value_text(key, value, mode, live values)` at the knob (`sw_vals`,
  `sw_mode`), `dim` with the cable on B's jack. `modules::MASTERED` adds `switcher`.
* `src/preset.rs`: `migrate_switcher` (a mixer saved before 0.8.133: its direction, the
  choices' depths, the luma key's clip), a warning for a cable into an unknown setting.
  Tests `switcher_before_v0_8_133_migrates`, the face's `dims_follow_what_acts`.
* DECISIONS 349; TODO 37.

## v0.8.134: the startup crash of v0.8.133

* `patch_ui.rs`: the vision mixer's `mode` read for the mixer alone (`sw_mode`); test module
  `draw_tests` (`every_module_draws`: every module of `modules::list` on the canvas — the scene
  over all of them — and each one in the inspector, through a headless `egui::Context`, in the
  three systems). DECISIONS 350.

## v0.8.135: the coax cable remastered

* `cable.rs` (*Coax cable*): `CableType::r_at` (the series resistance that gives the sheet's
  loss through γ), `gamma_zc`, `alpha`; `line_at` (the line equations: the run's ln magnitude
  and unwrapped phase, the round trip's phase), `run_loss`; `coax_ends` (studio / consumer /
  10 Ω source with its calibrated EMF, the T-piece's split), `tee_level`; `EqSet` (the
  equaliser: boost to 40 dB, its low-pass corner from its boost); `loop_wave` (the ground
  loop's odd harmonics); `on_grid`, `min_phase` (the folded cepstrum: its impulse response, its
  phase at the subcarrier, its ln spectrum), `analog_phase` (Bode's integral), `frac_split`
  (whole samples and the all-pass); `Split` / `SplitIn` (head at full rate, fine and coarse
  tails on block means; `run` the block path, `push` / `advance` sample by sample, the same
  arithmetic: `dot8`, `dot8x4`, `bsum`, `par_seq_fir`); `Coax::design` (the response less the
  echoes run apart, the echoes' split and round trip, the travel, the figures), `echo_block`
  (in runs of a round trip), `tick_*`, `set_link`. `coax_live` (15 values). `sync_shift`
  (the frame's H syncs against the grid) keys `AcCoupling`'s servo window and `Nonlinear`'s
  black crush. `Stage::tick_begin` / `tick` / `tick_end` (`stage.rs`). Twelve tests.
  `examples/coax_bench.rs` (new).
* `engine.rs`: `CableRt` holds the concrete `Coax`, its `split`; a loop with a physical cable
  in 1-sample steps (`run_loop_1`: `CabTick`, `tick_cables`, `Lp::cab`); `run_phys` skips the
  cables ticked in the loop and reuses their buffers; `Module::tick_end` after a loop's ticks.
  Test `a_cable_in_a_loop_keeps_it_sample_by_sample`.
* `wrap.rs`: `DeviceM` ticks the coax (`tickable`: not `frame_only`).
* `src/coax_face.rs`: the face (Source · Load, the knobs' "off", the mains' auto), the Module
  tab (the ends' level, the equaliser at 5 MHz, the echoes, the buzz, "not running"); its
  tests. `modules::MASTERED` adds `coax`. `patch_ui.rs`: the cable window's T-piece line.
* `src/preset.rs`: `migrate_coax` (in the knob's range), `migrate_coax_depth` (the length's and
  the equaliser's modulation depths). DECISIONS 351.

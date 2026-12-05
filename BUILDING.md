# Building NTSC Synth

NTSC Synth is written in Rust. The build gives `ntsc_synth.exe`; to open video files, it also
needs `ffmpeg.exe` placed next to it. The Windows download on the Releases page includes one, or
you can get one from <https://ffmpeg.org/download.html>.

The compiler version is fixed in `rust-toolchain.toml` (Rust 1.97.0). The first build installs it
through rustup and downloads the libraries listed in `Cargo.lock` from crates.io. A release build
optimises the whole program at once, so it takes several minutes.

## On Windows

1. Install Rust from <https://rustup.rs> (`rustup-init.exe`). When it asks about the Visual Studio
   prerequisites, let it install them. Rust needs the Visual Studio C++ Build Tools to link
   programs, and one library (mimalloc) is written in C.
2. Get the source: on the repository page, **Code → Download ZIP** and unzip it, or
   `git clone` the repository.
3. Run `build-windows.bat` in the source folder: double-click it, or run it from a command
   prompt to see the messages.
4. The program is `target\release\ntsc_synth.exe`. Copy `ffmpeg.exe` next to it.

The .exe gets its icon only if MinGW's `windres` is on the PATH, for example from MSYS2.
Otherwise the build prints a warning and Explorer shows a generic icon. The program's own windows
show the icon either way.

## On macOS (Apple Silicon)

1. Install the Xcode Command Line Tools with `xcode-select --install`.
2. Install Rust from <https://rustup.rs>.
3. Build and run from the source folder:

   ```sh
   cargo build --release
   ./target/release/ntsc_synth
   ```

The main app uses Metal through wgpu and needs no extra native libraries: the build bundles a
universal (arm64 + x86_64) Syphon framework through `syphon-core`. To open video files and record
output, install ffmpeg and keep it on the PATH, for example with `brew install ffmpeg`. CRTX is
separate: it needs Vulkan ray tracing and has not been verified on macOS.

## On Linux, for Windows

This is how the released .exe is built (Debian / Ubuntu):

```sh
sudo apt install mingw-w64          # the Windows linker and windres
curl https://sh.rustup.rs -sSf | sh # Rust, if not installed yet
./build-windows-cross.sh
```

The program is `target/x86_64-pc-windows-gnu/release/ntsc_synth.exe`.

Without network access for rustup, `BUILD_STD=1 ./build-windows-cross.sh` builds Rust's standard
library from source instead. That needs `rustup component add rust-src`.

## Live video

A Source module's **Live inputs** section plays live video, and the **Live outputs** section of
the **Audio / record** tab sends the main TV's picture to other programs. Building them needs
nothing extra: their libraries, `rustjay-io` and `rustjay-core`, are copied in `external/rustjay`.
Live video carries the picture only, no sound. At run time:

- **NDI (Windows, macOS, Linux):** install the NDI 6 runtime from <https://ndi.video/tools/>.
  The program looks for it beside the executable, in `NDI_RUNTIME_DIR_V6`, then on the system
  library path. Without it there are no NDI sources, and switching on NDI output shows an error.
- **Spout (Windows):** nothing to install.
- **Syphon (macOS):** nothing to install. An old Intel-only framework in `/Library/Frameworks` can
  interfere; the bundled universal framework is searched first.
- **V4L2 (Linux):** capture devices appear as inputs. Output needs a `v4l2loopback` device, for
  example `sudo modprobe v4l2loopback devices=1 video_nr=10 exclusive_caps=1`, then
  `/dev/video10` as the V4L2 device. Device access may require membership of the `video` group.

## CPU

`.cargo/config.toml` builds the Windows program for CPUs with AVX2 and FMA (`x86-64-v3`). These
are Intel 4th-generation Core (2013) and later, and AMD Ryzen and later.

- **Older CPU:** delete the `rustflags` line, and the program runs on any 64-bit x86 CPU. Every
  fast path has a plain fallback.
- **Your own CPU only:** change the line to `target-cpu=native` for the fastest build. That .exe
  may not run on other computers.

## Other parts

- **CRTX shaders:** CRTX's GPU shaders (GLSL, `crates/crt_gpu/shaders`) are checked in already
  compiled to SPIR-V (`spv/`). After editing one, run `crates/crt_gpu/shaders/compile.sh`. It needs
  `glslangValidator`, from the Vulkan SDK or the `glslang-tools` package.
- **RF field shaders:** these (WGSL, `src/rf/gpu`) are compiled when the program starts.
- **Tests:** `cargo test` runs the tests. Those that need a GPU are marked `#[ignore]`; run them
  with `cargo test -- --ignored`. The tests are developed and run on Linux.
- **Version shown:** the version in the program (hover over the logo) comes from the
  `NTSC_SYNTH_VERSION` environment variable that the build scripts set. Without it, the program
  shows `Cargo.toml`'s version.
- **Linux:** the program also builds and runs on Linux with X11 (`cargo build --release`; it
  needs `pkg-config` and the ALSA development package, `libasound2-dev`). Linux is where it is
  developed and tested. The supported platform is Windows.

## Layout

| Path | What |
|---|---|
| `src/` | The program: interface, patch bay, modules, pipeline, receiver screen |
| `crates/ntsc_base`, `ntsc_signal`, `ntsc_stages` | Signal processing: standards, encoder and decoder, equipment models |
| `crates/crt_core`, `crt_gpu`, `crt_audio`, `ntsc_crtx` | CRTX: the simulated picture tube, its Vulkan ray-traced renderer and its sound |
| `external/` | Other projects' code built from its own copy: `rustjay-io` and `rustjay-core` (live video) |
| `assets/` | Fonts (with their licences) and the logo |
| `docs/` | The manual, the code map, the design decisions, the to-do list |
| `tools/` | Developer scripts for comparing outputs between builds |

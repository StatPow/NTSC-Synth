# rustjay-io and rustjay-core

The live video inputs and outputs of NTSC Synth (`src/external_io.rs`; the **Live inputs** and
**Live outputs** sections: NDI, Spout, Syphon, cameras, V4L2) run on these two libraries from
[rustjay-engine](https://github.com/BlueJayLouche/rustjay-engine) by BlueJayLouche.

| | |
|---|---|
| Copied from | crates.io: [rustjay-io 0.2.0](https://crates.io/crates/rustjay-io/0.2.0), [rustjay-core 0.2.0](https://crates.io/crates/rustjay-core/0.2.0) |
| Packaged from | rustjay-engine commit `a4eb763eab8a8ee992cfe0c8d7c447522c03c16c` (in each `.cargo_vcs_info.json`) |
| SHA-256 of the packages | rustjay-io `12dd86a064782a80f2e86182865b4e18ad378112dda1b5b85d5fb1b69448a6c3`, rustjay-core `59c9a02a369632c3f9e782e8055f30636e2fd17daa2497fe3e7c6f485bccc3e4` |
| Changed | No code. `rustjay-io/Cargo.toml` gets one table, `[lints.rust.warnings]` (allow): the crate's own compiler warnings (57 on Windows, all `unsafe_op_in_unsafe_fn`) stay out of NTSC Synth's build output, as Cargo keeps them out for a library it takes from crates.io. Each package's own `Cargo.lock` is left out: Cargo ignores a library's lock file, and NTSC Synth's `Cargo.lock` sets the versions. |
| Licence | MIT, as each `Cargo.toml` declares (`license = "MIT"`). The project publishes no licence file or copyright line of its own. |

The root `Cargo.toml` points Cargo here with `[patch.crates-io]`. Updating to a newer release:
replace both folders with the new packages' contents (without their `Cargo.lock`), change the
version of `rustjay-io` in the root `Cargo.toml`, and update this file.

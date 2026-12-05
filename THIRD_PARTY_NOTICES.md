# Third-party notices

NTSC Synth's own code is in the public domain: see [LICENSE](LICENSE) (The Unlicense). The parts
below are other people's work. They keep their own licences, and those licences apply to them,
not The Unlicense.

## Rust libraries built into the program

The program is built from the Rust libraries (crates) pinned in `Cargo.lock`. Their licences are
permissive: MIT, Apache-2.0, BSD, Zlib, ISC, Unicode and the like.
[licenses/rust-crates.md](licenses/rust-crates.md) lists every library in the Windows program,
with the full text of each licence.

Rust's standard library, also built into the program, is by the Rust Project Contributors under
MIT or Apache-2.0: [licenses/rust-std.txt](licenses/rust-std.txt).

Live video in and out uses `rustjay-io` and `rustjay-core` from
[rustjay-engine](https://github.com/BlueJayLouche/rustjay-engine), under MIT; their code is copied
in [external/rustjay](external/rustjay/README.md). On macOS, `syphon-core` supplies the Syphon
framework (BSD 2-Clause); its notice is in [licenses/syphon.txt](licenses/syphon.txt). NDI support
loads the separately licensed, proprietary NDI 6 runtime at run time; that runtime is not included.
NDI® is a registered trademark of Vizrt NDI AB.

The camera input includes the JPEG library of the `mozjpeg` crates (libjpeg-turbo, under the IJG,
BSD 3-Clause and zlib licences: their texts are in [licenses/rust-crates.md](licenses/rust-crates.md)).
This software is based in part on the work of the Independent JPEG Group.

## Fonts built into the program

| Font | Licence | Text |
|---|---|---|
| Inter (Regular, SemiBold) | SIL Open Font License 1.1 | [assets/fonts/OFL-Inter.txt](assets/fonts/OFL-Inter.txt) |
| JetBrains Mono | SIL Open Font License 1.1 | [assets/fonts/OFL-JetBrainsMono.txt](assets/fonts/OFL-JetBrainsMono.txt) |
| IBM Plex Mono | SIL Open Font License 1.1 | [assets/fonts/OFL-IBMPlexMono.txt](assets/fonts/OFL-IBMPlexMono.txt) |
| Inconsolata | SIL Open Font License 1.1 | [assets/fonts/OFL-Inconsolata.txt](assets/fonts/OFL-Inconsolata.txt) |
| Ubuntu Mono | Ubuntu Font Licence 1.0 | [assets/fonts/UFL-UbuntuMono.txt](assets/fonts/UFL-UbuntuMono.txt) |
| egui's own fonts: Ubuntu Light, Hack, Noto Emoji, emoji-icon-font and egui's icons (built in by the egui library) | Ubuntu Font Licence 1.0, Hack's licence (MIT and Bitstream Vera), SIL OFL 1.1, MIT | [licenses/egui-default-fonts/](licenses/egui-default-fonts/) |

The logo's lettering (`assets/logo`) is drawn from Inter Display, converted to outlines.

## Measured head data (CRTX sound)

`crates/crt_audio/data/heads.bin` holds head-related impulse responses for CRTX's binaural sound.
`crates/crt_audio/tools/bake_heads.py` made it from three published measurements: resampled to
48 kHz, trimmed to 128 taps at 1200 directions, diffuse-field equalised, and turned into
Ambisonic decoders.

- **Neumann KU 100 dummy head:** B. Bernschütz, "A Spherical Far Field HRIR/HRTF Compilation of
  the Neumann KU 100", *Fortschritte der Akustik — AIA-DAGA 2013*, pp. 592–595; TH Köln.
  <https://doi.org/10.5281/zenodo.3928297>. Licensed under
  [Creative Commons Attribution 3.0 Unported](https://creativecommons.org/licenses/by/3.0/). The
  data derived from it in `heads.bin` was changed as described above, and is under the same
  licence.
- **MIT KEMAR dummy head:** B. Gardner and K. Martin, "HRTF Measurements of a KEMAR Dummy-Head
  Microphone", MIT Media Lab, 1994. "This HRTF data is Copyright 1994 by the MIT Media Lab. It
  is provided without any usage restrictions."
- **CIPIC HRTF database, subject 010:** V. R. Algazi, R. O. Duda, D. M. Thompson and C. Avendano,
  "The CIPIC HRTF Database", IEEE WASPAA 2001. Copyright (c) 2001 The Regents of the University
  of California. All Rights Reserved. The Regents allow the materials to be reproduced and used
  for any purpose, provided the copyright notice is included. They make no warranties about them.

## ffmpeg (in the Windows download only)

The Windows download on the Releases page includes `ffmpeg.exe`. It is a separate program, which
NTSC Synth runs to decode video files. It is not part of this repository and is not under The
Unlicense.

- **Version:** FFmpeg N-127696-g8b3525e718-20261019, built by BtbN's FFmpeg-Builds (win64, gpl).
- **Licence:** the GNU General Public License, version 3 or later. The text is included in the
  download as `ffmpeg/LICENSE-GPLv3.txt`.
- **Source:** see `ffmpeg/SOURCE.txt` in the download. The exact FFmpeg source and the build
  scripts are also attached to the same release.

FFmpeg is a trademark of Fabrice Bellard, originator of the FFmpeg project.

## MinGW-w64 runtime (in the Windows program)

The Windows program is linked with parts of the MinGW-w64 runtime: Zope Public License 2.1, with
some parts in the public domain. The notice is in
[licenses/mingw-w64-runtime.txt](licenses/mingw-w64-runtime.txt).

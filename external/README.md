# External code

Code from other people's projects that NTSC Synth builds from its own copy, so that building the
program never needs anyone else's repository, account or release.

| Folder | What it is | Where it came from | Licence |
|---|---|---|---|
| [rustjay](rustjay/README.md) | `rustjay-io` and `rustjay-core`: live video in and out (NDI, Spout, Syphon, cameras, V4L2) | crates.io release 0.2.0 of [rustjay-engine](https://github.com/BlueJayLouche/rustjay-engine) | MIT |

## The rule

Any outside code the program needs that is not an ordinary crates.io library is copied in here,
one folder per project, with a `README.md` that gives its origin (repository, version, commit),
anything changed in it and its licence. That covers, for example, a contributor's own library, a
dependency on a Git repository, or a file downloaded from a project's website. Cargo is pointed at
the copy with `[patch.crates-io]` in the root `Cargo.toml` (a copy of a crates.io release) or with a
`path` dependency (anything else).

Ordinary crates.io libraries are not copied: a version published on crates.io cannot be deleted,
and `Cargo.lock` pins each one by its checksum.

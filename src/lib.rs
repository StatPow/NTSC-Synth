//! NTSC/PAL/SECAM composite video core.
//!
//! Signal flow:  RGB frame -> [encoder] -> composite waveform (volts, f32 @ fs)
//!               -> [chain] (virtual analog stages) -> [decoder] -> RGBA frame
//!
//! The waveform is the full composite signal: H sync, front/back porch, colour
//! burst, equalising pulses, serrated vertical sync, VBI lines, interlace
//! half-lines, band-limited luma and QAM chroma on an exact subcarrier phase
//! (4-field NTSC / 8-field PAL sequence; SECAM: FM chroma). The decoder recovers everything from
//! the waveform alone: sync slicing, vertical detection + field parity,
//! horizontal AFC, burst PLL / ACC / colour killer, Y/C separation, demodulation.

// DSP code indexes several parallel arrays by sample position on purpose
// (clearer than zipped iterators); long parameter lists mirror the physics.
#![allow(clippy::needless_range_loop, clippy::too_many_arguments, clippy::type_complexity, clippy::doc_lazy_continuation)]

pub mod audio;
pub mod autocrop;
pub use ntsc_signal::decoder;
pub use ntsc_base::dsp;
pub mod hiccup;
pub mod lost;
pub use ntsc_signal::encoder;
pub mod feeder;
pub mod external_io;
pub mod fonts;
pub mod framing;
pub mod image_stages;
pub mod media;
pub mod patch;
pub use ntsc_base::pattern;
pub mod perflog;
pub mod pipeline;
pub mod preset;
pub use ntsc_base::prof;
pub mod record;
pub mod rf;
pub mod source;
pub use ntsc_base::stage;
pub use ntsc_stages as stages;
pub use ntsc_base::standard;
pub use ntsc_signal::vbi;

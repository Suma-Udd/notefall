//! NoteFall's engine: a MIDI file or a piano recording in, a falling notes video out.
//!
//! The app window and the command line both sit on top of this crate.

pub mod chords;
pub mod cli;
pub mod draw;
mod drawn;
pub mod error;
mod glow;
pub mod hands;
pub mod job;
pub mod keyboard;
pub mod listen;
pub mod media;
pub mod midi;
pub mod notes;
pub mod render;
pub mod synth;
pub mod theme;
pub mod video;

pub use error::{Error, Result};

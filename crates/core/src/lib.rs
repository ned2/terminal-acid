//! Everything in terminal-acid that has nothing to do with a terminal: the rack, what
//! is heard in the music, the drawing, and what each key does. The sidebar, the help
//! and the status line are here as well, as text with ANSI colours.

pub mod audio;
pub mod beat;
pub mod convert;
mod drops;
pub mod help;
mod hits;
pub mod input;
pub mod log;
pub mod marks;
mod patch;
mod pitches;
pub mod rack;
pub mod render;
pub mod settings;
mod shaders;
mod signals;
mod slider;
mod spec;
pub mod status;
pub mod storage;
mod tempo;
pub mod timeline;
pub mod view;
mod yours;

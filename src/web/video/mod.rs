//! Films on pages.
//!
//! - `mp4` finds pictures and sound in a file, and `movie` is what it found.
//! - `h264` decodes pictures, and `colors` makes pixels from them.
//! - `screen` shows each picture when it is its turn, in a thread. The time comes from the
//!   sound, so that both stay together.
//! - `stream` is for films that scripts put together, and `ranges` says what is there of them.

mod colors;
mod h264;
pub mod movie;
mod mp4;
pub mod ranges;
pub mod screen;
pub mod stream;

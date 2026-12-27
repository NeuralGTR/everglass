//! What Linux only offers through calls that Rust can't check: files that are dropped on a window of Wayland, and the picture of
//! another program from shared memory. It holds no other `unsafe`, and there is as little of it as possible. On other systems
//! it is empty.
#![cfg(target_os = "linux")]
#![warn(missing_docs)]

mod drops;
#[cfg(feature = "shared")]
mod shared;

pub use drops::{Drops, Held};
#[cfg(feature = "shared")]
pub use shared::*;

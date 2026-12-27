//! What Windows only offers through calls that Rust can't check: for web pages, for the picture of another program,
//! and for the layouts on a button for maximizing. It holds no other `unsafe`, and there is as little of it as possible. On
//! other systems it is empty.
#![cfg(target_os = "windows")]
#![warn(missing_docs)]

mod layouts;
pub use layouts::{Layouts, OnButton};
#[cfg(feature = "shared")]
mod shared;
#[cfg(feature = "shared")]
pub use shared::{Handles, shared_texture};
#[cfg(feature = "web")]
mod web;
#[cfg(feature = "web")]
pub use web::*;

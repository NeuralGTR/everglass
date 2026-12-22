//! The windowless heart of Everglass.
//!
//! An app is plain state ([`App`]), messages that change it, and a [`view`](App::view) that describes the screen. A
//! [`Runtime`] turns that into laid-out nodes, routes input to them, animates them on a clock it is given, paints them
//! on any [`Canvas`] and describes them for assistive technology and for AI agents. It never opens a window and never
//! reads the time itself, so the same app behaves the same in a window, in a test and in an agent's hands.

mod a11y;
mod audit;
mod canvas;
mod edit;
mod el;
mod input;
mod motion;
mod runtime;
mod snapshot;
mod text;
mod theme;

pub use accesskit;
pub use audit::{Finding, Rule};
pub use canvas::{Canvas, GlyphRun, PaintMode};
pub use el::{Align, El, Enter, Justify, Kind, Source, Span, col, input, list, rich, row, spacer, stack, text};
pub use input::{Input, Key, Mods, WheelUnit};
pub use kurbo::{Point, Rect, Size, Vec2};
pub use motion::Spring;
pub use peniko::Color;
pub use runtime::{App, Cx, Drive, Env, Fonts, NodeInfo, Proxy, Runtime, SizeClass};
pub use snapshot::Change;
pub use theme::{Theme, contrast, over};

/// The accessibility role of an element.
pub use accesskit::Role;

//! The windowless heart of Everglass.
//!
//! An app is plain state ([`App`]), messages that change it, and a [`view`](App::view) that describes the screen. A
//! [`Runtime`] turns that into laid-out nodes, routes input to them, animates them on a clock it is given, turns them
//! into a [`Drawing`] and describes them for assistive technology and for AI agents. It never opens a window and never
//! reads the time itself, so the same app behaves the same in a window, in a test and in an agent's hands.
#![warn(missing_docs)]

mod a11y;
mod address;
mod app;
mod audit;
mod bars;
mod carry;
mod chart;
mod code;
mod diff;
mod draw;
mod edit;
mod el;
mod fields;
mod film;
mod image;
mod input;
mod language;
mod live;
mod live_sound;
#[cfg(feature = "languages")]
pub mod local;
mod located;
#[cfg(feature = "markdown")]
mod markdown;
mod menu;
mod motion;
mod page;
mod pen;
mod popup;
mod reveal;
mod runtime;
mod select;
mod snapshot;
mod sound;
mod spell;
mod table;
mod tabs;
mod text;
mod theme;
pub mod ui;
mod video;
mod web;
#[cfg(feature = "languages")]
mod words;

pub use accesskit;
pub use address::opens_outside;
pub use app::{App, Cx, Env, FontUse, Fonts, Notice, Proxy, Reveal, SizeClass, Work};
pub use audit::{Finding, Rule};
pub use carry::Carried;
pub use draw::{Drawing, GlyphRun, Light, Op, Paint, PaintMode, Words};
pub use el::{
    Align, Chip, Cut, Drag, Drawn, El, Enter, Fit, Icon, Justify, Kind, Phase, Pointer, Range, Side, Source, Span, Track, Zoom, canvas,
    code, col, feed, film, grid, grid_of, icon, image, input, lines, list, live_view, rich, row, spacer, stack, text, video, web,
};
pub use film::Film;
pub use image::{Image, Shared};
pub use input::{Input, Key, KeyPlace, Mods, Pasted, WheelUnit};
pub use kurbo;
pub use kurbo::{Point, Rect, Size, Vec2};
pub use language::{choose_language, reads_right_to_left};
pub use live::{Button, Feed, Frame, Live, LiveEvent, Order};
pub use live_sound::{LiveSound, SoundFeed};
pub use located::Located;
pub use menu::{AppMenu, Does, FileAsk, FileKind, Item, Menu, Place, TextMenu, Tray, Window, WindowButtons};
pub use motion::Spring;
pub use pen::Pen;
pub use peniko::Color;
pub use runtime::{Drive, NodeInfo, Runtime};
pub use snapshot::Change;
pub use sound::{Heard, Sound, SoundDo, SoundNow, SoundTold};
pub use spell::{SpellAsk, spelled_words};
pub use text::find_fonts;
pub use theme::{Theme, contrast, over};
pub use video::{Video, VideoEvent, VideoSource};
pub use web::{Across, Allow, Cookie, Extension, Page, Profile, Serve, Through, Unreached, Web, WebAsk, WebAt, WebDo, WebEvent, WebView};
#[cfg(feature = "languages")]
pub use words::{Put, Say, Translations};

/// The accessibility role of an element.
pub use accesskit::Role;

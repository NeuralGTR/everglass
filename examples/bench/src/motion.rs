//! Things that move in a window, for a meter outside of the program. `docs/speed.md` says how it was used.
//!
//! `cargo run --release -p bench -- motion spring`, or `scroll`, `type` or `drawer`. The first and the last move by
//! themselves. The others wait for a wheel and for keys.

use super::{Msg as Row, line, paragraphs};
use everglass::prelude::*;

/// How long until something turns around, so soon that it is seen to move all the time.
const EACH: f64 = 0.35;

pub struct Moves {
    what: String,
    there: bool,
    words: String,
    told: std::cell::Cell<Option<bool>>,
}

#[derive(Clone)]
pub enum Msg {
    Turn,
    Typed(String),
    /// A row was pressed, which does nothing.
    Row,
}

impl Moves {
    pub fn new(what: &str) -> Self {
        Self { what: what.into(), there: false, words: paragraphs().join("\n"), told: Default::default() }
    }
}

impl App for Moves {
    type Msg = Msg;

    fn start(&mut self, cx: &mut Cx<Msg>) {
        if self.what == "type" {
            cx.focus("field");
        } else if self.what != "scroll" {
            cx.every("turn", EACH, Msg::Turn);
        }
    }

    fn update(&mut self, m: Msg, _: &mut Cx<Msg>) {
        match m {
            Msg::Turn => self.there = !self.there,
            Msg::Typed(s) => self.words = s,
            Msg::Row => {}
        }
    }

    fn view(&self, env: &Env) -> El<Msg> {
        // Whether the system's wish for less motion arrived.
        if self.told.replace(Some(env.reduced_motion)) != Some(env.reduced_motion) {
            println!("less motion: {}", env.reduced_motion);
        }
        let t = env.theme;
        let page = || col().grow().w_full().scroll().p(16.0);
        let cards = || {
            page().child(row().wrap().gap(12.0).align(Align::Start).children(paragraphs().into_iter().enumerate().map(|(i, p)| {
                let words = text(p).font_size(12.0).color(t.muted);
                let card = col().key(i.to_string()).w(300.0).fixed().p(12.0).gap(6.0).radius(8.0).fill(t.raised).border(1.0, t.border);
                card.child(text(format!("Card {i}")).font_size(14.0).bold()).child(words)
            })))
        };
        let all = stack().w_full().h_full().fill(t.background);
        match self.what.as_str() {
            "scroll" => all.child(list(50_000, 32.0, move |i| line(&t, i, 0).map(|_: Row| Msg::Row)).key("rows").grow()),
            "type" => {
                all.child(page().child(input(self.words.clone()).key("field").label("Text").multiline().on_input(Msg::Typed).w_full()))
            }
            "drawer" => {
                let at = if self.there { 640.0 } else { 1000.0 };
                let lines = paragraphs().into_iter().take(12).map(|p| text(p).font_size(13.0));
                let drawer = col().key("drawer").absolute(Some(0.0), None, Some(0.0), Some(at)).w(360.0).p(20.0).gap(10.0).fill(t.raised);
                let drawer = drawer.shadow(0.0, 32.0, Color::BLACK.with_alpha(0.3)).children(lines).motion(Spring::smooth());
                all.child(cards()).child(drawer)
            }
            _ => {
                let at = if self.there { 760.0 } else { 40.0 };
                let ball = row().key("ball").absolute(Some(280.0), None, None, Some(at)).size(200.0, 120.0).radius(16.0).fill(t.accent);
                all.child(cards()).child(ball.shadow(6.0, 24.0, Color::BLACK.with_alpha(0.3)).motion(Spring::bouncy()))
            }
        }
    }
}

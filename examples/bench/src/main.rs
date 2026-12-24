//! How long a frame takes, without a window: the app's change, its view, the layout and the list of what to draw.
//!
//! `cargo run --release -p bench`. `docs/speed.md` says what each scene is, so others can build the same.
//! `cargo run --release -p bench -- window` opens the cards in a window, to look at memory and start time.
//! `cargo run --release -p bench -- motion spring` moves something in a window, to look at how smooth it is.

mod motion;

use everglass::kurbo::{Point, Vec2};
use everglass::prelude::*;
use everglass::{Drive, Fonts, Input, PaintMode, Runtime, WheelUnit};
use std::{hint::black_box, time::Instant};

const SIZE: (f64, f64) = (1000.0, 700.0);

#[derive(Clone, Copy, PartialEq)]
enum Scene {
    Cards,
    Rows,
    Many,
    Kept,
    Typing,
    Wrapping,
}

const SCENES: [(Scene, &str); 6] = [
    (Scene::Cards, "48 cards, one changes"),
    (Scene::Rows, "50,000 rows, scrolled 40 points, all in sight change"),
    (Scene::Many, "1,000 rows that are all built, one changes"),
    (Scene::Kept, "the same rows, each made with `keep`"),
    (Scene::Typing, "a letter typed into 48 paragraphs"),
    (Scene::Wrapping, "48 paragraphs in another width"),
];

#[derive(Clone)]
enum Msg {
    Next,
    Typed(String),
}

struct Bench {
    scene: Scene,
    count: usize,
    text: String,
}

/// The same words in every framework that is measured.
fn paragraphs() -> Vec<String> {
    const LINES: [&str; 4] = [
        "The ferry leaves at seven and comes back when the harbor lights are on.",
        "Nobody had watered the tomatoes, yet they were the best of the whole summer.",
        "She wrote the address on the back of a receipt and put it in her coat.",
        "Turn left after the bakery, then follow the wall until you hear the river.",
    ];
    (0..48).map(|p| format!("{}. {} {} {}", p + 1, LINES[p % 4], LINES[(p + 1) % 4], LINES[(p + 2) % 4])).collect()
}

fn line(t: &Theme, i: usize, count: usize) -> El<Msg> {
    row()
        .h(32.0)
        .fixed()
        .px(12.0)
        .gap(8.0)
        .align(Align::Center)
        .child(text(format!("Row number {i}")).grow())
        .child(text(format!("changed {count}")).font_size(12.0).color(t.muted))
}

impl App for Bench {
    type Msg = Msg;

    fn update(&mut self, msg: Msg, _: &mut Cx<Msg>) {
        match msg {
            Msg::Next => self.count += 1,
            Msg::Typed(s) => self.text = s,
        }
    }

    fn view(&self, env: &Env) -> El<Msg> {
        let (t, count) = (env.theme, self.count);
        let page = col().grow().scroll().align(Align::Stretch);
        match self.scene {
            Scene::Cards => page.p(16.0).child(row().wrap().gap(12.0).align(Align::Start).children(
                paragraphs().into_iter().enumerate().map(|(i, p)| {
                    let badge = text(format!("{}", if i == 7 { count } else { i })).font_size(11.0).color(t.accent);
                    let badge = row().px(6.0).py(2.0).radius(4.0).fill(t.accent.with_alpha(0.1)).child(badge);
                    let head = row().align(Align::Center).child(text(format!("Card {i}")).font_size(14.0).bold().grow()).child(badge);
                    let words = text(p).font_size(12.0).color(t.muted);
                    let card = col().key(i.to_string()).w(300.0).fixed().align(Align::Stretch).p(12.0).gap(6.0).radius(8.0);
                    card.fill(t.raised).border(1.0, t.border).child(head).child(words)
                }),
            )),
            Scene::Rows => list(50_000, 32.0, move |i| line(&t, i, count)).key("rows").grow(),
            Scene::Many => page.key("rows").children((0..1000).map(|i| line(&t, i, if i == 3 { count } else { 0 }).key(i.to_string()))),
            Scene::Kept => (0..1000).fold(page.key("rows"), |page, i| {
                let count = if i == 3 { count } else { 0 };
                page.keep(i.to_string(), count, || line(&t, i, count))
            }),
            Scene::Typing => page.p(20.0).child(input(self.text.clone()).key("field").label("Text").multiline().on_input(Msg::Typed)),
            Scene::Wrapping => page.p(20.0).gap(12.0).max_w(700.0 + (count % 200) as f32).children(paragraphs().into_iter().map(text)),
        }
    }
}

fn app(scene: Scene) -> Bench {
    Bench { scene, count: 0, text: paragraphs().join("\n") }
}

/// One change and one frame, in milliseconds.
fn frame(rt: &mut Runtime<Bench>, scene: Scene, now: &mut f64) -> f64 {
    let start = Instant::now();
    *now += 1.0 / 60.0;
    match scene {
        Scene::Typing => rt.handle(Input::Text("a".into())),
        _ => rt.send(Msg::Next),
    }
    if scene == Scene::Rows {
        rt.handle(Input::Wheel { at: Point::new(SIZE.0 / 2.0, SIZE.1 / 2.0), by: Vec2::new(0.0, 40.0), unit: WheelUnit::Pixels });
    }
    rt.tick(*now);
    black_box(rt.paint(PaintMode::Screen));
    start.elapsed().as_secs_f64() * 1000.0
}

fn measure(scene: Scene) -> [f64; 4] {
    let env = Env { size: SIZE.into(), scale: 2.0, ..Env::default() };
    let start = Instant::now();
    let mut rt = Runtime::new(app(scene), env, Fonts::Bundled);
    black_box(rt.paint(PaintMode::Screen));
    let first = start.elapsed().as_secs_f64() * 1000.0;
    if scene == Scene::Typing {
        let field = rt.nodes().into_iter().find(|n| n.role == Role::MultilineTextInput).expect("the field");
        rt.focus(field.id);
    }
    let mut now = 0.0;
    for _ in 0..60 {
        frame(&mut rt, scene, &mut now);
    }
    let mut all: Vec<f64> = (0..300).map(|_| frame(&mut rt, scene, &mut now)).collect();
    all.sort_by(f64::total_cmp);
    [first, all[0], all[150], all[285]]
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().nth(1).as_deref() == Some("window") {
        return everglass::run("Bench", app(Scene::Cards));
    }
    if let Some(what) = std::env::args().skip_while(|a| a != "motion").nth(1) {
        return everglass::run("Bench", motion::Moves::new(&what));
    }
    // `bench again 2` measures the third scene over and over, for a profiler.
    if let Some(at) = std::env::args().skip_while(|a| a != "again").nth(1) {
        let (scene, name) = SCENES[at.parse::<usize>()?.min(SCENES.len() - 1)];
        loop {
            println!("{name}: {:.2?} ms", measure(scene));
        }
    }
    println!("| Scene | First frame | Fastest | Middle frame | Slowest of twenty |\n| --- | --- | --- | --- | --- |");
    for (scene, name) in SCENES {
        let [first, fast, middle, slow] = measure(scene);
        println!("| {name} | {first:.1} ms | {fast:.2} ms | {middle:.2} ms | {slow:.2} ms |");
    }
    Ok(())
}

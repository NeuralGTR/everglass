//! What is kept between frames must never show: a screen that was changed a hundred times looks like one made just now.

use everglass::{Drive, Fonts, Runtime, prelude::*};

#[derive(Clone)]
struct Part {
    key: usize,
    words: usize,
    width: Option<f32>,
    row: bool,
    popup: bool,
    parts: Vec<Part>,
}

#[derive(Clone)]
struct Tree(Vec<Part>);

#[derive(Clone)]
struct To(Vec<Part>);

fn show(p: &Part) -> El<To> {
    let words = "one of the words that make a line longer than it was ";
    let all: String = words.split_inclusive(' ').cycle().take(p.words).collect();
    let mut el = if p.row { row().wrap() } else { col() }.key(p.key.to_string()).p((p.key % 5) as f32).gap(3.0);
    if let Some(w) = p.width {
        el = el.w(w);
    }
    el = el.child(if p.words.is_multiple_of(3) { text(all).truncate() } else { text(all) });
    if p.popup {
        el = el.popup(Side::Below, || text("in front"));
    }
    el.children(p.parts.iter().map(show))
}

impl App for Tree {
    type Msg = To;
    fn update(&mut self, m: To, _: &mut Cx<To>) {
        self.0 = m.0;
    }
    fn view(&self, _: &Env) -> El<To> {
        // Two with one key, now and then: an app shouldn't, but it must not fall over.
        col().scroll().children(self.0.iter().map(show))
    }
}

/// The same numbers every time.
struct Dice(u64);

impl Dice {
    fn to(&mut self, below: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % below
    }
    fn part(&mut self, deep: usize) -> Part {
        let parts = if deep == 0 { 0 } else { self.to(4) };
        Part {
            key: self.to(12),
            words: self.to(40),
            width: (self.to(3) == 0).then_some(60.0 + self.to(300) as f32),
            row: self.to(2) == 0,
            popup: self.to(6) == 0,
            parts: (0..parts).map(|_| self.part(deep - 1)).collect(),
        }
    }
    fn change(&mut self, all: &mut Vec<Part>, deep: usize) {
        let at = self.to(all.len().max(1));
        match self.to(7) {
            _ if all.is_empty() => all.push(self.part(deep)),
            0 => all.insert(at, self.part(deep)),
            1 => drop(all.remove(at)),
            2 => all.rotate_left(at),
            3 => all[at].words = self.to(40),
            4 => all[at].width = Some(50.0 + self.to(300) as f32),
            5 => all[at].row ^= true,
            _ if deep > 0 => self.change(&mut all[at].parts, deep - 1),
            _ => all[at].key = self.to(12),
        }
    }
}

#[test]
fn a_changed_screen_is_laid_out_like_a_new_one() {
    let mut dice = Dice(7);
    let mut parts: Vec<Part> = (0..5).map(|_| dice.part(3)).collect();
    let new = |parts: &Vec<Part>| Runtime::new(Tree(parts.clone()), Env::default(), Fonts::Bundled);
    let places = |rt: &mut Runtime<Tree>| rt.nodes().into_iter().map(|n| (n.id, n.name, n.rect)).collect::<Vec<_>>();
    let mut old = new(&parts);
    let mut moved = 0;
    for n in 0..300 {
        dice.change(&mut parts, 3);
        let before = places(&mut old);
        old.send(To(parts.clone()));
        let after = places(&mut old);
        moved += usize::from(before != after);
        assert_eq!(after, places(&mut new(&parts)), "after change {n}");
    }
    assert!(moved > 200, "{moved} of the changes could be seen");
}

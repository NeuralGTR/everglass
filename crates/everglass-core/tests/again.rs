//! A screen that changes keeps what it can of the one before. It has to be the same as one made from nothing.

use everglass_core::{
    App, Cx, Drive, El, Enter, Env, Fonts, Input, Mods, PaintMode, Point, Runtime, Side, Spring, col, input, list, row, stack, text,
};

#[derive(Clone, Debug)]
struct Part {
    key: Option<u8>,
    kind: u8,
    inside: Vec<Part>,
}

struct Numbers(u64);

impl Numbers {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % below
    }

    fn part(&mut self, deep: usize) -> Part {
        let many = if deep == 0 { 0 } else { self.next(5) };
        let key = (self.next(3) > 0).then(|| self.next(9) as u8);
        Part { key, kind: self.next(14) as u8, inside: (0..many).map(|_| self.part(deep - 1)).collect() }
    }

    /// One change somewhere in it: a part goes, comes, moves, or becomes something else.
    fn change(&mut self, p: &mut Part) {
        if !p.inside.is_empty() && self.next(3) > 0 {
            let i = self.next(p.inside.len());
            return self.change(&mut p.inside[i]);
        }
        let many = p.inside.len();
        match self.next(6) {
            0 | 1 if many > 0 => drop(p.inside.remove(self.next(many))),
            2 if many > 1 => p.inside.swap(0, many - 1),
            3 => p.kind = self.next(14) as u8,
            4 => p.inside.clear(),
            _ => {
                let new = self.part(1);
                p.inside.insert(self.next(many + 1), new);
            }
        }
    }
}

struct Changing(Part);

fn show(p: &Part) -> El<Part> {
    let inside = || p.inside.iter().map(show).collect::<Vec<_>>();
    let el = match p.kind {
        0 => text(format!("word {:?}", p.key)),
        1 => input("a").label("Field").on_input(|_| Part { key: None, kind: 1, inside: Vec::new() }),
        2 => row().gap(4.0).scroll_x().children(inside()),
        3 => col().p(3.0).scroll().children(inside()),
        4 => row().gap(2.0).children(inside()).popup(Side::Below, || col().key("7").child(text("in front"))),
        5 => row().children(inside()).context_menu(|| col().child(text("menu"))),
        6 => stack().children(inside()),
        7 => row().children(inside()).tooltip("tip").on_press(Part { key: None, kind: 0, inside: Vec::new() }),
        8 => col().children(inside()).motion(Spring::snappy()).enter(Enter::fade()).exit(Enter::fade()),
        9 => row().children(inside()).carries("part").tooltip("carried").context_menu(|| col().child(text("menu"))),
        10 => row().children(inside().into_iter().enumerate().map(|(i, el)| el.key(format!("k{i}")))),
        11 => list(p.inside.len(), 20.0, {
            let p = p.clone();
            move |i| show(&p.inside[i])
        })
        .h(60.0),
        12 => row().absolute(Some(1.0), None, Some(2.0), None).children(inside()),
        _ => col().children(inside()),
    };
    match p.key {
        Some(k) => el.key(k.to_string()),
        None => el,
    }
}

impl App for Changing {
    type Msg = Part;
    fn update(&mut self, new: Part, _: &mut Cx<Part>) {
        self.0 = new;
    }
    fn view(&self, _: &Env) -> El<Part> {
        col().child(show(&self.0))
    }
}

fn seen(rt: &mut Runtime<Changing>) -> String {
    format!("{:?}", rt.paint(PaintMode::Screen))
}

/// Changes many screens step by step, and with `touch` uses them in between.
fn change_many(touch: bool) {
    for seed in 0..400 {
        let mut n = Numbers(seed);
        let mut now = n.part(3);
        // Something that fades away is only on the screen that changed.
        let env = Env { reduced_motion: !touch, ..Env::default() };
        let mut rt = Runtime::new(Changing(now.clone()), env.clone(), Fonts::Bundled);
        rt.paint(PaintMode::Screen);
        for step in 0..12 {
            n.change(&mut now);
            rt.send(now.clone());
            let old = seen(&mut rt);
            if !touch {
                let new = seen(&mut Runtime::new(Changing(now.clone()), env.clone(), Fonts::Bundled));
                assert!(old == new, "seed {seed}, step {step}: {now:?}\n{old}\n{new}");
                continue;
            }
            // Popups, tips and menus come and go too.
            let at = Point::new(n.next(200) as f64, n.next(80) as f64);
            match n.next(5) {
                2 => {
                    // Picked up, and let go somewhere else.
                    rt.handle(Input::Down { at, clicks: 1, mods: Mods::default() });
                    rt.handle(Input::Move(Point::new(at.x + 60.0, at.y + 9.0)));
                    n.change(&mut now);
                    rt.send(now.clone());
                    rt.handle(Input::Up(Point::new(at.x + 60.0, at.y + 9.0)));
                }
                0 => rt.handle(Input::Context(at)),
                1 => {
                    rt.handle(Input::Down { at, clicks: 1, mods: Mods::default() });
                    rt.handle(Input::Up(at));
                }
                _ => rt.handle(Input::Move(at)),
            }
            rt.tick(f64::from(step));
            seen(&mut rt);
        }
    }
}

#[test]
fn a_changed_screen_is_the_same_as_a_new_one() {
    change_many(false);
}

#[test]
fn a_screen_that_changes_while_it_is_used_goes_on() {
    change_many(true);
}

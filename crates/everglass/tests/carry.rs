//! Picking things up and letting them go, with the pointer, the keyboard, a screen reader and as a step.

use everglass::agent::{Recorder, Session};
use everglass::prelude::*;
use everglass::{Input, Mods, PaintMode, Point};

/// Rows to put in another order, and a bin that takes only some.
struct Rows {
    rows: Vec<String>,
    over: Option<String>,
    thrown: Vec<String>,
    pressed: usize,
}

#[derive(Clone)]
enum Msg {
    Next(String, String, bool),
    Over(Option<String>),
    Throw(String),
    Press,
}

impl App for Rows {
    type Msg = Msg;
    fn update(&mut self, m: Msg, _: &mut Cx<Msg>) {
        match m {
            Msg::Next(what, to, after) => {
                self.rows.retain(|r| *r != what);
                let at = self.rows.iter().position(|r| *r == to).unwrap();
                self.rows.insert(at + usize::from(after), what);
            }
            Msg::Over(o) => self.over = o,
            Msg::Throw(what) => {
                self.rows.retain(|r| *r != what);
                self.thrown.push(what);
            }
            Msg::Press => self.pressed += 1,
        }
    }
    fn view(&self, env: &Env) -> El<Msg> {
        let rows = self.rows.iter().map(|r| {
            let to = r.clone();
            row()
                .key(r.clone())
                .h(40.0)
                .fixed()
                .carries(r.clone())
                .on_press(Msg::Press)
                .takes(move |c: &Carried| Some(Msg::Next(c.what.clone(), to.clone(), c.part.y >= 0.5)))
                .child(text(r.clone()))
        });
        let bin = row()
            .key("bin")
            .label("Bin")
            .h(60.0)
            .fixed()
            .fill(env.theme.surface)
            .takes(|c: &Carried| (c.what != "Row 0").then(|| Msg::Throw(c.what.clone())))
            .on_carry(|c| Msg::Over(c.map(|c| c.what.clone())));
        let said = format!("{} pressed, {} thrown, {:?} over", self.pressed, self.thrown.len(), self.over);
        col()
            .w_full()
            .h_full()
            .align(Align::Stretch)
            .child(bin)
            .child(text(said).key("said").fixed())
            .child(col().key("rows").grow().scroll().align(Align::Stretch).children(rows))
    }
}

fn rows(n: usize) -> Session {
    everglass::test(Rows { rows: (0..n).map(|i| format!("Row {i}")).collect(), over: None, thrown: Vec::new(), pressed: 0 })
}

fn order(s: &mut Session) -> Vec<String> {
    s.nodes().into_iter().filter(|n| n.carries).filter_map(|n| n.key).collect()
}

fn said(s: &mut Session) -> String {
    s.find("#said").unwrap().name
}

#[test]
fn a_step_carries_a_row_to_another_place() {
    let mut s = rows(4);
    s.step("carry #Row 0 below #Row 2").unwrap();
    assert_eq!(order(&mut s), ["Row 1", "Row 2", "Row 0", "Row 3"]);
    s.step("carry button \"Row 3\" above button \"Row 1\"").unwrap();
    assert_eq!(order(&mut s), ["Row 3", "Row 1", "Row 2", "Row 0"]);
    s.step("carry #Row 1 to #bin").unwrap();
    assert_eq!(said(&mut s), "0 pressed, 1 thrown, None over", "carrying is no press");
    // What it doesn't take isn't let go on it, and nothing stays in the air.
    let e = s.step("carry #Row 0 to #bin").unwrap_err();
    assert!(e.contains("doesn't take"), "{e}");
    assert!(s.app().carrying().is_none());
    assert!(s.step("carry #bin to #Row 0").unwrap_err().contains("can't be carried"));
    s.click("#Row 0").unwrap();
    assert!(said(&mut s).starts_with("1 pressed"), "it can still be pressed");
}

#[test]
fn it_is_shown_where_it_is_held_and_escape_puts_it_back() {
    let mut s = rows(4);
    let quiet = s.app().paint(PaintMode::Screen);
    let (from, to) = (s.find("#Row 1").unwrap().rect.center(), s.find("#bin").unwrap().rect.center());
    s.app().handle(Input::Down { at: from, clicks: 1, mods: Mods::default() });
    s.app().handle(Input::Move(from + everglass::Vec2::new(2.0, 1.0)));
    assert!(s.app().carrying().is_none(), "a hand is never quite still");
    s.app().handle(Input::Move(to));
    assert!(s.app().paint(PaintMode::Screen) != quiet);
    assert_eq!(s.app().pointer(), Pointer::Grabbing);
    assert!(said(&mut s).ends_with("Some(\"Row 1\") over"));
    assert!(s.look().contains("carried"), "{}", s.look());
    s.app().handle(Input::Key { key: Key::Escape, mods: Mods::default() });
    s.app().handle(Input::Up(to));
    assert_eq!(said(&mut s), "0 pressed, 0 thrown, None over");
    assert_eq!(order(&mut s).len(), 4);
}

#[test]
fn the_keyboard_does_the_same() {
    let mut s = rows(4);
    s.key("tab").unwrap();
    s.key("space").unwrap();
    s.key("down").unwrap();
    s.key("down").unwrap();
    s.key("enter").unwrap();
    assert_eq!(order(&mut s), ["Row 1", "Row 2", "Row 0", "Row 3"]);
    assert!(s.find("#Row 0").unwrap().focused, "the keyboard stays with it");
    // Up again, and to the very first place.
    for k in ["space", "up", "up", "space"] {
        s.key(k).unwrap();
    }
    assert_eq!(order(&mut s), ["Row 0", "Row 1", "Row 2", "Row 3"]);
    // Tab goes round what takes it: not the bin, which doesn't take this one.
    s.key("space").unwrap();
    s.key("shift+tab").unwrap();
    s.key("escape").unwrap();
    assert_eq!(order(&mut s), ["Row 0", "Row 1", "Row 2", "Row 3"]);
    s.key("enter").unwrap();
    assert!(said(&mut s).starts_with("1 pressed"), "Enter still presses");
}

#[test]
fn a_long_list_scrolls_while_something_is_held_at_its_edge() {
    let mut s = rows(100);
    let (from, list) = (s.find("#Row 0").unwrap().rect.center(), s.find("#rows").unwrap().rect);
    s.app().handle(Input::Down { at: from, clicks: 1, mods: Mods::default() });
    s.app().handle(Input::Move(Point::new(from.x, list.y1 - 6.0)));
    s.wait(1.5);
    let scrolled = s.find("#rows").unwrap().scroll.unwrap().0;
    assert!(scrolled > 300.0, "{scrolled}");
    s.app().handle(Input::Up(Point::new(from.x, list.y1 - 6.0)));
    assert!(order(&mut s).iter().position(|r| r == "Row 0").unwrap() > 20);
    // A step finds the place by itself.
    s.step("carry #Row 99 above #Row 1").unwrap();
    assert_eq!(order(&mut s)[0], "Row 99");
}

#[test]
fn a_screen_reader_picks_up_and_lets_go() {
    struct Two(bool);
    impl App for Two {
        type Msg = ();
        fn update(&mut self, (): (), _: &mut Cx<()>) {
            self.0 = true;
        }
        fn view(&self, _: &Env) -> El<()> {
            let place = row().key("place").label(if self.0 { "Full" } else { "Empty" }).size(100.0, 100.0).takes(|_| Some(()));
            row().child(row().key("thing").size(50.0, 50.0).carries("it").child(text("Thing"))).child(place)
        }
    }
    let mut s = everglass::test(Two(false));
    for key in ["#thing", "#place"] {
        let target_node = everglass::accesskit::NodeId(s.find(key).unwrap().id);
        let action = everglass::accesskit::Action::Click;
        s.app().access(everglass::accesskit::ActionRequest {
            action,
            target_tree: everglass::accesskit::TreeId::ROOT,
            target_node,
            data: None,
        });
    }
    assert_eq!(s.find("#place").unwrap().name, "Full");
}

#[test]
fn a_secret_stays_covered_while_it_is_carried() {
    struct Card;
    impl App for Card {
        type Msg = ();
        fn update(&mut self, (): (), _: &mut Cx<()>) {}
        fn view(&self, _: &Env) -> El<()> {
            row().child(row().key("card").size(200.0, 50.0).carries("hunter2").secret().child(text("hunter2")))
        }
    }
    let mut s = everglass::test(Card);
    let at = s.find("#card").unwrap().rect.center();
    s.app().handle(Input::Down { at, clicks: 1, mods: Mods::default() });
    s.app().handle(Input::Move(at + everglass::Vec2::new(300.0, 300.0)));
    assert!(s.app().carrying().is_some());
    assert!(!s.look().contains("hunter2"), "{}", s.look());
    let words = |d: &everglass::Drawing| d.iter().filter(|o| matches!(o, everglass::Op::Words(_))).count();
    assert!(words(&s.app().paint(PaintMode::Screen)) >= 2);
    assert_eq!(words(&s.app().paint(PaintMode::Shared)), 0);
}

#[test]
fn carrying_in_a_window_is_written_down_as_one_step() {
    let file = std::env::temp_dir().join(format!("everglass-carry-{}", std::process::id()));
    let mut r = Recorder::new(std::fs::File::create(&file).unwrap());
    let mut s = rows(4);
    let at = |s: &mut Session, key: &str, y: f64| {
        let r = s.find(key).unwrap().rect;
        Point::new(r.x0 + 30.0, r.y0 + r.height() * y)
    };
    let (from, to) = (at(&mut s, "#Row 0", 0.5), at(&mut s, "#Row 2", 0.8));
    for input in [Input::Down { at: from, clicks: 1, mods: Mods::default() }, Input::Move(to), Input::Up(to)] {
        r.saw(s.app(), &input).unwrap();
        s.app().handle(input);
    }
    drop(r);
    let lines = std::fs::read_to_string(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    assert_eq!(lines, "carry #Row 0 below #Row 2\n");
    let mut again = rows(4);
    again.replay(&lines).unwrap();
    assert_eq!(order(&mut again), order(&mut s));
}

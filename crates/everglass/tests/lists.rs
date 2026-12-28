//! Lists that are steered by the app, the keyboard, an agent and a screen reader.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ops::Range;
use std::rc::Rc;

use everglass::agent::Session;
use everglass::prelude::*;

/// A list that loads more when its end is near.
struct Long {
    rows: usize,
    seen: Range<usize>,
    fitted: bool,
}

#[derive(Clone)]
enum Msg {
    Seen(Range<usize>),
    Go(usize),
}

impl App for Long {
    type Msg = Msg;
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Seen(r) => {
                if r.end + 10 > self.rows && self.rows < 5000 {
                    self.rows += 100;
                }
                self.seen = r;
            }
            Msg::Go(row) => cx.reveal_row("rows", row),
        }
    }
    fn view(&self, env: &Env) -> El<Msg> {
        let row = |i: usize| text(format!("Row {i} {}", "and more ".repeat(i % 40)));
        let rows = if self.fitted { feed(self.rows, 30.0, row).gap(3.0) } else { list(self.rows, 30.0, |i| text(format!("Row {i}"))) };
        let buttons = [0, 77, 99].map(|i| ui::button(&env.theme, format!("Go to {i}"), Msg::Go(i)));
        col()
            .w_full()
            .h_full()
            .align(Align::Stretch)
            .child(row_of(buttons))
            .child(text(format!("{:?} of {}", self.seen, self.rows)).key("seen").fixed())
            .child(rows.key("rows").grow().on_rows(Msg::Seen))
    }
}

fn row_of(els: [El<Msg>; 3]) -> El<Msg> {
    row().fixed().children(els)
}

fn long(fitted: bool) -> Session {
    everglass::test(Long { rows: 100, seen: 0..0, fitted })
}

fn seen(s: &mut Session) -> (usize, usize, usize) {
    let words = s.find("#seen").unwrap().name;
    let n: Vec<usize> = words.split(|c: char| !c.is_ascii_digit()).filter_map(|w| w.parse().ok()).collect();
    (n[0], n[1], n[2])
}

#[test]
fn the_app_goes_to_a_row_it_never_showed() {
    for fitted in [false, true] {
        let mut s = long(fitted);
        assert_eq!(seen(&mut s).0, 0);
        s.click("button \"Go to 77\"").unwrap();
        let (from, to, _) = seen(&mut s);
        assert!(from <= 77 && 77 < to && to - from < 40, "{fitted} {from} {to}");
        let (row, list) = (s.find("\"Row 77 \"").or_else(|_| s.find("\"Row 77\"")).unwrap(), s.find("#rows").unwrap());
        assert!(row.rect.y0 >= list.rect.y0 - 0.5 && row.rect.y1 <= list.rect.y1 + 0.5, "{fitted}: {row} in {list}");
        s.click("button \"Go to 0\"").unwrap();
        assert_eq!(seen(&mut s).0, 0, "{fitted}");
    }
}

#[test]
fn more_is_loaded_near_the_end() {
    let mut s = long(false);
    assert_eq!(seen(&mut s).2, 100);
    s.click("button \"Go to 99\"").unwrap();
    assert_eq!(seen(&mut s).2, 200);
    // An agent goes to a row by its number, and is told which ones it sees.
    s.step("row #rows 150").unwrap();
    assert!(s.find("\"Row 149\"").unwrap().visible.height() > 10.0);
    let look = s.look();
    assert!(look.contains("[rows ") && look.contains(" of 200, scrolled"), "{look}");
    assert!(s.step("row #rows 9000").unwrap_err().contains("no row 9000"));
    assert!(s.step("row #seen 1").is_err());
}

/// A chat in which some messages hold a web page.
struct Chat {
    rows: usize,
    kept: Vec<usize>,
    fitted: bool,
    /// How tall the page in row 3 is.
    tall: f32,
    seen: Range<usize>,
    built: Rc<RefCell<BTreeSet<usize>>>,
}

#[derive(Clone)]
enum ChatMsg {
    Seen(Range<usize>),
    Taller,
    More,
    Fewer,
    Go(usize),
}

impl App for Chat {
    type Msg = ChatMsg;
    fn update(&mut self, m: ChatMsg, cx: &mut Cx<ChatMsg>) {
        match m {
            ChatMsg::Seen(r) => self.seen = r,
            ChatMsg::Taller => self.tall += 70.0,
            ChatMsg::More => self.rows += 5,
            ChatMsg::Fewer => self.rows = 2,
            ChatMsg::Go(row) => cx.reveal_row("rows", row),
        }
    }
    fn view(&self, env: &Env) -> El<ChatMsg> {
        self.built.borrow_mut().clear();
        let (built, tall) = (self.built.clone(), self.tall);
        let row = move |i: usize| {
            built.borrow_mut().insert(i);
            if i == 3 || i == 170 {
                web(Web::html("<p>Hello")).key(format!("page-{i}")).label("An app").w_full().h(tall)
            } else {
                text(format!("Message {i}. {}", "It goes on. ".repeat(i % 30)))
            }
        };
        let rows = if self.fitted { feed(self.rows, 30.0, row).gap(3.0).stick_to_end() } else { list(self.rows, 30.0, row) };
        let t = &env.theme;
        col()
            .w_full()
            .h_full()
            .align(Align::Stretch)
            .child(ui::button(t, "Taller", ChatMsg::Taller))
            .child(ui::button(t, "More", ChatMsg::More))
            .child(ui::button(t, "Fewer", ChatMsg::Fewer))
            .child(ui::button(t, "Start", ChatMsg::Go(0)))
            .child(ui::button(t, "Middle", ChatMsg::Go(90)))
            .child(text(format!("{:?} of {}", self.seen, self.rows)).key("seen").fixed())
            .child(rows.key("rows").grow().on_rows(ChatMsg::Seen).keep_rows(self.kept.iter().copied()))
    }
}

fn chat(fitted: bool, kept: &[usize]) -> (Session, Rc<RefCell<BTreeSet<usize>>>) {
    let built = Rc::<RefCell<BTreeSet<usize>>>::default();
    let app = Chat { rows: 200, kept: kept.to_vec(), fitted, tall: 120.0, seen: 0..0, built: built.clone() };
    (everglass::test(app), built)
}

#[test]
fn a_page_in_a_kept_row_goes_on_out_of_sight() {
    for fitted in [false, true] {
        // The second name of a row counts once, and one that isn't there not at all.
        let (mut s, built) = chat(fitted, &[170, 3, 3, 9000]);
        s.click("button \"Start\"").unwrap();
        let page = s.find("#page-3").unwrap();
        assert!(page.visible.height() > 10.0, "{fitted}");
        s.click("button \"Middle\"").unwrap();
        let (from, to, _) = seen(&mut s);
        assert!(3 < from && from <= 90 && 90 < to && to < 170, "only what can be seen is told: {fitted} {from} {to}");
        let away = s.find("#page-3").unwrap();
        assert_eq!(away.id, page.id);
        // An agent is told of it as of any that is out of sight.
        assert!(away.to_string().contains("out of sight"), "{away}");
        assert!(away.visible.height() < 0.5 && away.rect.y1 < 0.0, "{fitted} {away}");
        assert!(s.find("#page-170").unwrap().rect.y0 > 600.0, "{fitted}");
        let rows = built.borrow().clone();
        assert!(rows.contains(&3) && rows.contains(&170) && rows.len() < 60, "{fitted} {rows:?}");
        assert!((4..50).chain(130..170).all(|r| !rows.contains(&r)), "{fitted} {rows:?}");
        s.click("button \"Start\"").unwrap();
        let back = s.find("#page-3").unwrap();
        assert_eq!((back.id, back.rect), (page.id, page.rect), "{fitted}");
        // Without it the page ends.
        let (mut s, _) = chat(fitted, &[]);
        s.click("button \"Middle\"").unwrap();
        assert!(s.find("#page-3").is_err(), "{fitted}");
    }
}

#[test]
fn kept_rows_move_nothing_that_is_in_sight() {
    let place =
        |s: &mut Session, r: usize| s.find(&format!("\"Message {r}. {}\"", "It goes on. ".repeat(r % 30).trim_end())).map(|f| f.rect);
    for fitted in [false, true] {
        let ((mut with, _), (mut without, _)) = (chat(fitted, &[3, 170]), chat(fitted, &[]));
        for s in [&mut with, &mut without] {
            s.click("button \"Start\"").unwrap();
            s.click("button \"Middle\"").unwrap();
        }
        assert_eq!(seen(&mut with), seen(&mut without), "{fitted}");
        let (from, to, _) = seen(&mut with);
        for r in from..to {
            let (a, b) = (place(&mut with, r), place(&mut without, r));
            assert!(a.is_ok() && a == b, "{fitted} {r}: {a:?} {b:?}");
        }
    }
    // One that grows out of sight pushes nothing away.
    let (mut s, _) = chat(true, &[3, 170]);
    s.click("button \"Start\"").unwrap();
    s.click("button \"Middle\"").unwrap();
    let was = (seen(&mut s), place(&mut s, 90).unwrap(), s.find("#page-3").unwrap().rect.height());
    s.click("button \"Taller\"").unwrap();
    assert_eq!(s.find("#page-3").unwrap().rect.height(), was.2 + 70.0);
    assert_eq!((seen(&mut s), place(&mut s, 90).unwrap()), (was.0, was.1));
}

#[test]
fn a_chat_with_kept_rows_stays_at_its_end_and_can_get_shorter() {
    let (mut s, _) = chat(true, &[3, 170]);
    assert_eq!(seen(&mut s).1, 200);
    s.click("button \"More\"").unwrap();
    s.click("button \"Taller\"").unwrap();
    assert_eq!((seen(&mut s).1, seen(&mut s).2), (205, 205));
    assert!(s.find("#page-3").is_ok() && s.find("#page-170").is_ok());
    s.click("button \"Fewer\"").unwrap();
    assert_eq!(seen(&mut s), (0, 2, 2));
    assert!(s.find("#page-3").is_err() && s.find("#page-170").is_err());
}

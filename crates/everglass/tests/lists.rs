//! Lists that are steered by the app, the keyboard, an agent and a screen reader.

use std::ops::Range;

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

//! What a text and a link in it look like under the pointer, figures that stand in columns, code at the start of a line, and a drawer over a
//! dimmed page.

use everglass::agent::Session;
use everglass::prelude::*;
use everglass::{FontUse, Input, Point, Rect, Rule};

struct Shows(fn(&Env) -> El<()>);

impl App for Shows {
    type Msg = ();
    fn update(&mut self, (): (), _: &mut Cx<()>) {}
    /// Its figures are of different widths, unless they are asked to be the same. All letters are boxes.
    fn fonts(&self) -> Vec<(FontUse, Vec<u8>)> {
        vec![(FontUse::Text("Figures"), include_bytes!("figures.ttf").to_vec())]
    }
    fn view(&self, env: &Env) -> El<()> {
        (self.0)(env)
    }
}

const RED: Color = Color::from_rgb8(220, 0, 0);
const BLUE: Color = Color::from_rgb8(0, 0, 220);
const GREEN: Color = Color::from_rgb8(0, 120, 0);

/// Which of these colours are in a box.
fn colours(s: &mut Session, r: Rect) -> Vec<&'static str> {
    let p = s.picture();
    let mut out = Vec::new();
    for y in r.y0 as usize..r.y1 as usize {
        for x in r.x0 as usize..r.x1 as usize {
            let at = &p.rgba[(y * p.width as usize + x) * 4..][..3];
            let name = match at {
                [220, 0, 0] => "red",
                [0, 0, 220] => "blue",
                [0, 120, 0] => "green",
                _ => continue,
            };
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out.sort_unstable();
    out
}

fn seen(s: &mut Session, keys: &[&str]) -> Vec<Vec<&'static str>> {
    keys.iter().map(|k| s.find(k).unwrap().rect).collect::<Vec<_>>().into_iter().map(|r| colours(s, r)).collect()
}

#[test]
fn words_and_icons_change_their_colour_under_the_pointer() {
    let mut s = everglass::test(Shows(|_| {
        let dot = Icon::filled("M2 2H22V22H2Z", 24.0).unwrap();
        let words = || rich(vec![Span::new("some words "), Span::new("own").color(GREEN)]);
        let button = row().key("button").p(10.0).gap(8.0).color(RED).hover_color(BLUE).on_press(());
        let button = button.child(icon(&dot, 24.0).key("icon")).child(words().key("words"));
        let button = button.child(text("fixed").key("fixed").color(RED)).child(text("a long name").w(40.0).truncate().key("cut"));
        let line =
            row().key("line").group().p(10.0).gap(8.0).child(row().child(text("near").key("near").color(RED).group_hover_color(BLUE)));
        let off = row().key("off").p(10.0).color(RED).hover_color(BLUE).on_press(()).disabled(true).child(text("off"));
        let field = input("typed").key("field").label("Field").w(200.0).color(RED).hover_color(BLUE).on_input(|_| ());
        col().align(Align::Start).p(20.0).gap(20.0).child(button).child(line.child(text("aside").key("aside"))).child(off).child(field)
    }));
    let parts = ["#icon", "#words", "#fixed", "#cut", "#near", "#field"];
    let plain = [vec!["red"], vec!["green", "red"], vec!["red"], vec!["red"], vec!["red"], vec!["red"]];
    assert_eq!(seen(&mut s, &parts), plain);
    let before: Vec<Rect> = parts.iter().map(|k| s.find(k).unwrap().rect).collect();

    s.step("hover #icon").unwrap();
    let lit = seen(&mut s, &parts);
    assert_eq!(lit[..4], [vec!["blue"], vec!["blue", "green"], vec!["red"], vec!["blue"]], "what has a colour of its own keeps it");
    assert_eq!(lit[4..], plain[4..]);
    assert_eq!(parts.iter().map(|k| s.find(k).unwrap().rect).collect::<Vec<_>>(), before, "nothing moves");

    s.step("hover #aside").unwrap();
    assert_eq!(seen(&mut s, &parts)[4], ["blue"], "anywhere over its line");
    assert_eq!(seen(&mut s, &parts)[..4], plain[..4]);
    s.step("hover #field").unwrap();
    assert_eq!(seen(&mut s, &parts)[5], ["blue"]);
    s.step("hover #off").unwrap();
    assert!(!seen(&mut s, &["#off"])[0].contains(&"blue"), "it does nothing");
}

#[test]
fn a_menu_does_not_take_the_colour_of_its_button() {
    let mut s = everglass::test(Shows(|_| {
        let menu = || col().key("menu").p(20.0).fill(Color::WHITE).child(text("inside"));
        col().align(Align::Start).p(20.0).child(text("open").key("open").color(RED).hover_color(BLUE).popup(Side::Below, menu))
    }));
    s.click("#open").unwrap();
    assert_eq!(seen(&mut s, &["#open", "#menu"]), [vec!["blue"], vec!["red"]]);
}

#[test]
fn the_audit_reads_a_text_as_it_is_under_the_pointer() {
    let found = |view: fn(&Env) -> El<()>| -> Vec<String> {
        let findings = everglass::test(Shows(view)).audit();
        findings.into_iter().filter(|f| f.rule == Rule::Contrast).map(|f| f.detail).collect()
    };
    let bad = found(|_| {
        let pale = Color::from_rgb8(200, 200, 200);
        row().p(20.0).fill(Color::WHITE).color(Color::BLACK).hover_color(pale).on_press(()).child(text("words"))
    });
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert!(bad[0].contains("under the pointer"), "{bad:?}");
    // White would be unreadable on the white it has without the pointer.
    let good = found(|_| {
        let b = row().p(20.0).fill(Color::WHITE).color(Color::BLACK).hover_color(Color::WHITE).hover_fill(Color::BLACK);
        b.on_press(()).child(text("words"))
    });
    assert!(good.is_empty(), "{good:?}");
}

#[test]
fn figures_can_be_as_wide_as_each_other() {
    let mut s = everglass::test(Shows(|_| {
        let numbers = ["1111", "2222", "9090"];
        let cell = |n: &str, even: bool| text(n).key(format!("{n} {even}")).font_size(20.0).when(even, El::even_figures);
        let all = numbers.iter().flat_map(|n| [cell(n, false), cell(n, true)]);
        col()
            .align(Align::Start)
            .children(all)
            .child(rich(vec![Span::new("1111").bold(), Span::new("2222")]).key("rich").font_size(20.0).even_figures())
    }));
    let mut wide = |k: &str| s.find(k).unwrap().rect.width().round();
    let [own, even] = [false, true].map(|e| ["1111", "2222", "9090"].map(|n| format!("#{n} {e}")).map(|k| wide(&k)));
    assert!(own[0] < own[1] && own[1] < own[2], "the font has a width for each: {own:?}");
    assert!(even[0] == even[1] && even[1] == even[2], "{even:?}");
    assert!((wide("#rich") - 2.0 * even[0]).abs() <= 2.0, "in every part of a text");
}

#[test]
fn code_at_the_start_of_a_line_begins_where_the_others_do() {
    let mut s = everglass::test(Shows(|_| {
        let code = |t: &str| Span::new(t).chip_like(Chip { pad: (5.0, 1.0), ..Chip::new(RED) }).color(RED);
        let words = |first: Span, key: &str| rich(vec![first, Span::new(" and more")]).key(key).color(BLUE);
        let page = col().p(20.0).gap(20.0).align(Align::Start);
        let page = page.child(words(code("code"), "code")).child(words(Span::new("plain").color(RED), "plain"));
        // Here the first line has room for the first word only.
        page.child(rich(vec![Span::new("word "), code("code")]).key("next").w(60.0).color(BLUE))
    }));
    let left = |s: &mut Session, key: &str| {
        let r = s.find(key).unwrap().rect;
        let p = s.picture();
        let red = |x: usize| (r.y0 as usize..r.y1 as usize).any(|y| p.rgba[(y * p.width as usize + x) * 4..][..3] == [220, 0, 0]);
        ((r.x0 as usize - 10)..r.x1 as usize).find(|x| red(*x)).unwrap() as f64 - r.x0
    };
    assert_eq!(left(&mut s, "#code"), 0.0, "its box begins at the edge, with its room inside");
    assert!(left(&mut s, "#plain") < 2.0);
    assert_eq!(left(&mut s, "#next"), 0.0, "also in a line further down");
    // The room is on both sides: 4 letters and 5 pixels twice.
    let r = s.find("#code").unwrap().rect;
    let p = s.picture();
    let row = r.center().y as usize * p.width as usize;
    let red = (r.x0 as usize..r.x1 as usize).filter(|x| p.rgba[(row + x) * 4..][..3] == [220, 0, 0]).count();
    assert_eq!(red, 4 * 7 + 10);
}

#[test]
fn a_drawer_lets_the_dimmed_page_through_without_its_words() {
    let page = |clear: bool, blurs: bool| {
        let mut s = everglass::test(Shows(match (clear, blurs) {
            (false, _) => |env| drawer(env, None, Color::WHITE),
            (true, false) => |env| drawer(env, None, Color::WHITE.with_alpha(0.6)),
            (true, true) => |env| drawer(env, Some(24.0), Color::WHITE.with_alpha(0.6)),
        }));
        s.set("size 400x600").unwrap();
        let r = s.find("#drawer").unwrap().rect;
        let p = s.picture();
        let line = |y: usize| p.rgba[(y * p.width as usize + r.x0 as usize + 100) * 4];
        let all: Vec<u8> = (100..500).map(line).collect();
        (*all.iter().min().unwrap(), *all.iter().max().unwrap())
    };
    assert_eq!(page(false, false), (255, 255), "solid");
    let (dark, light) = page(true, false);
    assert!(light - dark > 60, "the stripes are seen through it: {dark} to {light}");
    let (dark, light) = page(true, true);
    assert!(light - dark < 12 && light < 235, "they are gone, and the dimming is not: {dark} to {light}");
}

/// A page of stripes, dimmed, with a drawer over it.
fn drawer(_: &Env, blur: Option<f64>, fill: Color) -> El<()> {
    let stripes = (0..60).map(|i| row().h(10.0).fixed().fill(if i % 2 == 0 { Color::BLACK } else { Color::WHITE }));
    let dim = row().w_full().h_full().fill(Color::BLACK.with_alpha(0.3));
    let side = col().key("drawer").w(260.0).h_full().fill(fill);
    let side = if let Some(b) = blur { side.glass(b) } else { side };
    stack().w_full().h_full().child(col().w_full().children(stripes)).child(dim).child(side)
}

struct Through(bool);

impl App for Through {
    type Msg = ();
    fn update(&mut self, (): (), _: &mut Cx<()>) {
        self.0 = !self.0;
    }
    fn shows_desktop(&self) -> bool {
        true
    }
    fn view(&self, env: &Env) -> El<()> {
        let t = &env.theme;
        let solid = Color::from_rgb8(230, 230, 230);
        let side = col().key("side").w(200.0).h_full().fill(solid).desktop_fill(solid.with_alpha(0.5));
        let side = side.child(ui::button(t, "Ask", ()).key("ask"));
        let page = col().grow().h_full().key("page").fill(RED);
        let dialog = self.0.then(|| ui::dialog(t, "Sure?", (), text("Yes?")).glass(12.0));
        stack().w_full().h_full().fill(t.background).child(row().w_full().h_full().child(side).child(page)).maybe(dialog)
    }
}

#[test]
fn the_desktop_shows_through_a_sidebar_and_nowhere_else() {
    let mut s = everglass::test(Through(false));
    let at = |s: &mut Session, key: &str| {
        let (r, p) = (s.find(key).unwrap().rect, s.picture());
        let i = ((r.y1 as usize - 20) * p.width as usize + r.x0 as usize + 20) * 4;
        <[u8; 4]>::try_from(&p.rgba[i..i + 4]).unwrap()
    };
    assert_eq!((at(&mut s, "#side"), at(&mut s, "#page")), ([230, 230, 230, 255], [220, 0, 0, 255]), "solid where it isn't seen");
    s.set("desktop").unwrap();
    let side = at(&mut s, "#side");
    assert!(side[3].abs_diff(128) < 2 && side[0].abs_diff(230) < 3, "half of it, and nothing of the window's own behind it: {side:?}");
    assert_eq!(at(&mut s, "#page"), [220, 0, 0, 255]);
    assert!(s.audit().is_empty(), "{:?}", s.audit());
    // Glass over it blurs what the app drew there, so the window is solid as long.
    s.click("#ask").unwrap();
    assert_eq!(at(&mut s, "#side")[3], 255);
    s.key("escape").unwrap();
    assert!(at(&mut s, "#side")[3] < 130);
}

/// For each line of a text of so many lines, whether something green and something blue is in it.
fn green_and_blue(s: &mut Session, key: &str, lines: usize) -> Vec<(bool, bool)> {
    let r = s.find(key).unwrap().rect;
    let p = s.picture();
    let tall = r.height() / lines as f64;
    let mut out = vec![(false, false); lines];
    for y in r.y0 as usize..r.y1 as usize {
        for x in r.x0 as usize..r.x1 as usize {
            let [red, green, blue] = [0, 1, 2].map(|k| i32::from(p.rgba[(y * p.width as usize + x) * 4 + k]));
            let line = &mut out[(((y as f64 - r.y0) / tall) as usize).min(lines - 1)];
            line.0 |= green > red.max(blue) + 25;
            line.1 |= blue > red.max(green) + 25;
        }
    }
    out
}

#[test]
fn the_line_under_a_link_changes_under_the_pointer() {
    const REST: (bool, bool) = (true, false);
    const LIT: (bool, bool) = (false, true);
    let mut s = everglass::test(Shows(|_| {
        let link = |s: Span| s.link("https://example.com").color(RED).underline_color(GREEN).hover_underline_color(BLUE);
        // The first is on three lines and in three parts. The other leads to the same place.
        let first = [Span::new("one\n").bold(), Span::new("two\n").mono().chip(Color::WHITE, Color::WHITE), Span::new("three")].map(link);
        let words = first.into_iter().chain([Span::new("\nplain\n"), link(Span::new("other"))]).collect();
        let words = rich(words).key("words").font_size(20.0).color(RED);
        let off = rich(vec![link(Span::new("off"))]).key("off").font_size(20.0).disabled(true);
        let long = col().key("long").h(60.0).w(200.0).scroll().child(rich(vec![link(Span::new("away"))]).key("away").font_size(20.0));
        col().align(Align::Start).p(20.0).gap(20.0).child(words).child(off).child(long.child(col().h(400.0).shrink(0.0)))
    }));
    let r = s.find("#words").unwrap().rect;
    let on = |line: f64| Point::new(r.x0 + 6.0, r.y0 + r.height() / 5.0 * (line + 0.5));
    let plain = vec![REST, REST, REST, (false, false), REST];
    assert_eq!(green_and_blue(&mut s, "#words", 5), plain);
    for line in [0.0, 1.0, 2.0] {
        s.app().handle(Input::Move(on(line)));
        assert_eq!(green_and_blue(&mut s, "#words", 5), [LIT, LIT, LIT, (false, false), REST], "all of it from line {line}");
        assert_eq!(s.find("#words").unwrap().rect, r, "nothing moves");
    }
    s.app().handle(Input::Move(on(4.0)));
    assert_eq!(green_and_blue(&mut s, "#words", 5), [REST, REST, REST, (false, false), LIT], "only the other");
    s.app().handle(Input::Move(on(3.0)));
    assert_eq!(green_and_blue(&mut s, "#words", 5), plain, "beside the links");
    s.app().handle(Input::Move(on(0.0)));
    assert_ne!(green_and_blue(&mut s, "#words", 5), plain);
    s.app().handle(Input::Leave);
    assert_eq!(green_and_blue(&mut s, "#words", 5), plain, "the pointer left the window");
    s.step("key Tab").unwrap();
    assert_eq!(green_and_blue(&mut s, "#words", 5).iter().filter(|l| l.0).count(), 4, "the keyboard doesn't change it");

    s.step("hover #off").unwrap();
    assert_eq!(green_and_blue(&mut s, "#off", 1), [REST]);

    let away = s.find("#away").unwrap().rect;
    s.app().handle(Input::Move(Point::new(away.x0 + 6.0, away.center().y)));
    assert_eq!(green_and_blue(&mut s, "#away", 1), [LIT]);
    // Far enough that the pointer is no longer on it, and it is still in sight.
    s.step("scroll #long 16").unwrap();
    let now = s.find("#away").unwrap().rect;
    assert!(now.y0 < away.y0, "it scrolled");
    let p = s.picture();
    let blue = |y: usize| {
        (away.x0 as usize..away.x1 as usize)
            .any(|x| p.rgba[(y * p.width as usize + x) * 4 + 2] > 160 && p.rgba[(y * p.width as usize + x) * 4] < 60)
    };
    assert!(!(away.y0 as usize..away.y1 as usize).any(blue), "it scrolled away under the pointer");
}

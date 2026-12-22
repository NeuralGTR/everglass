//! The menu text has by itself, what a screen reader is told of a field, headings, baselines and corners.

use everglass::agent::Session;
use everglass::prelude::*;
use everglass::{Input, Mods, Point, Rect};

struct Page {
    text: String,
    zoom: f64,
    pasted: usize,
    picture: Image,
}

#[derive(Clone)]
enum Msg {
    Text(String),
    Zoom(f64),
    Picture,
    Pasted,
}

impl App for Page {
    type Msg = Msg;
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Text(t) => self.text = t,
            Msg::Zoom(by) => self.zoom *= by,
            Msg::Picture => cx.copy_image(&self.picture),
            Msg::Pasted => self.pasted += 1,
        }
    }
    fn view(&self, env: &Env) -> El<Msg> {
        let field = input(self.text.clone()).key("field").label("Field").size(300.0, 30.0).on_input(Msg::Text);
        let secret = input("hunter two").key("secret").label("Secret").size(300.0, 30.0).secret().on_input(Msg::Text);
        let sizes = row().key("row").baseline().gap(8.0);
        let sizes = sizes.child(text("Large").font_size(40.0).key("large")).child(text("small").font_size(12.0).key("small"));
        let corner =
            row().key("corner").size(60.0, 40.0).corners(20.0, 0.0, 0.0, 0.0).fill(Color::BLACK).edge(Side::Below, 4.0, Color::WHITE);
        col()
            .align(Align::Start)
            .p(20.0)
            .gap(12.0)
            .child(text("Words to read").heading(1).key("title"))
            .child(field)
            .child(secret)
            .child(sizes)
            .child(corner)
            .child(row().key("map").size(200.0, 60.0).fill(env.theme.surface).label("A map").on_zoom(|z| Msg::Zoom(z.by)))
            .child(text(format!("{:.2} times", self.zoom)).key("zoom"))
            .child(ui::button(&env.theme, "Copy the picture", Msg::Picture))
            .child(ui::button(&env.theme, "Paste here", Msg::Zoom(1.0)).key("paste").on_paste(|_| Msg::Pasted))
            .child(text(self.pasted.to_string()).key("pasted"))
    }
}

fn page() -> Session {
    let picture = Image::from_rgba(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
    everglass::test(Page { text: "one two three".into(), zoom: 1.0, pasted: 0, picture })
}

#[test]
fn a_field_has_a_menu_for_its_text() {
    let mut s = page();
    // The middle of the field is past its words, so the last word is taken.
    s.step("right-click #field").unwrap();
    s.click("menu-item \"Cut\"").unwrap();
    assert_eq!(s.copied(), "three");
    assert_eq!(s.find("#field").unwrap().value.as_deref(), Some("one two "));
    assert!(s.find("#field").unwrap().focused, "the keyboard is back");
    s.step("right-click #field").unwrap();
    s.click("menu-item \"Select all\"").unwrap();
    s.step("right-click #field").unwrap();
    s.click("menu-item \"Paste\"").unwrap();
    assert_eq!(s.find("#field").unwrap().value.as_deref(), Some("three"));
    // Nothing leads out of a secret.
    s.step("right-click #secret").unwrap();
    assert!(s.find("menu-item \"Paste\"").is_ok() && s.find("menu-item \"Copy\"").is_err());
    assert!(s.audit().is_empty(), "{:#?}", s.audit());
}

#[test]
fn a_word_in_a_text_is_copied_from_its_menu() {
    let mut s = page();
    s.step("right-click #title").unwrap();
    s.click("menu-item \"Copy\"").unwrap();
    assert_eq!(s.copied(), "to");
}

#[test]
fn two_presses_and_a_drag_select_whole_words() {
    let mut s = page();
    let r = s.find("#title").unwrap().rect;
    let (from, to) = (r.center(), Point::new(r.x1 - 2.0, r.center().y));
    s.app().handle(Input::Down { at: from, clicks: 2, mods: Mods::default() });
    s.app().handle(Input::Move(from + everglass::Vec2::new(1.0, 0.0)));
    s.key("primary+c").unwrap();
    assert_eq!(s.copied(), "to", "a small move takes nothing from the word");
    s.app().handle(Input::Move(to));
    s.app().handle(Input::Up(to));
    s.key("primary+c").unwrap();
    assert_eq!(s.copied(), "to read");
}

#[test]
fn a_picture_is_copied_and_pasted() {
    let mut s = page();
    s.click("\"Copy the picture\"").unwrap();
    assert_eq!(s.copied_picture().unwrap().plain_pixels(), [255, 0, 0, 255, 0, 0, 255, 255]);
    s.key("tab").unwrap();
    s.key("primary+v").unwrap();
    assert_eq!(s.find("#pasted").unwrap().name, "1");
}

#[test]
fn zooming_reaches_what_takes_it() {
    let mut s = page();
    s.step("zoom #map 1.5").unwrap();
    s.step("zoom #map 2").unwrap();
    assert_eq!(s.find("#zoom").unwrap().name, "3.00 times");
    assert!(s.step("zoom #title 2").is_err());
}

#[test]
fn a_screen_reader_knows_each_letter_of_a_field() {
    use everglass::accesskit::{Action, ActionData, ActionRequest, NodeId, Role, TextPosition, TextSelection, TreeId};
    let mut s = page();
    s.click("#field").unwrap();
    s.key("home").unwrap();
    s.key("shift+right").unwrap();
    let id = NodeId(s.find("#field").unwrap().id);
    let tree = s.app().access_tree();
    let of = |id: NodeId| tree.nodes.iter().find(|n| n.0 == id).map(|n| &n.1).unwrap();
    let run_id = of(id).children()[0];
    let run = of(run_id);
    assert_eq!((run.role(), run.value()), (Role::TextRun, Some("one two three")));
    assert_eq!((run.character_lengths().len(), run.word_starts()), (13, &[0, 4, 8][..]));
    let at = run.character_positions().unwrap();
    assert!(at.windows(2).all(|w| w[0] < w[1]), "{at:?}");
    let sel = of(id).text_selection().unwrap();
    assert_eq!((sel.anchor.character_index, sel.focus.character_index), (0, 1));
    // It moves the selection too.
    let place = |character_index| TextPosition { node: run_id, character_index };
    let data = Some(ActionData::SetTextSelection(TextSelection { anchor: place(4), focus: place(7) }));
    s.app().access(ActionRequest { action: Action::SetTextSelection, target_tree: TreeId::ROOT, target_node: id, data });
    s.key("primary+c").unwrap();
    assert_eq!(s.copied(), "two");
    // Of a secret not even that it has words.
    let secret = NodeId(s.find("#secret").unwrap().id);
    assert!(of(secret).children().is_empty());
    let title = NodeId(s.find("#title").unwrap().id);
    assert_eq!((of(title).role(), of(title).level()), (Role::Heading, Some(1)));
}

#[test]
fn words_of_different_sizes_stand_on_one_line() {
    let mut s = page();
    let picture = s.picture();
    // The lowest ink in a box: neither word has a letter that goes below the line.
    let lowest = |r: Rect| {
        let dark = |x: usize, y: usize| picture.rgba[(y * usize::from(picture.width) + x) * 4] < 110;
        (r.y0 as usize..r.y1 as usize)
            .rev()
            .find(|y| (r.x0 as usize..(r.x1 as usize).min(r.x0 as usize + 70)).any(|x| dark(x, *y)))
            .unwrap()
    };
    let large = s.find("#large").unwrap().rect;
    // Without the g of Large.
    let large = Rect { x1: large.x0 + 40.0, ..large };
    let (a, b) = (lowest(large), lowest(s.find("#small").unwrap().rect));
    assert!(a.abs_diff(b) <= 1, "{a} {b}");
}

#[test]
fn each_corner_is_its_own_and_follows_reading() {
    let mut s = page();
    let mut dark = || {
        let r = s.find("#corner").unwrap().rect;
        let p = s.picture();
        let at = |x: f64, y: f64| p.rgba[(y as usize * usize::from(p.width) + x as usize) * 4] < 50;
        let out = [at(r.x0 + 2.0, r.y0 + 2.0), at(r.x1 - 2.0, r.y0 + 2.0), at(r.center().x, r.y1 - 2.0), at(r.center().x, r.y1 - 8.0)];
        s.set("rtl").unwrap();
        out
    };
    assert_eq!(dark(), [false, true, false, true], "round, square, the edge, above the edge");
    assert_eq!(dark(), [true, false, false, true]);
}

#[test]
#[cfg(feature = "all-scripts")]
fn thai_breaks_between_its_words() {
    struct Thai;
    impl App for Thai {
        type Msg = ();
        fn update(&mut self, _: (), _: &mut Cx<()>) {}
        fn view(&self, _: &Env) -> El<()> {
            col().align(Align::Start).child(text("ภาษาไทยภาษาไทย").key("words"))
        }
    }
    // Two presses take a word: here the one for language.
    let mut s = everglass::test(Thai);
    let r = s.find("#words").unwrap().rect;
    s.app().handle(Input::Down { at: Point::new(r.x0 + 3.0, r.center().y), clicks: 2, mods: Mods::default() });
    s.key("primary+c").unwrap();
    assert_eq!(s.copied(), "ภาษา");
}

#[test]
fn a_word_of_a_quarter_of_a_million_letters_is_pasted_and_goes_on() {
    #[derive(Default)]
    struct Field(String);
    impl App for Field {
        type Msg = String;
        fn update(&mut self, s: String, _: &mut Cx<String>) {
            self.0 = s;
        }
        fn view(&self, _: &Env) -> El<String> {
            col().p(10.0).align(Align::Stretch).child(input(&self.0).key("field").label("Field").multiline().fixed().on_input(|s| s))
        }
    }
    let start = std::time::Instant::now();
    let mut s = everglass::test(Field::default());
    s.click("#field").unwrap();
    s.app().handle(Input::Paste("x".repeat(262_144)));
    let tall = s.find("#field").unwrap().rect.height();
    s.type_text("yz").unwrap();
    assert!(s.find("#field").unwrap().value.unwrap().ends_with("xyz"));
    // It took more than five minutes when each line had the rest of the word shaped again.
    assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
    // Its lines are as full as those of a shorter word.
    let mut short = everglass::test(Field("x".repeat(500)));
    let mut line = everglass::test(Field("x".into()));
    let (few, one) = (short.find("#field").unwrap().rect.height(), line.find("#field").unwrap().rect.height());
    let (lines, sample) = (tall / one, (few / one).round());
    assert!((lines / 262_144.0) < sample / 500.0 && lines / 262_144.0 > (sample - 1.0) / 500.0, "{lines} lines, {sample} for 500");
}

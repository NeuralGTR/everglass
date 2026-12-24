use everglass::agent::Session;
use everglass::prelude::{Film, Image};
use everglass::{Drive, Env, Fonts, Input, Mods, PaintMode, Point, Pointer, Role, Runtime, Size, Vec2};

fn app() -> Session {
    everglass::test(gallery::Gallery::default())
}

fn tab(name: &str) -> Session {
    let mut s = app();
    s.click(&format!("tab \"{name}\"")).unwrap();
    s
}

#[test]
fn controls_change_what_they_say() {
    let mut s = app();
    s.click("check-box \"Wrap long lines\"").unwrap();
    s.click("switch \"Keep in step\"").unwrap();
    s.click("radio-button \"Large\"").unwrap();
    assert_eq!(s.find("check-box").unwrap().checked, Some(false));
    assert_eq!(s.find("switch").unwrap().checked, Some(true));
    assert_eq!(s.find("radio-button \"Large\"").unwrap().checked, Some(true));
}

#[test]
fn a_slider_is_dragged_typed_and_set() {
    let mut s = app();
    let value = |s: &mut Session| s.find("#volume").unwrap().range.unwrap().value;
    s.click("#volume").unwrap();
    assert_eq!(value(&mut s), 50.0);
    s.key("right").unwrap();
    assert_eq!(value(&mut s), 55.0);
    s.step("drag #volume 4000 0").unwrap();
    assert_eq!(value(&mut s), 100.0);
    s.step("put #volume = 21").unwrap();
    assert_eq!(value(&mut s), 20.0);
    assert!(s.step("put #volume = 400").is_err());
}

#[test]
fn a_menu_opens_by_mouse_and_keys_and_closes_by_itself() {
    let mut s = app();
    s.click("#more").unwrap();
    s.click("menu-item \"Copy\"").unwrap();
    assert!(s.find("menu").is_err());
    assert!(s.find("\"Copied\"").is_ok());
    s.wait(4.0);
    assert!(s.find("\"Copied\"").is_err());

    s.click("#more").unwrap();
    s.key("s").unwrap();
    s.key("right").unwrap();
    s.key("down").unwrap();
    s.key("enter").unwrap();
    assert!(s.find("\"Sent to the printer\"").is_ok(), "{}", s.look());
    assert!(s.find("menu").is_err());

    s.click("#more").unwrap();
    s.key("escape").unwrap();
    assert!(s.find("menu").is_err());
    // It gives the keyboard back to what opened it.
    assert!(s.find("#more").unwrap().focused);
}

#[test]
fn a_press_outside_a_menu_only_closes_it() {
    let mut s = app();
    s.click("#more").unwrap();
    let at = s.find("switch").unwrap().rect.center();
    s.app().handle(Input::Down { at, clicks: 1, mods: Mods::default() });
    s.app().handle(Input::Up(at));
    s.settle();
    assert!(s.find("menu").is_err());
    assert_eq!(s.find("switch").unwrap().checked, Some(false));
}

#[test]
fn a_popup_stays_inside_the_window_wherever_it_opens() {
    for size in ["size 1100x720", "size 360x320", "size 400x700, rtl", "size 800x300, text 1.5"] {
        let mut s = app();
        s.set(size).unwrap();
        s.click("#fruit").unwrap();
        let window = s.app().env().size;
        let b = s.find("list-box").unwrap().rect;
        assert!(b.x0 >= 0.0 && b.y0 >= 0.0 && b.x1 <= window.width && b.y1 <= window.height, "{size}: {b:?}");
        s.click("list-box-option \"Cherry\"").unwrap();
        assert_eq!(s.find("#fruit").unwrap().name, "Fruit: Cherry");
    }
}

#[test]
fn a_tooltip_waits_and_leaves() {
    let mut s = app();
    s.step("hover button \"Add\"").unwrap();
    assert!(s.find("tooltip").is_err());
    s.wait(0.6);
    assert_eq!(s.find("tooltip").unwrap().name, "Add");
    s.step("hover heading \"Gallery\"").unwrap();
    assert!(s.find("tooltip").is_err());
}

#[test]
fn files_are_asked_for_dropped_and_cleared() {
    let mut s = app();
    assert!(s.step("choose File > Clear the list…").unwrap_err().contains("disabled"));
    s.step("choose File > Add files…").unwrap();
    assert!(s.look().contains("asks for files"));
    s.step("files /a/one.txt, /a/two.txt").unwrap();
    s.step("drop #files = /b/three.txt").unwrap();
    assert!(s.look().contains("three.txt"));
    assert_eq!(s.notices().len(), 2);
    assert!(s.look().contains("a notification: \"Files added\" \"3 on the list\""), "{}", s.look());
    s.click("tab \"Text\"").unwrap();
    assert!(s.find("#files").is_err());
    s.step("notification Files added").unwrap();
    assert!(s.find("#files").is_ok(), "pressing it goes to the list");
    assert!(s.step("notification Nothing").is_err());
    s.step("right-click #files").unwrap();
    s.click("menu-item \"Clear the list\"").unwrap();
    s.click("dialog \"Clear the list?\"").unwrap();
    s.click("button \"Keep them\"").unwrap();
    assert!(s.find("dialog").is_err());
    s.key("primary+o").unwrap();
    s.step("files").unwrap();
    assert!(!s.look().contains("asks for files"));
}

#[test]
fn files_held_over_an_element_show_where_they_would_go() {
    let mut s = app();
    let plain = s.app().paint(PaintMode::Screen);
    s.step("over #files").unwrap();
    assert!(s.app().paint(PaintMode::Screen) != plain);
    s.step("over #volume").unwrap();
    assert!(s.app().paint(PaintMode::Screen) == plain, "away from what takes them");
    s.step("over #files").unwrap();
    s.step("over").unwrap();
    assert!(s.app().paint(PaintMode::Screen) == plain, "taken away");
    s.step("over #files").unwrap();
    s.step("drop #files = /a/one.txt").unwrap();
    assert!(s.look().contains("one.txt"));
}

#[test]
fn files_let_go_somewhere_unknown_go_to_the_one_thing_that_takes_them() {
    let drop = |s: &mut Session, file: &str| {
        s.app().handle(Input::Drop { at: None, files: vec![file.into()] });
        s.settle();
    };
    let mut s = app();
    drop(&mut s, "/a/one.txt");
    assert!(s.look().contains("one.txt"));
    // Not past a dialog.
    s.step("choose File > Clear the list…").unwrap();
    drop(&mut s, "/a/two.txt");
    s.click("button \"Keep them\"").unwrap();
    assert!(!s.look().contains("two.txt"));
}

#[test]
fn files_and_pictures_are_pasted_where_the_keyboard_is() {
    let mut s = app();
    assert!(s.step("paste-files /a/one.txt").unwrap_err().contains("Click"), "the keyboard is nowhere");
    s.click("#volume").unwrap();
    s.step("paste-files /a/one.txt, /a/two.txt").unwrap();
    assert!(s.look().contains("two.txt"));
    let file = std::env::temp_dir().join(format!("everglass-paste-{}.png", std::process::id()));
    std::fs::write(&file, s.png()).unwrap();
    let pasted = s.step(&format!("paste-picture {}", file.display()));
    std::fs::remove_file(&file).unwrap();
    pasted.unwrap();
    assert!(s.find("image \"The pasted picture\"").is_ok());
    let mut other = tab("Text");
    other.click("#splitter").unwrap();
    assert!(!other.app().takes_things());
}

#[test]
fn a_name_is_written_at_the_caret_and_goes_as_one() {
    let mut s = tab("Keys");
    let note = |s: &mut Session| s.find("#note").unwrap().value.unwrap();
    s.fill("#note", "Ask for it").unwrap();
    for _ in 0..7 {
        s.key("left").unwrap();
    }
    s.click("button \"@Grace Hopper\"").unwrap();
    assert_eq!(note(&mut s), "Ask @Grace Hopper for it");
    // The caret is after it, and the keyboard is back in the field.
    s.type_text("now").unwrap();
    assert_eq!(note(&mut s), "Ask @Grace Hoppernow for it");
    for _ in 0..3 {
        s.key("backspace").unwrap();
    }
    s.key("backspace").unwrap();
    assert_eq!(note(&mut s), "Ask  for it");
    s.key("primary+z").unwrap();
    assert_eq!(note(&mut s), "Ask @Grace Hopper for it");
    // Part of a longer word is only letters.
    s.fill("#note", "me@Ada").unwrap();
    s.key("backspace").unwrap();
    assert_eq!(note(&mut s), "me@Ad");
    // The space after a name goes with it.
    s.fill("#note", "").unwrap();
    s.click("button \"@Ada\"").unwrap();
    assert_eq!(note(&mut s), "@Ada ");
    s.key("backspace").unwrap();
    assert_eq!(note(&mut s), "");
}

/// The last line of the screen that takes every key.
fn last_line(s: &mut Session) -> String {
    s.nodes().into_iter().rfind(|n| n.name.starts_with("$ ")).unwrap().name
}

#[test]
fn something_that_is_no_field_takes_what_is_typed() {
    let mut s = tab("Keys");
    // What was copied is pasted into it.
    s.fill("#note", "echo hi").unwrap();
    s.key("primary+a").unwrap();
    s.key("primary+c").unwrap();
    s.click("tab \"Screen\"").unwrap();
    assert!(s.type_text("lost").is_err());
    s.click("#screen").unwrap();
    s.type_text("ls -la").unwrap();
    s.key("shift+x").unwrap();
    assert_eq!(last_line(&mut s), "$ ls -laX ");
    s.key("enter").unwrap();
    s.key("a").unwrap();
    s.key("b").unwrap();
    s.key("backspace").unwrap();
    assert_eq!(last_line(&mut s), "$ a ");
    s.key("primary+v").unwrap();
    assert_eq!(last_line(&mut s), "$ aecho hi ");
}

#[test]
fn an_element_knows_how_many_letters_fit_in_it() {
    let mut s = tab("Screen");
    let room = |s: &mut Session| {
        let n = s.nodes().into_iter().find(|n| n.name.ends_with("letters fit")).unwrap().name;
        let mut n = n.split(' ').filter_map(|w| w.parse::<usize>().ok());
        (n.next().unwrap(), n.next().unwrap())
    };
    let (wide, tall) = room(&mut s);
    // 12 pixels are free on each side. Lines are whole pixels high, so they touch.
    let screen = s.find("#screen").unwrap().rect;
    let line = s.nodes().into_iter().rfind(|n| n.name.starts_with("$ ")).unwrap().rect;
    assert_eq!(line.height(), line.height().round());
    assert_eq!(tall, ((screen.height() - 24.0) / line.height()).floor() as usize);
    let before = (wide, tall);
    s.set("size 375x812").unwrap();
    assert!(room(&mut s).0 < wide);
    s.set("size 1100x720").unwrap();
    assert_eq!(room(&mut s), before);
    s.set("text 1.5").unwrap();
    assert!(room(&mut s).0 < before.0 && room(&mut s).1 < before.1);
}

#[test]
fn all_a_terminal_ever_said_can_be_copied_though_only_a_few_lines_are_laid_out() {
    let mut s = tab("Screen");
    s.click("#screen").unwrap();
    s.type_text("the end").unwrap();
    assert!(s.nodes().len() < 120);
    s.key("primary+a").unwrap();
    s.key("primary+c").unwrap();
    assert!(s.nodes().len() < 120);
    let all: Vec<&str> = s.copied().lines().collect();
    assert_eq!(all.len(), gallery::screen::SAID + 1);
    // Empty lines are kept, and what only fills a line up is not.
    assert_eq!(&all[..6], ["$ build --part 0", "   Compiling part-0 v0.1.0", all[2], "│12345 │ 1234 │ 1 │ 12 │", all[4], ""]);
    assert_eq!(*all.last().unwrap(), "$ the end");
}

#[test]
fn lines_are_selected_with_the_mouse_and_stay_selected_when_scrolled_away() {
    let mut s = tab("Screen");
    let line = |s: &mut Session, words: &str| s.find(&format!("\"{words}\"")).unwrap().rect;
    let (a, b) = (line(&mut s, "$ build --part 3330"), line(&mut s, "$ build --part 3332"));
    let letter = 13.0 * 0.602;
    let app = s.app();
    app.handle(Input::Down { at: Point::new(a.x0 + letter * 2.0, a.center().y), clicks: 1, mods: Mods::default() });
    app.handle(Input::Move(Point::new(b.x0 + letter * 7.0, b.center().y)));
    app.handle(Input::Up(Point::new(b.x0 + letter * 7.0, b.center().y)));
    s.key("primary+c").unwrap();
    let copied = s.copied().to_owned();
    assert!(copied.starts_with("build --part 3330\n") && copied.ends_with("\n\n$ build"), "{copied}");
    // It has the keyboard as well.
    assert!(s.find("#screen").unwrap().focused);
    s.scroll("#screen", -100_000.0).unwrap();
    s.key("primary+c").unwrap();
    assert_eq!(s.copied(), copied);
}

#[test]
fn a_second_window_shares_the_app() {
    let mut s = app();
    s.key("primary+,").unwrap();
    assert_eq!(s.windows(), ["", "settings"]);
    s.click("switch \"Keep in step\"").unwrap();
    s.step("window main").unwrap();
    assert_eq!(s.find("switch").unwrap().checked, Some(true));
    s.step("window settings").unwrap();
    s.step("close").unwrap();
    assert_eq!(s.windows(), [""]);
    assert!(s.find("#volume").is_ok());
}

#[test]
fn text_is_selected_across_paragraphs() {
    let mut s = tab("Text");
    let (a, b) = (s.find("#first").unwrap().rect, s.find("#last").unwrap().rect);
    let app = s.app();
    app.handle(Input::Down { at: Point::new(a.x0 + 1.0, a.center().y), clicks: 1, mods: Mods::default() });
    app.handle(Input::Move(Point::new(b.x0 + 400.0, b.center().y)));
    app.handle(Input::Up(Point::new(b.x0 + 400.0, b.center().y)));
    s.key("primary+c").unwrap();
    assert!(s.copied().starts_with("Select from here\nText can"), "{}", s.copied());
    assert!(s.copied().ends_with("with one key."), "{}", s.copied());
    // A word, by pressing twice.
    let at = Point::new(b.x0 + 4.0, b.center().y);
    s.app().handle(Input::Down { at, clicks: 2, mods: Mods::default() });
    s.app().handle(Input::Up(at));
    s.key("primary+c").unwrap();
    assert_eq!(s.copied(), "To");
}

#[test]
fn a_secret_is_never_selected() {
    let mut s = app();
    s.key("primary+,").unwrap();
    s.fill("#pin", "4821").unwrap();
    s.click("heading \"Settings\"").unwrap();
    s.key("primary+a").unwrap();
    s.key("primary+c").unwrap();
    assert!(s.copied().contains("Settings") && !s.copied().contains("4821"), "{}", s.copied());
    assert!(!s.look().contains("4821"));
}

#[test]
fn links_are_pressed_tabbed_to_and_described() {
    let mut s = tab("Text");
    assert_eq!(s.find("link \"a link\"").unwrap().link.as_deref(), Some("https://example.com/a"));
    s.click("link \"a link\"").unwrap();
    assert!(s.find("\"Followed https://example.com/a\"").is_ok());
    // The app took it, so no browser opens.
    assert!(s.opened().is_empty());
}

#[test]
fn the_pointer_says_what_can_be_done() {
    let mut s = tab("Text");
    let mut over = |what: &str| {
        s.step(&format!("hover {what}")).unwrap();
        s.app().pointer()
    };
    assert_eq!(over("link \"a link\""), Pointer::Hand);
    assert_eq!(over("#last"), Pointer::Text);
    assert_eq!(over("#splitter"), Pointer::ResizeX);
    assert_eq!(over("tab \"Text\""), Pointer::Arrow);
}

#[test]
fn a_splitter_moves_what_is_beside_it() {
    let mut s = tab("Text");
    let was = s.find("#side").unwrap().rect.width();
    s.step("drag #splitter 60 0").unwrap();
    assert_eq!(s.find("#side").unwrap().rect.width(), was + 60.0);
    s.key("right").unwrap();
    s.key("shift+left").unwrap();
    assert_eq!(s.find("#side").unwrap().rect.width(), was + 69.0);
    // It stops at its limits, and comes back with the pointer.
    s.step("drag #splitter 500 0").unwrap();
    assert_eq!(s.find("#side").unwrap().rect.width(), 420.0);
    assert_eq!(s.find("#splitter").unwrap().range.map(|r| (r.value, r.min, r.max)), Some((420.0, 180.0, 420.0)));
    s.step("put #splitter = 200").unwrap();
    assert_eq!(s.find("#side").unwrap().rect.width(), 200.0);
    s.set("rtl").unwrap();
    s.key("left").unwrap();
    assert_eq!(s.find("#side").unwrap().rect.width(), 210.0);
}

#[test]
fn rows_of_any_height_stay_where_they_are_while_scrolling() {
    let mut s = tab("Log");
    assert!(s.nodes().len() < 300);
    let (_, most) = s.find("#log").unwrap().scroll.unwrap();
    assert!(most > 300_000.0, "{most}");
    s.scroll("#log", 100_000.0).unwrap();
    // Going up over rows that weren't measured yet moves what is seen by exactly as much as was scrolled.
    for _ in 0..12 {
        let (seen, at) = {
            let log = s.find("#log").unwrap().rect;
            let n = s.nodes().into_iter().find(|n| n.name.starts_with("Entry") && n.rect.y0 > log.y0 + 40.0).unwrap();
            (n.id, n.rect.y0)
        };
        s.scroll("#log", -90.0).unwrap();
        let now = s.nodes().into_iter().find(|n| n.id == seen).unwrap().rect.y0;
        assert!((now - at - 90.0).abs() < 1.5, "moved {}", now - at);
    }
    // Rows follow one another without gaps or overlaps.
    let mut rows: Vec<_> = s.nodes().into_iter().filter(|n| n.name.starts_with("Entry")).map(|n| n.rect).collect();
    rows.sort_by(|a, b| a.y0.total_cmp(&b.y0));
    assert!(rows.windows(2).all(|w| (6.0..30.0).contains(&(w[1].y0 - w[0].y1))), "{rows:?}");
}

#[test]
fn what_leaves_fades_and_is_gone() {
    let mut rt = Runtime::new(gallery::Gallery::default(), Env::default(), Fonts::Bundled);
    rt.send(gallery::Msg::Tab(1));
    // Nothing else moves.
    rt.send(gallery::Msg::Film);
    let still = rt.paint(PaintMode::Screen);
    rt.send(gallery::Msg::Say("Hello"));
    for i in 1..=120 {
        rt.tick(f64::from(i) / 60.0);
    }
    let shown = rt.paint(PaintMode::Screen);
    rt.send(gallery::Msg::Quiet);
    rt.tick(2.05);
    let leaving = rt.paint(PaintMode::Screen);
    assert!(leaving != still && leaving != shown && rt.animating());
    assert!(!rt.nodes().iter().any(|n| n.name == "Hello"), "it can't be used any more");
    for i in 0..120 {
        rt.tick(2.1 + f64::from(i) / 60.0);
    }
    assert!(rt.paint(PaintMode::Screen) == still, "the same picture as before");
}

#[test]
fn a_frame_without_news_is_the_same_frame() {
    let mut rt = Runtime::new(gallery::Gallery::default(), Env::default(), Fonts::Bundled);
    let first = rt.paint(PaintMode::Screen);
    let p = Point::new(600.0, 700.0);
    rt.handle(Input::Move(p));
    rt.handle(Input::Move(p + Vec2::new(1.0, 0.0)));
    assert!(rt.paint(PaintMode::Screen) == first);
}

#[test]
fn the_menu_bar_is_drawn_where_the_system_has_none() {
    let env = Env { menu_bar: true, size: Size::new(900.0, 600.0), ..Env::default() };
    let mut s = Session::new(Runtime::new(gallery::Gallery::default(), env, Fonts::Bundled));
    s.click("menu-item \"View\"").unwrap();
    s.key("f").unwrap();
    s.key("right").unwrap();
    s.key("c").unwrap();
    s.key("enter").unwrap();
    assert_eq!(s.find("#fruit").unwrap().name, "Fruit: Cherry");
    assert!(s.audit().is_empty(), "{:#?}", s.audit());
}

#[test]
fn it_passes_the_audit_everywhere() {
    for name in ["Controls", "Pictures", "Text", "Keys", "Log"] {
        let found = tab(name).audit_everywhere();
        assert!(found.is_empty(), "{name}: {found:#?}");
    }
    let mut s = app();
    s.click("#more").unwrap();
    let found = s.audit();
    assert!(found.is_empty(), "{found:#?}");
}

/// Somewhere to write that the test can read.
#[derive(Clone, Default)]
struct Paper(std::rc::Rc<std::cell::RefCell<Vec<u8>>>);

impl std::io::Write for Paper {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn what_a_person_did_is_written_down_and_done_again() {
    let paper = Paper::default();
    let mut recorder = everglass::agent::Recorder::new(paper.clone());
    let mut s = app();
    let mut press = |s: &mut Session, what: &str, then: &[Input]| {
        let at = s.find(what).unwrap().rect.center();
        let all = [Input::Move(at), Input::Down { at, clicks: 1, mods: Mods::default() }, Input::Up(at)];
        for input in all.iter().chain(then) {
            recorder.saw(s.app(), input).unwrap();
            s.app().handle(input.clone());
        }
        s.settle();
    };
    press(&mut s, "switch", &[]);
    press(&mut s, "#more", &[]);
    press(&mut s, "menu-item \"Rename\"", &[]);
    let (key, mods) = everglass::Key::parse("primary+,").unwrap();
    press(&mut s, "radio-button \"Large\"", &[Input::Key { key, mods }]);
    s.settle();
    let typed = ["4", "8"].map(|t| Input::Text(t.into()));
    press(&mut s, "#pin", &typed);
    drop(recorder);
    let written = String::from_utf8(paper.0.borrow().clone()).unwrap();
    assert!(written.contains("click switch \"Keep in step\"\n") && written.contains("window settings\n"), "{written}");
    assert!(!written.contains("48") && written.contains("// something secret was typed here"), "{written}");

    let mut again = app();
    again.replay(&written).unwrap();
    again.step("window main").unwrap();
    assert_eq!(again.find("switch").unwrap().checked, Some(true));
    assert_eq!(again.find("radio-button \"Large\"").unwrap().checked, Some(true));
}

#[test]
fn the_inspector_shows_the_code_and_a_press_copies_it() {
    let mut s = app();
    s.step("hover #fruit").unwrap();
    let plain = s.app().paint(PaintMode::Screen);
    s.app().set_inspect(true);
    assert!(s.app().paint(PaintMode::Screen) != plain);
    s.click("#fruit").unwrap();
    assert!(s.copied().contains("lib.rs:"), "{}", s.copied());
    assert!(s.find("list-box").is_err(), "the press only inspects");
}

/// Something secret that is typed into and isn't a field.
struct Vault(String);

impl everglass::App for Vault {
    type Msg = String;
    fn update(&mut self, typed: String, _: &mut everglass::Cx<String>) {
        self.0.push_str(&typed);
    }
    fn view(&self, _: &Env) -> everglass::El<String> {
        everglass::col().child(everglass::text(&self.0).key("vault").label("Vault").size(200.0, 60.0).secret().on_text(|t| t))
    }
}

#[test]
fn what_is_typed_into_something_secret_is_told_to_no_one() {
    let paper = Paper::default();
    let mut recorder = everglass::agent::Recorder::new(paper.clone());
    let mut s = everglass::test(Vault(String::new()));
    s.click("#vault").unwrap();
    for t in ["4", "8", "2"] {
        let input = Input::Text(t.into());
        recorder.saw(s.app(), &input).unwrap();
        s.app().handle(input);
    }
    drop(recorder);
    let written = String::from_utf8(paper.0.borrow().clone()).unwrap();
    assert!(written.contains("something secret") && !written.contains('8'), "{written}");
    assert!(!s.look().contains("482"), "{}", s.look());
}

#[test]
fn a_program_is_searched_and_edited_with_its_colours() {
    let mut s = tab("Code");
    s.fill("#find", "Adds 1500").unwrap();
    s.key("enter").unwrap();
    assert!(s.find("#place").unwrap().name.starts_with("Line 15001, column 14, 9 selected"), "{}", s.find("#place").unwrap().name);
    let plain = s.app().paint(PaintMode::Screen);
    s.fill("#find", "most").unwrap();
    assert!(s.app().paint(PaintMode::Screen) != plain, "what is searched for is marked");
    assert!(s.audit_everywhere().is_empty(), "{:#?}", s.audit_everywhere());
}

#[test]
fn cards_are_carried_across_a_board() {
    let mut s = tab("Board");
    s.step("carry \"Buy flour\" to #Done").unwrap();
    s.step("carry \"Water the plants\" above \"Bake the bread\"").unwrap();
    let left = |s: &mut everglass::agent::Session, name: &str| s.find(&format!("list-item {name:?}")).unwrap().rect;
    let (flour, plants, bread) = (left(&mut s, "Buy flour"), left(&mut s, "Water the plants"), left(&mut s, "Bake the bread"));
    assert!(flour.x0 > bread.x0 && plants.x0 == bread.x0 && plants.y0 < bread.y0);
    assert!(s.audit_everywhere().is_empty(), "{:#?}", s.audit_everywhere());
}

#[test]
fn a_table_is_steered_with_the_keyboard_and_sorted() {
    let mut s = tab("Table");
    let chosen = |s: &mut everglass::agent::Session| {
        let nodes = s.nodes();
        let row = nodes.iter().find(|n| n.role == Role::Row && n.checked == Some(true)).expect("a chosen row in sight");
        assert!(row.visible.height() > row.rect.height() - 1.0, "{row}");
        row.name.clone()
    };
    assert!(s.nodes().len() < 800, "only what is in sight is made");
    s.click("row \"picture-000003.png\"").unwrap();
    s.key("down").unwrap();
    assert!(chosen(&mut s).starts_with("picture-000004.png"));
    s.key("end").unwrap();
    assert!(chosen(&mut s).starts_with("picture-100000.png"));
    s.key("pageup").unwrap();
    s.key("up").unwrap();
    assert!(chosen(&mut s).starts_with("picture-099989.png"));
    s.key("enter").unwrap();
    assert!(s.find("\"Opened picture-099989.png\"").is_ok());
    // Sorted another way, the same file is chosen and still in sight.
    s.click("button \"Size\"").unwrap();
    assert!(chosen(&mut s).starts_with("picture-099989.png"));
    assert_eq!(s.find("button \"Size\"").unwrap().sorted, Some(true));
    s.click("button \"Size\"").unwrap();
    assert_eq!(s.find("button \"Size\"").unwrap().sorted, Some(false));
    // A column is made wider with the pointer and the keyboard.
    let width = |s: &mut everglass::agent::Session| s.find("column-header \"Taken\"").unwrap().rect.width();
    let was = width(&mut s);
    s.step("drag splitter \"Size |\" 30 0").unwrap();
    assert!((width(&mut s) - was).abs() < 0.5);
    s.key("tab").unwrap();
    s.click("button \"Taken\"").unwrap();
    s.key("alt+right").unwrap();
    assert!((width(&mut s) - was - 16.0).abs() < 0.5, "{} {was}", width(&mut s));
}

#[test]
fn several_rows_are_chosen_with_the_pointer_the_keyboard_and_a_finger() {
    use everglass::accesskit::NodeId;
    let mut s = tab("Table");
    let chosen = |s: &mut Session| {
        let on = s.nodes().into_iter().filter(|n| n.role == Role::Row && n.checked == Some(true));
        on.map(|n| n.name[8..14].parse::<usize>().unwrap()).collect::<Vec<_>>()
    };
    s.click("row \"picture-000002.png\"").unwrap();
    s.step("shift-click row \"picture-000005.png\"").unwrap();
    assert_eq!(chosen(&mut s), [2, 3, 4, 5]);
    s.step("primary-click row \"picture-000003.png\"").unwrap();
    s.step("primary-click row \"picture-000008.png\"").unwrap();
    assert_eq!(chosen(&mut s), [2, 4, 5, 8]);
    s.key("shift+up").unwrap();
    s.key("shift+up").unwrap();
    assert_eq!(chosen(&mut s), [6, 7, 8]);
    s.key("space").unwrap();
    assert_eq!(chosen(&mut s), [7, 8], "the row the keyboard is on is left out");
    // The same files stay chosen in another order.
    s.click("button \"Name\"").unwrap();
    s.click("button \"Name\"").unwrap();
    assert_eq!(chosen(&mut s), [7, 8]);
    let grid = NodeId(s.find("grid").unwrap().id);
    let tree = s.app().access_tree();
    assert!(tree.nodes.iter().find(|n| n.0 == grid).unwrap().1.is_multiselectable());
    s.key("home").unwrap();
    s.click("row \"picture-000001.png\"").unwrap();
    assert_eq!(chosen(&mut s), [1]);
    s.key("primary+a").unwrap();
    assert!(chosen(&mut s).len() > 8);
    s.click("row \"picture-000001.png\"").unwrap();
    s.set("touch").unwrap();
    s.click("row \"picture-000003.png\"").unwrap();
    assert_eq!(chosen(&mut s), [1, 3], "a finger holds no keys");
}

#[test]
fn a_tree_is_steered_with_the_arrow_keys() {
    let mut s = tab("Table");
    let names = |s: &mut everglass::agent::Session| {
        s.nodes().into_iter().filter(|n| n.role == Role::TreeItem).map(|n| (n.name, n.level.unwrap())).collect::<Vec<_>>()
    };
    let chosen = |s: &mut everglass::agent::Session| {
        s.nodes().into_iter().find(|n| n.role == Role::TreeItem && n.checked == Some(true)).unwrap().name
    };
    assert_eq!(names(&mut s).len(), 4);
    s.click("tree-item \"Pictures\"").unwrap();
    s.key("right").unwrap();
    assert_eq!(names(&mut s).len(), 6);
    assert!(names(&mut s).contains(&("Holidays".into(), 3)));
    s.key("right").unwrap();
    assert_eq!(chosen(&mut s), "Holidays");
    s.key("left").unwrap();
    assert_eq!(chosen(&mut s), "Pictures");
    s.key("left").unwrap();
    assert_eq!(names(&mut s).len(), 4);
    assert_eq!(s.find("tree-item \"Pictures\"").unwrap().expanded, Some(false));
    s.click("button \"Shared\"").unwrap();
    assert!(names(&mut s).contains(&("Music".into(), 2)));
    assert_eq!(chosen(&mut s), "Pictures", "opening with the mouse chooses nothing");
}

#[test]
fn a_table_tells_screen_readers_where_they_are() {
    use everglass::accesskit::NodeId;
    let mut s = tab("Table");
    s.click("row \"picture-000003.png\"").unwrap();
    let id = |s: &mut everglass::agent::Session, what: &str| NodeId(s.find(what).unwrap().id);
    let (grid, row, folder) = (id(&mut s, "grid"), id(&mut s, "row \"picture-000003.png\""), id(&mut s, "tree-item \"Pictures\""));
    let tree = s.app().access_tree();
    let node = |id: NodeId| &tree.nodes.iter().find(|n| n.0 == id).unwrap().1;
    assert_eq!(tree.focus, grid);
    assert_eq!(node(grid).size_of_set(), Some(100_000));
    assert_eq!(node(grid).active_descendant(), Some(row));
    assert_eq!((node(row).position_in_set(), node(row).is_selected()), (Some(2), Some(true)));
    assert_eq!((node(folder).level(), node(folder).is_expanded()), (Some(2), Some(false)));
    assert!(s.audit_everywhere().is_empty(), "{:#?}", s.audit_everywhere());
}

#[test]
fn charts_say_what_they_show() {
    let mut s = tab("Charts");
    let point = s.find("graphics-symbol \"Jun: Visits 1,620, Sales 330\"").unwrap();
    assert!(s.find("graphics-symbol \"Apr: Degrees 12, Rain –\"").is_ok(), "a gap is said too");
    assert!(s.find("graphics-symbol \"Search: 5,200, 63.3 %\"").is_ok(), "a part of a whole says how much it is");
    // The largest part begins at the top and goes on past the right side, and the middle of the ring is empty.
    let ring = s.find("graphics-document \"Visits by way\"").unwrap().rect;
    let shot = s.picture();
    let on = |x: f64, y: f64| {
        let k = ((ring.y0 + y) as usize * usize::from(shot.width) + (ring.x0 + x) as usize) * 4;
        shot.rgba[k..k + 3].to_vec()
    };
    assert_eq!(on(118.0, 66.0), [0x25, 0x7d, 0xe0], "Search");
    assert_ne!(on(66.0, 66.0), [0x25, 0x7d, 0xe0], "the middle");
    assert_eq!(on(14.0, 66.0), [0xf4, 0x72, 0x30], "Links");
    // The highest bar is where its words are.
    let at = Point::new(point.rect.center().x - 6.0, point.rect.y1 - 6.0);
    let picture = s.picture();
    let k = (at.y as usize * usize::from(picture.width) + at.x as usize) * 4;
    assert_eq!(picture.rgba[k..k + 3], [0x25, 0x7d, 0xe0], "the bar of the first series");
    // Resting on it shows the same words.
    s.step("hover \"Jun: Visits 1,620, Sales 330\"").unwrap();
    s.wait(1.0);
    assert!(s.find("tooltip").unwrap().name.contains("Visits 1,620"));
    assert!(s.audit_everywhere().is_empty(), "{:#?}", s.audit_everywhere());
}

#[test]
fn a_sheet_is_drawn_on() {
    let mut s = tab("Charts");
    s.step("drag #sheet 60 20").unwrap();
    assert_eq!(s.find("#sheet").unwrap().name, "A sheet with 1 lines, 1.0 times as large");
    let r = s.find("#sheet").unwrap().visible;
    let picture = s.picture();
    let k = (r.center().y as usize * usize::from(picture.width) + r.center().x as usize) * 4;
    assert_eq!(picture.rgba[k..k + 3], [0x24, 0x57, 0xd6]);
    s.step("zoom #sheet 2").unwrap();
    assert_eq!(s.find("#sheet").unwrap().name, "A sheet with 1 lines, 2.0 times as large");
}

#[test]
fn a_number_is_typed_and_stepped() {
    let mut s = tab("Fields");
    let seats = |s: &mut Session| s.find("spin-button \"Seats\"").unwrap();
    s.step("click \"Seats +1\"").unwrap();
    assert_eq!(seats(&mut s).value.as_deref(), Some("3"));
    // What is typed waits for Enter, so that 1 on the way to 10 changes nothing.
    s.fill("spin-button \"Seats\"", "10").unwrap();
    assert!(seats(&mut s).unfinished && seats(&mut s).range.unwrap().value == 3.0);
    s.key("escape").unwrap();
    assert_eq!(seats(&mut s).value.as_deref(), Some("3"));
    s.fill("spin-button \"Seats\"", "10").unwrap();
    s.key("up").unwrap();
    assert_eq!(seats(&mut s).value.as_deref(), Some("11"), "from what was typed");
    s.fill("spin-button \"Seats\"", "900").unwrap();
    s.key("tab").unwrap();
    assert_eq!(seats(&mut s).value.as_deref(), Some("12"), "no more than there are, once it is left");
    assert!(s.find("button \"Seats +1\"").unwrap().disabled);
    s.fill("spin-button \"Seats\"", "many").unwrap();
    s.key("enter").unwrap();
    assert_eq!(seats(&mut s).value.as_deref(), Some("12"), "what is no number changes nothing");
    s.step("put spin-button \"Weight\" = 2.25").unwrap();
    assert_eq!(s.find("spin-button \"Weight\"").unwrap().value.as_deref(), Some("2.25"));
}

#[test]
fn a_city_is_found_by_typing() {
    let mut s = tab("Fields");
    s.fill("#city", "ro").unwrap();
    assert!(s.find("list-box-option \"Cairo\"").is_ok() && s.find("list-box-option \"Paris\"").is_err());
    s.key("down").unwrap();
    s.key("down").unwrap();
    s.key("down").unwrap();
    assert_eq!(s.find("list-box-option \"Rotterdam\"").unwrap().checked, Some(true));
    assert!(s.find("#city").unwrap().focused, "the keyboard stays in the field");
    s.key("enter").unwrap();
    assert_eq!(s.find("#city").unwrap().value.as_deref(), Some("Rotterdam"));
    assert!(s.find("list-box-option").is_err(), "taken, so nothing more is suggested");
    s.fill("#city", "o").unwrap();
    s.step("click list-box-option \"Tokyo\"").unwrap();
    assert_eq!(s.find("#city").unwrap().value.as_deref(), Some("Tokyo"));
    assert!(s.find("#city").unwrap().focused);
    s.fill("#city", "l").unwrap();
    s.key("escape").unwrap();
    assert!(s.find("list-box-option").is_err());
    s.key("down").unwrap();
    assert!(s.find("list-box-option \"Lima\"").is_ok());
    s.key("tab").unwrap();
    assert!(s.find("list-box-option").is_err() && !s.find("#city").unwrap().focused);
}

#[test]
fn a_day_is_typed_or_chosen() {
    let mut s = tab("Fields");
    let day = |s: &mut Session| s.find("text-input \"Day\"").unwrap().value.unwrap();
    s.step("click \"Day, calendar\"").unwrap();
    // December has five rows from Tuesday the first; down a week is January, left a day is still that.
    for k in ["down", "down", "left"] {
        s.key(k).unwrap();
    }
    assert!(s.find("grid \"January 2027\"").unwrap().focused);
    s.key("enter").unwrap();
    assert_eq!(day(&mut s), "2027-01-04");
    assert!(s.find("grid").is_err());
    assert!(s.find("\"Day, calendar\"").unwrap().focused, "the keyboard goes back to where it was");
    s.step("click \"Day, calendar\"").unwrap();
    s.step("click \"The month before\"").unwrap();
    s.step("click \"December 24, 2026\"").unwrap();
    assert_eq!(day(&mut s), "2026-12-24");
    s.fill("text-input \"Day\"", "2028-02-29").unwrap();
    s.key("enter").unwrap();
    s.fill("text-input \"Day\"", "2027-02-29").unwrap();
    s.key("enter").unwrap();
    assert_eq!(day(&mut s), "2028-02-29", "a day that isn't there changes nothing");
    s.step("click \"Day, calendar\"").unwrap();
    assert!(s.audit_everywhere().is_empty(), "{:#?}", s.audit_everywhere());
}

#[test]
fn seconds_go_on_until_they_are_stopped() {
    let mut s = tab("Fields");
    s.step("click \"Count seconds\"").unwrap();
    s.wait(3.5);
    assert_eq!(s.find("#seconds").unwrap().name, "3");
    s.step("click \"Count seconds\"").unwrap();
    s.wait(5.0);
    assert_eq!(s.find("#seconds").unwrap().name, "3");
}

#[test]
fn an_answer_comes_in_words_and_can_be_stopped() {
    let mut s = tab("Fields");
    s.step("click \"Answer me\"").unwrap();
    s.step("until \"An answer can\"").unwrap();
    s.step("click \"Stop\"").unwrap();
    let so_far = s.find("#answer").unwrap().name;
    std::thread::sleep(std::time::Duration::from_millis(200));
    s.wait(0.1);
    assert_eq!(s.find("#answer").unwrap().name, so_far, "nothing arrives once it is stopped");
    s.step("click \"Answer me\"").unwrap();
    s.step("until \"half way.\"").unwrap();
    s.step("until button \"Answer me\"").unwrap();
}

#[test]
fn what_is_suggested_never_covers_the_field() {
    let mut s = tab("Fields");
    for size in ["size 700x640", "size 700x420", "size 700x700, rtl"] {
        s.set(size).unwrap();
        s.fill("#city", "a").unwrap();
        let (field, list) = (s.find("#city").unwrap().rect, s.find("#suggestions").unwrap().rect);
        assert!(list.intersect(field).area() <= 0.0, "{size}: {list:?} over {field:?}");
    }
}

#[test]
fn a_line_starts_on_the_right_when_reading_does() {
    let ink = |s: &mut Session, what: &str| {
        let r = s.find(what).unwrap().visible;
        let p = s.picture();
        let at = |x: f64| {
            let k = (r.center().y as usize * usize::from(p.width) + x as usize) * 4;
            p.rgba[k..k + 3].to_vec()
        };
        let ground = at(r.x0 + 3.0);
        let xs: Vec<f64> = (r.x0 as i32 + 3..r.x1 as i32 - 3).map(f64::from).filter(|x| at(*x) != ground).collect();
        (xs[0] - r.x0, r.x1 - xs[xs.len() - 1])
    };
    let mut s = tab("Fields");
    s.fill("#city", "ro").unwrap();
    let (left, right) = ink(&mut s, "list-box-option \"Cairo\"");
    assert!(left < 20.0 && right > 100.0, "{left} {right}");
    s.set("rtl").unwrap();
    let (left, right) = ink(&mut s, "list-box-option \"Cairo\"");
    assert!(right < 20.0 && left > 100.0, "{left} {right}");
}

#[test]
fn a_drawing_from_a_file_is_sharp_in_every_size() {
    let file = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 5"><path d="M0 0h5v5H0z" fill="#f00"/><image href="/etc/hosts" width="9" height="5"/></svg>"##;
    let i = Image::svg(file).unwrap();
    assert_eq!((i.width(), i.height()), (10, 5));
    let large = i.at_width(1000.0);
    assert_eq!((large.width(), large.height()), (1000, 500));
    let at = |x: usize| &large.pixels()[x * 4..x * 4 + 4];
    assert_eq!((at(498), at(501)), (&[255, 0, 0, 255][..], &[0, 0, 0, 0][..]), "an edge without a blur");
    assert_eq!(large, i.at_width(1000.0), "drawn once");
    assert!(Image::svg(b"<svg>").is_err() && Image::svg(b"no drawing").is_err());
}

#[test]
fn a_film_goes_on_until_it_is_stopped() {
    let mut s = tab("Pictures");
    let shot = |s: &mut Session| s.picture().rgba;
    let first = shot(&mut s);
    s.step("wait 0.3").unwrap();
    let second = shot(&mut s);
    assert!(first != second, "it moves");
    s.click("\"Stop\"").unwrap();
    s.step("hover #more").ok();
    let stopped = shot(&mut s);
    s.step("wait 0.3").unwrap();
    assert!(shot(&mut s) == stopped, "it stands still");
    s.click("\"Go on\"").unwrap();
    s.set("still").unwrap();
    let calm = shot(&mut s);
    s.step("wait 0.3").unwrap();
    assert!(shot(&mut s) == calm, "no motion for who wants none");
}

/// Two frames, red for 0.2 seconds and blue for 0.4, as a GIF file.
const GIF: &[u8] = &[
    b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, 255, 0, 0, 0, 0, 255, // two colours
    0x21, 0xf9, 4, 0, 20, 0, 0, 0, 0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 1, 0, // red
    0x21, 0xf9, 4, 0, 40, 0, 0, 0, 0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x4c, 1, 0, // blue
    0x3b,
];

#[test]
fn a_gif_is_read_with_its_times() {
    let f = Film::decode(GIF).unwrap();
    assert!((f.seconds() - 0.6).abs() < 1e-9);
    let at = |t: f64| f.at(t).pixels()[..3].to_vec();
    assert_eq!((at(0.1), at(0.3), at(0.7)), (vec![255, 0, 0], vec![0, 0, 255], vec![255, 0, 0]));
    assert!(Film::decode(b"GIF89a").is_err());
}

#[test]
fn markdown_is_text_that_can_be_read_and_used() {
    let mut s = tab("Text");
    for what in [
        "heading \"Written in Markdown\"",
        "label \"First this\"",
        "label \"with a part of its own\"",
        "blockquote",
        "label \"Price\"",
        "label \"0.80\"",
    ] {
        assert!(s.find(what).is_ok(), "{what}: {}", s.look());
    }
    let done: Vec<_> = s.nodes().into_iter().filter(|n| n.role == Role::CheckBox).map(|n| n.name).collect();
    assert_eq!(done, ["done", "to do"]);
    s.click("link \"a page\"").unwrap();
    assert!(s.find("\"Followed https://example.com/page\"").is_ok(), "{}", s.look());
}

#[test]
fn it_speaks_the_language_of_the_user_or_the_one_they_choose() {
    assert_eq!(gallery::forms::words().problems(), [""; 0]);
    let said = |s: &mut Session| s.find("#said").unwrap().name;
    let mut s = tab("Fields");
    assert_eq!(said(&mut s), "2 seats on December 22, 2026, and 1,250.5 metres to walk.");
    s.step("put spin-button \"Seats\" = 1").unwrap();
    assert!(said(&mut s).starts_with("One seat on"));
    s.set("language tr-TR").unwrap();
    assert_eq!(said(&mut s), "22 Aralık 2026 için 1 koltuk. Yürüyüş 1.250,5 metre.");
    s.set("language fr").unwrap();
    assert!(said(&mut s).starts_with("One seat on"), "the first language stands in for one it doesn't have");
    assert!(!s.app().env().right_to_left);
    s.click("\"العربية\"").unwrap();
    assert!(s.app().env().right_to_left && s.app().env().language == "ar");
    assert!(said(&mut s).contains("ديسمبر"));
    s.click("\"English\"").unwrap();
    assert!(!s.app().env().right_to_left);
}

#[test]
fn a_calendar_has_the_names_and_the_first_day_of_the_language() {
    let mut s = tab("Fields");
    s.set("language tr").unwrap();
    s.click("#calendar").unwrap();
    // The first of the month was a Tuesday.
    let from_edge = |s: &mut Session, name: &str| (s.find(name).unwrap().rect.x0 - s.find("#days").unwrap().rect.x0) / 34.0;
    assert_eq!(from_edge(&mut s, "\"1 Aralık 2026\"").round(), 1.0, "weeks begin on a Monday");
    s.set("language en").unwrap();
    assert_eq!(from_edge(&mut s, "\"December 1, 2026\"").round(), 2.0, "and here on a Sunday");
}

#[test]
fn tabs_are_gone_through_closed_and_carried() {
    let mut s = tab("Rows");
    let shown = |s: &mut Session| s.find("#shown").unwrap().name;
    s.click("tab \"Recipes\"").unwrap();
    assert!(s.find("#open").unwrap().focused, "the keyboard goes to them as one");
    s.key("right").unwrap();
    assert_eq!(shown(&mut s), "Travel");
    s.key("end").unwrap();
    assert_eq!(shown(&mut s), "Notes");
    let (tab, all) = (s.find("tab \"Notes\"").unwrap(), s.find("#open").unwrap());
    assert!(all.rect.contains(tab.rect.center()) && tab.rect.x1 <= all.rect.x1, "it is scrolled into sight");
    let on = s.app().access_tree();
    let list = on.nodes.iter().find(|n| n.0.0 == all.id).unwrap();
    assert_eq!(list.1.active_descendant().map(|n| n.0), Some(tab.id));
    s.key("alt+left").unwrap();
    s.key("home").unwrap();
    s.step("carry tab \"Letters\" to tab \"Travel\"").unwrap();
    s.key("delete").unwrap();
    s.set("rtl").unwrap();
    let mut names: Vec<_> = s.nodes().into_iter().filter(|n| n.role == Role::Tab && n.parent == Some(all.id)).map(|n| n.name).collect();
    names.truncate(3);
    assert!(!names.contains(&"Letters".to_owned()), "{names:?}");
    let before = shown(&mut s);
    s.key("left").unwrap();
    assert_ne!(shown(&mut s), before);
}

#[test]
fn a_rows_button_is_seen_when_it_is_near_and_always_found() {
    let mut s = tab("Rows");
    let row = "list-item \"home/notes.md\"";
    let row = if s.find(row).is_ok() { row } else { "#home/notes.md" };
    let r = s.find(row).unwrap().rect;
    let button = s.nodes().into_iter().find(|n| n.name == "More" && n.rect.y0 >= r.y0).unwrap();
    assert!(button.waits && s.look().contains("seen when the pointer is near"));
    let middle = button.rect.center();
    let ink = |s: &mut Session| {
        let p = s.picture();
        let at = |x: f64, y: f64| p.rgba[(y as usize * usize::from(p.width) + x as usize) * 4];
        (-9..=9).map(|x| at(middle.x + f64::from(x), middle.y)).min().unwrap()
    };
    assert!(ink(&mut s) > 200, "nothing is drawn there");
    s.app().handle(Input::Move(Point::new(r.x0 + 20.0, r.center().y)));
    assert!(ink(&mut s) < 200, "the pointer is over its row");
    s.app().handle(Input::Down { at: middle, clicks: 1, mods: Mods::default() });
    s.app().handle(Input::Up(middle));
    s.app().handle(Input::Move(Point::new(600.0, 600.0)));
    assert!(ink(&mut s) < 200, "its menu is open");
    let menu = s.find("menu").unwrap().rect;
    assert!((menu.x1 - button.rect.x1).abs() < 1.0, "{menu:?} ends where the button does: {:?}", button.rect);
    s.key("escape").unwrap();
    s.set("touch").unwrap();
    assert!(!s.nodes().into_iter().any(|n| n.waits), "a finger is never near");
}

#[test]
fn a_path_is_cut_in_the_middle_and_said_whole() {
    let mut s = tab("Rows");
    let path = "home/pictures/holidays/a-long-walk-by-the-sea/evening.png";
    let line = s.find(&format!("label {path:?}")).unwrap();
    s.app().handle(Input::Move(line.rect.center()));
    s.step("wait 0.6").unwrap();
    assert_eq!(s.find("tooltip").unwrap().name, path);
    // One that fits has nothing more to say.
    let short = s.find("label \"home/notes.md\"").unwrap().rect.center();
    s.app().handle(Input::Move(short));
    s.step("wait 0.6").unwrap();
    assert!(s.find("tooltip").is_err());
}

#[test]
fn names_in_a_field_stand_in_boxes() {
    let mut s = tab("Rows");
    let r = s.find("#ask").unwrap().rect;
    let blue = |s: &mut Session| {
        let p = s.picture();
        let row = r.center().y as usize * usize::from(p.width);
        (r.x0 as usize..r.x1 as usize).filter(|x| p.rgba[(row + x) * 4 + 2] as i32 - i32::from(p.rgba[(row + x) * 4]) > 15).count()
    };
    let both = blue(&mut s);
    assert!(both > 60, "{both}");
    s.fill("#ask", "Look at @evening.png and nothing else").unwrap();
    let one = blue(&mut s);
    assert!(one > 30 && one < both, "{one} {both}");
    assert_eq!(s.find("#ask").unwrap().value.as_deref(), Some("Look at @evening.png and nothing else"));
    assert!(s.audit_everywhere().is_empty(), "{:#?}", s.audit_everywhere());
}

#[test]
fn it_is_reached_from_outside_its_window() {
    let mut s = tab("Keys");
    let on = |s: &mut Session, name: &str| s.nodes().iter().any(|n| n.role == Role::Tab && n.name == name && n.checked == Some(true));
    s.step("global primary+shift+alt+g").unwrap();
    assert!(on(&mut s, "Controls"));
    s.step("open gallery://charts").unwrap();
    assert!(on(&mut s, "Charts"));
    s.step("open").unwrap();
    assert!(on(&mut s, "Charts"), "started again with nothing to open");
    let e = s.step("global primary+x").unwrap_err();
    assert!(e.to_string().contains("primary+shift+alt+g"), "{e}");
}

#[test]
fn a_time_a_colour_and_a_part_that_opens() {
    let mut s = tab("Fields");
    let value = |s: &mut Session, name: &str| s.find(&format!("text-input \"{name}\"")).unwrap().value.unwrap();
    s.fill("text-input \"Time\"", "2:45 pm").unwrap();
    s.key("enter").unwrap();
    assert_eq!(value(&mut s, "Time"), "14:45");
    s.key("pagedown").unwrap();
    s.key("up").unwrap();
    assert_eq!(value(&mut s, "Time"), "13:46");
    s.fill("text-input \"Time\"", "later").unwrap();
    s.key("enter").unwrap();
    assert_eq!(value(&mut s, "Time"), "13:46", "what is no time changes nothing");
    s.fill("text-input \"Color\"", "#f80").unwrap();
    s.key("enter").unwrap();
    s.click("button \"Color, #ff8800\"").unwrap();
    s.step("put slider \"Blue\" = 128").unwrap();
    assert_eq!(value(&mut s, "Color"), "#ff8880");
    assert!(s.find("slider \"Red\"").is_ok(), "it stays open while a colour is looked for");
    // On the plane: all the way to grey and back, and the hue is still known.
    let hue = |s: &mut Session| s.find("slider \"Hue\"").unwrap().range.unwrap().value;
    s.step("put slider \"Hue\" = 120").unwrap();
    assert_eq!(value(&mut s, "Color"), "#80ff80");
    s.step("click #plane").unwrap();
    let plane = s.find("#plane").unwrap();
    s.step(&format!("drag #plane {} 10", -plane.rect.width())).unwrap();
    let grey = value(&mut s, "Color");
    assert_eq!((&grey[1..3], &grey[3..5]), (&grey[3..5], &grey[5..7]), "{grey}");
    assert_eq!(hue(&mut s), 120.0);
    s.step(&format!("drag #plane {} {}", plane.rect.width(), -plane.rect.height())).unwrap();
    assert_eq!(value(&mut s, "Color"), "#00ff00");
    s.key("down").unwrap();
    assert_eq!(value(&mut s, "Color"), "#00f200");
    let found = s.audit_everywhere();
    assert!(found.is_empty(), "{found:#?}");
    s.key("escape").unwrap();
    assert!(s.find("\"What is seldom needed waits here.\"").is_err());
    s.click("button \"More\"").unwrap();
    assert!(s.find("\"What is seldom needed waits here.\"").is_ok());
    assert_eq!(s.find("button \"More\"").unwrap().expanded, Some(true));
}

#[test]
fn what_changed_in_the_program_is_shown() {
    let mut s = tab("Code");
    let source = s.find("#code").unwrap().value.unwrap();
    s.step("click #code").unwrap();
    s.key("primary+a").unwrap();
    let new = source.replacen("return None;", "return Some(0);", 1);
    s.step("wait 0.1").unwrap();
    s.app().handle(Input::Paste(new));
    s.click("switch \"Changes\"").unwrap();
    let shown = s.find("#changes").unwrap().value.unwrap();
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines[4], "-         return None;", "{shown}");
    assert_eq!(lines[5], "+         return Some(0);", "{shown}");
    assert!(lines[0].starts_with('⋯') && lines.len() == 10, "{shown}");
    let found = s.audit_everywhere();
    assert!(found.is_empty(), "{found:#?}");
    // Side by side, the line that went stands at the height of the one that came.
    s.click("switch \"Side by side\"").unwrap();
    let old = s.find("\"        return None;\"").unwrap().rect;
    let new = s.find("\"        return Some(0);\"").unwrap().rect;
    assert!(old.y0 == new.y0 && old.x1 <= new.x0, "{old:?} {new:?}");
    let found = s.audit_everywhere();
    assert!(found.is_empty(), "{found:#?}");
    s.click("switch \"Changes\"").unwrap();
    assert!(s.find("#code").is_ok());
}

#[test]
fn a_clip_shows_what_the_steps_did() {
    let clip = || {
        let mut s = app();
        s.film();
        s.click("switch \"Keep in step\"").unwrap();
        s.click("tab \"Fields\"").unwrap();
        let last = s.picture();
        (s.clip().unwrap(), last, s.clip())
    };
    let (bytes, last, after) = clip();
    assert_eq!(bytes, clip().0, "the same steps give the same clip");
    assert!(after.is_none(), "it ended");
    // Put together again, its pictures lead to the last screen.
    let mut r = png::Decoder::new(std::io::Cursor::new(&bytes)).read_info().unwrap();
    let count = r.info().animation_control.unwrap().num_frames;
    assert!(count > 5, "the switch slides: {count}");
    let (w, mut seconds) = (usize::from(last.width) * 4, 0.0);
    let mut screen = vec![0; w * usize::from(last.height)];
    for _ in 0..count {
        let mut part = vec![0; screen.len()];
        r.next_frame(&mut part).unwrap();
        let f = *r.info().frame_control.as_ref().unwrap();
        seconds += f64::from(f.delay_num) / f64::from(f.delay_den);
        let wide = f.width as usize * 4;
        for (y, row) in part.chunks_exact(wide).take(f.height as usize).enumerate() {
            let at = (y + f.y_offset as usize) * w + f.x_offset as usize * 4;
            screen[at..at + wide].copy_from_slice(row);
        }
    }
    assert!((2.0..6.0).contains(&seconds), "{seconds}");
    let unlike = screen.as_chunks::<4>().0.iter().zip(last.rgba.as_chunks::<4>().0).filter(|(a, b)| a != b).count();
    assert!((50..600).contains(&unlike), "only the ring of the pointer is more: {unlike}");
}

#[test]
fn after_a_choice_the_caret_is_at_its_end() {
    let mut s = tab("Fields");
    s.click("#city").unwrap();
    s.type_text("am").unwrap();
    s.key("down").unwrap();
    s.key("enter").unwrap();
    s.type_text("!").unwrap();
    assert_eq!(s.find("#city").unwrap().value.as_deref(), Some("Amsterdam!"));
}

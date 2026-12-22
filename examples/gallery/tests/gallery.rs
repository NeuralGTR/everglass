use everglass::agent::Session;
use everglass::{Drive, Env, Fonts, Input, PaintMode, Point, Pointer, Runtime, Size, Vec2};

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
    s.app().handle(Input::Down { at, clicks: 1, shift: false });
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
    app.handle(Input::Down { at: Point::new(a.x0 + 1.0, a.center().y), clicks: 1, shift: false });
    app.handle(Input::Move(Point::new(b.x0 + 400.0, b.center().y)));
    app.handle(Input::Up(Point::new(b.x0 + 400.0, b.center().y)));
    s.key("primary+c").unwrap();
    assert!(s.copied().starts_with("Select from here\nText can"), "{}", s.copied());
    assert!(s.copied().ends_with("with one key."), "{}", s.copied());
    // A word, by pressing twice.
    let at = Point::new(b.x0 + 4.0, b.center().y);
    s.app().handle(Input::Down { at, clicks: 2, shift: false });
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
    for name in ["Controls", "Pictures", "Text", "Log"] {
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
        let all = [Input::Move(at), Input::Down { at, clicks: 1, shift: false }, Input::Up(at)];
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

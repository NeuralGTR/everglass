//! What an app says about its window, and what happens before it closes.

use everglass::prelude::*;
use everglass::{Point, Size};

#[derive(Default)]
struct Editor {
    unsaved: bool,
    asking: bool,
    full: bool,
}

#[derive(Clone)]
enum Msg {
    Write,
    Ask,
    Leave,
    Stay,
    Full,
}

impl App for Editor {
    type Msg = Msg;
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Write => self.unsaved = true,
            Msg::Ask => self.asking = true,
            Msg::Leave => cx.quit(),
            Msg::Stay => self.asking = false,
            Msg::Full => self.full = !self.full,
        }
    }
    fn first_window(&self) -> Window {
        let title = if self.unsaved { "Letter, not saved" } else { "Letter" };
        Window::new("", title, 640.0, 480.0).least(400.0, 300.0).full_screen(self.full)
    }
    fn closing(&self) -> Option<Msg> {
        self.unsaved.then_some(Msg::Ask)
    }
    fn view(&self, env: &Env) -> El<Msg> {
        let t = &env.theme;
        let page = col().p(20.0).gap(8.0).child(ui::button(t, "Write", Msg::Write)).child(ui::button(t, "Full screen", Msg::Full));
        let ask = || {
            let buttons = row().gap(8.0).child(ui::button(t, "Leave", Msg::Leave)).child(ui::button(t, "Stay", Msg::Stay));
            ui::dialog(t, "Leave without saving?", Msg::Stay, buttons)
        };
        stack().child(page).maybe(self.asking.then(ask))
    }
}

#[test]
fn an_app_can_ask_before_it_closes() {
    let mut s = everglass::test(Editor::default());
    assert!(s.step("close").unwrap_err().contains("end here"), "nothing to ask");
    s.click("\"Write\"").unwrap();
    s.step("close").unwrap();
    assert!(!s.ended() && s.find("dialog \"Leave without saving?\"").is_ok());
    s.click("\"Stay\"").unwrap();
    assert!(!s.ended() && s.find("dialog").is_err());
    s.step("close").unwrap();
    s.click("\"Leave\"").unwrap();
    assert!(s.ended());
}

#[test]
fn the_first_window_is_what_the_app_says() {
    let mut s = everglass::test(Editor::default());
    assert_eq!(s.app().env().size, Size::new(640.0, 480.0), "a test sees it as large as a person does");
    let w = s.app().first_window();
    assert_eq!((w.title.as_str(), w.least, w.full_screen), ("Letter", Size::new(400.0, 300.0), false));
    s.click("\"Write\"").unwrap();
    s.click("\"Full screen\"").unwrap();
    let w = s.app().first_window();
    assert_eq!((w.title.as_str(), w.full_screen), ("Letter, not saved", true));
    assert!(s.find("\"Write\"").unwrap().rect.contains(Point::new(30.0, 30.0)));
}

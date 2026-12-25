//! The picture of another program: it is shown as it comes, and what is pressed and typed on it goes back.

use std::cell::RefCell;
use std::rc::Rc;

use everglass::agent::Session;
use everglass::prelude::*;
use everglass::{Button, Feed, Frame, Input, KeyPlace, Order, Point, Rect, Vec2, WheelUnit};

#[derive(Clone, Debug, PartialEq)]
enum Msg {
    Leave,
    Saved,
    Dialog(bool),
    Off(bool),
    Ended(String),
}

struct Screen {
    live: Live,
    heard: Rc<RefCell<Vec<LiveEvent>>>,
    made: Rc<RefCell<usize>>,
    secret: bool,
    off: bool,
    dialog: bool,
    log: Vec<Msg>,
}

impl App for Screen {
    type Msg = Msg;
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match &m {
            Msg::Dialog(on) => self.dialog = *on,
            Msg::Off(off) => self.off = *off,
            Msg::Leave => cx.focus("other"),
            _ => {}
        }
        self.log.push(m);
    }
    fn key(&self, key: &Key, mods: Mods) -> Option<Msg> {
        if *key == Key::Char('o') && mods.ctrl {
            return Some(Msg::Off(true));
        }
        // The letter by itself would be a shortcut anywhere else.
        (*key == Key::Char('s') && (mods.primary() || mods == Mods::default())).then_some(Msg::Saved)
    }
    fn view(&self, env: &Env) -> El<Msg> {
        *self.made.borrow_mut() += 1;
        let heard = self.heard.clone();
        let mut page = live_view(&self.live)
            .key("page")
            .label("Page")
            .size(200.0, 100.0)
            .disabled(self.off)
            .on_key(|k, m| (*k == Key::Tab && m.ctrl).then_some(Msg::Leave))
            .on_live(move |e| {
                heard.borrow_mut().push(e.clone());
                if let LiveEvent::Ended(why) = e { Some(Msg::Ended(why)) } else { None }
            });
        if self.secret {
            page = page.secret();
        }
        let dialog = self.dialog.then(|| ui::dialog(&env.theme, "Sure?", Msg::Dialog(false), text("It is.")));
        let other = ui::button(&env.theme, "Other", Msg::Dialog(true)).key("other");
        stack().child(col().child(row().p(20.0).child(page)).child(row().child(other))).maybe(dialog)
    }
}

type Heard = Rc<RefCell<Vec<LiveEvent>>>;

fn open(secret: bool) -> (Session, Feed, Live, Heard, Rc<RefCell<usize>>) {
    let (live, feed) = Live::new();
    let (heard, made) = (Heard::default(), Rc::new(RefCell::new(0)));
    let app = Screen { live: live.clone(), heard: heard.clone(), made: made.clone(), secret, off: false, dialog: false, log: Vec::new() };
    let mut s = everglass::test(app);
    s.settle();
    (s, feed, live, heard, made)
}

fn colour(w: u32, h: u32, bgr: [u8; 3]) -> Frame {
    let one = [bgr[0], bgr[1], bgr[2], 0];
    Frame::pixels(w, h, w as usize * 4, Order::Bgra, &one.repeat((w * h) as usize)).unwrap()
}

fn take(h: &Heard) -> Vec<LiveEvent> {
    std::mem::take(&mut h.borrow_mut())
}

const NONE: Mods = Mods { shift: false, ctrl: false, alt: false, meta: false };

#[test]
fn it_hears_its_size_first_and_shows_only_the_newest_picture() {
    let (mut s, feed, live, heard, made) = open(false);
    let scale = s.app().env().scale;
    let size = LiveEvent::Size { width: (200.0 * scale) as u32, height: (100.0 * scale) as u32, scale };
    assert_eq!(take(&heard), [size]);
    let before = *made.borrow();
    s.app().take_redraw();
    for blue in 0..50 {
        assert!(feed.show(colour((200.0 * scale) as u32, (100.0 * scale) as u32, [blue, 0, 250])));
    }
    s.wait(0.05);
    assert!(s.app().take_redraw(), "a new picture is a reason to draw");
    assert_eq!((live.pictures(), *made.borrow()), (50, before), "no picture makes the view anew");
    let p = s.picture();
    let at = |x: f64, y: f64| {
        let k = ((y * scale) as usize * p.width as usize + (x * scale) as usize) * 4;
        [p.rgba[k], p.rgba[k + 1], p.rgba[k + 2]]
    };
    assert_eq!([at(21.0, 21.0), at(218.0, 118.0)], [[250, 0, 49]; 2]);
    // One of before the size changed is cut, or leaves room. It isn't stretched.
    feed.show(colour((50.0 * scale) as u32, (500.0 * scale) as u32, [0, 200, 0]));
    s.wait(0.05);
    let p = s.picture();
    let at = |x: f64, y: f64| p.rgba[((y * scale) as usize * p.width as usize + (x * scale) as usize) * 4 + 1] == 200;
    assert_eq!([at(68.0, 118.0), at(72.0, 60.0), at(30.0, 122.0)], [true, false, false]);
    s.app().take_redraw();
    s.wait(0.05);
    assert!(!s.app().take_redraw(), "nothing new, nothing to draw");
}

#[test]
fn a_press_a_wheel_and_a_drag_reach_it_in_its_own_places() {
    let (mut s, _feed, _, heard, made) = open(false);
    take(&heard);
    s.step("click-at #page 30 40").unwrap();
    let at = Point::new(30.0, 40.0);
    assert_eq!(
        take(&heard),
        [
            LiveEvent::Moved { at, mods: NONE },
            LiveEvent::Focus(true),
            LiveEvent::Pressed { at, button: Button::Main, clicks: 1, mods: NONE },
            LiveEvent::Released { at, button: Button::Main, clicks: 1, mods: NONE },
        ]
    );

    s.step("right-click #page").unwrap();
    s.step("middle-click #page").unwrap();
    let buttons: Vec<(Button, bool)> = take(&heard)
        .into_iter()
        .filter_map(|e| match e {
            LiveEvent::Pressed { button, .. } => Some((button, true)),
            LiveEvent::Released { button, .. } => Some((button, false)),
            _ => None,
        })
        .collect();
    assert_eq!(buttons, [(Button::Other, true), (Button::Other, false), (Button::Middle, true), (Button::Middle, false)]);

    for (forward, button) in [(false, Button::Back), (true, Button::Forward)] {
        let at = Point::new(30.0, 30.0);
        s.app().handle(Input::Side { at, forward, down: true });
        s.app().handle(Input::Side { at, forward, down: false });
        let at = Point::new(10.0, 10.0);
        assert_eq!(
            take(&heard),
            [LiveEvent::Pressed { at, button, clicks: 1, mods: NONE }, LiveEvent::Released { at, button, clicks: 1, mods: NONE },]
        );
    }

    s.scroll("#page", 30.0).unwrap();
    let by = Vec2::new(0.0, 30.0);
    assert!(take(&heard).iter().any(|e| matches!(e, LiveEvent::Wheel { by: b, unit: WheelUnit::Pixels, .. } if *b == by)));

    // A button that is held keeps the pointer, also outside.
    s.step("drag #page 300 0").unwrap();
    let e = take(&heard);
    let out = Point::new(400.0, 50.0);
    assert!(e.contains(&LiveEvent::Moved { at: out, mods: NONE }), "{e:?}");
    assert_eq!(e[e.len() - 2..], [LiveEvent::Released { at: out, button: Button::Main, clicks: 1, mods: NONE }, LiveEvent::Left]);
    // Without one it doesn't.
    let before = *made.borrow();
    s.app().handle(Input::Move(Point::new(30.0, 30.0)));
    s.app().handle(Input::Move(Point::new(300.0, 30.0)));
    s.app().handle(Input::Move(Point::new(310.0, 30.0)));
    assert_eq!(take(&heard), [LiveEvent::Moved { at: Point::new(10.0, 10.0), mods: NONE }, LiveEvent::Left]);
    assert_eq!(*made.borrow(), before, "no move makes the app's view anew");
}

#[test]
fn keys_go_down_and_up_and_letters_write() {
    let (mut s, _feed, _, heard, _) = open(false);
    let key = |key: Key, down, again, mods| {
        let code = match &key {
            Key::Char(c) => format!("Key{}", c.to_ascii_uppercase()),
            _ => "ArrowLeft".into(),
        };
        LiveEvent::Key { key, place: KeyPlace { code, keypad: false }, down, again, mods }
    };
    s.click("#page").unwrap();
    take(&heard);
    // This letter by itself is one of the app's shortcuts, but not where it may be written.
    s.key("s").unwrap();
    let c = Key::Char('s');
    assert_eq!(take(&heard), [key(c.clone(), true, false, NONE), LiveEvent::Text("s".into()), key(c, false, false, NONE)]);
    s.type_text("É").unwrap();
    assert!(take(&heard).contains(&LiveEvent::Text("É".into())));
    s.key("tab").unwrap();
    s.key("escape").unwrap();
    assert_eq!(take(&heard).len(), 4, "it keeps these for itself");
    // The app's own keys come first.
    s.key("primary+s").unwrap();
    assert_eq!(take(&heard), []);

    let shift = Mods { shift: true, ..NONE };
    s.app().handle(Input::Held(shift));
    s.app().handle(Input::Key { key: Key::Left, mods: shift });
    s.app().handle(Input::Key { key: Key::Left, mods: shift });
    s.app().handle(Input::KeyUp { key: Key::Left, mods: shift });
    s.app().handle(Input::KeyUp { key: Key::Left, mods: shift });
    s.app().handle(Input::Held(NONE));
    assert_eq!(
        take(&heard),
        [
            LiveEvent::Mods(shift),
            key(Key::Left, true, false, shift),
            key(Key::Left, true, true, shift),
            key(Key::Left, false, false, shift),
            LiveEvent::Mods(NONE),
        ]
    );

    // A Mac doesn't say when a key is let go that was pressed with Command.
    let meta = Mods { meta: true, ..NONE };
    s.app().handle(Input::Held(meta));
    s.app().handle(Input::Key { key: Key::Char('x'), mods: meta });
    s.app().handle(Input::Held(NONE));
    assert!(take(&heard).contains(&key(Key::Char('x'), false, false, NONE)));

    // The same number is there twice, and both can be held.
    let one = |code: &str, keypad| KeyPlace { code: code.into(), keypad };
    let (top, side) = (one("Digit1", false), one("Numpad1", true));
    for place in [&top, &side] {
        s.app().handle(Input::KeyPlace(place.clone()));
        s.app().handle(Input::Key { key: Key::Char('1'), mods: NONE });
    }
    s.app().handle(Input::KeyPlace(side.clone()));
    s.app().handle(Input::KeyUp { key: Key::Char('1'), mods: NONE });
    s.app().handle(Input::KeyPlace(top.clone()));
    s.app().handle(Input::KeyUp { key: Key::Char('1'), mods: NONE });
    let told = |place: &KeyPlace, down| LiveEvent::Key { key: Key::Char('1'), place: place.clone(), down, again: false, mods: NONE };
    assert_eq!(take(&heard), [told(&top, true), told(&side, true), told(&side, false), told(&top, false)]);

    // Another window comes to the front, and this one again.
    s.app().handle(Input::Front(false));
    s.app().handle(Input::Front(true));
    assert_eq!(take(&heard), [LiveEvent::Focus(false), LiveEvent::Focus(true)]);

    // The way out that the app gives.
    s.key("ctrl+tab").unwrap();
    assert_eq!(take(&heard), [LiveEvent::Focus(false)]);
    s.key("x").unwrap();
    assert_eq!(take(&heard), []);
}

#[test]
fn an_input_method_works_at_its_caret() {
    let (mut s, feed, _, heard, _) = open(false);
    s.click("#page").unwrap();
    take(&heard);
    assert!(s.app().takes_keys());
    assert_eq!(s.app().caret(), None, "nothing is written there");
    feed.caret(Some(Rect::new(10.0, 20.0, 12.0, 36.0)));
    assert_eq!(s.app().caret(), Some(Rect::new(30.0, 40.0, 32.0, 56.0)));
    // A caret can't be anywhere else than in the picture.
    feed.caret(Some(Rect::new(-1e300, 1e300, 5.0, 1e301)));
    assert_eq!(s.app().caret(), Some(Rect::new(20.0, 120.0, 25.0, 120.0)));
    s.app().handle(Input::Preedit { text: String::new(), selected: None });
    s.app().handle(Input::Preedit { text: "ni".into(), selected: None });
    s.app().handle(Input::Preedit { text: String::new(), selected: None });
    s.app().handle(Input::Text("你".into()));
    let c = |t: &str| LiveEvent::Composing { text: t.into(), selected: (t.len(), t.len()) };
    assert_eq!(take(&heard), [c("ni"), c(""), LiveEvent::Text("你".into())]);

    // What is selected never cuts a letter, whatever the system says.
    for (says, is) in [((0, 3), (0, 3)), ((4, 1), (0, 3)), ((3, 99), (3, 6))] {
        s.app().handle(Input::Preedit { text: "日本".into(), selected: Some(says) });
        assert_eq!(take(&heard), [LiveEvent::Composing { text: "日本".into(), selected: is }]);
    }
    s.app().handle(Input::Preedit { text: String::new(), selected: None });
    assert_eq!(take(&heard), [c("")], "it was called off");

    feed.point(Pointer::Text);
    s.step("point #page 5 5").unwrap();
    assert_eq!(s.app().pointer(), Pointer::Text);
}

#[test]
fn what_is_in_front_or_off_keeps_things_from_it() {
    let (mut s, _feed, _, heard, _) = open(false);
    s.click("#other").unwrap();
    take(&heard);
    let inside = Point::new(150.0, 100.0);
    s.app().handle(Input::Move(inside));
    s.app().handle(Input::Wheel { at: inside, by: Vec2::new(0.0, 9.0), unit: WheelUnit::Pixels });
    s.app().handle(Input::Middle { at: inside, down: true });
    s.app().handle(Input::Middle { at: inside, down: false });
    s.app().handle(Input::Down { at: inside, clicks: 1, mods: NONE });
    s.app().handle(Input::Up(inside));
    s.settle();
    assert!(!take(&heard).iter().any(|e| !matches!(e, LiveEvent::Moved { .. })), "that press only closed the dialog");
    s.click("#page").unwrap();
    assert!(!take(&heard).is_empty());
    s.step("key ctrl+o").unwrap();
    assert_eq!(take(&heard), [LiveEvent::Focus(false)], "it is off");
    assert!(s.click("#page").is_err());
    s.app().handle(Input::Down { at: Point::new(50.0, 50.0), clicks: 1, mods: NONE });
    s.app().handle(Input::Up(Point::new(50.0, 50.0)));
    s.key("a").unwrap();
    assert_eq!(take(&heard), []);
}

#[test]
fn the_app_hears_once_that_it_ended_and_a_new_one_starts_afresh() {
    let (mut s, feed, live, heard, _) = open(false);
    feed.show(colour(400, 200, [0, 0, 200]));
    s.click("#page").unwrap();
    take(&heard);
    drop(feed);
    s.wait(0.1);
    s.wait(0.1);
    assert_eq!(take(&heard), [LiveEvent::Ended("No more pictures come.".into())]);
    assert!(live.picture().is_some(), "the last picture stays");
    // Pressing what is dead harms no one.
    s.step("click-at #page 5 5").unwrap();
    s.key("a").unwrap();
}

#[test]
fn a_program_that_never_shows_anything_stops_no_one() {
    let (mut s, _feed, live, _, _) = open(false);
    let start = std::time::Instant::now();
    s.wait(0.2);
    s.click("#other").unwrap();
    s.picture();
    assert!(start.elapsed().as_secs() < 5);
    assert_eq!((live.pictures(), live.ended()), (0, None));
}

#[test]
fn agents_and_screen_readers_know_what_it_is_and_secrets_stay_covered() {
    for secret in [false, true] {
        let (mut s, feed, _, _, _) = open(secret);
        feed.show(colour(400, 200, [10, 20, 240]));
        feed.say("Three letters from Ada");
        s.wait(0.05);
        let look = s.look();
        assert!(look.contains("\"Page\"") && look.contains("picture of another program"), "{look}");
        assert_eq!(look.contains("Ada"), !secret, "{look}");
        let tree = format!("{:?}", s.app().access_tree());
        assert!(tree.contains("Page"));
        assert_eq!(tree.contains("Ada"), !secret);
        let shows = s.picture().rgba.as_chunks::<4>().0.contains(&[240, 20, 10, 255]);
        assert_eq!(shows, !secret);
        assert!(s.audit().is_empty(), "{:?}", s.audit());
        assert!(s.fill("#page", "x").is_err());
    }
}

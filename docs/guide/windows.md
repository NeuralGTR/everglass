# Several windows

`App::windows` lists the windows that are open besides the first. Each has a key, and `Env::window` tells the view which one it draws. The first one's key is empty. The app opens a window by listing it, and closes it by leaving it out. `App::closed` tells that the user wants to close one.

## A part for each window

Windows of the same kind are best a part of their own, with its own messages. `El::map` puts what a part looks like into the app, and `cx.part` what it does: timers, work, sounds and questions for files come back as the part's messages.

```rust
use everglass::prelude::*;

/// What one window has. It doesn't know that there are others.
#[derive(Default)]
struct Note {
    words: String,
    saved: bool,
}

#[derive(Clone)]
enum Do {
    Words(String),
    Save,
    Search,
}

impl Note {
    fn update(&mut self, m: Do, cx: &mut Cx<Do>) {
        match m {
            Do::Words(w) => {
                (self.words, self.saved) = (w, false);
                cx.after_quiet("save", 1.0, Do::Save);
            }
            Do::Save => self.saved = true,
            Do::Search => cx.focus("words"),
        }
    }
    fn view(&self) -> El<Do> {
        let state = if self.saved { "Saved" } else { "Not saved" };
        col().child(input(self.words.clone()).key("words").label("Words").on_input(Do::Words)).child(text(state))
    }
}

#[derive(Default)]
struct Notes {
    first: Note,
    second: Note,
}

#[derive(Clone)]
enum Msg {
    In(String, Do),
}

impl App for Notes {
    type Msg = Msg;
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        let Msg::In(window, m) = m;
        let note = if window.is_empty() { &mut self.first } else { &mut self.second };
        let of = window.clone();
        cx.in_window(window.clone(), |cx| cx.part(window, move |m| Msg::In(of.clone(), m), |cx| note.update(m, cx)));
    }
    fn windows(&self) -> Vec<Window> {
        vec![Window::new("second", "Second", 400.0, 300.0)]
    }
    fn key_in(&self, window: &str, key: &Key, mods: Mods) -> Option<Msg> {
        (mods.primary() && *key == Key::Char('f')).then(|| Msg::In(window.into(), Do::Search))
    }
    fn view(&self, env: &Env) -> El<Msg> {
        let note = if env.window.is_empty() { &self.first } else { &self.second };
        let of = env.window.clone();
        note.view().map(move |m| Msg::In(of.clone(), m))
    }
}

let mut s = everglass::test(Notes::default());
assert_eq!(s.windows(), ["", "second"]);
s.key("primary+f").unwrap();
s.step("type hello").unwrap();
s.wait(1.1);
assert!(s.find("\"Saved\"").is_ok());
s.step("window main").unwrap();
assert!(s.find("\"Not saved\"").is_ok());
```

The first argument of `cx.part` is its name. It keeps the keys of timers, work and sounds apart: `save` in the part `second` is `second/save` for the app. `cx.stop_part` stops all of them, for a window that was closed.

## Which window

- `cx.in_window(key, |cx| …)` makes `focus`, `reveal`, `reveal_row` and their `_as`, `insert`, `select`, `web`, `show` and `hide` go to that window. The app may have opened it in the same update. Without it they go to the window where the message came from, or to the first one for a timer, work and the like. `show` and `hide` then always mean the first.
- `cx.window()` says where the message came from, such as the window in front for a menu item. It is `None` for what comes from no window: a timer, work, a sound, the tray, an answer.
- `App::key_in` and `App::menus_in` get the window's key. Without them `App::key` and `App::menus` are asked for all.
- `App::closing` is only asked about the first window, and `App::closed` about the others. After `App::came_back`, `cx.window()` says which one is back.

On Windows and Linux only the first window draws the menu bar. The keys of its items work in all of them.

## Where a window is

`App::placed` tells where a window is and how large, once it stays there. Keep it, and give it to `Window::placed` at the next start:

```rust
use everglass::prelude::*;
use everglass::{Place, Point, Size};

let kept = Place { at: Some(Point::new(200.0, 120.0)), size: Size::new(900.0, 640.0), maximized: false };
let window = Window::new("second", "Second", 600.0, 400.0).placed(kept);
assert_eq!(window.size.width, 900.0);
```

- When the screen it was on is gone, it opens on one that is there.
- `at` is in the system's own measure. Give it back as it was told.
- For a window as large as the screen, `at` and `size` are what it goes back to.
- Wayland and phones don't tell where a window is, and choose the place themselves: `at` is `None`.
- A test moves the window in front with `s.place(…)`. The step `set size 900x640` tells the app too, without a place.

## In the place of the title bar

With `App::merged_title_bar` the app draws up to the top edge of its windows. Leave free what the window's buttons cover, and say what moves the window:

```rust
use everglass::prelude::*;

struct Mail;

impl App for Mail {
    type Msg = ();
    fn update(&mut self, _: (), _: &mut Cx<()>) {}
    fn merged_title_bar(&self) -> bool {
        true
    }
    fn view(&self, env: &Env) -> El<()> {
        let (start, end) = (env.title_room, env.title_end);
        let bar = row().key("bar").w_full().h(start.height.max(end.height).max(40.0) as f32).fixed().moves_window();
        let bar = bar.child(row().w(start.width as f32).fixed()).child(text("Mail")).child(spacer());
        col().w_full().child(bar.child(row().w(end.width as f32).fixed()))
    }
}

let mut s = everglass::test(Mail);
// As on Windows and Linux.
s.set("buttons").unwrap();
s.click("\"Maximize\"").unwrap();
assert_eq!(s.asked(), [everglass::Does::Zoom]);
```

- On macOS the system's buttons lie over the start, and `env.title_room` says how much they cover.
- With a top row that isn't as tall as in the system's own apps, 52, say so with `App::title_bar_height`: `Some(64.0)` has the buttons in the middle of 64, as far from the side as from the top, as the system has them, and `env.title_room` says what they cover there. It may be 28 to 100 points on the screen. With `App::zoom` the row grows and the buttons don't: 64 at 1.25 is 80 on the screen, with the buttons in the middle of those. Other systems don't ask, as Everglass draws the buttons there.
- On Windows and Linux the system draws no title bar then. Everglass draws the buttons at the end, over everything else, and `env.title_end` says how much they cover. Screen readers and agents find them like any other button. `App::window_buttons` has their names in another language.
- Moving the window is the system's own, so it snaps to the edges of the screen as other windows do. Two presses make it as large as the screen, or bring it back. The edges and corners change its size, and the other mouse button opens the system's menu for the window, but not on X11. A `context_menu` of your own comes first.
- In full screen there are no buttons, and both sizes are zero.
- Where Everglass draws the menu bar too, that is the title bar: it moves the window and has the buttons, and `env.title_end` is zero.
- Resting on the button for maximizing asks Windows 11 for its layouts, as on any other window.
- On Linux with Wayland Everglass draws a shadow around such a window, on desktops that can show one (`wp_viewporter`). It comes once the keyboard is in the window for the first time, and is away while the window is maximized or in full screen. A desktop that puts windows side by side may cut it off. With X11 there is none. There is no frame.

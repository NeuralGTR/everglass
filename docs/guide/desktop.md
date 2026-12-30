# Menus, the tray, going on without a window, and where the user is

## Menus

`App::menus` is the menu bar: the system's on macOS, drawn at the top of the window elsewhere. An item sends a message, or does what every app can do:

```rust
use everglass::prelude::*;

#[derive(Default)]
struct Mail {
    unread: usize,
}

#[derive(Clone)]
enum Msg {
    Hide,
    Show,
    Settings,
}

impl App for Mail {
    type Msg = Msg;
    fn update(&mut self, msg: Msg, cx: &mut Cx<Msg>) {
        match msg {
            Msg::Hide => cx.hide(),
            Msg::Show => cx.show(),
            Msg::Settings => {}
        }
    }
    fn menus(&self) -> Vec<Menu<Msg>> {
        let edit = Menu::new("Edit").item(Item::does(Does::Copy, "Copy")).item(Item::does(Does::Paste, "Paste"));
        vec![edit, Menu::new("Window").item(Item::does(Does::Minimize, "Minimize")).item(Item::does(Does::CloseWindow, "Close"))]
    }
    fn app_menu(&self) -> AppMenu<Msg> {
        let settings = Item::new("Settings…", Msg::Settings).keys("primary+,");
        AppMenu { items: vec![settings], version: Some("1.0".into()), ..AppMenu::default() }
    }
    fn tray(&self) -> Option<Tray<Msg>> {
        let dot = Image::from_rgba(1, 1, vec![0, 0, 0, 255])?;
        Some(Tray::new(dot, "Mail", Menu::new("Mail").item(Item::new("Open", Msg::Show))).shape())
    }
    fn badge(&self) -> Option<String> {
        (self.unread > 0).then(|| self.unread.to_string())
    }
    fn closing(&self) -> Option<Msg> {
        Some(Msg::Hide)
    }
    fn leaving(&self) -> Option<Msg> {
        None
    }
    fn view(&self, _: &Env) -> El<Msg> {
        text("No mail")
    }
}

let mut s = everglass::test(Mail::default());
s.step("close").unwrap();
assert!(s.hidden() && !s.ended());
s.step("tray Open").unwrap();
assert!(!s.hidden());
```

`Does` has undo, redo, cut, copy, paste, paste only the text (`PastePlain`), delete and select all for the field with the keyboard, reading the selected text or the field aloud and ending that (`Speak` and `StopSpeaking`, on macOS only), minimize, zoom, full screen, all windows to the front, close and quit. They have their usual keys, and the words are the app's.

`App::app_menu` is the menu with the app's name on macOS: the app's items come after About, and About, Services, Hide, Hide Others, Show All and Quit can be in the app's language. Elsewhere the items are the first menu, called `title`.

With `App::menu_bar_waits` the drawn bar stays away until Alt is pressed by itself. The keys of its items work without it.

## Everything larger

`App::zoom` says how many times larger than usual the app shows everything, from 0.5 to 3, as a browser does with its page. The app keeps the number and has the menu items for it. Text, lines and pictures are drawn as sharp as before, web pages grow too, and the view finds less room in `env.size`:

```rust
use everglass::prelude::*;

struct Page {
    zoom: f64,
}

impl App for Page {
    type Msg = f64;
    fn update(&mut self, zoom: f64, _: &mut Cx<f64>) {
        self.zoom = zoom;
    }
    fn zoom(&self) -> f64 {
        self.zoom
    }
    fn menus(&self) -> Vec<Menu<f64>> {
        let view = Menu::new("View")
            .item(Item::new("Actual Size", 1.0).keys("primary+0"))
            .item(Item::new("Zoom In", self.zoom * 1.2).keys("primary+="))
            .item(Item::new("Zoom Out", self.zoom / 1.2).keys("primary+-"));
        vec![view]
    }
    fn view(&self, env: &Env) -> El<f64> {
        text(format!("{:.0} wide", env.size.width))
    }
}

let mut s = everglass::test(Page { zoom: 1.0 });
let wide = s.app().env().size.width;
s.step("choose View > Zoom In").unwrap();
assert!((s.app().env().size.width - wide / 1.2).abs() < 0.01);
```

It is the same in all windows. A window's own size, its place and the system's buttons stay as they are. The size of text alone is the user's choice, `env.text_scale`.

## A sidebar that shows the desktop

On macOS a sidebar can let the desktop through, in the system's own material:

```rust
use everglass::prelude::*;

struct Mail;

impl App for Mail {
    type Msg = ();
    fn update(&mut self, _: (), _: &mut Cx<()>) {}
    fn shows_desktop(&self) -> bool {
        true
    }
    fn view(&self, env: &Env) -> El<()> {
        let t = &env.theme;
        let side = col().key("side").w(220.0).h_full().fill(t.surface).desktop_fill(t.surface.with_alpha(0.4));
        row().w_full().h_full().fill(t.background).child(side.child(text("Inbox"))).child(col().grow())
    }
}

let mut s = everglass::test(Mail);
s.set("desktop").unwrap();
assert!(s.audit().is_empty());
```

`desktop_fill` lies over the material, and `fill` is what is there instead everywhere else: on Windows and Linux, when the user asked macOS for less transparency, and in every picture. `env.desktop` says which it is. The material is light or dark as your theme is. The desktop can have any color, so the audit can't judge the words over it, and reads them on `fill`. Leave them enough contrast.

While something with `glass` lies over the sidebar, or the sidebar itself fades in or out, that part of the window is solid.

## Notifications

`cx.notify` shows one of the system's, with its usual sound. `cx.notify_then` also sends a message when it is pressed. `cx.notify_as` takes a `Notice`, which can be `quiet()`: it is shown without a sound. On Linux the system decides whether the others make one. Title and body are plain text on every system.

## Without a window

`App::closing` is asked when the window is closed, and `App::leaving` when the user quits from a menu, with its keys, or on macOS from the Dock or by logging out. Without `leaving`, both are the same. Above, closing hides the window and quitting ends the app.

After `cx.hide()` messages, timers, menus and the tray go on, and nothing is drawn. The window comes back with `cx.show()`, when an app with `one_copy` is started again, and on macOS with a click in the Dock. `cx.show()` also brings a window to the front that is minimized or behind others. The system may keep the app in front that the user is in.

Wayland can neither hide a window nor bring one to the front: there `cx.hide()` minimizes it, and the user brings it back. `cx.hide_or_quit()` ends the app there instead, which is what most users expect of a window they closed. The view finds `env.hides`.

`App::came_back` tells the app that the window is back, whoever brought it. What the system still says of a window that was just hidden, such as that it has the keyboard, doesn't count. macOS takes a moment to hide an app, so there the message comes a second after `cx.hide()` at the earliest, unless the app calls `cx.show()`. On Wayland it does, as no one can tell there whether a window can be seen: after `cx.hide()` the message comes with the next time the window gets the keyboard.

An app that calls `cx.hide()` in `App::start` begins without a window.

`App::badge` puts a few letters on the icon in the Dock. A tray icon is 18 points high in the menu bar of macOS, whatever the size of its picture, and a wide one keeps its shape: 36 pixels are sharp on every Mac. With `shape()` it is drawn by macOS in black or white, as the menu bar needs it. The letters and the shape do nothing elsewhere.

## Where the user is

`cx.locate` asks the system once where the user is, about to a kilometre. This needs the feature `location`:

```toml
everglass = { version = "0.2", features = ["location"] }
```

The system asks the user the first time, and not before you call it. So call it when they pressed something that says what it is for. One answer comes:

```rust
use everglass::prelude::*;

#[derive(Default)]
struct Weather {
    place: String,
}

#[derive(Clone)]
enum Msg {
    Detect,
    There(Located),
}

impl App for Weather {
    type Msg = Msg;
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Detect => cx.locate("weather", Msg::There),
            Msg::There(Located::Found { latitude, longitude }) => self.place = format!("{latitude:.2}, {longitude:.2}"),
            Msg::There(Located::Refused) => self.place = "You can type your city instead.".into(),
            Msg::There(Located::Failed(why)) => self.place = why,
        }
    }
    fn view(&self, env: &Env) -> El<Msg> {
        col().gap(8.0).child(ui::button(&env.theme, "Detect", Msg::Detect)).child(text(&self.place))
    }
}

let mut s = everglass::test(Weather::default());
s.click("\"Detect\"").unwrap();
s.step("locate 52.52 13.4").unwrap();
assert!(s.find("\"52.52, 13.40\"").is_ok());
```

It gives up about ten seconds after the user said yes. `cx.stop` with the same key drops the question. Without a window the system is never asked: a test or an agent answers with `locate 52.52 13.4`, `locate refused` or `locate failed`.

| | Who is asked | What a package needs |
|---|---|---|
| macOS | Core Location | the reason, below. Without a package the answer is `Failed` |
| Windows | Geolocator. Newer versions ask for each app, and the answer comes when the user gives it. Older ones have one switch for all desktop apps | nothing |
| Linux | the desktop's portal, which asks GeoClue. `Failed` where there is none | nothing in a Flatpak. A Snap needs the plug `desktop` |
| iOS, Android | no one yet: `Failed` | |

`everglass bundle` puts the reason where macOS looks for it, and gives a signed app the right to ask:

```toml
[package.metadata.everglass]
location = "To show the weather where you are."
```

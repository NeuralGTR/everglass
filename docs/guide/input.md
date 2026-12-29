# Input

## Pressing

`on_press` sends a message when an element is pressed with a mouse, a finger, the keyboard or a screen reader. That makes it a button to all of them. `disabled(true)` turns it off.

## Fields

The app keeps the text of a field, and gets every change:

```rust
use everglass::prelude::*;

#[derive(Default)]
struct Login {
    name: String,
    password: String,
    sent: bool,
}

#[derive(Clone)]
enum Msg {
    Name(String),
    Password(String),
    Send,
}

impl App for Login {
    type Msg = Msg;
    fn update(&mut self, msg: Msg, _: &mut Cx<Msg>) {
        match msg {
            // The app may change what was typed, or not take it.
            Msg::Name(s) => self.name = s.to_lowercase(),
            Msg::Password(s) => self.password = s,
            Msg::Send => self.sent = true,
        }
    }
    fn view(&self, env: &Env) -> El<Msg> {
        col()
            .gap(8.0)
            .child(input(&self.name).key("name").label("Name").autofocus().on_input(Msg::Name))
            .child(input(&self.password).key("password").label("Password").secret().on_input(Msg::Password).on_submit(Msg::Send))
            .child(ui::primary(&env.theme, "Sign in", Msg::Send).disabled(self.name.is_empty()))
            .maybe(self.sent.then(|| text("Welcome")))
    }
}

let mut s = everglass::test(Login::default());
s.type_text("Ada").unwrap();
assert_eq!(s.find("#name").unwrap().value.as_deref(), Some("ada"));
s.fill("#password", "correct horse").unwrap();
assert!(!s.look().contains("correct horse"));
s.key("enter").unwrap();
assert!(s.find("label \"Welcome\"").is_ok());
```

`secret` hides what is typed from the screen, and leaves it out of pictures, recordings and every text an agent gets. `multiline` makes a field with several lines. `ui::number`, `ui::combo`, `ui::DateField`, `ui::time` and `ui::color` are fields for numbers, choices, dates, times and colors.

`spelled` marks misspelled words once nothing was typed for a moment, and offers others in the menu of the other mouse button, with an item that teaches the word to the system's dictionary. It goes by the app's language; `spelled_in("de")` names another. The dictionary is the system's: macOS brings one, Windows has those of the languages that are installed there, Linux needs `aspell` or `hunspell` with the language, and phones have none here yet. A secret field is never looked at.

## Keys

`App::key` gets the keys that nothing on screen took. `primary` is Command on a Mac and Control elsewhere. A key in the menu bar works by itself:

```rust
use everglass::prelude::*;

#[derive(Default)]
struct Editor {
    saved: bool,
    closed: bool,
}

#[derive(Clone)]
enum Msg {
    Save,
    Close,
}

impl App for Editor {
    type Msg = Msg;
    fn update(&mut self, msg: Msg, _: &mut Cx<Msg>) {
        match msg {
            Msg::Save => self.saved = true,
            Msg::Close => self.closed = true,
        }
    }
    fn menus(&self) -> Vec<Menu<Msg>> {
        vec![Menu::new("File").item(Item::new("Save", Msg::Save).keys("primary+s"))]
    }
    fn key(&self, key: &Key, _: Mods) -> Option<Msg> {
        (*key == Key::Escape).then_some(Msg::Close)
    }
    fn view(&self, _: &Env) -> El<Msg> {
        col().maybe(self.saved.then(|| text("Saved"))).maybe(self.closed.then(|| text("Closed")))
    }
}

let mut s = everglass::test(Editor::default());
s.key("primary+s").unwrap();
s.key("escape").unwrap();
assert!(s.find("label \"Saved\"").is_ok() && s.find("label \"Closed\"").is_ok());
```

`on_key` on an element gets keys while the keyboard is in it. `App::global_keys` lists keys that work while another app is in front.

## Dragging, files and more

| for | use |
|---|---|
| moving something with the pointer | `on_drag` |
| where the pointer is over something, such as a chart of your own | `on_point`, in the places a `canvas` draws at. `on_point_in` also tells how large it is |
| a press anywhere else, without taking the keyboard from a field | `on_press_outside` |
| carrying something from one place to another | `carries` and `takes` |
| files let go over an element | `on_drop`, and `on_files_over` to show that it takes them |
| pasting files or pictures | `on_paste` |
| two fingers or the wheel to zoom | `on_zoom` |
| a menu for the right mouse button or a long press | `context_menu` |

`on_middle_press` is for the middle mouse button, such as closing a tab. Not everyone has one, so give another way too.

`on_double_press` is for two presses close after each other, such as giving a chat another name. The first does what `on_press` says, the second only this. There is nothing like it by touch and with the keyboard, so give another way too.

The menu of a text also has items for a link: opening its address and copying it, when it is one that a link opens: `https://`, `http://` or `mailto:`. On macOS it shows the selected words in the system's dictionary. Their words are in `App::text_menu`.

`on_press_with` is `on_press` for what depends on the keys that are held. `ui::Table` uses it to choose several rows, which the app keeps in a `ui::Chosen`.

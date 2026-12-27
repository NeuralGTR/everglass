# State and work that takes time

All state is in your app's value, and only `update` changes it. `update` and `view` must be quick, because nothing is drawn while they run. For everything else there is `Cx`, which `update` gets.

## Work on another thread

`spawn` runs a function on another thread and sends what it returns:

```rust
use everglass::prelude::*;

#[derive(Default)]
struct Sum {
    busy: bool,
    result: Option<u64>,
}

#[derive(Clone)]
enum Msg {
    Start,
    Done(u64),
}

impl App for Sum {
    type Msg = Msg;
    fn update(&mut self, msg: Msg, cx: &mut Cx<Msg>) {
        match msg {
            Msg::Start => {
                self.busy = true;
                cx.spawn(|| Msg::Done((1..=1_000_000).sum()));
            }
            Msg::Done(n) => {
                self.busy = false;
                self.result = Some(n);
            }
        }
    }
    fn view(&self, env: &Env) -> El<Msg> {
        col()
            .child(ui::button(&env.theme, "Add up", Msg::Start).disabled(self.busy))
            .maybe(self.result.map(|n| text(n.to_string()).key("result")))
    }
}

let mut s = everglass::test(Sum::default());
s.click("button \"Add up\"").unwrap();
s.step("until #result").unwrap();
assert_eq!(s.find("#result").unwrap().name, "500000500000");
```

- `work(key, ...)` is for work that sends several messages, such as an answer that arrives in pieces, or that can be stopped. Starting it again with the same key stops the one before. The work asks `stopped()` now and then and ends.
- `proxy` gives something that sends messages from any thread, for a server or a library with threads of its own. This is also how an async runtime such as Tokio is used: run it on its own thread and send its results.

## Timers

`after` sends a message once, `every` again and again until `stop`. `after_quiet` waits until nothing new came for a while, which suits searching while someone types:

```rust
use everglass::prelude::*;

#[derive(Default)]
struct Search {
    typed: String,
    searches: Vec<String>,
}

#[derive(Clone)]
enum Msg {
    Typed(String),
    Search,
}

impl App for Search {
    type Msg = Msg;
    fn update(&mut self, msg: Msg, cx: &mut Cx<Msg>) {
        match msg {
            Msg::Typed(s) => {
                self.typed = s;
                cx.after_quiet("search", 0.3, Msg::Search);
            }
            Msg::Search => self.searches.push(self.typed.clone()),
        }
    }
    fn view(&self, _: &Env) -> El<Msg> {
        col()
            .child(input(&self.typed).key("field").label("Search").on_input(Msg::Typed))
            .child(text(self.searches.join(", ")).key("searches"))
    }
}

let mut s = everglass::test(Search::default());
s.click("#field").unwrap();
s.type_text("a").unwrap();
s.type_text("b").unwrap();
s.wait(1.0);
assert_eq!(s.find("#searches").unwrap().name, "ab");
```

Without a window the clock only moves when you say so, so a test never waits for real.

## What is outside the app

`copy`, `open` (a link), `notify`, `ask_files`, `focus`, `reveal` and `quit` are on `Cx` too. `cx.notify_then(title, body, msg)` shows a notification and sends the message when the user presses it, also after a while; `cx.notify_as` can show one without a sound. For passwords and tokens use the system's own store, for example with the `keyring` crate. Never write them to a file.

`cx.reveal(key)` scrolls until an element can be seen, and `cx.reveal_row(key, row)` does so for a row of a list. `reveal_as` and `reveal_row_as` also say how:

```rust
use everglass::prelude::*;

fn go_to_message(cx: &mut Cx<()>, row: usize) {
    cx.reveal_row_as("messages", row, Reveal::new().middle().gliding());
}
fn go_to_tab(cx: &mut Cx<()>, tab: &str) {
    cx.reveal_as(tab, Reveal::new().middle_across());
}
```

`middle` puts it in the middle from top to bottom, `middle_across` from left to right. With `gliding` it moves there, unless the user wants less motion, and stops when they scroll.

## Parts with a state of their own

A larger part of the screen can be a value with its own messages, `update` and `view`. `El::map` turns its messages into those of the app:

```rust
use everglass::prelude::*;

#[derive(Default)]
struct Counter(i32);

impl Counter {
    fn view(&self, env: &Env, name: &str) -> El<i32> {
        row().child(ui::button(&env.theme, format!("More {name}"), 1)).child(text(format!("{} {name}", self.0)))
    }
}

#[derive(Default)]
struct Two {
    cats: Counter,
    dogs: Counter,
}

#[derive(Clone)]
enum Msg {
    Cats(i32),
    Dogs(i32),
}

impl App for Two {
    type Msg = Msg;
    fn update(&mut self, msg: Msg, _: &mut Cx<Msg>) {
        match msg {
            Msg::Cats(n) => self.cats.0 += n,
            Msg::Dogs(n) => self.dogs.0 += n,
        }
    }
    fn view(&self, env: &Env) -> El<Msg> {
        col().child(self.cats.view(env, "cats").map(Msg::Cats)).child(self.dogs.view(env, "dogs").map(Msg::Dogs))
    }
}

let mut s = everglass::test(Two::default());
s.click("button \"More dogs\"").unwrap();
assert!(s.find("label \"1 dogs\"").is_ok() && s.find("label \"0 cats\"").is_ok());
```

## A thousand parts of which one changes

Each change makes the whole view again. That costs about a microsecond for a small row, so it only matters with many hundreds of them. For a long list whose rows are as tall as each other, `list` makes only the ones in sight. For others there is `keep`: the element is only made again when what it is made of has changed.

```rust
use everglass::prelude::*;

struct Inbox(Vec<(u32, String, bool)>);

impl App for Inbox {
    type Msg = u32;
    fn update(&mut self, id: u32, _: &mut Cx<u32>) {
        self.0.iter_mut().filter(|m| m.0 == id).for_each(|m| m.2 = true);
    }
    fn view(&self, _: &Env) -> El<u32> {
        self.0.iter().fold(col().scroll(), |page, (id, title, read)| {
            page.keep(id.to_string(), (title, read), || {
                row().on_press(*id).child(text(title.clone())).maybe(read.then(|| text("read")))
            })
        })
    }
}

let mut s = everglass::test(Inbox((0..1000).map(|i| (i, format!("Letter {i}"), false)).collect()));
s.click("#3").unwrap();
assert!(s.find("label \"read\"").is_ok());
```

The first part is the key, the second is everything the third uses besides `env`. A debug build makes the element anyway and panics when something was left out, so a test finds it.

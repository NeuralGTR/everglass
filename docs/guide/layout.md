# Layout

Boxes go inside boxes. Sizes are in logical pixels, which are the same size to the eye on every screen.

| makes | what it does with its children |
|---|---|
| `row()` | beside each other, in the direction of reading |
| `col()` | below each other |
| `stack()` | on top of each other |
| `grid(columns)` | in columns that are as wide as each other |
| `grid_of(&[...])` | in columns whose widths you choose |

```rust
use everglass::prelude::*;

struct Page;

impl App for Page {
    type Msg = ();
    fn update(&mut self, _: (), _: &mut Cx<()>) {}
    fn view(&self, _: &Env) -> El<()> {
        row()
            .w_full()
            .h_full()
            .child(col().key("side").w(200.0).h_full())
            .child(col().key("main").grow().h_full())
    }
}

let mut s = everglass::test(Page);
s.set("size 800x600").unwrap();
assert_eq!(s.find("#side").unwrap().rect.width(), 200.0);
assert_eq!(s.find("#main").unwrap().rect.width(), 600.0);
```

## Sizes and room

- `w`, `h` and `size` fix a size. `min_w`, `max_w` and the like limit it. `w_full` and `h_full` take all there is.
- `grow` takes the room that is left. `share(2.0)` takes twice as much of it as `share(1.0)`. `fixed` keeps an element from getting smaller. Where there is too little room, `shrink(100.0)` with `min_w(0.0)` lets an element give way long before its neighbours do.
- `p`, `px`, `py`, `pt`, `pb`, `ps` and `pe` leave room inside. `s` and `e` are the start and the end in the direction of reading, so they change sides in Arabic.
- `gap` leaves room between children.
- `align` places children across the direction, `justify` along it, and `center` does both.
- `wrap` lets children go on in the next line.

## Phones, tablets and computers

`env.class()` says how much room there is. Decide with it, not with the kind of machine: a small window on a computer is as narrow as a phone.

```rust
use everglass::prelude::*;

struct Page;

impl App for Page {
    type Msg = ();
    fn update(&mut self, _: (), _: &mut Cx<()>) {}
    fn view(&self, env: &Env) -> El<()> {
        let wide = env.class() == SizeClass::Wide;
        row().child(text("The page")).maybe(wide.then(|| text("The side")))
    }
}

let mut s = everglass::test(Page);
s.set("size 1280x800").unwrap();
assert!(s.find("label \"The side\"").is_ok());
s.set("size 375x812").unwrap();
assert!(s.find("label \"The side\"").is_err());
```

## What doesn't fit

`scroll` makes a box that scrolls, and `scroll_x` one that scrolls sideways. A bar says how far while it scrolls, and goes a second later. Where the user asked macOS, Windows or GNOME to keep such bars, it stays, and `env.scroll_bars` says so. `no_bar` leaves it out. What `stays_at_start` in a box with `scroll_x` stays in sight there while the rest of its row goes by, such as the number of a row. For many rows use `list`, which makes only the rows that are seen, or `feed` when they differ in height:

```rust
use everglass::prelude::*;

struct Many;

impl App for Many {
    type Msg = ();
    fn update(&mut self, _: (), _: &mut Cx<()>) {}
    fn view(&self, _: &Env) -> El<()> {
        list(50_000, 32.0, |i| text(format!("Row {i}"))).key("rows").w_full().h_full()
    }
}

let mut s = everglass::test(Many);
s.scroll("#rows", 32.0 * 40_000.0).unwrap();
assert!(s.find("label \"Row 40000\"").is_ok());
```

A list needs a height: from `h`, `h_full` or `grow`.

A row that is scrolled away ends, and is made anew when it comes back. What the app keeps itself, such as the words of a field, isn't touched by that. A web page or the picture of another program is: name its row in `keep_rows`, and it stays built, in its place, while the rows between aren't. `on_rows` still tells only the rows that can be seen. Each kept row costs as much as one in sight, so name only those that need it.

```rust
use everglass::prelude::*;

struct Chat;

impl App for Chat {
    type Msg = ();
    fn update(&mut self, _: (), _: &mut Cx<()>) {}
    fn view(&self, _: &Env) -> El<()> {
        let row = |i: usize| match i {
            3 => web(Web::html("<p>A small app")).key("app").label("A small app").w_full().h(200.0),
            _ => text(format!("Message {i}")),
        };
        feed(5_000, 24.0, row).keep_rows([3]).key("chat").w_full().h_full()
    }
}

let mut s = everglass::test(Chat);
s.scroll("#chat", 10_000.0).unwrap();
assert!(s.find("#app").is_ok());
```

For code or a table that scrolls sideways, put a `col().w_content()` in the box with `scroll_x`. It is as wide as its widest line and never narrower than the box, so what fills the shorter lines reaches the end too. `no_wrap` keeps text from breaking.

In a column that doesn't stretch it, text that goes on in a second line is as wide as its longest line, so a bubble around it leaves no empty room at the end. With `wrap_wide` it takes all the width it may have as soon as it needs a second line, as in CSS.

## Over everything

`popup` opens a box beside an element and keeps it inside the window. With `popup_at_end` their ends are in line instead of their starts. With `popup_beside("key")` it opens beside a box around the element, and `popup_room` says how far away. With `popup_fits` it is no taller than the room above or below, and what scrolls in it gives way: for a long menu. `tooltip` shows words when the pointer rests. `ui::dialog` covers everything behind it and keeps the keyboard inside. `layer` lifts any element over the rest.

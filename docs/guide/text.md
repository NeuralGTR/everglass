# Text

`text` breaks into lines where there is no more room. `font_size`, `weight`, `bold`, `mono`, `line_height` and `letter_spacing` hold for that text. `color` also holds for everything inside an element. Large headings often look better with `letter_spacing(-0.6)`, which moves letters that many pixels closer together. With `even_figures` all figures are as wide, so that numbers under each other stand in columns, if the font has such figures. In `rich` text it holds for all of it, while a `Span` can be `bold` or have a `weight` of its own.

The user's own text size multiplies every size you give, so leave text room to grow: use `min_h` where you would write `h`.

## Parts that look different

`rich` takes several `Span`s, which break into lines together:

```rust
use everglass::prelude::*;

struct Words;

impl App for Words {
    type Msg = ();
    fn update(&mut self, _: (), _: &mut Cx<()>) {}
    fn view(&self, env: &Env) -> El<()> {
        rich(vec![
            Span::new("Press "),
            Span::new("Save").weight(500.0),
            Span::new(" or read "),
            Span::new("the manual").link("https://example.com/manual").color(env.theme.accent),
        ])
        .key("hint")
    }
}

let mut s = everglass::test(Words);
assert_eq!(s.find("#hint").unwrap().name, "Press Save or read the manual");
s.click("link \"the manual\"").unwrap();
assert_eq!(s.opened(), ["https://example.com/manual"]);
```

A link opens a web address in the user's browser and a `mailto:` in their mail program, and so does `cx.open`. Nothing else is opened, no file and no other program: `everglass::opens_outside` says whether an address is. A `mailto:` may fill in `to`, `cc`, `bcc`, `subject` and `body`; with anything else, such as a file to attach, it is refused. With `on_link` the app gets the address instead.

## The line under a link

A link has a line under it in the colour of its letters. `underline_color` gives the line another, and `hover_underline_color` one for while the pointer is over the link:

```rust
use everglass::prelude::*;

fn sentence(env: &Env) -> El<()> {
    let t = env.theme;
    let link = |s: Span| s.link("https://example.com/manual").color(t.text).underline_color(t.muted).hover_underline_color(t.text);
    rich(vec![Span::new("Read "), link(Span::new("the ")), link(Span::new("manual").bold()), Span::new(".")])
}
```

Parts with one address, one after the other, are one link and change as one, on all its lines. Give the colours to each part. Another link to the same address stays as it is, and the size of the text never changes.

## A drawing in a sentence

`Span::drawn` puts a drawing in the line, such as a formula or a small picture. It breaks into lines with the words. Give it a size, how much of it is below the line that letters stand on, and a label. The label is what is read out, copied and found:

```rust
use everglass::prelude::*;
use everglass::{Rect, Size};

struct Sum;

impl App for Sum {
    type Msg = ();
    fn update(&mut self, _: (), _: &mut Cx<()>) {}
    fn view(&self, _: &Env) -> El<()> {
        let square = Span::drawn("x squared", Size::new(14.0, 14.0), 2.0, |pen| {
            pen.stroke(&Rect::new(1.0, 1.0, 13.0, 13.0), 1.0, pen.color);
        });
        rich(vec![Span::new("Here "), square, Span::new(" is four.")]).key("sum")
    }
}

let mut s = everglass::test(Sum);
assert_eq!(s.find("#sum").unwrap().name, "Here x squared is four.");
```

It grows with the user's text size by itself. `pen.color` is the color of the words around it.

## Too long for its place

`truncate` ends a line with three dots. `cut(Cut::Middle)` takes the letters out of the middle, which suits paths. Give text that is cut a `tooltip` with all of it.

## Markdown and code

`ui::markdown(env, words)` shows Markdown as text that can be selected. It shows no HTML and no pictures yet.

`code` is an editor for code, with `numbers`, `indent` and a `highlight` that colours each line. Its lines don't wrap yet. `ui::Diff` shows what changed between two texts, with `view` in one column and with `side_by_side` in two. `lines` shows many lines, such as a log, of which only those that are seen are made.

## Several languages

Write what the app says in files in the format of [Project Fluent](https://projectfluent.org), and name the languages in `App::languages`. This needs the feature `languages`:

```bash
cargo add everglass --features languages
```


```rust
use everglass::prelude::*;
use everglass::Translations;

struct Hello(Translations);

impl App for Hello {
    type Msg = ();
    fn update(&mut self, _: (), _: &mut Cx<()>) {}
    fn languages(&self) -> Vec<String> {
        vec!["en".into(), "tr".into()]
    }
    fn view(&self, env: &Env) -> El<()> {
        text(self.0.of(env).say("hello")).key("hello")
    }
}

let words = Translations::new().add("en", "hello = Hello").unwrap().add("tr", "hello = Merhaba").unwrap();
let mut s = everglass::test(Hello(words));
assert_eq!(s.find("#hello").unwrap().name, "Hello");
s.set("language tr").unwrap();
assert_eq!(s.find("#hello").unwrap().name, "Merhaba");
```

`everglass::number`, `date` and `time` write values as the language does. In a language that is read from right to left, rows turn around by themselves.

# Text

`text` breaks into lines where there is no more room. `font_size`, `weight`, `bold`, `mono`, `color` and `line_height` hold for the element and everything in it.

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
            Span::new("Save").bold(),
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

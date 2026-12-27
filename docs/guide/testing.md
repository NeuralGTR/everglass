# Testing

`everglass::test(app)` gives you a `Session`: the app without a window, with a clock of its own and the same letters on every machine. It needs no screen and no graphics card. A test uses the app as a person would:

```rust
use everglass::prelude::*;

#[derive(Default)]
struct Counter(i32);

impl App for Counter {
    type Msg = i32;
    fn update(&mut self, by: i32, _: &mut Cx<i32>) {
        self.0 += by;
    }
    fn view(&self, env: &Env) -> El<i32> {
        row().p(16.0).gap(12.0).child(ui::button(&env.theme, "More", 1)).child(text(self.0.to_string()).key("count"))
    }
}

let mut s = everglass::test(Counter::default());
s.click("button \"More\"").unwrap();
assert_eq!(s.find("#count").unwrap().name, "1");

// Several steps, one in each line, as agents and recordings write them.
s.replay("click \"More\"\nclick \"More\"").unwrap();
assert_eq!(s.find("#count").unwrap().name, "3");

// What went wrong is said in words.
assert!(s.click("button \"Less\"").is_err());
```

An element is found by its key (`#count`), its name (`"More"`), or its role and its name (`button "More"`). A press goes to what is really on top at that place, so a button behind a dialog can't be pressed by a test either. [docs/agents.md](../agents.md) lists every step.

## Situations

`set` changes the screen: `size 375x812`, `dark`, `touch`, `text 1.5`, `language tr`, `rtl`. `audit_everywhere` goes through many of them and should find nothing. `overview` gives one picture of the screen in all of them, side by side; from the shell it is `--overview screens.png`.

## Spelling

A field with `spelled` marks nothing in a test, so that no test depends on the dictionary of a computer. Give the session one: `s.dictionary(|word, language| (word == "teh").then(|| vec!["the".into()]))`. After a moment, `s.wait(0.5)`, the marked words are in `s.find("#field")?.misspelled` and in what `look` prints. A word that is learned from the menu is only remembered by the app that is tested.

## Pictures

`png` gives a picture of the screen. The same steps make the same picture each time, so it can be compared with one you keep:

```rust
# use everglass::prelude::*;
# #[derive(Default)]
# struct Counter(i32);
# impl App for Counter {
#     type Msg = i32;
#     fn update(&mut self, by: i32, _: &mut Cx<i32>) { self.0 += by; }
#     fn view(&self, env: &Env) -> El<i32> { ui::button(&env.theme, self.0.to_string(), 1) }
# }
let picture = || everglass::test(Counter::default()).png();
assert_eq!(picture(), picture());
```

## Clips

`film` begins a moving picture and `clip` gives it, as a PNG that browsers play. On the command line it is `--clip`:

```bash
cargo run -- --do 'click "More"' --do 'click "More"' --clip more.png
```

The same steps give the same clip each time, and secrets are covered in it.

## From using it to a test

Start the app with `--record steps.txt`, use it, and close it. `--replay steps.txt` does the same again without a window, and `Session::as_test` writes the steps of a session as a Rust test. Neither holds what was typed into a `secret` field.

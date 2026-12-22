# Getting started

Install the command, make an app and run it:

```bash
cargo install everglass-cli
```

```bash
everglass new my-app
```

```bash
cd my-app && everglass dev
```

`everglass dev` builds and starts the app again when a file changes, on the screen you were on.

## The three parts of an app

An app is a value of your own, and implements `App`:

- **Msg** is everything that can happen to it.
- **update** changes the value when something happened.
- **view** says what the app looks like now. It is asked again after every message.

```rust
use everglass::prelude::*;

#[derive(Default)]
struct Shopping {
    draft: String,
    things: Vec<String>,
}

#[derive(Clone)]
enum Msg {
    Draft(String),
    Add,
    Remove(usize),
}

impl App for Shopping {
    type Msg = Msg;

    fn update(&mut self, msg: Msg, _: &mut Cx<Msg>) {
        match msg {
            Msg::Draft(s) => self.draft = s,
            Msg::Add if self.draft.is_empty() => {}
            Msg::Add => self.things.push(std::mem::take(&mut self.draft)),
            Msg::Remove(i) => drop(self.things.remove(i)),
        }
    }

    fn view(&self, env: &Env) -> El<Msg> {
        let t = &env.theme;
        let field = input(&self.draft)
            .key("draft")
            .label("What to buy")
            .on_input(Msg::Draft)
            .on_submit(Msg::Add)
            .grow()
            .p(10.0)
            .border(1.0, t.border)
            .radius(8.0);
        let things = self.things.iter().enumerate().map(|(i, name)| {
            row().gap(8.0).child(text(name).grow()).child(ui::button(t, format!("Remove {name}"), Msg::Remove(i)))
        });
        col().p(24.0).gap(12.0).child(row().gap(8.0).child(field).child(ui::primary(t, "Add", Msg::Add))).children(things)
    }
}

let mut s = everglass::test(Shopping::default());
s.fill("#draft", "Milk").unwrap();
s.key("enter").unwrap();
assert!(s.find("label \"Milk\"").is_ok());
s.click("button \"Remove Milk\"").unwrap();
assert!(s.find("label \"Milk\"").is_err());
```

The last lines use the app without a window. To open it in one, write this in `main`:

```rust,no_run
# use everglass::prelude::*;
# struct Shopping;
# impl App for Shopping {
#     type Msg = ();
#     fn update(&mut self, _: (), _: &mut Cx<()>) {}
#     fn view(&self, _: &Env) -> El<()> { col() }
# }
fn main() -> Result<(), Box<dyn std::error::Error>> {
    everglass::run("Shopping", Shopping)
}
```

## Elements

Everything on screen is an `El`. `row`, `col`, `text`, `input` and others make one, and its methods say what it looks like and does. `everglass::ui` has ready-made controls such as buttons, menus, tabs and dialogs. The gallery shows them all:

```bash
cargo run -p gallery
```

Give an element a `key` when it can move among others, when your code or a test has to name it, or when it keeps something of its own, such as where it is scrolled to.

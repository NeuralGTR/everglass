use std::path::Path;

const MAIN: &str = r##"fn main() -> Result<(), Box<dyn std::error::Error>> {
    everglass::run("NAME", LIB::Counter::default())
}
"##;

const LIB: &str = r##"use everglass::prelude::*;

#[derive(Default)]
pub struct Counter {
    count: i32,
}

#[derive(Clone)]
pub enum Msg {
    Add(i32),
}

impl App for Counter {
    type Msg = Msg;

    fn update(&mut self, msg: Msg, _: &mut Cx<Msg>) {
        match msg {
            Msg::Add(n) => self.count += n,
        }
    }

    fn view(&self, env: &Env) -> El<Msg> {
        let t = &env.theme;
        let buttons = row().gap(8.0).child(ui::button(t, "Less", Msg::Add(-1))).child(ui::primary(t, "More", Msg::Add(1)));
        col()
            .w_full()
            .h_full()
            .center()
            .gap(16.0)
            .child(text(self.count.to_string()).key("count").font_size(48.0).bold())
            .child(buttons)
    }
}
"##;

const TEST: &str = r##"#[test]
fn it_counts() {
    let mut s = everglass::test(LIB::Counter::default());
    s.click("button \"More\"").unwrap();
    assert_eq!(s.find("#count").unwrap().name, "1");
}

#[test]
fn it_looks_right_everywhere() {
    let found = everglass::test(LIB::Counter::default()).audit_everywhere();
    assert!(found.is_empty(), "{found:#?}");
}
"##;

const AGENTS: &str = "# Working on this app

It is made with Everglass. You can use it without a screen:

- `cargo run -- --look` prints the screen as text; `--do 'click \"More\"'` before it does something first.
- `cargo run -- --picture out.png` saves a picture.
- `cargo run -- --audit-everywhere` finds cut-off text, low contrast, small targets and more. Run it before you finish.
- `cargo run -- --agent` serves the running app over the Model Context Protocol.
- `cargo test` runs the tests, which use the app the same way.
";

/// The new app uses the framework of this command's own version, so what it writes fits what is downloaded.
fn manifest(name: &str) -> String {
    format!(
        "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\neverglass = \"{}\"\n\n[package.metadata.everglass]\nname = \"{name}\"\nid = \"com.example.{name}\"\n\n# Smaller and faster for the people who use it, and slower to build.\n[profile.release]\nlto = true\ncodegen-units = 1\nstrip = true\n",
        env!("CARGO_PKG_VERSION")
    )
}

pub fn new(name: &str) -> Result<(), String> {
    let plain = name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !plain {
        return Err("A name is small letters, digits and dashes, like my-app.".into());
    }
    let folder = Path::new(name);
    if folder.exists() {
        return Err(format!("There already is a {name} here."));
    }
    let lib = name.replace('-', "_");
    let fill = |s: &str| s.replace("NAME", name).replace("LIB", &lib);
    let files = [
        ("Cargo.toml", manifest(name)),
        ("src/main.rs", fill(MAIN)),
        ("src/lib.rs", LIB.to_owned()),
        ("tests/app.rs", fill(TEST)),
        ("AGENTS.md", AGENTS.to_owned()),
        (".gitignore", "/target\n".to_owned()),
    ];
    for (file, words) in files {
        let at = folder.join(file);
        let made = std::fs::create_dir_all(at.parent().unwrap_or(folder)).and_then(|()| std::fs::write(&at, words));
        made.map_err(|e| format!("{}: {e}", at.display()))?;
    }
    println!("Made {name}. Go on with:\n  cd {name}\n  everglass dev");
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_new_app_takes_the_published_version_that_fits_this_command() {
        let m = super::manifest("my-app");
        assert!(m.contains(&format!("\neverglass = \"{}\"\n", env!("CARGO_PKG_VERSION"))), "{m}");
        assert!(!m.contains("git"), "{m}");
    }
}

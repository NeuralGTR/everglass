//! Tabs that close and move, rows whose buttons come with the pointer, paths cut in the middle and marked words.

use everglass::prelude::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    On(usize),
    Close(usize),
    Move(usize, usize),
    Rename(usize),
    Remove(usize),
    Ask(String),
}

pub struct Rows {
    pub open: Vec<String>,
    pub on: usize,
    pub files: Vec<String>,
    pub said: String,
    ask: String,
}

impl Default for Rows {
    fn default() -> Self {
        let own = |s: &str| s.to_owned();
        Self {
            open: ["Letters", "Recipes", "Travel", "Garden", "Music", "Bills", "Photos", "Notes"].map(own).into(),
            on: 0,
            files: [
                "home/documents/letters/2026/december/to-the-garden-club.md",
                "home/pictures/holidays/a-long-walk-by-the-sea/evening.png",
                "home/notes.md",
            ]
            .map(own)
            .into(),
            said: String::new(),
            ask: own("Look at @evening.png and @notes.md please"),
        }
    }
}

/// The names in it that begin with an @ in a box of their own.
fn names(t: &Theme, words: &str) -> Vec<Span> {
    let chip = Chip { radius: 6.0, pad: (3.0, 2.0), ..Chip::new(t.accent.with_alpha(0.16)) };
    let part = |w: &str| if w.trim_end().len() > 1 && w.starts_with('@') { Span::new(w.trim_end()).chip_like(chip) } else { Span::new(w) };
    let mut out = Vec::new();
    for w in words.split_inclusive(' ') {
        let own = part(w);
        let rest = w[own.text.len()..].to_owned();
        out.push(own);
        out.extend((!rest.is_empty()).then(|| Span::new(rest)));
    }
    out
}

impl Rows {
    pub fn update(&mut self, m: Msg) {
        match m {
            Msg::On(i) => self.on = i,
            Msg::Close(i) => {
                self.open.remove(i);
                if self.on > i || self.on == self.open.len() {
                    self.on = self.on.saturating_sub(1);
                }
            }
            Msg::Move(from, to) => {
                let on = self.open[self.on].clone();
                let tab = self.open.remove(from);
                self.open.insert(to, tab);
                self.on = self.open.iter().position(|t| *t == on).unwrap_or_default();
            }
            Msg::Rename(i) => self.said = format!("Rename {}", self.files[i]),
            Msg::Remove(i) => {
                self.files.remove(i);
            }
            Msg::Ask(s) => self.ask = s,
        }
    }

    pub fn view(&self, env: &Env) -> El<Msg> {
        let t = env.theme;
        let tabs = ui::Tabs::new(self.open.iter().map(|n| (n.clone(), n.clone())), self.on, Msg::On);
        let tabs = tabs.on_close(Msg::Close).on_move(Msg::Move).view(env).key("open").p(4.0).max_w(460.0);
        let rows = self.files.iter().enumerate().map(|(i, path)| {
            let more = ui::icon_button(&t, Glyph::More.icon(), "More", Msg::Rename(i))
                .popup(Side::Below, move || {
                    ui::menu(&t).child(ui::menu_item(&t, "Rename", Msg::Rename(i))).child(ui::menu_item(&t, "Remove", Msg::Remove(i)))
                })
                .popup_at_end()
                .on_approach();
            row()
                .key(path.clone())
                .fixed()
                .gap(8.0)
                .ps(10.0)
                .radius(8.0)
                .role(Role::ListItem)
                .hover_fill(t.surface)
                .group()
                .child(text(path.clone()).cut(Cut::Middle).grow())
                .child(more)
        });
        let field = input(self.ask.clone()).key("ask").label("Ask").on_input(Msg::Ask).parts(move |s| names(&t, s));
        let field = field.fixed().target().min_h(36.0).p(9.0).radius(9.0).fill(t.raised).border(1.0, t.border);
        col()
            .key("page")
            .grow()
            .scroll()
            .align(Align::Stretch)
            .p(20.0)
            .gap(16.0)
            .child(tabs)
            .child(text(self.open.get(self.on).map_or("Nothing is open", |s| s)).key("shown"))
            .child(col().fixed().align(Align::Stretch).gap(2.0).max_w(360.0).key("files").role(Role::List).children(rows))
            .child(field.max_w(460.0))
            .maybe((!self.said.is_empty()).then(|| text(self.said.clone()).key("said")))
    }
}

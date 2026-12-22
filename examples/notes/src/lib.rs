//! Notes with a search field, a dialog and a private note: a small app that uses most of Everglass.

use everglass::prelude::*;

#[derive(Clone, Default)]
pub struct Note {
    id: u64,
    title: String,
    done: bool,
}

pub struct Notes {
    notes: Vec<Note>,
    next: u64,
    draft: String,
    pin: String,
    asking: Option<u64>,
}

impl Default for Notes {
    fn default() -> Self {
        let titles = ["Water the plants", "Call the bank about the card", "Book train tickets"];
        let notes = titles.iter().zip(1..).map(|(t, id)| Note { id, title: t.to_string(), done: id == 1 }).collect();
        Self { notes, next: 4, draft: String::new(), pin: String::new(), asking: None }
    }
}

#[derive(Clone)]
pub enum Msg {
    Draft(String),
    Pin(String),
    Add,
    Toggle(u64),
    Ask(u64),
    Delete,
    Keep,
}

impl App for Notes {
    type Msg = Msg;

    fn update(&mut self, msg: Msg, cx: &mut Cx<Msg>) {
        match msg {
            Msg::Draft(s) => self.draft = s,
            Msg::Pin(s) => self.pin = s,
            Msg::Add if self.draft.trim().is_empty() => {}
            Msg::Add => {
                self.notes.insert(0, Note { id: self.next, title: std::mem::take(&mut self.draft), done: false });
                self.next += 1;
                cx.focus("draft");
            }
            Msg::Toggle(id) => {
                if let Some(n) = self.notes.iter_mut().find(|n| n.id == id) {
                    n.done = !n.done;
                }
            }
            Msg::Ask(id) => self.asking = Some(id),
            Msg::Delete => {
                if let Some(id) = self.asking.take() {
                    self.notes.retain(|n| n.id != id);
                }
            }
            Msg::Keep => self.asking = None,
        }
    }

    fn view(&self, env: &Env) -> El<Msg> {
        let t = &env.theme;
        let phone = env.class() == SizeClass::Compact;
        let page = col()
            .w_full()
            .h_full()
            .align(Align::Stretch)
            .p(if phone { 16.0 } else { 32.0 })
            .gap(16.0)
            .child(text("Notes").font_size(28.0).bold().role(Role::Heading))
            .child(
                row()
                    .gap(8.0)
                    .align(Align::Stretch)
                    .child(
                        field(env, input(self.draft.clone()))
                            .key("draft")
                            .grow()
                            .placeholder("New note")
                            .on_input(Msg::Draft)
                            .on_submit(Msg::Add)
                            .autofocus(),
                    )
                    .child(button(env, "Add", Msg::Add).key("add").fill(t.accent).color(t.on_accent)),
            )
            .child(
                col()
                    .key("notes")
                    .role(Role::List)
                    .align(Align::Stretch)
                    .grow()
                    .scroll()
                    .gap(8.0)
                    .children(self.notes.iter().map(|n| note(env, n))),
            )
            .child(field(env, input(self.pin.clone())).key("pin").fixed().placeholder("PIN for private notes").on_input(Msg::Pin).secret());
        stack().w_full().h_full().child(page).maybe(self.asking.map(|id| self.dialog(env, id)))
    }
}

fn field(env: &Env, el: El<Msg>) -> El<Msg> {
    let t = &env.theme;
    el.px(12.0).py(11.0).min_h(46.0).radius(10.0).fill(t.raised).border(1.0, t.border).font_size(15.0)
}

fn button(env: &Env, label: &str, msg: Msg) -> El<Msg> {
    let t = &env.theme;
    row()
        .center()
        .fixed()
        .px(18.0)
        .min_h(46.0)
        .radius(10.0)
        .fill(t.surface)
        .motion(Spring::snappy())
        .on_press(msg)
        .child(text(label).weight(600.0))
}

fn note(env: &Env, n: &Note) -> El<Msg> {
    let t = &env.theme;
    let title = Span { strike: n.done, ..Span::new(&n.title) };
    row()
        .key(format!("note-{}", n.id))
        .role(Role::ListItem)
        .fixed()
        .gap(4.0)
        .px(8.0)
        .radius(12.0)
        .fill(t.raised)
        .border(1.0, t.border)
        .motion(Spring::smooth())
        .enter(Enter::from(0.0, -16.0))
        .child(
            row()
                .grow()
                .gap(12.0)
                .p(12.0)
                .min_h(46.0)
                .role(Role::CheckBox)
                .checked(n.done)
                .on_press(Msg::Toggle(n.id))
                .child(row().size(18.0, 18.0).radius(5.0).border(1.5, t.muted).when(n.done, |e| e.fill(t.accent)))
                .child(rich(vec![title]).grow().font_size(15.0).color(if n.done { t.muted } else { t.text })),
        )
        .child(
            row()
                .center()
                .fixed()
                .px(12.0)
                .min_h(46.0)
                .label(format!("Delete {}", n.title))
                .on_press(Msg::Ask(n.id))
                .child(text("Delete").color(t.danger)),
        )
}

impl Notes {
    fn dialog(&self, env: &Env, id: u64) -> El<Msg> {
        let t = &env.theme;
        let title = self.notes.iter().find(|n| n.id == id).map_or("", |n| &n.title);
        let ask = col()
            .key("dialog")
            .label("Delete this note?")
            .max_w(380.0)
            .align(Align::Stretch)
            .gap(12.0)
            .p(24.0)
            .radius(16.0)
            .fill(t.raised)
            .shadow(8.0, 32.0, Color::from_rgba8(0, 0, 0, 70))
            .motion(Spring::snappy())
            .enter(Enter::from(0.0, 12.0))
            .on_dismiss(Msg::Keep)
            .child(text("Delete this note?").font_size(18.0).bold())
            .child(text(format!("“{title}” will be gone for good.")).color(t.muted))
            .child(
                row()
                    .justify(Justify::End)
                    .gap(8.0)
                    .child(button(env, "Keep", Msg::Keep))
                    .child(button(env, "Delete", Msg::Delete).key("confirm").color(t.danger)),
            );
        row().layer().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().p(16.0).fill(Color::from_rgba8(0, 0, 0, 110)).child(ask)
    }
}

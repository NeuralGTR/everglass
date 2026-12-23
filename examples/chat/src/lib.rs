//! A chat with a long history and a reply that arrives word by word, beside a list of ten thousand chats.

use everglass::prelude::*;

pub struct Chat {
    draft: String,
    messages: Vec<(bool, String)>,
    /// Words of the reply that haven't arrived.
    coming: Vec<&'static str>,
    open: usize,
    drawer: bool,
}

const REPLY: &str = "Here is what I would do. First, keep the state of the app in one place, so every screen is drawn from the same facts. \
Then let messages change it, one at a time, so that what happened can be written down and played again. The screen follows from that, on a phone, \
in a window, or with no screen at all.";

impl Default for Chat {
    fn default() -> Self {
        let messages =
            (0..12)
                .map(|i| {
                    if i % 2 == 0 {
                        (true, format!("Question {}: how should this part work?", i / 2 + 1))
                    } else {
                        (false, REPLY.to_owned())
                    }
                })
                .collect();
        Self { draft: String::new(), messages, coming: Vec::new(), open: 0, drawer: false }
    }
}

#[derive(Clone)]
pub enum Msg {
    Draft(String),
    Send,
    Word,
    Stop,
    Open(usize),
    Drawer(bool),
}

impl App for Chat {
    type Msg = Msg;

    fn update(&mut self, msg: Msg, cx: &mut Cx<Msg>) {
        match msg {
            Msg::Draft(s) => self.draft = s,
            Msg::Send if self.draft.trim().is_empty() || !self.coming.is_empty() => {}
            Msg::Send => {
                self.messages.push((true, std::mem::take(&mut self.draft)));
                self.messages.push((false, String::new()));
                self.coming = REPLY.split_inclusive(' ').rev().collect();
                cx.after(0.2, Msg::Word);
            }
            Msg::Word => {
                if let (Some(w), Some(last)) = (self.coming.pop(), self.messages.last_mut()) {
                    last.1.push_str(w);
                    cx.after(0.03, Msg::Word);
                }
            }
            Msg::Stop => self.coming.clear(),
            Msg::Open(i) => {
                self.open = i;
                self.drawer = false;
            }
            Msg::Drawer(d) => self.drawer = d,
        }
    }

    fn key(&self, key: &Key, mods: Mods) -> Option<Msg> {
        (*key == Key::Char('b') && mods.primary()).then_some(Msg::Drawer(!self.drawer))
    }

    fn view(&self, env: &Env) -> El<Msg> {
        let t = env.theme;
        let phone = env.class() == SizeClass::Compact;
        let head = row()
            .fixed()
            .gap(8.0)
            .px(12.0)
            .min_h(56.0)
            .when(phone, |r| r.child(button(env, "Chats", Msg::Drawer(true))))
            .child(text(format!("Chat {}", self.open + 1)).bold().font_size(16.0).truncate().grow().role(Role::Heading));
        let messages = col()
            .key("messages")
            .role(Role::Log)
            .grow()
            .scroll()
            .stick_to_end()
            .align(Align::Stretch)
            .px(16.0)
            .py(16.0)
            .gap(16.0)
            .children(self.messages.iter().enumerate().map(|(i, (mine, words))| bubble(env, i, *mine, words)));
        let busy = !self.coming.is_empty();
        let write = row()
            .fixed()
            .align(Align::End)
            .gap(8.0)
            .p(12.0)
            .child(
                input(self.draft.clone())
                    .key("message")
                    .multiline()
                    .spelled()
                    .placeholder("Message")
                    .on_input(Msg::Draft)
                    .on_submit(Msg::Send)
                    .autofocus()
                    .grow()
                    .min_h(46.0)
                    .max_h(160.0)
                    .px(14.0)
                    .py(12.0)
                    .radius(14.0)
                    .fill(t.raised)
                    .border(1.0, t.border)
                    .font_size(15.0),
            )
            .child(if busy { button(env, "Stop", Msg::Stop) } else { button(env, "Send", Msg::Send).fill(t.accent).color(t.on_accent) });
        let main = col().grow().h_full().align(Align::Stretch).child(head).child(messages).child(write);
        let page = row().w_full().h_full().align(Align::Stretch).when(!phone, |r| r.child(self.chats(env))).child(main);
        stack().w_full().h_full().child(page).maybe((phone && self.drawer).then(|| {
            row()
                .layer()
                .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .align(Align::Stretch)
                .fill(Color::from_rgba8(0, 0, 0, 110))
                .child(
                    self.chats(env).label("Chats").motion(Spring::smooth()).enter(Enter::from(-280.0, 0.0)).on_dismiss(Msg::Drawer(false)),
                )
        }))
    }
}

impl Chat {
    fn chats(&self, env: &Env) -> El<Msg> {
        let t = env.theme;
        let open = self.open;
        let rows = list(10_000, 46.0, move |i| {
            row()
                .px(12.0)
                .radius(8.0)
                .role(Role::ListItem)
                .checked(i == open)
                .when(i == open, |r| r.fill(t.raised))
                .hover_fill(t.raised)
                .on_press(Msg::Open(i))
                .child(text(format!("Chat {}", i + 1)).truncate().grow())
        });
        col().key("sidebar").w(260.0).fixed().align(Align::Stretch).p(8.0).fill(t.surface).child(rows.key("chats").label("Chats").grow())
    }
}

fn button(env: &Env, label: &str, msg: Msg) -> El<Msg> {
    let t = env.theme;
    row()
        .center()
        .fixed()
        .px(18.0)
        .min_h(46.0)
        .radius(14.0)
        .fill(t.surface)
        .motion(Spring::snappy())
        .on_press(msg)
        .child(text(label).weight(600.0))
}

fn bubble(env: &Env, i: usize, mine: bool, words: &str) -> El<Msg> {
    let t = env.theme;
    let said = text(words).font_size(15.0).line_height(1.55);
    row()
        .key(format!("m{i}"))
        .fixed()
        .justify(if mine { Justify::End } else { Justify::Start })
        .motion(Spring::snappy())
        .enter(Enter::from(0.0, 14.0))
        .child(if mine { said.max_w(520.0).px(14.0).py(10.0).radius(14.0).fill(t.surface) } else { said.max_w(680.0) })
}

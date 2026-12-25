//! A small browser: one page, its address, and buttons to go back, forward and load again.

use everglass::prelude::*;
use everglass::{WebAt, ui};

pub struct Browser {
    /// The page it was sent to first.
    home: String,
    /// What is in the field.
    typed: String,
    at: WebAt,
    title: String,
    /// What went wrong, or was refused.
    note: Option<String>,
}

impl Default for Browser {
    fn default() -> Self {
        let home = "https://www.rust-lang.org/".to_owned();
        Self { typed: home.clone(), home, at: WebAt::default(), title: String::new(), note: None }
    }
}

#[derive(Clone)]
pub enum Msg {
    Typed(String),
    Go,
    Tell(WebDo),
    Page(WebEvent),
}

impl App for Browser {
    type Msg = Msg;

    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Typed(t) => self.typed = t,
            Msg::Go => {
                let typed = self.typed.trim();
                let url = if typed.contains("://") { typed.to_owned() } else { format!("https://{typed}") };
                self.note = None;
                cx.web("page", WebDo::Go(url));
                cx.focus("page");
            }
            Msg::Tell(what) => cx.web("page", what),
            Msg::Page(e) => match e {
                WebEvent::At(at) => {
                    if at.url != self.at.url {
                        self.typed.clone_from(&at.url);
                        self.note = None;
                    }
                    self.at = at;
                }
                WebEvent::Title(t) => self.title = t,
                // One page is all there is, so what wants a window goes there. The page is asked about like any other.
                WebEvent::Refused(WebAsk::Window(url)) => cx.web("page", WebDo::Go(url)),
                WebEvent::Refused(ask) => self.note = Some(format!("Refused: {ask:?}")),
                WebEvent::Failed(why) => self.note = Some(why),
                // Nothing else is asked for.
                _ => {}
            },
        }
    }

    fn view(&self, env: &Env) -> El<Msg> {
        let t = env.theme;
        let button = |label: &str, can: bool, what: WebDo| ui::button(&t, label, Msg::Tell(what)).disabled(!can);
        let bar = row()
            .p(8.0)
            .gap(8.0)
            .center()
            .wrap()
            .child(button("Back", self.at.back, WebDo::Back))
            .child(button("Forward", self.at.forward, WebDo::Forward))
            .child(if self.at.loading { button("Stop", true, WebDo::Stop) } else { button("Reload", true, WebDo::Reload) })
            .child(
                input(&self.typed)
                    .key("address")
                    .label("Address")
                    .grow()
                    .min_w(180.0)
                    .p(8.0)
                    .h(if env.touch { 44.0 } else { 36.0 })
                    .radius(8.0)
                    .fill(t.surface)
                    .on_input(Msg::Typed)
                    .on_submit(Msg::Go),
            );
        let page = Web::url(&self.home)
            .allow(|ask| matches!(ask, WebAsk::Go(url) | WebAsk::Frame(url) if url.starts_with("https://") || url.starts_with("http://")));
        col()
            .fill(t.background)
            .child(bar)
            .maybe(self.note.as_ref().map(|n| text(n).p(8.0).color(t.muted).key("note").live()))
            .child(web(page).key("page").label("Page").grow().on_web(Msg::Page))
    }

    fn prefers_x11(&self) -> bool {
        true
    }

    fn first_window(&self) -> Window {
        Window::new("", &self.title, 1000.0, 720.0)
    }
}

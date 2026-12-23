//! Records what you say and plays it back.

use everglass::prelude::*;

/// What the app is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Now {
    #[default]
    Nothing,
    /// The system may be asking the user.
    Asking,
    Listening,
    Playing,
    Held,
}

/// The app.
#[derive(Default)]
pub struct Voice {
    now: Now,
    heard: Vec<Sound>,
    trouble: Option<String>,
}

/// What happens in it.
#[derive(Clone, Debug)]
pub enum Msg {
    /// The user wants to record.
    Record,
    /// The user has said it all.
    Done,
    /// From the microphone.
    Heard(Heard),
    /// The user wants to hear it.
    Play,
    /// Hold it, or let it go on.
    Hold(bool),
    /// It was played.
    Played(Result<(), String>),
}

impl App for Voice {
    type Msg = Msg;

    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Record => {
                cx.stop("voice");
                (self.now, self.trouble) = (Now::Asking, None);
                self.heard.clear();
                cx.listen("voice", Msg::Heard);
            }
            Msg::Heard(Heard::Started) => self.now = Now::Listening,
            Msg::Heard(Heard::Sound(s)) => self.heard.push(s),
            Msg::Heard(Heard::Refused) => {
                (self.now, self.trouble) = (Now::Nothing, Some("Allow the microphone in the system's settings to record.".into()));
            }
            Msg::Heard(Heard::Failed(why)) => (self.now, self.trouble) = (Now::Nothing, Some(why)),
            Msg::Done => {
                cx.stop("voice");
                self.now = Now::Nothing;
            }
            Msg::Play => {
                cx.play("voice", Sound::join(&self.heard), Msg::Played);
                (self.now, self.trouble) = (Now::Playing, None);
            }
            Msg::Hold(yes) => {
                cx.pause("voice", yes);
                self.now = if yes { Now::Held } else { Now::Playing };
            }
            Msg::Played(r) => (self.now, self.trouble) = (Now::Nothing, r.err()),
        }
    }

    fn first_window(&self) -> Window {
        Window::new("", "Voice", 420.0, 260.0)
    }

    fn view(&self, env: &Env) -> El<Msg> {
        let t = &env.theme;
        let long = Sound::join(&self.heard).seconds();
        let record = match self.now {
            Now::Asking | Now::Listening => ui::button(t, "Stop", Msg::Done),
            _ => ui::button(t, "Record", Msg::Record),
        };
        let play = match self.now {
            Now::Playing => ui::button(t, "Pause", Msg::Hold(true)),
            Now::Held => ui::button(t, "Go on", Msg::Hold(false)),
            _ => ui::button(t, "Play", Msg::Play).disabled(self.now != Now::Nothing || self.heard.is_empty()),
        };
        let what = match self.now {
            Now::Nothing if self.heard.is_empty() => "Nothing recorded yet".into(),
            Now::Nothing => format!("{long:.1} seconds recorded"),
            Now::Asking => "Waiting for the microphone".into(),
            Now::Listening => format!("Listening, {long:.1} seconds"),
            Now::Playing => "Playing".into(),
            Now::Held => "Paused".into(),
        };
        let loud = self.heard.last().filter(|_| self.now == Now::Listening).map_or(0.0, |s| f64::from(s.loudness() * 4.0).min(1.0));
        col()
            .align(Align::Stretch)
            .p(24.0)
            .gap(16.0)
            .child(text(what).key("what").font_size(18.0))
            .child(ui::progress(t, "How loud it is", loud))
            .child(row().gap(8.0).child(record).child(play))
            .maybe(self.trouble.clone().map(|w| text(w).key("trouble").color(t.danger)))
    }
}

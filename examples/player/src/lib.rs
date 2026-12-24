//! A small video player: it opens MP4 files, plays, stops, goes elsewhere and gets louder and quieter.

use std::path::PathBuf;

use everglass::prelude::*;

/// Three seconds of getting brighter, with a tone, for when there is no file.
const CLIP: &[u8] = include_bytes!("../../../crates/everglass-video/tests/clip.mp4");

#[derive(Default)]
pub struct Player {
    /// A file to begin with.
    file: Option<PathBuf>,
    video: Option<Video>,
    plays: bool,
    at: f64,
    volume: f64,
    wrong: Option<String>,
}

#[derive(Clone)]
pub enum Msg {
    Open(Option<PathBuf>),
    Opened(Result<Video, String>),
    Plays(bool),
    Go(f64),
    Volume(f64),
    Video(VideoEvent),
}

impl Player {
    /// Opens this file, or a short clip of its own.
    pub fn with(file: Option<PathBuf>) -> Self {
        Self { file, ..Self::default() }
    }
}

impl App for Player {
    type Msg = Msg;

    fn start(&mut self, cx: &mut Cx<Msg>) {
        self.volume = 1.0;
        let file = self.file.take();
        cx.spawn(move || Msg::Opened(file.map_or_else(|| everglass::read_video(CLIP.to_vec()), everglass::open_video)));
    }

    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Open(None) => {}
            Msg::Open(Some(file)) => cx.spawn(move || Msg::Opened(everglass::open_video(file))),
            Msg::Opened(Ok(v)) => (self.video, self.plays, self.at, self.wrong) = (Some(v), false, 0.0, None),
            Msg::Opened(Err(why)) => self.wrong = Some(why),
            Msg::Plays(yes) => self.plays = yes,
            Msg::Go(to) => {
                self.at = to;
                cx.seek("video", to);
            }
            Msg::Volume(to) => self.volume = to,
            Msg::Video(VideoEvent::At(at)) => self.at = at,
            Msg::Video(VideoEvent::Over) => self.plays = false,
            Msg::Video(VideoEvent::Failed(why)) => (self.plays, self.wrong) = (false, Some(why)),
        }
    }

    fn view(&self, env: &Env) -> El<Msg> {
        let t = &env.theme;
        let long = self.video.as_ref().map_or(0.0, Video::seconds);
        let time = |s: f64| format!("{}:{:02}", s as u64 / 60, s as u64 % 60);
        let shown = self.video.as_ref().map(|v| {
            video(v)
                .key("video")
                .label("The video")
                .grow()
                .min_h(0.0)
                .w_full()
                .paused(!self.plays)
                .volume(self.volume as f32)
                .on_video(Msg::Video)
        });
        let play = if self.plays { ui::button(t, "Stop", Msg::Plays(false)) } else { ui::button(t, "Play", Msg::Plays(true)) };
        let there = self.video.is_some();
        let controls = row()
            .w_full()
            .gap(12.0)
            .align(Align::Center)
            .child(play.disabled(!there))
            .child(ui::slider(t, "Where it is", self.at, (0.0, long.max(0.1)), 0.1, Msg::Go).grow())
            .child(text(format!("{} of {}", time(self.at), time(long))).key("time"))
            .child(ui::slider(t, "Volume", self.volume, (0.0, 1.0), 0.05, Msg::Volume).w(110.0));
        col()
            .w_full()
            .h_full()
            .p(16.0)
            .gap(12.0)
            .fill(t.background)
            .on_drop(|files| Msg::Open(files.into_iter().next()))
            .maybe(shown)
            .maybe(self.wrong.as_ref().map(|w| text(w.clone()).color(t.danger).key("wrong")))
            .child(controls)
    }

    fn first_window(&self) -> Window {
        Window::new("", "Player", 720.0, 480.0)
    }
}

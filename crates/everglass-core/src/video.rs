use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::app::{App, Cx};
use crate::image::Image;
use crate::runtime::Runtime;
use crate::sound::{Sound, SoundTold};

/// Where a video's pictures and sound come from, in seconds from its start. The feature `video` has one for MP4 files; an
/// app can bring its own for anything else.
///
/// It is asked on the thread that draws, so it has to get its pictures ready on another one.
pub trait VideoSource: Send + Sync {
    /// How long it is.
    fn seconds(&self) -> f64;
    /// The picture at this moment, and until when it is shown. None while it isn't ready. With `wait` it takes the time it
    /// needs: that is for tests and pictures, where every moment has to look the same each time.
    ///
    /// Asked for a moment further ahead or back, it goes there.
    fn picture(&self, at: f64, wait: bool) -> Option<(Image, f64)>;
    /// The sound from this moment on, about as long as asked. None where there is none.
    fn sound(&self, from: f64, seconds: f64) -> Option<Sound>;
    /// Why it can't go on, when it can't.
    fn failed(&self) -> Option<String>;
}

/// A video, to show with [`video`](crate::video). Cheap to clone: keep it in the app's state. Its clones are one video, at
/// one moment; open it twice to show two moments of it.
#[derive(Clone)]
pub struct Video(Arc<Data>);

struct Data {
    id: u64,
    first: Image,
    source: Box<dyn VideoSource>,
}

impl PartialEq for Video {
    fn eq(&self, o: &Self) -> bool {
        self.0.id == o.0.id
    }
}

impl std::fmt::Debug for Video {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Video {} {:?} {:.1}s", self.0.id, self.0.first, self.seconds())
    }
}

impl Video {
    /// From a source of the app's own. It waits for the first picture.
    pub fn new(source: impl VideoSource + 'static) -> Result<Self, String> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let first = source.picture(0.0, true).map(|p| p.0);
        let first = first.ok_or_else(|| source.failed().unwrap_or_else(|| "The video has no pictures.".into()))?;
        Ok(Self(Arc::new(Data { id: NEXT.fetch_add(1, Ordering::Relaxed), first, source: Box::new(source) })))
    }

    /// How long it is.
    pub fn seconds(&self) -> f64 {
        self.0.source.seconds()
    }

    /// Its first picture.
    pub fn first(&self) -> &Image {
        &self.0.first
    }
}

/// What happened in a [`video`](crate::video).
#[derive(Clone, Debug, PartialEq)]
pub enum VideoEvent {
    /// Where it is, in seconds: a few times a second while it plays, and after it went elsewhere.
    At(f64),
    /// It came to its end and stands on its last picture. Going on from there starts it over.
    Over,
    /// It can't go on, and why.
    Failed(String),
}

/// Sound is asked for this long before it is heard.
const AHEAD: f64 = 1.0;
/// So long is a piece of it. The first is shorter, so that the pictures soon know how late the loudspeaker is.
const PIECE: f64 = 0.4;
const FIRST: f64 = 0.1;
/// Pictures and sound may be this far apart before the pictures follow.
const APART: f64 = 0.04;
/// How often the app is told where it is.
const TELL: f64 = 0.25;
/// When a picture isn't ready it is looked for again after so long.
const AGAIN: f64 = 0.004;

/// How the keys of the sounds of all videos in this window begin. No app has a key like that.
pub(crate) fn begin(window: &str) -> String {
    format!("\u{0}video {window}\u{0}")
}

/// A video that is on the screen of the app.
pub(crate) struct Playing {
    /// The element.
    id: u64,
    video: Video,
    at: f64,
    /// The picture that is shown and until when.
    shown: Option<(Image, f64)>,
    plays: bool,
    over: bool,
    failed: bool,
    told: Option<f64>,
    /// Up to where its sound was handed over, and each piece with where it ends.
    fed: f64,
    pieces: VecDeque<(u64, f64)>,
    /// The loudspeaker doesn't work.
    silent: bool,
    loud: f32,
}

impl Playing {
    fn key(&self, window: &str) -> String {
        format!("{}{}", begin(window), self.id)
    }

    /// The picture for now, when it is there and isn't the one that is shown.
    fn look(&mut self, wait: bool) -> bool {
        if self.shown.as_ref().is_some_and(|s| self.at < s.1 && !self.stale()) {
            return false;
        }
        let Some(next) = self.video.0.source.picture(self.at, wait) else { return false };
        let new = self.shown.as_ref().is_none_or(|s| s.0 != next.0);
        self.shown = Some(next);
        new
    }

    /// It went elsewhere, and what is shown is from before.
    fn stale(&self) -> bool {
        self.shown.as_ref().is_none_or(|s| s.1 == f64::NEG_INFINITY)
    }
}

impl<M> Cx<M> {
    /// Goes to this moment of the [`video`](crate::video) with this key, in seconds from its start.
    pub fn seek(&mut self, key: impl Into<String>, seconds: f64) {
        self.effects.push(crate::app::Effect::Seek(self.to.clone(), key.into(), seconds));
    }
}

impl<A: App> Runtime<A> {
    /// Every video on the screen goes on by so much, and those that left it stop.
    pub(crate) fn play_videos(&mut self, dt: f64) {
        if self.videos.is_empty() && self.moving.iter().all(|i| self.nodes[*i].el.video.is_none()) {
            return;
        }
        let window = self.env.window.clone();
        let on: Vec<(u64, usize)> =
            self.moving.iter().filter(|i| self.nodes[**i].el.video.is_some()).map(|i| (self.nodes[*i].id, *i)).collect();
        let (stay, gone) = std::mem::take(&mut self.videos)
            .into_iter()
            .partition::<Vec<_>, _>(|p| on.iter().any(|(id, i)| *id == p.id && self.nodes[*i].el.video.as_ref() == Some(&p.video)));
        self.videos = stay;
        for p in gone {
            self.shared.borrow_mut().sounds.stop(&p.key(&window));
        }
        for (id, i) in on {
            let el = &self.nodes[i].el;
            let Some(video) = el.video.clone() else { continue };
            let (plays, loud, repeats, tells) = (!el.paused, el.volume, el.repeats, el.on_video.clone());
            let k = self.videos.iter().position(|p| p.id == id).unwrap_or_else(|| {
                let shown = None;
                self.videos.push(Playing {
                    id,
                    video,
                    at: 0.0,
                    shown,
                    plays: false,
                    over: false,
                    failed: false,
                    told: None,
                    fed: 0.0,
                    pieces: VecDeque::new(),
                    silent: false,
                    loud: 1.0,
                });
                self.videos.len() - 1
            });
            let mut events = Vec::new();
            let p = &mut self.videos[k];
            let (key, long) = (p.key(&window), p.video.seconds());
            let mut s = self.shared.borrow_mut();
            if p.loud != loud {
                p.loud = loud;
                s.sounds.volume(&key, loud);
            }
            if plays != p.plays {
                p.plays = plays;
                if plays && p.over {
                    (p.at, p.over, p.fed, p.silent) = (0.0, false, 0.0, false);
                    p.shown = None;
                } else {
                    // What was to be heard by now is still in the loudspeaker.
                    s.sounds.hold(&key, !plays);
                }
            } else if plays && !p.over && !p.failed {
                p.at += dt;
            }
            if p.at >= long && !p.over && !p.failed {
                s.sounds.stop(&key);
                p.pieces.clear();
                if repeats && plays {
                    p.at %= long.max(0.001);
                    (p.fed, p.shown, p.silent) = (p.at, None, false);
                } else {
                    // Its last picture stays.
                    (p.at, p.over) = (long, true);
                    events.push(VideoEvent::At(long));
                    events.push(VideoEvent::Over);
                }
            }
            if !p.over {
                self.redraw |= p.look(self.patient);
            }
            if !p.failed
                && let Some(why) = p.video.0.source.failed()
            {
                p.failed = true;
                s.sounds.stop(&key);
                events.push(VideoEvent::Failed(why));
            }
            while plays && !p.over && !p.failed && !p.silent && p.fed < (p.at + AHEAD).min(long) {
                // Sound that has gone by isn't made up for.
                if p.fed < p.at - AHEAD {
                    p.fed = p.at;
                }
                let piece = if p.pieces.is_empty() { FIRST } else { PIECE };
                let Some(sound) = p.video.0.source.sound(p.fed, piece).filter(|s| s.seconds() > 0.0) else {
                    p.silent = true;
                    break;
                };
                p.fed += sound.seconds();
                p.pieces.push_back((s.sounds.feed(&key, sound, loud), p.fed));
            }
            if !p.over && p.told.is_none_or(|t| (p.at - t).abs() >= TELL) {
                p.told = Some(p.at);
                events.push(VideoEvent::At(p.at));
            }
            drop(s);
            if let Some(tells) = tells {
                events.into_iter().for_each(|e| self.send(tells(e)));
            }
        }
    }

    /// When a video wants to be looked at again.
    pub(crate) fn video_due(&self) -> Option<f64> {
        let due = |p: &Playing| {
            let waits = p.stale() || p.shown.as_ref().is_some_and(|s| s.1 <= p.at);
            if p.over || p.failed {
                return None;
            }
            if waits {
                return Some(AGAIN);
            }
            let next = p.shown.as_ref().map_or(AGAIN, |s| s.1 - p.at).min(p.video.seconds() - p.at);
            p.plays.then_some(next.max(0.0) + 0.0005)
        };
        self.videos.iter().filter_map(due).min_by(f64::total_cmp).map(|t| self.now + t)
    }

    /// The picture a video shows now.
    pub(crate) fn video_now(&self, id: u64) -> Option<&Image> {
        self.videos.iter().find(|p| p.id == id)?.shown.as_ref().map(|s| &s.0)
    }

    /// What everyone is told about a video: whether it plays, and where it is.
    pub(crate) fn video_said(&self, i: usize) -> Option<String> {
        let video = self.nodes[i].el.video.as_ref()?;
        let p = self.videos.iter().find(|p| p.id == self.nodes[i].id);
        let time = |s: f64| format!("{}:{:02}", s as u64 / 60, s as u64 % 60);
        let does = if p.is_some_and(|p| p.failed) {
            "failed"
        } else if p.is_some_and(|p| p.over) {
            "over"
        } else if self.nodes[i].el.paused {
            "paused"
        } else {
            "plays"
        };
        Some(format!("{does}, {} of {}", time(p.map_or(0.0, |p| p.at)), time(video.seconds())))
    }

    /// Goes where the app said, in the window that has the video.
    pub(crate) fn seek_videos(&mut self) {
        let me = self.env.window.clone();
        let mine = |to: &Option<String>| to.as_ref().is_none_or(|w| *w == me);
        let asked = self.take_effects(|e| match e {
            crate::app::Effect::Seek(to, key, at) if mine(&to) => Ok((key, at)),
            e => Err(e),
        });
        for (key, at) in asked {
            self.seek_video(&key, at);
        }
    }

    fn seek_video(&mut self, key: &str, seconds: f64) {
        self.refresh();
        let id = self.nodes.iter().find(|n| n.el.video.is_some() && n.el.key.as_deref() == Some(key)).map(|n| n.id);
        self.play_videos(0.0);
        let Some(p) = self.videos.iter_mut().find(|p| Some(p.id) == id) else { return };
        let to = if seconds.is_finite() { seconds.clamp(0.0, p.video.seconds()) } else { 0.0 };
        self.shared.borrow_mut().sounds.stop(&p.key(&self.env.window));
        // The picture of before is seen until the new one is ready.
        if let Some(s) = &mut p.shown {
            s.1 = f64::NEG_INFINITY;
        }
        (p.at, p.fed, p.over, p.silent, p.told) = (to, to, false, false, None);
        p.pieces.clear();
        self.redraw = true;
        self.play_videos(0.0);
    }

    /// A piece of a video's sound is over, which says how far it was really heard.
    pub(crate) fn video_heard(&mut self, id: u64, told: &SoundTold) {
        for p in &mut self.videos {
            let Some(k) = p.pieces.iter().position(|(n, _)| *n == id) else { continue };
            let (_, end) = p.pieces[k];
            p.pieces.drain(..=k);
            match told {
                SoundTold::Played if (p.at - end).abs() > APART && !p.over => p.at = end,
                // It goes on without sound.
                SoundTold::Failed(_) => p.silent = true,
                _ => {}
            }
        }
    }
}

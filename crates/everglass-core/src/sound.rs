use std::sync::Arc;

use crate::app::{App, Cx, Later};
use crate::live_sound::{LiveSound, Playing};
use crate::runtime::Runtime;

/// A piece of sound: how loud it is at each moment, from -1 to 1. Cheap to clone.
#[derive(Clone, PartialEq)]
pub struct Sound {
    rate: u32,
    channels: u16,
    /// One for each channel, then the next moment.
    samples: Arc<[f32]>,
}

impl std::fmt::Debug for Sound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Sound({:.2} s, {} Hz, {} channels)", self.seconds(), self.rate, self.channels)
    }
}

impl Sound {
    /// So many moments a second. With two channels the samples are left, right, left, right.
    pub fn new(rate: u32, channels: u16, samples: impl Into<Arc<[f32]>>) -> Self {
        Self { rate: rate.max(1), channels: channels.max(1), samples: samples.into() }
    }

    /// From whole numbers of 16 bits, as speech often comes.
    pub fn from_i16(rate: u32, channels: u16, samples: &[i16]) -> Self {
        Self::new(rate, channels, samples.iter().map(|s| f32::from(*s) / 32768.0).collect::<Vec<_>>())
    }

    /// From a WAV file that isn't compressed. For MP3 and the like, bring a decoder and use [`new`](Self::new).
    pub fn wav(bytes: &[u8]) -> Option<Self> {
        let (head, mut rest) = bytes.split_at_checked(12)?;
        if &head[..4] != b"RIFF" || &head[8..] != b"WAVE" {
            return None;
        }
        let mut how = None;
        loop {
            let (head, after) = rest.split_at_checked(8)?;
            let long = u32::from_le_bytes(head[4..].try_into().ok()?) as usize;
            // One that was still being written, or is cut off, has what it has.
            let part = &after[..long.min(after.len())];
            match &head[..4] {
                b"fmt " => {
                    let two = |at: usize| Some(u16::from_le_bytes(part.get(at..at + 2)?.try_into().ok()?));
                    let rate = u32::from_le_bytes(part.get(4..8)?.try_into().ok()?);
                    // The long form says further on what it is.
                    let kind = two(0).filter(|k| *k != 0xfffe).or_else(|| two(24))?;
                    how = Some((kind, two(2)?, rate, two(14)?));
                }
                b"data" => {
                    let (kind, channels, rate, bits) = how?;
                    if channels == 0 || rate == 0 {
                        return None;
                    }
                    let whole = |b: &[u8]| {
                        // The bytes that are there are the upper ones.
                        let mut all = [0; 4];
                        all[4 - b.len()..].copy_from_slice(b);
                        i32::from_le_bytes(all) as f32 / 2_147_483_648.0
                    };
                    let samples: Vec<f32> = match (kind, bits) {
                        (1, 8) => part.iter().map(|b| (f32::from(*b) - 128.0) / 128.0).collect(),
                        (1, 16 | 24 | 32) => part.chunks_exact(usize::from(bits / 8)).map(whole).collect(),
                        (3, 32) => part.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect(),
                        (3, 64) => part.as_chunks().0.iter().map(|b| f64::from_le_bytes(*b) as f32).collect(),
                        _ => return None,
                    };
                    return Some(Self::new(rate, channels, samples));
                }
                _ => {}
            }
            rest = after.get(long + long % 2..)?;
        }
    }

    /// As a WAV file with 16 bits, which most services for speech take.
    pub fn to_wav(&self) -> Vec<u8> {
        let long = self.samples.len() as u32 * 2;
        let wide = self.channels * 2;
        let mut out = Vec::with_capacity(44 + long as usize);
        out.extend(b"RIFF");
        out.extend((36 + long).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16_u32.to_le_bytes());
        out.extend([1, self.channels].map(u16::to_le_bytes).concat());
        out.extend([self.rate, self.rate * u32::from(wide)].map(u32::to_le_bytes).concat());
        out.extend([wide, 16].map(u16::to_le_bytes).concat());
        out.extend(b"data");
        out.extend(long.to_le_bytes());
        out.extend(self.samples.iter().flat_map(|s| ((s * 32768.0).round().clamp(-32768.0, 32767.0) as i16).to_le_bytes()));
        out
    }

    /// How many moments there are in a second.
    pub fn rate(&self) -> u32 {
        self.rate
    }
    /// How many channels it has: 1, or 2 for left and right.
    pub fn channels(&self) -> u16 {
        self.channels
    }
    /// All of it, channel by channel for each moment.
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }
    /// How long it is.
    pub fn seconds(&self) -> f64 {
        self.moments() as f64 / f64::from(self.rate)
    }
    fn moments(&self) -> usize {
        self.samples.len() / usize::from(self.channels)
    }

    /// How loud it is altogether, from 0 to 1: for a meter that moves while someone speaks.
    pub fn loudness(&self) -> f32 {
        let all: f32 = self.samples.iter().map(|s| s * s).sum();
        (all / self.samples.len().max(1) as f32).sqrt()
    }

    /// In one channel, with so many moments a second. Speech is often wanted at 16000.
    pub fn mono(&self, rate: u32) -> Self {
        let wide = usize::from(self.channels);
        let one: Vec<f32> = self.samples.chunks_exact(wide).map(|m| m.iter().sum::<f32>() / wide as f32).collect();
        let rate = rate.max(1);
        if rate == self.rate || one.is_empty() {
            return Self::new(self.rate, 1, one);
        }
        let step = f64::from(self.rate) / f64::from(rate);
        let count = (one.len() as f64 / step).round() as usize;
        let at = |t: f64| {
            let k = (t as usize).min(one.len() - 1);
            let next = one[(k + 1).min(one.len() - 1)];
            one[k] + (next - one[k]) * (t - k as f64) as f32
        };
        let out = (0..count).map(|n| {
            let from = n as f64 * step;
            if step <= 1.0 {
                return at(from);
            }
            // What lies between two moments is not left out, or high tones come back as low ones.
            let to = ((from + step) as usize).min(one.len());
            let part = &one[(from as usize).min(to.saturating_sub(1))..to];
            part.iter().sum::<f32>() / part.len() as f32
        });
        Self::new(rate, 1, out.collect::<Vec<_>>())
    }

    /// One after the other, such as all that was heard. They are taken to be of one kind, that of the first.
    pub fn join(parts: &[Self]) -> Self {
        let (rate, channels) = parts.first().map_or((48000, 1), |p| (p.rate, p.channels));
        Self::new(rate, channels, parts.iter().flat_map(|p| p.samples.iter().copied()).collect::<Vec<_>>())
    }
}

/// What comes from the microphone, after [`Cx::listen`].
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// It is on. This comes once the user has allowed it, which may take a while.
    Started,
    /// The next piece, about a twentieth of a second in one channel.
    Sound(Sound),
    /// The user or the system doesn't allow it. Nothing more comes.
    Refused,
    /// It doesn't work, and why. Nothing more comes.
    Failed(String),
}

/// What the app wants of the microphone and the loudspeaker, for whoever has them. Each piece and each listening has its
/// own number, which [`Drive::sound_told`](crate::Drive::sound_told) takes.
#[derive(Clone, Debug, PartialEq)]
pub enum SoundDo {
    /// Play this after what the same key still has to play.
    Play(u64, String, Sound),
    /// Play what this is fed. Tell that it was played once [`LiveSound::is_over`].
    PlayLive(u64, String, LiveSound),
    /// Hold what this key plays, or go on.
    Pause(String, bool),
    /// How loud this key plays from now on, from 0 to 1, until it is stopped.
    Volume(String, f32),
    /// Turn the microphone on. With true, what plays meanwhile is taken out of what it hears.
    Listen(u64, String, bool),
    /// Drop what has this key, sounds and listening.
    Stop(String),
}

/// What became of it.
#[derive(Clone, Debug, PartialEq)]
pub enum SoundTold {
    /// A piece was played to its end.
    Played,
    /// A piece couldn't be played, and why.
    Failed(String),
    /// The microphone.
    Heard(Heard),
}

/// What is going on with sound under one key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundNow {
    /// The key.
    pub key: String,
    /// It is the microphone.
    pub listens: bool,
    /// It is held.
    pub paused: bool,
}

type Hears<M> = Box<dyn Fn(Heard) -> M>;
type Then<M> = Box<dyn FnOnce(Result<(), String>) -> M>;

pub(crate) enum Ask<M> {
    Play(String, Sound, Then<M>),
    PlayLive(String, LiveSound),
    Pause(String, bool),
    Listen(String, bool, Hears<M>),
}

impl<M: 'static> Ask<M> {
    /// The same for the app that a part belongs to.
    pub fn map<N>(self, key: impl Fn(String) -> String, f: impl Fn(M) -> N + 'static) -> Ask<N> {
        match self {
            Ask::Play(k, sound, then) => Ask::Play(key(k), sound, Box::new(move |r| f(then(r)))),
            Ask::PlayLive(k, live) => Ask::PlayLive(key(k), live),
            Ask::Pause(k, yes) => Ask::Pause(key(k), yes),
            Ask::Listen(k, clear, heard) => Ask::Listen(key(k), clear, Box::new(move |h| f(heard(h)))),
        }
    }
}

enum Live<M> {
    Plays(Then<M>),
    Listens(Hears<M>),
    /// A piece of a video's sound.
    Video,
    /// What is fed while it plays.
    Fed(Playing),
}

/// What plays and listens, and who is told.
pub(crate) struct Sounds<M> {
    next: u64,
    live: Vec<(u64, String, Live<M>)>,
    paused: Vec<String>,
    todo: Vec<SoundDo>,
    /// What became of pieces of videos.
    pub videos: Vec<(u64, SoundTold)>,
}

impl<M> Default for Sounds<M> {
    fn default() -> Self {
        Self { next: 0, live: Vec::new(), paused: Vec::new(), todo: Vec::new(), videos: Vec::new() }
    }
}

impl<M> Sounds<M> {
    pub fn stop(&mut self, key: &str) {
        if self.live.iter().any(|l| l.1 == key) {
            self.live.retain(|l| l.1 != key);
            self.paused.retain(|k| k != key);
            self.todo.push(SoundDo::Stop(key.into()));
        }
    }

    pub fn stop_all(&mut self, begin: &str) {
        let keys: Vec<String> = self.live.iter().map(|l| l.1.clone()).filter(|k| k.starts_with(begin)).collect();
        keys.iter().for_each(|k| self.stop(k));
    }

    /// Hands over a piece of a video's sound. Gives its number.
    pub fn feed(&mut self, key: &str, sound: Sound, volume: f32) -> u64 {
        let id = self.next;
        self.next += 1;
        if volume != 1.0 && self.live.iter().all(|l| l.1 != key) {
            self.todo.push(SoundDo::Volume(key.into(), volume));
        }
        self.live.push((id, key.into(), Live::Video));
        self.todo.push(SoundDo::Play(id, key.into(), sound));
        id
    }

    pub fn volume(&mut self, key: &str, volume: f32) {
        if self.live.iter().any(|l| l.1 == key) {
            self.todo.push(SoundDo::Volume(key.into(), volume));
        }
    }

    /// Stops the videos of windows that are gone.
    pub fn stop_windows(&mut self, there: &[String]) {
        let stay: Vec<String> = there.iter().map(String::as_str).chain([""]).map(crate::video::begin).collect();
        let gone = |l: &(u64, String, Live<M>)| matches!(l.2, Live::Video) && !stay.iter().any(|b| l.1.starts_with(b));
        let keys: Vec<String> = self.live.iter().filter(|l| gone(l)).map(|l| l.1.clone()).collect();
        keys.iter().for_each(|k| self.stop(k));
    }

    /// Holds what this key plays, or lets it go on.
    pub fn hold(&mut self, key: &str, yes: bool) {
        let plays = self.live.iter().any(|l| l.1 == key && !matches!(l.2, Live::Listens(_)));
        if plays && yes != self.paused.iter().any(|k| k == key) {
            self.paused.retain(|k| *k != key);
            self.paused.extend(yes.then(|| key.to_owned()));
            self.todo.push(SoundDo::Pause(key.into(), yes));
        }
    }

    pub fn ask(&mut self, ask: Ask<M>) {
        let id = self.next;
        self.next += 1;
        match ask {
            Ask::Play(key, sound, then) => {
                if self.live.iter().any(|l| l.1 == key && matches!(l.2, Live::Listens(_) | Live::Fed(_))) {
                    self.stop(&key);
                }
                self.live.push((id, key.clone(), Live::Plays(then)));
                self.todo.push(SoundDo::Play(id, key, sound));
            }
            Ask::PlayLive(key, live) => {
                let plays = |l: &&(u64, String, Live<M>)| matches!(&l.2, Live::Fed(p) if p.plays(&live));
                let before = self.live.iter().find(plays).map(|l| l.1.clone());
                if before.as_ref() == Some(&key) {
                    return;
                }
                // First, so that what waits is kept when it only gets another key.
                let playing = live.clone().begin();
                before.iter().for_each(|k| self.stop(k));
                self.stop(&key);
                self.live.push((id, key.clone(), Live::Fed(playing)));
                self.todo.push(SoundDo::PlayLive(id, key, live));
            }
            Ask::Pause(key, yes) => self.hold(&key, yes),
            Ask::Listen(key, clear, hears) => {
                self.stop(&key);
                self.live.push((id, key.clone(), Live::Listens(hears)));
                self.todo.push(SoundDo::Listen(id, key, clear));
            }
        }
    }

    /// The message for the app, unless it stopped this in the meantime.
    fn told(&mut self, id: u64, told: SoundTold) -> Option<M> {
        let at = self.live.iter().position(|l| l.0 == id)?;
        if matches!(self.live[at].2, Live::Video) {
            let (_, key, _) = self.live.remove(at);
            if self.live.iter().all(|l| l.1 != key) {
                self.paused.retain(|k| *k != key);
            }
            self.videos.push((id, told));
            return None;
        }
        if matches!(self.live[at].2, Live::Fed(_)) {
            // The app has nothing to be told: whoever feeds it knows.
            let (_, key, _) = self.live.remove(at);
            self.paused.retain(|k| *k != key);
            return None;
        }
        let heard = match (told, &self.live[at].2) {
            (SoundTold::Heard(h), Live::Listens(_)) => h,
            (SoundTold::Failed(why), Live::Listens(_)) => Heard::Failed(why),
            (told @ (SoundTold::Played | SoundTold::Failed(_)), Live::Plays(_)) => {
                let (_, key, live) = self.live.remove(at);
                if self.live.iter().all(|l| l.1 != key) {
                    self.paused.retain(|k| *k != key);
                }
                let Live::Plays(then) = live else { return None };
                return Some(then(if let SoundTold::Failed(why) = told { Err(why) } else { Ok(()) }));
            }
            _ => return None,
        };
        let over = matches!(heard, Heard::Refused | Heard::Failed(_));
        let Live::Listens(hears) = &self.live[at].2 else { return None };
        let m = hears(heard);
        if over {
            self.live.remove(at);
        }
        Some(m)
    }

    fn now(&self) -> Vec<SoundNow> {
        let mut out: Vec<SoundNow> = Vec::new();
        // A video is told where it is seen.
        for (_, key, live) in self.live.iter().filter(|l| !matches!(l.2, Live::Video)) {
            if out.iter().all(|n| n.key != *key) {
                let listens = matches!(live, Live::Listens(_));
                out.push(SoundNow { key: key.clone(), listens, paused: self.paused.contains(key) });
            }
        }
        out
    }
}

impl<M: Send + 'static> Cx<M> {
    /// Plays a sound, after what was given with the same key before and hasn't been played yet: speech that comes in pieces
    /// goes on without a gap. Different keys play at the same time. `then` is told when this piece is over, or why it can't
    /// be played. What [`stop`](Self::stop) cuts off is not told.
    ///
    /// It needs the `sound` feature. Without a window nothing is heard, and a piece takes as long as it is on the app's clock.
    pub fn play(&mut self, key: impl Into<String>, sound: Sound, then: impl FnOnce(Result<(), String>) -> M + 'static) {
        self.later.push(Later::Sound(Ask::Play(key.into(), sound, Box::new(then))));
    }

    /// Plays what a [`SoundFeed`](crate::SoundFeed) is fed from any thread, such as the sound of another program, until
    /// [`stop`](Self::stop) or until the last clone of the feed is gone. It begins once a little waits, and so again after it
    /// ran dry. What played with this key before is cut off. One sound plays under one key: with another it goes on there.
    /// While it is held, the newest half second is kept.
    ///
    /// Nothing comes back to the app. Without a loudspeaker it is silent, and is heard once there is one. It needs the `sound`
    /// feature: without it, it is over at once.
    pub fn play_live(&mut self, key: impl Into<String>, live: &LiveSound) {
        self.later.push(Later::Sound(Ask::PlayLive(key.into(), live.clone())));
    }

    /// Holds what plays with this key, or lets it go on where it was.
    pub fn pause(&mut self, key: impl Into<String>, yes: bool) {
        self.later.push(Later::Sound(Ask::Pause(key.into(), yes)));
    }

    /// Turns the microphone on until [`stop`](Self::stop) with the same key. The system asks the user the first time, and not
    /// before this is called. Show that the app listens for as long as it does.
    ///
    /// It needs the `sound` feature. On macOS a packaged app has to say why it listens: `microphone` in its `Cargo.toml`.
    pub fn listen(&mut self, key: impl Into<String>, heard: impl Fn(Heard) -> M + 'static) {
        self.later.push(Later::Sound(Ask::Listen(key.into(), false, Box::new(heard))));
    }

    /// The same as [`listen`](Self::listen) for talking with someone: what the app plays meanwhile is taken out of what it
    /// hears, and so is steady noise. Without headphones the app would hear itself speak otherwise. It takes a second or two
    /// of playing to learn the room. For music, or whatever is to be kept as it sounds, use `listen`.
    pub fn converse(&mut self, key: impl Into<String>, heard: impl Fn(Heard) -> M + 'static) {
        self.later.push(Later::Sound(Ask::Listen(key.into(), true, Box::new(heard))));
    }
}

impl<A: App> Runtime<A> {
    pub(crate) fn sound_orders(&mut self) -> Vec<SoundDo> {
        std::mem::take(&mut self.shared.borrow_mut().sounds.todo)
    }

    pub(crate) fn sound_event(&mut self, id: u64, told: SoundTold) {
        let (m, videos) = {
            let mut s = self.shared.borrow_mut();
            (s.sounds.told(id, told), std::mem::take(&mut s.sounds.videos))
        };
        videos.iter().for_each(|(id, told)| self.video_heard(*id, told));
        if let Some(m) = m {
            self.send_from(None, m);
        }
    }

    pub(crate) fn sounds_now(&self) -> Vec<SoundNow> {
        self.shared.borrow().sounds.now()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wav_file_goes_there_and_back() {
        let s = Sound::new(8000, 2, vec![0.0, 0.5, -0.5, 1.0, -1.0, 0.25]);
        let back = Sound::wav(&s.to_wav()).unwrap();
        assert_eq!((back.rate(), back.channels(), back.samples().len()), (8000, 2, 6));
        assert!(back.samples().iter().zip(s.samples()).all(|(a, b)| (a - b).abs() < 0.0001), "{:?}", back.samples());
        // Cut off anywhere it is a shorter one or none, and never a crash.
        let whole = s.to_wav();
        for n in 0..whole.len() {
            Sound::wav(&whole[..n]);
        }
        assert_eq!(Sound::wav(&whole[..48]).unwrap().samples().len(), 2);
    }

    #[test]
    fn other_kinds_of_wav_are_read() {
        let file = |kind: u16, bits: u16, data: &[u8]| {
            let mut out = Sound::new(1000, 1, vec![]).to_wav();
            out[20..22].copy_from_slice(&kind.to_le_bytes());
            out[34..36].copy_from_slice(&bits.to_le_bytes());
            // Something else may stand before the sound.
            out.splice(36..36, *b"LIST\x01\0\0\0x\0");
            let at = out.len() - 4;
            out[at..].copy_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend(data);
            Sound::wav(&out).map(|s| s.samples().to_vec())
        };
        assert_eq!(file(1, 8, &[128, 0, 192]), Some(vec![0.0, -1.0, 0.5]));
        assert_eq!(file(1, 24, &[0, 0, 0x40, 0, 0, 0x80]), Some(vec![0.5, -1.0]));
        assert_eq!(file(3, 32, &0.25_f32.to_le_bytes()), Some(vec![0.25]));
        assert_eq!(file(2, 4, &[1]), None, "compressed");
        assert_eq!(Sound::wav(b"not a sound at all"), None);
    }

    #[test]
    fn another_rate_keeps_the_length_and_the_tone() {
        let tone = |hz: f32, rate: u32| {
            let s: Vec<f32> = (0..rate).flat_map(|n| [(n as f32 / rate as f32 * hz * std::f32::consts::TAU).sin(); 2]).collect();
            Sound::new(rate, 2, s)
        };
        let ups = |s: &Sound| s.samples().windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        for rate in [16000, 44100, 96000] {
            let s = tone(440.0, 48000).mono(rate);
            assert_eq!((s.rate(), s.channels()), (rate, 1));
            assert!((s.seconds() - 1.0).abs() < 0.001 && ups(&s).abs_diff(440) <= 1, "{rate}: {}", ups(&s));
            assert!((s.loudness() - 0.707).abs() < 0.02, "{rate}: {}", s.loudness());
        }
        // One too high for the new rate is made quiet.
        assert!(tone(15000.0, 48000).mono(16000).loudness() < 0.3);
        assert_eq!(Sound::new(48000, 1, vec![]).mono(16000).samples().len(), 0);
    }
}

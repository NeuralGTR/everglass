//! The loudspeaker and the microphone. A thread of its own has them: opening one can take a while, and no window waits for it.

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig};
use everglass_core::{Drive, Heard, LiveSound, Sound, SoundDo, SoundTold};

type Told = Sender<(u64, SoundTold)>;
type Hearsay = Receiver<(u64, SoundTold)>;

/// What the thread is told.
enum To {
    Do(SoundDo),
    /// The user answered whether the app may listen.
    Allowed(u64, String, bool, bool),
    /// The loudspeaker had nothing to play for a while.
    Idle,
    /// A live sound has something to play again, or has ended.
    Fed,
    /// The loudspeaker went away.
    Gone(String),
    /// A microphone went away.
    Deaf(u64, String),
}

/// The app's sounds. Nothing is opened before the app asks for the first.
pub struct Sounds {
    wake: Arc<dyn Fn() + Send + Sync>,
    thread: Option<(Sender<To>, Hearsay)>,
}

impl Sounds {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self { wake: Arc::new(wake), thread: None }
    }

    /// Tells the app what became of its sounds, and passes on what it asks for.
    pub fn follow(&mut self, app: &mut dyn Drive) {
        let told: Vec<_> = self.thread.iter().flat_map(|(_, told)| told.try_iter()).collect();
        told.into_iter().for_each(|(id, what)| app.sound_told(id, what));
        for what in app.take_sounds() {
            let (to, _) = self.thread.get_or_insert_with(|| {
                let ((to, todo), (tell, told)) = (channel(), channel());
                let (again, wake) = (to.clone(), self.wake.clone());
                std::thread::spawn(move || {
                    Desk {
                        to: again,
                        tell,
                        wake,
                        mix: Arc::default(),
                        speaker: None,
                        born: Instant::now(),
                        again: None,
                        ears: Vec::new(),
                        played: Default::default(),
                    }
                    .run(&todo)
                });
                (to, told)
            });
            // The thread runs as long as the app.
            let _ = to.send(To::Do(what));
        }
    }
}

/// How long no loudspeaker is looked for after there was none.
const LOOK_AGAIN: Duration = Duration::from_secs(2);

struct Piece {
    id: u64,
    sound: Sound,
    /// How far it is, in its own moments.
    at: f64,
}

struct Voice {
    key: String,
    paused: bool,
    pieces: VecDeque<Piece>,
    /// What is fed while it plays, in place of pieces.
    live: Option<(u64, LiveSound)>,
}

/// Everything that plays now.
#[derive(Default)]
struct Mix {
    voices: Vec<Voice>,
    /// How loud a key plays, where that isn't as it is.
    volumes: HashMap<String, f32>,
    /// For so many moments there was nothing to play.
    quiet: usize,
}

impl Mix {
    /// Adds up what plays, for a loudspeaker with so many moments a second. `now` is in seconds. Gives what is over.
    fn fill(&mut self, out: &mut [f32], channels: usize, rate: u32, now: f64) -> Vec<u64> {
        out.fill(0.0);
        let mut over = Vec::new();
        let mut any = false;
        for v in self.voices.iter_mut().filter(|v| !v.paused) {
            let volume = self.volumes.get(&v.key).copied().unwrap_or(1.0);
            if let Some((_, live)) = &v.live {
                any |= live.mix(out, channels, rate, volume, now);
                continue;
            }
            for moment in out.chunks_mut(channels) {
                // What ends within a moment goes on in the next piece.
                while let Some(p) = v.pieces.front().filter(|p| p.at >= (p.sound.samples().len() / usize::from(p.sound.channels())) as f64)
                {
                    over.push(p.id);
                    v.pieces.pop_front();
                }
                let Some(p) = v.pieces.front_mut() else { break };
                let (all, wide) = (p.sound.samples(), usize::from(p.sound.channels()));
                let (k, part) = (p.at as usize, p.at.fract() as f32);
                for (c, o) in moment.iter_mut().enumerate() {
                    let here = |k: usize| {
                        if channels == 1 {
                            return all[k * wide..(k + 1) * wide].iter().sum::<f32>() / wide as f32;
                        }
                        // One channel is heard on both sides, and more than two ears get nothing.
                        if wide == 1 && c < 2 { all[k] } else { all.get(k * wide + c).filter(|_| c < wide).copied().unwrap_or(0.0) }
                    };
                    let next = if (k + 2) * wide <= all.len() { here(k + 1) } else { here(k) };
                    *o += (here(k) * (1.0 - part) + next * part) * volume;
                }
                p.at += f64::from(p.sound.rate()) / f64::from(rate);
            }
        }
        over.extend(self.ended());
        self.voices.retain(|v| v.live.is_some() || !v.pieces.is_empty());
        any |= self.voices.iter().any(|v| !v.paused && v.live.is_none());
        self.quiet = if any { 0 } else { self.quiet + out.len() / channels };
        out.iter_mut().for_each(|o| *o = o.clamp(-1.0, 1.0));
        over
    }

    /// Takes out the live sounds that are over, and gives their numbers.
    fn ended(&mut self) -> Vec<u64> {
        let mut out = Vec::new();
        self.voices.retain(|v| match &v.live {
            Some((id, live)) if live.is_over() => {
                out.push(*id);
                false
            }
            _ => true,
        });
        out
    }

    /// Whether there is nothing to play. Then the next piece of any live sound that isn't held wakes the thread.
    fn rests(&self) -> bool {
        let mut all = true;
        // Each is asked, also after one that doesn't rest: each has to know.
        for v in self.voices.iter().filter(|v| !v.paused) {
            all &= v.live.as_ref().is_some_and(|l| l.1.rest());
        }
        all
    }

    /// Takes out all pieces, which can't be played. Live sounds stay, and what they have now is dropped.
    fn give_up(&mut self) -> Vec<u64> {
        let left = self.voices.iter().flat_map(|v| v.pieces.iter().map(|p| p.id)).collect();
        self.voices.retain(|v| v.live.is_some());
        self.forget();
        left
    }

    /// Nothing that waited before there was a loudspeaker is heard later.
    fn forget(&self) {
        self.voices.iter().filter_map(|v| v.live.as_ref()).for_each(|l| l.1.clear());
    }
}

fn lock(mix: &Mutex<Mix>) -> MutexGuard<'_, Mix> {
    mix.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the thread has.
struct Desk {
    to: Sender<To>,
    tell: Told,
    wake: Arc<dyn Fn() + Send + Sync>,
    mix: Arc<Mutex<Mix>>,
    speaker: Option<Stream>,
    /// What the time is counted from.
    born: Instant,
    /// When a loudspeaker may be looked for again, after there was none.
    again: Option<Instant>,
    /// Each microphone that is on or waits for the user, with its number and key.
    ears: Vec<(u64, String, Option<Stream>)>,
    /// What the loudspeaker played, for a microphone that is not to hear it.
    played: crate::echo::Shared,
}

impl Desk {
    fn run(mut self, todo: &Receiver<To>) {
        loop {
            let what = match self.again {
                None => todo.recv().ok(),
                Some(at) => match todo.recv_timeout(at.saturating_duration_since(Instant::now())) {
                    Err(RecvTimeoutError::Timeout) => {
                        // The next piece looks for one. As long as none comes, no one does.
                        self.again = None;
                        lock(&self.mix).forget();
                        self.fed();
                        continue;
                    }
                    what => what.ok(),
                },
            };
            let Some(what) = what else { return };
            match what {
                To::Do(SoundDo::Play(id, key, sound)) => {
                    let piece = Piece { id, sound, at: 0.0 };
                    let mut mix = lock(&self.mix);
                    mix.quiet = 0;
                    match mix.voices.iter_mut().find(|v| v.key == key) {
                        Some(v) => v.pieces.push_back(piece),
                        None => mix.voices.push(Voice { key, paused: false, pieces: [piece].into(), live: None }),
                    }
                    drop(mix);
                    self.speak();
                }
                To::Do(SoundDo::PlayLive(id, key, live)) => {
                    let to = self.to.clone();
                    // The thread runs as long as the app.
                    live.on_fed(move || drop(to.send(To::Fed)));
                    lock(&self.mix).voices.push(Voice { key, paused: false, pieces: VecDeque::new(), live: Some((id, live)) });
                    self.fed();
                }
                To::Fed => self.fed(),
                To::Do(SoundDo::Pause(key, yes)) => {
                    lock(&self.mix).voices.iter_mut().filter(|v| v.key == key).for_each(|v| v.paused = yes);
                    if !yes {
                        self.speak();
                    }
                }
                To::Do(SoundDo::Volume(key, volume)) => _ = lock(&self.mix).volumes.insert(key, volume),
                To::Do(SoundDo::Stop(key)) => {
                    let mut mix = lock(&self.mix);
                    mix.voices.retain(|v| v.key != key);
                    mix.volumes.remove(&key);
                    drop(mix);
                    self.ears.retain(|e| e.1 != key);
                }
                To::Do(SoundDo::Listen(id, key, clear)) => {
                    self.ears.push((id, key.clone(), None));
                    let to = self.to.clone();
                    // Whoever is gone by then doesn't need the answer.
                    match allow(move |yes| drop(to.send(To::Allowed(id, key.clone(), clear, yes)))) {
                        Ok(()) => {}
                        Err(why) => self.deaf(id, Heard::Failed(why)),
                    }
                }
                To::Allowed(id, _, _, false) => self.deaf(id, Heard::Refused),
                To::Allowed(id, key, clear, true) => {
                    // The app may have stopped it while the user was asked.
                    if let Some(at) = self.ears.iter().position(|e| e.0 == id && e.1 == key) {
                        match self.listen(id, clear) {
                            Ok(ear) => self.ears[at].2 = Some(ear),
                            Err(e) if e.kind() == ErrorKind::PermissionDenied => self.deaf(id, Heard::Refused),
                            Err(e) => self.deaf(id, Heard::Failed(e.to_string())),
                        }
                    }
                }
                To::Idle => {
                    let mix = lock(&self.mix);
                    if mix.quiet > 0 && mix.rests() {
                        drop(mix);
                        self.speak_no_more();
                    }
                }
                To::Gone(why) => {
                    self.speak_no_more();
                    // Another one may be there: headphones were pulled out.
                    let mix = lock(&self.mix);
                    let any = mix.voices.iter().any(|v| v.live.is_none()) || !mix.rests();
                    drop(mix);
                    if any {
                        self.speak_or(&why);
                    }
                }
                To::Deaf(id, why) => self.deaf(id, Heard::Failed(why)),
            }
        }
    }

    /// A live sound may have something to play, or be over. While there is no loudspeaker, one is not looked for each time.
    fn fed(&mut self) {
        let mut mix = lock(&self.mix);
        let over = mix.ended();
        let opens = self.speaker.is_none() && self.again.is_none() && !mix.rests();
        drop(mix);
        over.into_iter().for_each(|id| self.say(id, SoundTold::Played));
        if opens {
            self.speak();
        }
    }

    fn say(&self, id: u64, what: SoundTold) {
        // No one is left to tell when the app is closing.
        let _ = self.tell.send((id, what));
        (self.wake)();
    }

    fn deaf(&mut self, id: u64, why: Heard) {
        let before = self.ears.len();
        self.ears.retain(|e| e.0 != id);
        if self.ears.len() < before {
            self.say(id, SoundTold::Heard(why));
        }
    }

    fn speak_no_more(&mut self) {
        self.speaker = None;
        crate::echo::lock(&self.played).on = false;
    }

    fn speak(&mut self) {
        self.speak_or("");
    }

    /// Opens the loudspeaker unless it is open. When that can't be done, no piece can be played.
    fn speak_or(&mut self, before: &str) {
        if self.speaker.is_some() {
            return;
        }
        match self.speaker() {
            Ok(s) => {
                self.speaker = Some(s);
                self.again = None;
                crate::echo::lock(&self.played).on = true;
            }
            Err(e) => {
                let why = if before.is_empty() { e.to_string() } else { format!("{before}; {e}") };
                let mut mix = lock(&self.mix);
                let left = mix.give_up();
                let over = mix.ended();
                self.again = (!mix.voices.is_empty()).then(|| Instant::now() + LOOK_AGAIN);
                drop(mix);
                left.into_iter().for_each(|id| self.say(id, SoundTold::Failed(why.clone())));
                over.into_iter().for_each(|id| self.say(id, SoundTold::Played));
            }
        }
    }

    fn speaker(&self) -> Result<Stream, cpal::Error> {
        let device = cpal::default_host().default_output_device();
        let device = device.ok_or_else(|| cpal::Error::with_message(ErrorKind::DeviceNotAvailable, "There is no loudspeaker"))?;
        let like = device.default_output_config()?;
        let config: StreamConfig = like.into();
        let stream = match like.sample_format() {
            SampleFormat::F32 => self.speaker_of::<f32>(&device, config),
            SampleFormat::F64 => self.speaker_of::<f64>(&device, config),
            SampleFormat::I8 => self.speaker_of::<i8>(&device, config),
            SampleFormat::I16 => self.speaker_of::<i16>(&device, config),
            SampleFormat::I24 => self.speaker_of::<cpal::I24>(&device, config),
            SampleFormat::I32 => self.speaker_of::<i32>(&device, config),
            SampleFormat::U8 => self.speaker_of::<u8>(&device, config),
            SampleFormat::U16 => self.speaker_of::<u16>(&device, config),
            other => return Err(strange(other)),
        }?;
        stream.play()?;
        Ok(stream)
    }

    fn speaker_of<T: SizedSample + FromSample<f32>>(&self, device: &cpal::Device, config: StreamConfig) -> Result<Stream, cpal::Error> {
        let (mix, tell, wake, to, gone) = (self.mix.clone(), self.tell.clone(), self.wake.clone(), self.to.clone(), self.to.clone());
        let (channels, rate) = (usize::from(config.channels), config.sample_rate);
        let (played, born) = (self.played.clone(), self.born);
        let mut room = Vec::new();
        let mut idle = false;
        device.build_output_stream(
            config,
            move |out: &mut [T], _: &_| {
                room.resize(out.len(), 0.0);
                let mut mix = lock(&mix);
                let t = born.elapsed().as_secs_f64();
                let w: Vec<String> = mix.voices.iter().filter_map(|v| v.live.as_ref()).map(|l| format!("{:.3}", l.1.waiting())).collect();
                let over = mix.fill(&mut room, channels, rate, t);
                let z = room.chunks(channels).filter(|m| m[0] == 0.0).count();
                eprintln!("CB {t:.4} takes {} zero {z} waits {w:?}", out.len() / channels);
                // Long enough for the last sound to come out.
                let done = mix.quiet > rate as usize;
                drop(mix);
                crate::echo::lock(&played).keep(&room, channels, rate);
                out.iter_mut().zip(&room).for_each(|(o, s)| *o = T::from_sample(*s));
                let any = !over.is_empty();
                over.into_iter().for_each(|id| drop(tell.send((id, SoundTold::Played))));
                if any {
                    wake();
                }
                if done && !idle {
                    let _ = to.send(To::Idle);
                }
                idle = done;
            },
            move |e| {
                if serious(&e) {
                    let _ = gone.send(To::Gone(e.to_string()));
                }
            },
            None,
        )
    }

    fn listen(&self, id: u64, clear: bool) -> Result<Stream, cpal::Error> {
        let device = cpal::default_host().default_input_device();
        let device = device.ok_or_else(|| cpal::Error::with_message(ErrorKind::DeviceNotAvailable, "There is no microphone"))?;
        let like = device.default_input_config()?;
        let config: StreamConfig = like.into();
        let ear = match like.sample_format() {
            SampleFormat::F32 => self.ear_of::<f32>(&device, config, id, clear),
            SampleFormat::F64 => self.ear_of::<f64>(&device, config, id, clear),
            SampleFormat::I8 => self.ear_of::<i8>(&device, config, id, clear),
            SampleFormat::I16 => self.ear_of::<i16>(&device, config, id, clear),
            SampleFormat::I24 => self.ear_of::<cpal::I24>(&device, config, id, clear),
            SampleFormat::I32 => self.ear_of::<i32>(&device, config, id, clear),
            SampleFormat::U8 => self.ear_of::<u8>(&device, config, id, clear),
            SampleFormat::U16 => self.ear_of::<u16>(&device, config, id, clear),
            other => return Err(strange(other)),
        }?;
        // Before the first sound of it can come.
        self.say(id, SoundTold::Heard(Heard::Started));
        ear.play()?;
        Ok(ear)
    }

    fn ear_of<T: SizedSample>(&self, device: &cpal::Device, config: StreamConfig, id: u64, clear: bool) -> Result<Stream, cpal::Error>
    where
        f32: FromSample<T>,
    {
        let (tell, wake, gone) = (self.tell.clone(), self.wake.clone(), self.to.clone());
        let (channels, rate) = (usize::from(config.channels), config.sample_rate);
        let mut heard: Vec<f32> = Vec::new();
        let mut echo = clear.then(|| crate::echo::Echo::new(rate, self.played.clone())).flatten();
        if clear && echo.is_none() {
            return Err(cpal::Error::with_message(ErrorKind::UnsupportedConfig, format!("An echo can't be taken out at {rate} Hz")));
        }
        device.build_input_stream(
            config,
            move |data: &[T], _: &_| {
                heard.extend(data.chunks_exact(channels).map(|m| m.iter().map(|s| f32::from_sample(*s)).sum::<f32>() / channels as f32));
                if heard.len() >= rate as usize / 20 {
                    let piece = std::mem::take(&mut heard);
                    let piece = Sound::new(rate, 1, echo.as_mut().map(|e| e.take_out(&piece)).unwrap_or(piece));
                    let _ = tell.send((id, SoundTold::Heard(Heard::Sound(piece))));
                    wake();
                }
            },
            move |e| {
                if serious(&e) {
                    let _ = gone.send(To::Deaf(id, e.to_string()));
                }
            },
            None,
        )
    }
}

fn strange(kind: SampleFormat) -> cpal::Error {
    cpal::Error::with_message(ErrorKind::UnsupportedConfig, format!("The device wants sound as {kind}"))
}

/// Some only say that a moment was missed, or that the sound goes elsewhere now.
fn serious(e: &cpal::Error) -> bool {
    !matches!(e.kind(), ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied)
}

/// Asks the user whether the app may listen, unless they have said so before.
#[cfg(target_os = "macos")]
fn allow(then: impl Fn(bool) + Send + 'static) -> Result<(), String> {
    everglass_macos::ask_microphone(then)
}

/// Windows says no when the microphone is opened. Linux asks no one.
#[cfg(any(target_os = "windows", target_os = "linux"))]
fn allow(then: impl Fn(bool) + Send + 'static) -> Result<(), String> {
    then(true);
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn allow(_: impl Fn(bool) + Send + 'static) -> Result<(), String> {
    Err("Everglass can't use the microphone of this system yet".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use everglass_core::SoundFeed;

    fn mix(voices: Vec<(&str, Vec<Sound>)>) -> Mix {
        let mut id = 0;
        let mut piece = |sound| {
            id += 1;
            Piece { id, sound, at: 0.0 }
        };
        let voices = voices.into_iter();
        let voices =
            voices.map(|(k, s)| Voice { key: k.into(), paused: false, pieces: s.into_iter().map(&mut piece).collect(), live: None });
        Mix { voices: voices.collect(), volumes: HashMap::new(), quiet: 0 }
    }

    #[test]
    fn pieces_follow_without_a_gap_and_voices_add_up() {
        let flat = |v: f32, n: usize| Sound::new(100, 1, vec![v; n]);
        let mut m = mix(vec![("a", vec![flat(0.25, 3), flat(0.5, 3)]), ("b", vec![flat(0.125, 4)])]);
        let mut out = [9.0; 16];
        assert_eq!(m.fill(&mut out, 2, 100, 0.0), [1, 2, 3]);
        let left: Vec<f32> = out.iter().step_by(2).copied().collect();
        assert_eq!(left, [0.375, 0.375, 0.375, 0.625, 0.5, 0.5, 0.0, 0.0]);
        assert!(out.chunks(2).all(|m| m[0] == m[1]), "one channel is heard on both sides");
        assert!(m.voices.is_empty());
    }

    #[test]
    fn another_rate_lasts_as_long_across_calls() {
        let ramp = Sound::new(100, 1, (0..100).map(|n| n as f32 / 100.0).collect::<Vec<_>>());
        let mut m = mix(vec![("a", vec![ramp])]);
        let mut all = Vec::new();
        let mut over = 0;
        while over == 0 {
            let mut out = [0.0; 7];
            over = m.fill(&mut out, 1, 441, 0.0).len();
            all.extend(out);
        }
        let long = all.iter().rposition(|s| *s != 0.0).unwrap();
        assert!(long.abs_diff(441) <= 5, "{long}");
        assert!(all[..long].windows(2).all(|w| (-1e-6..0.01).contains(&(w[1] - w[0]))), "it goes up evenly");
    }

    fn fed(key: &str, id: u64) -> (Voice, SoundFeed) {
        let (live, feed) = LiveSound::new();
        (Voice { key: key.into(), paused: false, pieces: VecDeque::new(), live: Some((id, live)) }, feed)
    }

    #[test]
    fn a_live_sound_plays_along_and_goes_with_its_feed() {
        let mut m = mix(vec![("a", vec![Sound::new(100, 1, vec![0.25; 4])])]);
        let (voice, feed) = fed("b", 7);
        m.voices.push(voice);
        m.volumes.insert("b".into(), 0.5);
        feed.push(100, 1, &[0.5; 20]);
        let mut out = [0.0; 6];
        assert_eq!(m.fill(&mut out, 1, 100, 0.0), [1]);
        assert_eq!((out, m.quiet), ([0.5, 0.5, 0.5, 0.5, 0.25, 0.25], 0));
        // Held, it waits, and the loudspeaker may close.
        m.voices[0].paused = true;
        m.fill(&mut out, 1, 100, 0.1);
        assert_eq!((out, m.quiet), ([0.0; 6], 6));
        m.voices[0].paused = false;
        drop(feed);
        assert!(m.fill(&mut out, 1, 100, 0.2).is_empty(), "what is left is still played");
        let mut out = [0.0; 10];
        assert_eq!(m.fill(&mut out, 1, 100, 0.3), [7]);
        assert_eq!(out, [0.25, 0.25, 0.25, 0.25, 0.25, 0.25, 0.25, 0.25, 0.0, 0.0]);
        assert!(m.voices.is_empty());
    }

    #[test]
    fn a_live_sound_without_anything_lets_the_loudspeaker_close() {
        let mut m = Mix::default();
        let (voice, feed) = fed("a", 1);
        m.voices.push(voice);
        let mut out = [0.0; 5];
        m.fill(&mut out, 1, 100, 0.0);
        assert!(m.quiet == 5 && m.rests());
        feed.push(100, 1, &[0.5; 2]);
        assert!(!m.rests(), "something waits");
        m.fill(&mut out, 1, 100, 0.1);
        assert_eq!(m.quiet, 0, "it stays open for what waits, even if it isn't enough yet");
        // Without a loudspeaker the voice stays, and nothing old is heard later.
        assert!(m.give_up().is_empty());
        assert_eq!((m.voices.len(), m.rests()), (1, true));
        drop(feed);
        assert_eq!((m.ended(), m.voices.len()), (vec![1], 0));
    }

    #[test]
    fn what_is_held_stays_where_it_is_and_too_loud_is_cut() {
        let loud = || Sound::new(100, 2, vec![0.9, -0.9, 0.9, -0.9]);
        let mut m = mix(vec![("a", vec![loud()]), ("b", vec![loud()])]);
        m.voices[0].paused = true;
        m.voices[1].paused = true;
        let mut out = [1.0; 4];
        assert!(m.fill(&mut out, 2, 100, 0.0).is_empty());
        assert_eq!((out, m.quiet), ([0.0; 4], 2));
        m.voices.iter_mut().for_each(|v| v.paused = false);
        m.fill(&mut out, 2, 100, 0.0);
        assert_eq!((out, m.quiet), ([1.0, -1.0, 1.0, -1.0], 0));
        // Both ears in one.
        let mut m = mix(vec![("a", vec![loud()])]);
        let mut out = [1.0; 2];
        m.fill(&mut out, 1, 100, 0.0);
        assert_eq!(out, [0.0; 2]);
    }
}

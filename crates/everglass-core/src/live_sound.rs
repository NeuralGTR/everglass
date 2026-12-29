use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

/// The longest that waits to be played, in seconds. Beyond it the oldest goes.
const LONGEST: f64 = 0.5;
/// The most samples that wait, whatever rate and channels they claim to have: half a second of 8 channels at 48000.
const MOST: usize = 192_000;
/// The most changes of the rate or the channels among what waits.
const MOST_RUNS: usize = 32;
/// The most channels that are taken for real.
const MOST_CHANNELS: usize = 64;
/// It begins once this much waits, in seconds. Otherwise every late piece would be heard as a crackle.
const ENOUGH: f64 = 0.08;
/// When nothing came for this long, in seconds, what is there is played, even if it isn't enough.
const LATE: f64 = 0.1;

/// Sound that is made while it plays, such as that of another program, to play with
/// [`Cx::play_live`](crate::Cx::play_live). Cheap to clone: keep it in the app's state. What is heard comes from its
/// [`SoundFeed`].
#[derive(Clone)]
pub struct LiveSound(Arc<Mutex<Line>>);

type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Line {
    runs: VecDeque<Run>,
    /// How far the first of them is, in its own moments.
    at: f64,
    /// Enough waited, and it hasn't run dry since.
    flows: bool,
    /// Counts the pieces that came, and how many of them the loudspeaker has seen, and when it saw the last.
    pieces: u64,
    seen: u64,
    seen_at: f64,
    ended: bool,
    /// How many play it. None as long as no one ever has.
    players: Option<usize>,
    wake: Option<Wake>,
    /// Whoever plays it wants to be woken by the next piece.
    asleep: bool,
}

/// Pieces of one kind that follow each other.
struct Run {
    rate: u32,
    channels: usize,
    samples: VecDeque<f32>,
}

impl Run {
    fn moments(&self) -> usize {
        self.samples.len() / self.channels
    }
    fn seconds(&self) -> f64 {
        self.moments() as f64 / f64::from(self.rate)
    }
    /// How loud it is at a moment, on one side of a loudspeaker with so many channels.
    fn loud(&self, moment: usize, side: usize, of: usize) -> f32 {
        let from = moment * self.channels;
        if of == 1 {
            return self.samples.range(from..from + self.channels).sum::<f32>() / self.channels as f32;
        }
        // One channel is heard on both sides, and more than two ears get nothing.
        match self.channels {
            1 if side < 2 => self.samples[from],
            wide if side < wide => self.samples[from + side],
            _ => 0.0,
        }
    }
}

impl Line {
    fn seconds(&self) -> f64 {
        self.runs.iter().map(Run::seconds).sum()
    }

    fn clear(&mut self) {
        self.runs.clear();
        (self.at, self.flows) = (0.0, false);
    }

    fn drop_run(&mut self) {
        self.runs.pop_front();
        self.at = 0.0;
    }

    /// Drops the oldest until no more than this is left.
    fn shorten(&mut self, to: f64) {
        while let Some(r) = self.runs.front() {
            let whole = self.runs.iter().map(Run::seconds).sum::<f64>();
            // A little less than a moment too much is from counting in fractions.
            let much = ((whole - to) * f64::from(r.rate) - 1e-3).ceil();
            if much <= 0.0 {
                return;
            }
            if much as usize >= r.moments() {
                self.drop_run();
            } else {
                let many = much as usize * r.channels;
                self.runs[0].samples.drain(..many);
                return;
            }
        }
    }

    fn add(&mut self, rate: u32, channels: usize, samples: Vec<f32>) {
        match self.runs.back_mut().filter(|r| r.rate == rate && r.channels == channels) {
            Some(r) => r.samples.extend(samples),
            None => self.runs.push_back(Run { rate, channels, samples: samples.into() }),
        }
        self.shorten(LONGEST);
        while self.runs.len() > MOST_RUNS {
            self.drop_run();
        }
        loop {
            let over = self.runs.iter().map(|r| r.samples.len()).sum::<usize>().saturating_sub(MOST);
            let Some(r) = self.runs.front_mut().filter(|_| over > 0) else { return };
            if over >= r.samples.len() {
                self.drop_run();
            } else {
                r.samples.drain(..over.next_multiple_of(r.channels));
                return;
            }
        }
    }
}

fn lock(line: &Mutex<Line>) -> MutexGuard<'_, Line> {
    line.lock().unwrap_or_else(|e| e.into_inner())
}

impl PartialEq for LiveSound {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}

impl std::fmt::Debug for LiveSound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LiveSound")
    }
}

impl LiveSound {
    /// One that is silent yet, and the feed that gives it its sound.
    pub fn new() -> (Self, SoundFeed) {
        let line = Arc::new(Mutex::new(Line::default()));
        let feed = SoundFeed(Arc::new(Tail(Arc::downgrade(&line))));
        (Self(line), feed)
    }

    /// How much waits to be played, in seconds: half a second at most.
    pub fn waiting(&self) -> f64 {
        lock(&self.0).seconds()
    }

    /// The last clone of its feed is gone, and nothing waits any more.
    pub fn is_over(&self) -> bool {
        let line = lock(&self.0);
        line.ended && line.seconds() == 0.0
    }

    /// For whoever has the loudspeaker: adds what comes next to `out`, for so many channels and moments a second. `now` is
    /// in seconds, from any beginning. False when there was nothing to play and nothing waits.
    pub fn mix(&self, out: &mut [f32], channels: usize, rate: u32, volume: f32, now: f64) -> bool {
        let line = &mut *lock(&self.0);
        if line.seen != line.pieces {
            (line.seen, line.seen_at) = (line.pieces, now);
        }
        if !line.flows {
            let waits = line.seconds();
            if waits == 0.0 {
                return false;
            }
            // A loudspeaker that takes a lot at once needs more than that.
            let takes = (out.len() / channels.max(1)) as f64 / f64::from(rate.max(1));
            let least = std::env::var("EG_ENOUGH").ok().and_then(|v| v.parse().ok()).unwrap_or(ENOUGH);
            let enough = f64::max(least, takes + 0.02).min(LONGEST * 0.8);
            line.flows = waits >= enough || line.ended || now - line.seen_at >= LATE;
            if !line.flows {
                return true;
            }
        }
        let mut any = false;
        for moment in out.chunks_exact_mut(channels.max(1)) {
            // What ends within a moment goes on in the next run.
            while let Some(r) = line.runs.front().filter(|r| line.at >= r.moments() as f64) {
                let over = (line.at - r.moments() as f64) / f64::from(r.rate);
                line.runs.pop_front();
                line.at = line.runs.front().map_or(0.0, |r| over * f64::from(r.rate));
            }
            let Some(r) = line.runs.front() else {
                (line.at, line.flows) = (0.0, false);
                break;
            };
            any = true;
            let (k, part) = (line.at as usize, line.at.fract() as f32);
            let next = (k + 1).min(r.moments() - 1);
            for (side, o) in moment.iter_mut().enumerate() {
                let (a, b) = (r.loud(k, side, channels), r.loud(next, side, channels));
                *o += (a + (b - a) * part) * volume;
            }
            line.at += f64::from(r.rate) / f64::from(rate.max(1));
        }
        // What was played goes. The rest of a moment stays for the next piece, or there would be a click between two.
        if let Some(r) = line.runs.front_mut() {
            let done = (line.at as usize).min(r.moments());
            r.samples.drain(..done * r.channels);
            line.at -= done as f64;
        }
        any
    }

    /// For whoever plays it without a loudspeaker: so many seconds went by.
    pub fn pass(&self, seconds: f64) {
        let line = &mut *lock(&self.0);
        let left = line.seconds() - seconds.max(0.0);
        if left <= 0.0 { line.clear() } else { line.shorten(left) }
    }

    /// For whoever has the loudspeaker: `wake` is called when the feed ends, and by the first piece after
    /// [`rest`](Self::rest). It comes from the thread that feeds, and must not wait for anything.
    pub fn on_fed(&self, wake: impl Fn() + Send + Sync + 'static) {
        lock(&self.0).wake = Some(Arc::new(wake));
    }

    /// For whoever has the loudspeaker: true when nothing waits. Then the next piece wakes it.
    pub fn rest(&self) -> bool {
        let line = &mut *lock(&self.0);
        line.asleep = line.seconds() == 0.0;
        line.asleep
    }

    /// Drops what waits.
    pub fn clear(&self) {
        lock(&self.0).clear();
    }

    pub(crate) fn begin(self) -> Playing {
        let line = &mut *lock(&self.0);
        line.players = Some(line.players.unwrap_or(0) + 1);
        Playing(self.clone())
    }
}

/// As long as there is one, the sound is played.
pub(crate) struct Playing(LiveSound);

impl Playing {
    pub fn plays(&self, live: &LiveSound) -> bool {
        self.0 == *live
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        let line = &mut *lock(&self.0.0);
        let left = line.players.unwrap_or(1).saturating_sub(1);
        line.players = Some(left);
        if left == 0 {
            line.clear();
        }
    }
}

/// Gives a [`LiveSound`] its sound, from any thread. When the last clone of it goes, the sound ends once all of it was
/// played.
#[derive(Clone)]
pub struct SoundFeed(Arc<Tail>);

struct Tail(Weak<Mutex<Line>>);

impl Drop for Tail {
    fn drop(&mut self) {
        let Some(line) = self.0.upgrade() else { return };
        let wake = {
            let mut line = lock(&line);
            line.ended = true;
            line.wake.clone()
        };
        if let Some(wake) = wake {
            wake();
        }
    }
}

impl std::fmt::Debug for SoundFeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SoundFeed")
    }
}

impl SoundFeed {
    /// Plays this after what waits: so many moments a second, and one sample for each channel, then the next moment. Both
    /// may change from one piece to the next. It never waits for the loudspeaker. When more than half a second would wait,
    /// the oldest goes. What isn't a number is silence, and what is beyond -1 to 1 is cut.
    ///
    /// False when no one plays it any more: the app stopped it or let go of it. Before the app has begun to play it, the
    /// newest half second is kept. A piece without a rate, without channels or
    /// with more than 64 of them is left out.
    pub fn push(&self, rate: u32, channels: u16, samples: &[f32]) -> bool {
        let Some(line) = self.0.0.upgrade() else { return false };
        if lock(&line).players == Some(0) {
            return false;
        }
        let wide = usize::from(channels);
        if rate == 0 || !(1..=MOST_CHANNELS).contains(&wide) {
            return true;
        }
        let there = samples.len() / wide;
        let keep = there.min((f64::from(rate) * LONGEST) as usize).min(MOST / wide);
        if keep == 0 {
            return true;
        }
        let clean = |s: &f32| if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 };
        // Before it is locked, as the loudspeaker may want the line meanwhile.
        let samples: Vec<f32> = samples[(there - keep) * wide..there * wide].iter().map(clean).collect();
        let wake = {
            let mut line = lock(&line);
            // It may have been stopped in the meantime.
            if line.players == Some(0) {
                return false;
            }
            line.add(rate, wide, samples);
            line.pieces += 1;
            if std::mem::take(&mut line.asleep) { line.wake.clone() } else { None }
        };
        if let Some(wake) = wake {
            wake();
        }
        true
    }

    /// Drops what waits, as when the user goes elsewhere in a film. It can be fed again right away.
    pub fn clear(&self) {
        if let Some(line) = self.0.0.upgrade() {
            lock(&line).clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What comes out in so many moments, at 1000 a second in one channel.
    fn take(live: &LiveSound, moments: usize, now: f64) -> Vec<f32> {
        let mut out = vec![0.0; moments];
        live.mix(&mut out, 1, 1000, 1.0, now);
        out
    }

    #[test]
    fn it_can_be_fed_from_any_thread() {
        fn any<T: Send + Sync + Clone>(_: &T) {}
        let (live, feed) = LiveSound::new();
        any(&live);
        any(&feed);
        std::thread::spawn(move || assert!(feed.push(1000, 1, &[0.5; 100]))).join().unwrap();
        assert_eq!(take(&live, 100, 0.0), [0.5; 100], "what is left goes out after the end");
        assert!(live.is_over());
    }

    #[test]
    fn only_the_newest_half_second_waits() {
        let (live, feed) = LiveSound::new();
        for n in 0..100 {
            feed.push(1000, 1, &[n as f32 / 100.0; 20]);
            assert!(live.waiting() <= LONGEST + 1e-9);
        }
        assert_eq!(live.waiting(), 0.5);
        assert_eq!(take(&live, 1, 0.0), [0.75], "the oldest went");
        // One that is longer keeps its end.
        let long: Vec<f32> = (0..2000).map(|n| n as f32 / 2000.0).collect();
        feed.push(1000, 1, &long);
        assert_eq!((live.waiting(), take(&live, 1, 0.0)), (0.5, vec![0.75]));
    }

    #[test]
    fn whatever_comes_it_stays_small() {
        let (live, feed) = LiveSound::new();
        let noise = vec![0.5; 400_000];
        let kinds = [(u32::MAX, 1), (u32::MAX, u16::MAX), (1, 1), (0, 2), (48000, 0), (3, 7), (48000, 8), (192_000, 32), (44100, 2)];
        for n in 0..2000 {
            let (rate, channels) = kinds[n % kinds.len()];
            let long = [0, 1, 7, 960, noise.len()][n % 5];
            assert!(feed.push(rate, channels, &noise[..long]));
            {
                let line = lock(&live.0);
                assert!(line.runs.iter().map(|r| r.samples.len()).sum::<usize>() <= MOST);
                assert!(line.runs.len() <= MOST_RUNS && line.seconds() <= LONGEST + 1e-3);
                assert!(line.runs.iter().all(|r| r.samples.len() % r.channels == 0));
            }
            if n % 3 == 0 {
                let mut out = [0.0; 64];
                live.mix(&mut out, 1 + n % 4, 48000, 1.0, n as f64 / 100.0);
                assert!(out.iter().all(|s| (-1.0..=1.0).contains(s)));
            }
        }
        for n in 0..10_000 {
            feed.push(1000 + n % 2, 1, &[0.5]);
        }
        assert!(lock(&live.0).runs.len() <= MOST_RUNS);
    }

    #[test]
    fn what_is_no_sound_is_not_played() {
        let (live, feed) = LiveSound::new();
        feed.push(1000, 1, &[f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 7.0, -7.0, 0.25]);
        drop(feed);
        assert_eq!(take(&live, 6, 0.0), [0.0, 0.0, 0.0, 1.0, -1.0, 0.25]);
    }

    #[test]
    fn it_begins_with_enough_and_again_after_it_ran_dry() {
        let (live, feed) = LiveSound::new();
        for n in 0..3 {
            feed.push(1000, 1, &[0.5; 20]);
            assert_eq!(take(&live, 10, f64::from(n) * 0.02), [0.0; 10]);
        }
        feed.push(1000, 1, &[0.5; 20]);
        assert_eq!(take(&live, 10, 0.06), [0.5; 10]);
        assert_eq!(take(&live, 60, 0.07), [0.5; 60]);
        let dry = take(&live, 20, 0.13);
        assert_eq!((&dry[..10], &dry[10..]), (&[0.5; 10][..], &[0.0; 10][..]));
        feed.push(1000, 1, &[0.5; 20]);
        assert_eq!(take(&live, 10, 0.15), [0.0; 10], "it waits for enough again");
        assert_eq!(take(&live, 10, 0.2), [0.0; 10]);
        // Nothing more came for a tenth of a second.
        assert_eq!(take(&live, 20, 0.26), [0.5; 20]);
        assert!(!live.mix(&mut [0.0; 10], 1, 1000, 1.0, 0.3), "nothing waits");
    }

    #[test]
    fn a_loudspeaker_that_takes_much_at_once_waits_for_more() {
        let (live, feed) = LiveSound::new();
        feed.push(1000, 1, &[0.5; 100]);
        assert_eq!(take(&live, 150, 0.0), [0.0; 150]);
        feed.push(1000, 1, &[0.5; 80]);
        assert_eq!(take(&live, 150, 0.01), [0.5; 150]);
    }

    #[test]
    fn what_was_cleared_is_not_heard_and_it_goes_on() {
        let (live, feed) = LiveSound::new();
        feed.push(1000, 1, &[0.5; 100]);
        take(&live, 10, 0.0);
        feed.clear();
        assert_eq!((live.waiting(), take(&live, 10, 0.01)), (0.0, vec![0.0; 10]));
        assert!(feed.push(1000, 1, &[0.25; 100]));
        assert_eq!(take(&live, 10, 0.02), [0.25; 10]);
    }

    #[test]
    fn small_pieces_of_another_rate_sound_like_one() {
        // A tone in pieces of 20 ms, for a loudspeaker with another rate that takes 7 ms at once.
        let (live, feed) = LiveSound::new();
        let tone = |t: f64| (t * 440.0 * std::f64::consts::TAU).sin() as f32 * 0.5;
        let mut all = Vec::new();
        let mut fed = 0_u32;
        for n in 0..140 {
            while f64::from(fed) / 44100.0 < f64::from(n) * 0.007 + 0.2 {
                let piece: Vec<f32> = (fed..fed + 882).flat_map(|k| [tone(f64::from(k) / 44100.0); 2]).collect();
                feed.push(44100, 2, &piece);
                fed += 882;
            }
            let mut out = [0.0; 336 * 2];
            assert!(live.mix(&mut out, 2, 48000, 1.0, f64::from(n) * 0.007));
            all.extend(out.chunks(2).map(|m| m[0]));
        }
        let off = all.iter().enumerate().map(|(n, s)| (s - tone(n as f64 / 48000.0)).abs()).fold(0.0, f32::max);
        assert!(off < 0.003, "{off}");
    }

    #[test]
    fn the_rate_and_the_channels_may_change() {
        let (live, feed) = LiveSound::new();
        feed.push(1000, 1, &[0.5; 50]);
        feed.push(2000, 2, &[0.25; 200]);
        feed.push(500, 1, &[0.125; 25]);
        assert!((live.waiting() - 0.15).abs() < 1e-9);
        let mut out = take(&live, 10, 0.0);
        out.extend(take(&live, 150, 0.01));
        let long = |v: f32| out.iter().filter(|s| **s == v).count();
        assert_eq!([0.5, 0.25, 0.125, 0.0].map(long), [50, 50, 50, 10], "each lasts as long as it is");
        // One channel is heard on both sides, two on their own, and in one ear both.
        feed.push(1000, 2, &[0.5, -0.25].repeat(100));
        let mut out = [0.0; 6];
        live.mix(&mut out, 3, 1000, 1.0, 1.0);
        assert_eq!(out, [0.5, -0.25, 0.0, 0.5, -0.25, 0.0]);
        assert_eq!(take(&live, 1, 1.0), [0.125]);
    }

    #[test]
    fn whoever_feeds_is_told_when_no_one_plays_it() {
        let (live, feed) = LiveSound::new();
        assert!(feed.push(1000, 1, &[0.5; 10]), "it may begin soon");
        let plays = live.clone().begin();
        assert_eq!(live.waiting(), 0.01);
        drop(plays);
        assert!(!feed.push(1000, 1, &[0.5; 10]));
        assert_eq!(live.waiting(), 0.0);
        let _plays = live.clone().begin();
        assert!(feed.push(1000, 1, &[0.5; 10]), "it is played again");
        let (live, feed) = LiveSound::new();
        drop(live);
        assert!(!feed.push(1000, 1, &[0.5; 10]));
    }

    #[test]
    fn one_piece_wakes_who_rests_and_the_end_always_does() {
        let (live, feed) = LiveSound::new();
        let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = || woken.load(std::sync::atomic::Ordering::Relaxed);
        let w = woken.clone();
        live.on_fed(move || _ = w.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        feed.push(1000, 1, &[0.5; 10]);
        assert!(!live.rest() && count() == 0, "something waits");
        live.clear();
        assert!(live.rest());
        feed.push(1000, 1, &[0.5; 10]);
        feed.push(1000, 1, &[0.5; 10]);
        assert_eq!(count(), 1);
        let other = feed.clone();
        drop(feed);
        assert_eq!(count(), 1, "another clone may go on");
        drop(other);
        assert_eq!(count(), 2);
    }
}

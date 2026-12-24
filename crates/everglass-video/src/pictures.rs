//! Pictures are decoded ahead on a thread of their own and wait for their moment.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use everglass_core::Image;
use rust_h264::decoder::Decoder;
use rust_h264::nal::{parse_avcc, parse_avcc_config, parse_sps_info};

use crate::color::Colors;
use crate::file::{PictureTrack, Shared};

/// So much may wait, but always a few pictures.
const BYTES: usize = 64 << 20;
const FEW: usize = 3;
const MANY: usize = 12;
/// A computer that is too slow still shows a picture this often.
const SLOW: f64 = 0.1;
/// After so many broken ones in a row it is given up.
const BROKEN: usize = 30;

/// When each picture is shown. They are numbered in this order, which isn't the one they are decoded in.
struct Plan {
    starts: Vec<f64>,
    /// The number of each piece.
    numbers: Vec<usize>,
    /// Pieces where decoding can begin, and their numbers.
    firsts: Vec<(usize, usize)>,
    seconds: f64,
}

impl Plan {
    fn new(track: &PictureTrack, seconds: f64) -> Self {
        let mut order: Vec<usize> = (0..track.pieces.len()).collect();
        order.sort_by(|a, b| track.pieces[*a].at.total_cmp(&track.pieces[*b].at));
        let mut numbers = vec![0; order.len()];
        order.iter().enumerate().for_each(|(n, i)| numbers[*i] = n);
        let mut firsts: Vec<_> = (0..numbers.len()).filter(|i| track.pieces[*i].first).map(|i| (i, numbers[i])).collect();
        if firsts.first().is_none_or(|f| f.0 != 0) {
            firsts.insert(0, (0, numbers[0]));
        }
        Self { starts: order.iter().map(|i| track.pieces[*i].at).collect(), numbers, firsts, seconds }
    }

    fn number(&self, at: f64) -> usize {
        // A hair early counts: a clock that adds up small steps is never exact.
        self.starts.partition_point(|s| *s <= at + 1e-6).saturating_sub(1)
    }

    fn until(&self, number: usize) -> f64 {
        self.starts.get(number + 1).copied().unwrap_or(self.seconds)
    }

    /// Where to begin for this picture.
    fn first(&self, number: usize) -> (usize, usize) {
        self.firsts.iter().rev().find(|f| f.1 <= number).copied().unwrap_or(self.firsts[0])
    }
}

#[derive(Default)]
struct State {
    ready: VecDeque<(usize, Image)>,
    /// The last one that was asked for and came.
    now: Option<(usize, Image)>,
    want: usize,
    /// Where it last went to: nothing before that comes.
    floor: usize,
    /// The picture that comes out next.
    next: usize,
    /// Go to this picture.
    go: Option<usize>,
    /// Nothing more comes.
    ended: bool,
    failed: Option<String>,
    stop: bool,
}

struct Desk {
    state: Mutex<State>,
    news: Condvar,
    plan: Plan,
}

impl Desk {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn sleep<'a>(&self, s: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.news.wait(s).unwrap_or_else(|e| e.into_inner())
    }
}

pub struct Pictures(Arc<Desk>);

impl Pictures {
    pub fn new(track: PictureTrack, seconds: f64, bytes: Shared) -> Self {
        let plan = Plan::new(&track, seconds);
        let state = State { go: Some(0), next: plan.first(0).1, ..State::default() };
        let desk = Arc::new(Desk { state: Mutex::new(state), news: Condvar::new(), plan });
        let own = desk.clone();
        let made = std::thread::Builder::new().name("video".into()).spawn(move || {
            // Whoever waits is told, also when a broken file brought the decoder down.
            struct Told(Arc<Desk>);
            impl Drop for Told {
                fn drop(&mut self) {
                    let mut s = self.0.lock();
                    if std::thread::panicking() {
                        s.failed = Some("The video is broken.".into());
                    }
                    s.ended = true;
                    self.0.news.notify_all();
                }
            }
            let told = Told(own);
            work(&told.0, &track, &bytes);
        });
        if let Err(e) = made {
            let mut s = desk.lock();
            (s.failed, s.ended) = (Some(e.to_string()), true);
        }
        Self(desk)
    }

    pub fn failed(&self) -> Option<String> {
        self.0.lock().failed.clone()
    }

    pub fn at(&self, at: f64, wait: bool) -> Option<(Image, f64)> {
        let desk = &*self.0;
        let want = desk.plan.number(at);
        let mut s = desk.lock();
        s.want = want;
        loop {
            while s.ready.front().is_some_and(|r| r.0 <= want) {
                s.now = s.ready.pop_front();
            }
            // There is room for more.
            desk.news.notify_all();
            if s.now.as_ref().is_some_and(|n| n.0 == want) {
                break;
            }
            let back = want < s.floor || s.now.as_ref().is_some_and(|n| n.0 > want);
            let first = desk.plan.first(want).1;
            if back || first > s.next {
                // Back, or so far ahead that there is a shorter way.
                s.ready.clear();
                (s.now, s.go, s.floor, s.next) = (None, Some(want), want, first);
                s.ended &= s.failed.is_some();
            } else if let Some((n, i)) = s.ready.front() {
                // The one that is wanted was broken.
                return Some(s.now.as_ref().map_or_else(|| (i.clone(), desk.plan.until(*n)), |(_, i)| (i.clone(), desk.plan.until(want))));
            }
            if !wait || s.ended || s.failed.is_some() {
                break;
            }
            s = desk.sleep(s);
        }
        s.now.as_ref().map(|(n, i)| (i.clone(), desk.plan.until(*n)))
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        self.0.lock().stop = true;
        self.0.news.notify_all();
    }
}

fn work(desk: &Desk, track: &PictureTrack, bytes: &Shared) {
    let config = match parse_avcc_config(&track.config) {
        Ok(c) => c,
        Err(e) => {
            desk.lock().failed = Some(e.into());
            return;
        }
    };
    let info = config.sps_nals.first().and_then(|n| parse_sps_info(n).ok());
    let colors = Colors::new(info.as_ref());
    let fresh = || {
        let mut d = Decoder::new();
        // What is wrong with these shows with the first picture.
        config.sps_nals.iter().chain(&config.pps_nals).for_each(|n| _ = d.decode_nal(n));
        d
    };
    let mut decoder = fresh();
    let (mut piece, mut next, mut floor) = (0, 0, 0);
    let mut waiting = BTreeMap::new();
    let (mut broken, mut shown) = (0, f64::NEG_INFINITY);
    loop {
        let want = {
            let mut s = desk.lock();
            loop {
                if s.stop {
                    return;
                }
                if let Some(to) = s.go.take() {
                    (piece, next) = desk.plan.first(to);
                    (floor, shown) = (to, f64::NEG_INFINITY);
                    decoder = fresh();
                    waiting.clear();
                }
                let size = s.ready.front().map_or(0, |r| r.1.pixels().len());
                let room = s.ready.len() < FEW || (s.ready.len() < MANY && s.ready.len() * size < BYTES);
                if piece >= track.pieces.len() && !s.ended {
                    s.ended = true;
                    desk.news.notify_all();
                }
                if room && !s.ended {
                    break;
                }
                s = desk.sleep(s);
            }
            s.want
        };
        let mut why = None;
        let mut frame = None;
        if let Some(data) = bytes.read(track.pieces[piece]) {
            for nal in &parse_avcc(&data, config.length_size) {
                match decoder.decode_nal(nal) {
                    Ok(f) => frame = f.or(frame),
                    Err(e) => why = Some(e.to_string()),
                }
            }
            frame = decoder.flush().or(frame);
        }
        broken = if frame.is_some() { 0 } else { broken + 1 };
        waiting.insert(desk.plan.numbers[piece], frame);
        piece += 1;
        let last = piece >= track.pieces.len();
        // Those that come from before the beginning can't be right.
        waiting = waiting.split_off(&next);
        while let Some((&number, _)) = waiting.first_key_value() {
            if number > next && !last && waiting.len() < 32 {
                break;
            }
            let frame = waiting.remove(&number).flatten();
            next = number + 1;
            let start = desk.plan.starts[number];
            let seen = number >= floor && (number >= want || start - shown >= SLOW);
            let image = frame.filter(|_| seen).and_then(|f| colors.image(&f, track.turns));
            let mut s = desk.lock();
            if s.go.is_some() || s.stop {
                break;
            }
            s.next = next;
            if let Some(image) = image {
                shown = start;
                s.ready.push_back((number, image));
            }
            desk.news.notify_all();
        }
        if broken >= BROKEN || (last && broken == track.pieces.len()) {
            let mut s = desk.lock();
            s.failed = Some(why.map_or_else(|| "The pictures can't be read.".into(), |w| format!("The pictures can't be read: {w}")));
            return;
        }
    }
}

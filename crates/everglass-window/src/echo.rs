//! Takes what the loudspeaker plays out of what the microphone hears, so that an app can talk with someone without headphones.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use sonora::config::{EchoCanceller, NoiseSuppression};
use sonora::{AudioProcessing, Config, StreamConfig};

/// What was played and hasn't been compared yet, in one channel, and how many of its moments are in a second.
#[derive(Default)]
pub struct Played {
    /// Someone listens, so it is worth keeping.
    pub wanted: usize,
    /// The loudspeaker is on.
    pub on: bool,
    rate: u32,
    sound: VecDeque<f32>,
}

pub type Shared = Arc<Mutex<Played>>;

impl Played {
    /// Keeps what goes to the loudspeaker now.
    pub fn keep(&mut self, out: &[f32], channels: usize, rate: u32) {
        if self.wanted == 0 {
            return;
        }
        if self.rate != rate {
            self.rate = rate;
            self.sound.clear();
        }
        self.sound.extend(out.chunks_exact(channels).map(|m| m.iter().sum::<f32>() / channels.min(2) as f32));
        // More than half a second behind no one listens any more.
        let much = self.sound.len().saturating_sub(rate as usize / 2);
        self.sound.drain(..much);
    }
}

/// One microphone's part of it.
pub struct Echo {
    work: AudioProcessing,
    played: Shared,
    rate: u32,
    /// Heard, and not yet a hundredth of a second.
    rest: Vec<f32>,
}

impl Echo {
    /// None for a microphone whose seconds don't have whole hundredths.
    pub fn new(rate: u32, played: Shared) -> Option<Self> {
        if rate < 8000 || !rate.is_multiple_of(100) {
            return None;
        }
        let config = Config {
            echo_canceller: Some(EchoCanceller::default()),
            noise_suppression: Some(NoiseSuppression::default()),
            ..Config::default()
        };
        let own = StreamConfig::new(rate, 1);
        let work = AudioProcessing::builder().config(config).capture_config(own).render_config(own).build();
        lock(&played).wanted += 1;
        Some(Self { work, played, rate, rest: Vec::new() })
    }

    /// Gives what is left of what was heard, some of it with the next call.
    pub fn take_out(&mut self, heard: &[f32]) -> Vec<f32> {
        self.rest.extend(heard);
        let part = self.rate as usize / 100;
        let whole = self.rest.len() / part * part;
        let mut out = vec![0.0; whole];
        let all = std::mem::take(&mut self.rest);
        for (heard, out) in all[..whole].chunks_exact(part).zip(out.chunks_exact_mut(part)) {
            self.compare(part);
            if self.work.process_capture_f32(&[heard], &mut [&mut *out]).is_err() {
                // Better with an echo than not at all.
                out.copy_from_slice(heard);
            }
        }
        self.rest.extend(&all[whole..]);
        out
    }

    /// Shows it all that was played since.
    fn compare(&mut self, part: usize) {
        let (rate, sound, on) = {
            let mut p = lock(&self.played);
            let long = p.rate as usize / 100;
            let whole = if long == 0 || !p.rate.is_multiple_of(100) { 0 } else { p.sound.len() / long * long };
            (p.rate, p.sound.drain(..whole).collect::<Vec<_>>(), p.on)
        };
        let mut show = |rate: u32, sound: &[f32]| {
            let config = StreamConfig::new(rate, 1);
            let mut none = vec![0.0; sound.len()];
            // What it can't take only leaves the echo in.
            let _ = self.work.process_render_f32_with_config(&[sound], &config, &config, &mut [&mut none]);
        };
        sound.chunks_exact((rate as usize / 100).max(1)).for_each(|s| show(rate, s));
        if !on {
            // A loudspeaker that is off plays silence, which keeps the two in step.
            show(self.rate, &vec![0.0; part]);
        }
    }
}

impl Drop for Echo {
    fn drop(&mut self) {
        let mut p = lock(&self.played);
        p.wanted -= 1;
        if p.wanted == 0 {
            p.sound.clear();
        }
    }
}

pub fn lock(played: &Shared) -> std::sync::MutexGuard<'_, Played> {
    played.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Something like speech: noise in syllables, the same every time.
    fn speech(rate: usize, seconds: f64, mut seed: u32) -> Vec<f32> {
        let mut low = 0.0;
        let n = (rate as f64 * seconds) as usize;
        let mut next = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / 8_388_608.0 - 1.0
        };
        let one = |i: usize| {
            low += (next() - low) * 0.25;
            let t = i as f32 / rate as f32;
            low * 0.8 * (t * 3.0 * std::f32::consts::TAU).sin().max(0.0)
        };
        (0..n).map(one).collect()
    }

    fn loud(s: &[f32]) -> f32 {
        (s.iter().map(|v| v * v).sum::<f32>() / s.len() as f32).sqrt()
    }

    /// Plays `far` at one rate and lets a microphone of another hear it late and quieter, together with `near`.
    fn room(far: &[f32], out: u32, near: &[f32], rate: u32) -> Vec<f32> {
        let shared = Shared::default();
        let mut echo = Echo::new(rate, shared.clone()).unwrap();
        lock(&shared).on = true;
        let (step, part) = (out as usize / 50, rate as usize / 50);
        let late = rate as usize * 60 / 1000;
        let mut got = Vec::new();
        for (k, near) in near.chunks_exact(part).enumerate() {
            let played = &far[k * step..(k + 1) * step];
            // Both ears get it.
            let both: Vec<f32> = played.iter().flat_map(|s| [*s, *s]).collect();
            lock(&shared).keep(&both, 2, out);
            let heard: Vec<f32> = (0..part)
                .map(|i| {
                    let at = (k * part + i).checked_sub(late).map(|n| n * out as usize / rate as usize);
                    near[i] + at.map_or(0.0, |n| far[n] * 0.5)
                })
                .collect();
            got.extend(echo.take_out(&heard));
        }
        got
    }

    #[test]
    fn what_is_played_goes_and_who_speaks_stays() {
        for (out, rate) in [(48_000_u32, 48_000_u32), (44_100, 48_000), (48_000, 16_000)] {
            let (long, r) = (12.0, rate as usize);
            let far = speech(out as usize, long, 1);
            // Someone answers after nine seconds, when the app is quiet.
            let quiet = far.iter().enumerate().map(|(i, s)| if i < out as usize * 9 { *s } else { 0.0 }).collect::<Vec<_>>();
            let mut near = vec![0.0; r * 12];
            let words = speech(r, 3.0, 7);
            near[r * 9..].copy_from_slice(&words);
            let got = room(&quiet, out, &near, rate);
            let echo = loud(&far[out as usize * 6..out as usize * 9]) * 0.5;
            let left = loud(&got[r * 6..r * 9]);
            assert!(left < echo / 30.0, "{out} {rate}: {left} of {echo} is left");
            let answer = loud(&got[r * 10..]);
            assert!(answer > loud(&words[r..]) / 2.0, "{out} {rate}: {answer} of {}", loud(&words[r..]));
        }
    }

    #[test]
    fn nothing_is_kept_when_no_one_listens() {
        let shared = Shared::default();
        lock(&shared).keep(&[1.0; 960], 2, 48_000);
        assert!(lock(&shared).sound.is_empty());
        let e = Echo::new(48_000, shared.clone());
        (0..200).for_each(|_| lock(&shared).keep(&[1.0; 960], 2, 48_000));
        assert_eq!(lock(&shared).sound.len(), 24_000, "not without end");
        drop(e);
        assert!(lock(&shared).sound.is_empty());
        assert!(Echo::new(11_025, shared).is_none());
    }
}

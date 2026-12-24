//! The sound of a video, from any moment on.

use std::sync::Mutex;

use everglass_core::Sound;
use rusty_aac::AacDecoder;

use crate::file::{Shared, SoundTrack};

/// So many pieces before the one that is wanted are decoded too: each is mixed with the one before it.
const BEFORE: usize = 2;
/// Closer than this it just goes on.
const NEAR: f64 = 0.03;

pub struct Voice {
    track: SoundTrack,
    bytes: Shared,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    decoder: Option<AacDecoder>,
    piece: usize,
    /// Decoded, and not yet asked for.
    rest: Vec<f32>,
    /// When the rest begins.
    at: f64,
    rate: u32,
    channels: u16,
    /// How long a piece is, for one that is broken.
    long: usize,
}

impl Voice {
    pub fn new(track: SoundTrack, bytes: Shared) -> Self {
        Self { track, bytes, state: Mutex::default() }
    }

    pub fn from(&self, from: f64, seconds: f64) -> Option<Sound> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.decoder.is_none() || (s.at - from).abs() > NEAR {
            self.go(&mut s, from)?;
        }
        while s.rate == 0 || s.rest.len() < (seconds * f64::from(s.rate)) as usize * usize::from(s.channels) {
            if !self.more(&mut s) {
                break;
            }
        }
        if s.rate == 0 || s.rest.is_empty() {
            return None;
        }
        let wide = usize::from(s.channels);
        let n = ((seconds * f64::from(s.rate)) as usize * wide).clamp(wide, s.rest.len());
        let left = s.rest.split_off(n);
        let out = std::mem::replace(&mut s.rest, left);
        s.at += (n / wide) as f64 / f64::from(s.rate);
        Some(Sound::new(s.rate, s.channels, out))
    }

    fn go(&self, s: &mut State, to: f64) -> Option<()> {
        let decoder = AacDecoder::with_config_bytes(&self.track.config).ok()?;
        let here = self.track.pieces.partition_point(|p| p.at <= to).saturating_sub(1);
        *s = State { decoder: Some(decoder), piece: here.saturating_sub(BEFORE), ..State::default() };
        let begin = self.track.pieces.get(s.piece)?.at;
        while s.rate == 0 || begin + (s.rest.len() / usize::from(s.channels)) as f64 / f64::from(s.rate) <= to {
            if !self.more(s) {
                break;
            }
        }
        if s.rate == 0 {
            return None;
        }
        let early = ((to - begin).max(0.0) * f64::from(s.rate)).round() as usize * usize::from(s.channels);
        s.rest.drain(..early.min(s.rest.len()));
        s.at = to;
        Some(())
    }

    /// Decodes one more piece. False at the end.
    fn more(&self, s: &mut State) -> bool {
        let Some(p) = self.track.pieces.get(s.piece) else { return false };
        s.piece += 1;
        let heard = self.bytes.read(*p).and_then(|b| s.decoder.as_mut()?.decode(&b, None).ok());
        match heard {
            Some(h) if s.rate == 0 || (h.sample_rate, h.channels) == (s.rate, s.channels) => {
                (s.rate, s.channels, s.long) = (h.sample_rate, h.channels.max(1), h.samples.len());
                s.rest.extend(h.samples);
            }
            // A broken one is silent, so that what follows isn't too early.
            _ => s.rest.extend(std::iter::repeat_n(0.0, s.long)),
        }
        true
    }
}

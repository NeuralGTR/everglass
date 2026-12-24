//! What is in an MP4 file, and where.

use std::io::{Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex};

use re_mp4::{StsdBoxContent, Track, TrackKind};

pub trait Bytes: Read + Seek + Send {}
impl<T: Read + Seek + Send> Bytes for T {}

/// The file, for the pictures and the sound alike.
#[derive(Clone)]
pub struct Shared(Arc<Mutex<Box<dyn Bytes>>>);

/// A part of the file that is decoded in one go.
#[derive(Clone, Copy)]
pub struct Piece {
    offset: u64,
    size: u64,
    /// When it is shown or heard, in seconds.
    pub at: f64,
    /// Decoding can begin here.
    pub first: bool,
}

pub struct PictureTrack {
    /// In the order they are decoded in.
    pub pieces: Vec<Piece>,
    /// What the decoder has to know first.
    pub config: Vec<u8>,
    /// Quarter turns to the right.
    pub turns: u8,
}

pub struct SoundTrack {
    pub pieces: Vec<Piece>,
    pub config: [u8; 2],
}

pub struct Film {
    pub seconds: f64,
    pub pictures: PictureTrack,
    pub sound: Option<SoundTrack>,
    pub bytes: Shared,
}

impl Shared {
    pub fn read(&self, p: Piece) -> Option<Vec<u8>> {
        let mut out = vec![0; usize::try_from(p.size).ok()?];
        let mut file = self.0.lock().unwrap_or_else(|e| e.into_inner());
        file.seek(SeekFrom::Start(p.offset)).ok()?;
        file.read_exact(&mut out).ok()?;
        Some(out)
    }
}

impl Film {
    pub fn new(mut bytes: Box<dyn Bytes>) -> Result<Self, String> {
        let size = bytes.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
        bytes.rewind().map_err(|e| e.to_string())?;
        let mp4 = re_mp4::Mp4::read(&mut bytes, size).map_err(|e| format!("This isn't an MP4 file that can be read: {e}"))?;
        let mut pictures = None;
        let mut sound = None;
        for t in mp4.tracks().values() {
            let about = t.trak(&mp4);
            match (&about.mdia.minf.stbl.stsd.contents, t.kind) {
                (StsdBoxContent::Avc1(avc), _) if pictures.is_none() => {
                    let m = &about.tkhd.matrix;
                    let turns = turns([m.a, m.b, m.c, m.d]);
                    pictures = Some(Ok(PictureTrack { pieces: pieces(t, 0.0, size), config: avc.avcc.raw.clone(), turns }));
                }
                (_, Some(TrackKind::Video)) if pictures.is_none() => {
                    let kind = t.codec_string(&mp4).unwrap_or_else(|| "of a kind that isn't known".into());
                    pictures = Some(Err(format!("Only H.264 pictures can be shown, and these are {kind}.")));
                }
                (StsdBoxContent::Mp4a(aac), _) if sound.is_none() => {
                    let Some(es) = &aac.esds else { continue };
                    let c = &es.es_desc.dec_config.dec_specific;
                    // Low complexity, also when more was laid on top of it.
                    let kind = if matches!(c.profile, 5 | 29) { 2 } else { c.profile };
                    // An encoder begins a little early, and the file says by how much.
                    let long = t.duration;
                    let edits = about.edts.as_ref().and_then(|e| e.elst.as_ref()).map_or(&[][..], |e| &e.entries);
                    let early = edits.iter().map(|e| e.media_time).find(|m| *m < long).unwrap_or(0) as f64 / t.timescale.max(1) as f64;
                    if kind < 31 && c.freq_index < 13 {
                        let config = [kind << 3 | c.freq_index >> 1, c.freq_index << 7 | (c.chan_conf & 15) << 3];
                        sound = Some(SoundTrack { pieces: pieces(t, early, size), config });
                    }
                }
                _ => {}
            }
        }
        let pictures = pictures.ok_or("There are no pictures in it.")??;
        let last = pictures.pieces.iter().map(|p| p.at).fold(0.0, f64::max);
        if pictures.pieces.is_empty() {
            return Err("There are no pictures in it.".into());
        }
        // The last picture is shown as long as the one before it.
        let before = pictures.pieces.iter().map(|p| p.at).filter(|at| *at < last).fold(0.0, f64::max);
        let shown = if last > before { last - before } else { 0.04 };
        Ok(Self { seconds: last + shown, pictures, sound, bytes: Shared(Arc::new(Mutex::new(bytes))) })
    }
}

/// Those that are really in the file.
fn pieces(t: &Track, early: f64, size: u64) -> Vec<Piece> {
    let there = |s: &&re_mp4::Sample| s.offset.checked_add(s.size).is_some_and(|end| end <= size);
    let one = |s: &re_mp4::Sample| Piece {
        offset: s.offset,
        size: s.size,
        at: s.composition_timestamp as f64 / s.timescale.max(1) as f64 - early,
        first: s.is_sync,
    };
    t.samples.iter().filter(there).map(one).collect()
}

/// A phone that was held upright writes the pictures lying, and that they have to be turned.
fn turns(m: [i32; 4]) -> u8 {
    match m.map(i32::signum) {
        [0, 1, -1, 0] => 1,
        [-1, 0, 0, -1] => 2,
        [0, -1, 1, 0] => 3,
        _ => 0,
    }
}

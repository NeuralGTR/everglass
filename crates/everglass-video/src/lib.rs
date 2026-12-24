//! Reads MP4 videos for Everglass: H.264 pictures and AAC sound, in Rust alone.
#![warn(missing_docs)]

mod color;
mod file;
mod pictures;
mod voice;

use std::path::Path;

use everglass_core::{Image, Sound, Video, VideoSource};

use file::Film;
use pictures::Pictures;
use voice::Voice;

/// Opens an MP4 file. It is read while it plays, not all at once. Slow for a large one, as its first picture is waited for:
/// do it in [`Cx::spawn`](everglass_core::Cx::spawn).
pub fn open(path: impl AsRef<Path>) -> Result<Video, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    Video::new(Mp4::new(Film::new(Box::new(std::io::BufReader::new(file)))?))
}

/// The same for a file that is in memory.
pub fn read(bytes: Vec<u8>) -> Result<Video, String> {
    Video::new(Mp4::new(Film::new(Box::new(std::io::Cursor::new(bytes)))?))
}

struct Mp4 {
    seconds: f64,
    pictures: Pictures,
    voice: Option<Voice>,
}

impl Mp4 {
    fn new(film: Film) -> Self {
        let Film { seconds, pictures, sound, bytes } = film;
        Self { seconds, voice: sound.map(|s| Voice::new(s, bytes.clone())), pictures: Pictures::new(pictures, seconds, bytes) }
    }
}

impl VideoSource for Mp4 {
    fn seconds(&self) -> f64 {
        self.seconds
    }
    fn picture(&self, at: f64, wait: bool) -> Option<(Image, f64)> {
        self.pictures.at(at, wait)
    }
    fn sound(&self, from: f64, seconds: f64) -> Option<Sound> {
        self.voice.as_ref()?.from(from, seconds)
    }
    fn failed(&self) -> Option<String> {
        self.pictures.failed()
    }
}

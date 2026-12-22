//! One running copy of an app. A second one hands over what it was started with, and ends.

use std::fs::{self, File};
use std::hash::{BuildHasher, RandomState};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Longer than any list of words a system starts a program with.
const MOST: u64 = 1 << 21;

pub(crate) enum Copy {
    /// Nobody else runs. Others are heard for as long as this is there.
    First(Listener),
    /// Another one runs, and has the words now.
    Second,
}

pub(crate) struct Listener {
    /// Locked for as long as the app runs, however it ends.
    _lock: File,
    door: TcpListener,
    word: String,
}

/// Where only this user can read and write.
fn own_folder() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    match () {
        () if cfg!(windows) => var("LOCALAPPDATA"),
        () if cfg!(target_os = "macos") => var("HOME").map(|h| h.join("Library/Caches")),
        () => var("XDG_RUNTIME_DIR").or_else(|| var("HOME").map(|h| h.join(".cache"))),
    }
}

fn private(path: &Path) -> std::io::Result<File> {
    let mut how = fs::OpenOptions::new();
    how.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut how, 0o600);
    how.open(path)
}

/// Finds out whether a copy of the app with this id runs already, and hands it the words if so.
pub(crate) fn begin(id: &str, words: &[String]) -> std::io::Result<Copy> {
    let folder = own_folder().ok_or_else(|| std::io::Error::other("no folder of the user's own"))?;
    begin_in(&folder.join("everglass"), id, words)
}

fn begin_in(folder: &Path, id: &str, words: &[String]) -> std::io::Result<Copy> {
    fs::create_dir_all(folder)?;
    let name: String = id.chars().map(|c| if c.is_alphanumeric() || ".-_".contains(c) { c } else { '_' }).collect();
    let (lock, note) = (private(&folder.join(format!("{name}.lock")))?, folder.join(format!("{name}.door")));
    let start = Instant::now();
    loop {
        if lock.try_lock().is_ok() {
            let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
            // Any program of this computer can knock. Only those of this user can read the word.
            let word: String = (0..4).map(|n| format!("{:016x}", RandomState::new().hash_one((n, Instant::now())))).collect();
            let mut f = private(&note)?;
            f.set_len(0)?;
            writeln!(f, "{} {word}", door.local_addr()?.port())?;
            return Ok(Copy::First(Listener { _lock: lock, door, word }));
        }
        match hand_over(&note, words) {
            Ok(()) => return Ok(Copy::Second),
            // The first one may be about to open its door, or about to end.
            Err(e) if start.elapsed() > Duration::from_secs(5) => return Err(e),
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

fn hand_over(note: &Path, words: &[String]) -> std::io::Result<()> {
    let wrong = || std::io::Error::other("the first copy doesn't answer");
    let note = fs::read_to_string(note)?;
    let (port, word) = note.trim().split_once(' ').ok_or_else(wrong)?;
    let mut to = TcpStream::connect((Ipv4Addr::LOCALHOST, port.parse().map_err(|_| wrong())?))?;
    to.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut all = format!("{word}\n{}\n", words.len());
    for w in words {
        all.push_str(&format!("{}\n{w}", w.len()));
    }
    to.write_all(all.as_bytes())?;
    let mut answer = [0; 2];
    to.read_exact(&mut answer)?;
    if &answer == b"ok" { Ok(()) } else { Err(wrong()) }
}

impl Listener {
    /// Hears others on a thread of its own, for as long as the app runs.
    pub fn listen(self, told: impl Fn(Vec<String>) + Send + 'static) {
        std::thread::spawn(move || {
            for from in self.door.incoming().flatten() {
                if let Some(words) = self.hear(from) {
                    told(words);
                }
            }
        });
    }

    fn hear(&self, from: TcpStream) -> Option<Vec<String>> {
        from.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
        let mut r = BufReader::new((&from).take(MOST));
        let line = |r: &mut BufReader<_>| {
            let mut s = String::new();
            r.read_line(&mut s).ok()?;
            Some(s.trim_end_matches('\n').to_owned())
        };
        if line(&mut r)? != self.word {
            return None;
        }
        let count: usize = line(&mut r)?.parse().ok()?;
        let mut words = Vec::new();
        for _ in 0..count {
            let size = line(&mut r)?.parse().ok()?;
            let mut word = Vec::new();
            r.by_ref().take(size).read_to_end(&mut word).ok()?;
            words.push(String::from_utf8(word).ok()?);
        }
        (&from).write_all(b"ok").ok()?;
        Some(words)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn a_second_copy_hands_over_its_words_and_a_stranger_is_not_heard() {
        let folder = std::env::temp_dir().join(format!("everglass-one-{}", std::process::id()));
        let words = ["notes://open/7".to_owned(), "two\nlines, ü".to_owned(), String::new()];
        let Copy::First(first) = begin_in(&folder, "com.example/app", &[]).unwrap() else { panic!("nobody else runs") };
        let port = first.door.local_addr().unwrap().port();
        let (tx, rx) = channel();
        first.listen(move |w| tx.send(w).unwrap());
        let mut stranger = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stranger.write_all(b"guess\n1\n4\nevil").unwrap();
        assert!(matches!(begin_in(&folder, "com.example/app", &words).unwrap(), Copy::Second));
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), words);
        assert!(rx.try_recv().is_err(), "the stranger was heard");
        assert!(matches!(begin_in(&folder, "com.example.other", &[]).unwrap(), Copy::First(_)));
        fs::remove_dir_all(folder).unwrap();
    }
}

//! Plays silence on the real loudspeaker, in two pieces, and says whether it was told of their ends in time. Then it plays
//! silence that is fed from another thread. With
//! `EVERGLASS_MICROPHONE` set it listens for a moment too, plays noise, fed and in one piece, and checks that its echo is
//! taken out, and the system may ask whether it is allowed.

use everglass::prelude::*;

struct Sounds {
    listens: bool,
    over: Vec<f64>,
    heard: f64,
    /// How loud the noise it played came back: as it is, with the echo taken out, and the same for noise in one piece.
    loud: [Loud; 3],
    round: usize,
}

/// How loud a second is.
#[derive(Clone, Copy, Default, Debug)]
struct Loud {
    /// Of its pieces, and how many there are.
    all: f32,
    pieces: u16,
    /// Of the loudest piece, a twentieth of a second.
    most: f32,
}

impl Loud {
    fn hear(&mut self, s: &Sound) {
        self.all += s.loudness();
        self.pieces += 1;
        self.most = self.most.max(s.loudness());
    }
    fn mean(&self) -> f32 {
        self.all / f32::from(self.pieces.max(1))
    }
}

/// The most of an echo that may be left in a second, and in the loudest piece of it. Now and then a single syllable comes
/// through quietly, whichever way it was played: in 168 rounds the worst were 1/22 of the second and 1/7 of a piece.
const LEFT: f32 = 0.1;
const LEFT_AT_MOST: f32 = 0.25;

#[derive(Clone, Debug)]
enum Msg {
    Begin,
    Played(Result<(), String>),
    Fed(f64),
    Stopped(bool),
    Heard(Heard),
    Echo(Heard),
    Noise,
    Late,
}

const LONG: f64 = 0.5;

impl App for Sounds {
    type Msg = Msg;
    fn start(&mut self, cx: &mut Cx<Msg>) {
        cx.after(0.5, Msg::Begin);
        cx.after(45.0, Msg::Late);
    }
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        println!("{:.2} {m:?}", cx.now());
        match m {
            Msg::Begin => {
                // Other than any device is likely to be, so that it has to be changed for it.
                let silence = Sound::new(22050, 1, vec![0.0; (LONG * 22050.0) as usize]);
                cx.play("silence", silence.clone(), Msg::Played);
                cx.play("silence", silence, Msg::Played);
            }
            Msg::Played(Ok(())) => {
                self.over.push(cx.now());
                if let [a, b] = self.over[..] {
                    let apart = b - a;
                    assert!((apart - LONG).abs() < 0.2, "the second piece took {apart:.2} seconds");
                    let (live, feed) = LiveSound::new();
                    cx.play_live("live", &live);
                    let silence = Sound::new(22050, 1, vec![0.0; 22050 * 2]);
                    cx.work("feeding", move |tell| {
                        // More than may wait: a loudspeaker that takes nothing would leave half a second.
                        give(&feed, &silence);
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        tell.send(Msg::Fed(live.waiting()));
                        // The app stops it, and whoever feeds is told.
                        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
                        while feed.push(22050, 1, &[0.0; 441]) && std::time::Instant::now() < until {
                            std::thread::sleep(std::time::Duration::from_millis(20));
                        }
                        tell.send(Msg::Stopped(!feed.push(22050, 1, &[0.0; 441])));
                    });
                }
            }
            Msg::Fed(waits) => {
                assert!(waits < 0.4, "{waits:.2} seconds of what was fed still wait");
                cx.stop("live");
            }
            Msg::Stopped(told) => {
                assert!(told, "whoever feeds wasn't told that no one plays it");
                if self.listens {
                    cx.listen("ear", Msg::Heard);
                } else {
                    println!("Sound works.");
                    cx.quit();
                }
            }
            Msg::Heard(Heard::Started) => {}
            Msg::Heard(Heard::Sound(s)) => {
                self.heard += s.seconds();
                if self.heard > 1.0 {
                    cx.stop("ear");
                    self.heard = 0.0;
                    cx.listen("echo", Msg::Echo);
                }
            }
            // This microphone hears what is played, and here that is noise.
            Msg::Echo(Heard::Started) if self.round == 2 => cx.play("noise", noise(), |_| Msg::Noise),
            Msg::Echo(Heard::Started) => {
                let (live, feed) = LiveSound::new();
                cx.play_live("noise", &live);
                std::thread::spawn(move || give(&feed, &noise()));
            }
            Msg::Noise => {}
            Msg::Echo(Heard::Sound(s)) => {
                self.heard += s.seconds();
                // Learning the room comes first.
                if self.heard > 4.0 {
                    self.loud[self.round].hear(&s);
                }
                if self.heard > 5.0 {
                    cx.stop("echo");
                    cx.stop("noise");
                    self.heard = 0.0;
                    if self.round == 2 {
                        let [echo, rounds @ ..] = self.loud;
                        println!("The echo was {:.4}, at most {:.4}.", echo.mean(), echo.most);
                        let mut why = Vec::new();
                        if echo.most < 0.01 {
                            why.push("what was fed is not heard".to_owned());
                        }
                        for (how, left) in ["fed", "in one piece"].into_iter().zip(rounds) {
                            let (mean, most) = (left.mean() / echo.mean(), left.most / echo.most);
                            println!("Of the noise {how} {mean:.4} is left, at most {most:.4}.");
                            if mean > LEFT {
                                why.push(format!("the echo of the noise {how} is not taken out"));
                            }
                            if most > LEFT_AT_MOST {
                                why.push(format!("a piece of the noise {how} comes through too loud"));
                            }
                        }
                        if !why.is_empty() {
                            fail(&why.join(", "));
                        }
                        println!("Sound and the microphone work.");
                        cx.quit();
                    } else {
                        self.round += 1;
                        cx.converse("echo", Msg::Echo);
                    }
                }
            }
            Msg::Echo(Heard::Failed(why)) => fail(&why),
            Msg::Echo(Heard::Refused) => fail("the microphone is not allowed"),
            Msg::Played(Err(why)) | Msg::Heard(Heard::Failed(why)) => fail(&why),
            Msg::Heard(Heard::Refused) => fail("the microphone is not allowed"),
            Msg::Late => fail("it isn't done after 45 seconds"),
        }
    }
    fn view(&self, _: &Env) -> El<Msg> {
        col().p(20.0).child(text("Playing silence"))
    }
}

/// Feeds it in pieces of 20 ms, as fast as they are heard, until no one plays it any more.
fn give(feed: &SoundFeed, sound: &Sound) {
    let begin = std::time::Instant::now();
    for (n, piece) in (0_u32..).zip(sound.samples().chunks(sound.rate() as usize / 50)) {
        std::thread::sleep((begin + std::time::Duration::from_millis(20) * n).saturating_duration_since(std::time::Instant::now()));
        if !feed.push(sound.rate(), 1, piece) {
            return;
        }
    }
}

/// Six seconds in syllables, like speech.
fn noise() -> Sound {
    let (mut seed, mut low) = (1_u32, 0.0_f32);
    let one = |i: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        low += ((seed >> 8) as f32 / 8_388_608.0 - 1.0 - low) * 0.25;
        low * 0.8 * (f64::from(i) / 48_000.0 * 3.0 * std::f64::consts::TAU).sin().max(0.0) as f32
    };
    Sound::new(48_000, 1, (0..48_000 * 6).map(one).collect::<Vec<_>>())
}

fn fail(why: &str) {
    println!("It doesn't work: {why}");
    std::process::exit(1);
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let listens = std::env::var_os("EVERGLASS_MICROPHONE").is_some();
    everglass::run("Sounds", Sounds { listens, over: Vec::new(), heard: 0.0, loud: [Loud::default(); 3], round: 0 })
}

//! Plays silence on the real loudspeaker, in two pieces, and says whether it was told of their ends in time. With
//! `EVERGLASS_MICROPHONE` set it listens for a moment too, plays noise and checks that its echo is taken out, and the system may ask whether it is allowed.

use everglass::prelude::*;

struct Sounds {
    listens: bool,
    over: Vec<f64>,
    heard: f64,
    /// How loud the noise it played came back: as it is, and with the echo taken out.
    loud: [f32; 2],
    clear: bool,
}

#[derive(Clone, Debug)]
enum Msg {
    Begin,
    Played(Result<(), String>),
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
        cx.after(30.0, Msg::Late);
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
                    if self.listens {
                        cx.listen("ear", Msg::Heard);
                    } else {
                        println!("Sound works.");
                        cx.quit();
                    }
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
            Msg::Echo(Heard::Started) => cx.play("noise", noise(), |_| Msg::Noise),
            Msg::Noise => {}
            Msg::Echo(Heard::Sound(s)) => {
                self.heard += s.seconds();
                // Learning the room comes first.
                if self.heard > 4.0 {
                    let loud = &mut self.loud[usize::from(self.clear)];
                    *loud = loud.max(s.loudness());
                }
                if self.heard > 5.0 {
                    cx.stop("echo");
                    cx.stop("noise");
                    self.heard = 0.0;
                    if self.clear {
                        let [echo, left] = self.loud;
                        println!("The echo was {echo:.4}, and {left:.4} of it is left.");
                        if echo < 0.01 || left > echo / 10.0 {
                            fail("the echo is not taken out");
                        }
                        println!("Sound and the microphone work.");
                        cx.quit();
                    } else {
                        self.clear = true;
                        cx.converse("echo", Msg::Echo);
                    }
                }
            }
            Msg::Echo(Heard::Failed(why)) => fail(&why),
            Msg::Echo(Heard::Refused) => fail("the microphone is not allowed"),
            Msg::Played(Err(why)) | Msg::Heard(Heard::Failed(why)) => fail(&why),
            Msg::Heard(Heard::Refused) => fail("the microphone is not allowed"),
            Msg::Late => fail("nothing more came for 30 seconds"),
        }
    }
    fn view(&self, _: &Env) -> El<Msg> {
        col().p(20.0).child(text("Playing silence"))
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
    everglass::run("Sounds", Sounds { listens, over: Vec::new(), heard: 0.0, loud: [0.0; 2], clear: false })
}

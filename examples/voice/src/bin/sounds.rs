//! Plays silence on the real loudspeaker, in two pieces, and says whether it was told of their ends in time. With
//! `EVERGLASS_MICROPHONE` set it listens for a moment too, and the system may ask whether it is allowed.

use everglass::prelude::*;

struct Sounds {
    listens: bool,
    over: Vec<f64>,
    heard: f64,
}

#[derive(Clone, Debug)]
enum Msg {
    Begin,
    Played(Result<(), String>),
    Heard(Heard),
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
                    println!("Sound and the microphone work.");
                    cx.quit();
                }
            }
            Msg::Played(Err(why)) | Msg::Heard(Heard::Failed(why)) => fail(&why),
            Msg::Heard(Heard::Refused) => fail("the microphone is not allowed"),
            Msg::Late => fail("nothing more came for 30 seconds"),
        }
    }
    fn view(&self, _: &Env) -> El<Msg> {
        col().p(20.0).child(text("Playing silence"))
    }
}

fn fail(why: &str) {
    println!("It doesn't work: {why}");
    std::process::exit(1);
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let listens = std::env::var_os("EVERGLASS_MICROPHONE").is_some();
    everglass::run("Sounds", Sounds { listens, over: Vec::new(), heard: 0.0 })
}

//! Sounds that are played, and what the microphone hears.

use everglass::agent::Session;
use everglass::prelude::*;

#[derive(Default)]
struct Talks {
    log: Vec<String>,
    heard: Vec<Sound>,
}

#[derive(Clone)]
enum Msg {
    Say(&'static str, f64),
    Said(&'static str, Result<(), String>),
    Hold(bool),
    Listen,
    Converse,
    Heard(Heard),
    Stop(&'static str),
}

fn tone(seconds: f64) -> Sound {
    Sound::new(8000, 1, vec![0.5; (seconds * 8000.0) as usize])
}

impl App for Talks {
    type Msg = Msg;
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Say(what, seconds) => cx.play("voice", tone(seconds), move |r| Msg::Said(what, r)),
            Msg::Said(what, r) => self.log.push(format!("{what} {r:?} at {:.1}", cx.now())),
            Msg::Hold(yes) => cx.pause("voice", yes),
            Msg::Listen => cx.listen("mic", Msg::Heard),
            Msg::Converse => cx.converse("mic", Msg::Heard),
            Msg::Heard(Heard::Sound(s)) => self.heard.push(s),
            Msg::Heard(h) => self.log.push(format!("{h:?}")),
            Msg::Stop(key) => cx.stop(key),
        }
    }
    fn view(&self, env: &Env) -> El<Msg> {
        let b = |name: &str, m| ui::button(&env.theme, name, m);
        col()
            .child(b("One", Msg::Say("one", 1.0)))
            .child(b("Two", Msg::Say("two", 0.5)))
            .child(b("Hold", Msg::Hold(true)))
            .child(b("On", Msg::Hold(false)))
            .child(b("Listen", Msg::Listen))
            .child(b("Converse", Msg::Converse))
            .child(b("Stop voice", Msg::Stop("voice")))
            .child(b("Stop mic", Msg::Stop("mic")))
            .child(text(self.log.join(", ")).key("log"))
            .child(text(format!("{:.2}", Sound::join(&self.heard).seconds())).key("heard"))
    }
}

fn press(s: &mut Session, names: &[&str]) {
    names.iter().for_each(|n| s.click(&format!("button \"{n}\"")).unwrap());
}

fn log(s: &mut Session) -> String {
    s.find("#log").unwrap().name
}

#[test]
fn pieces_with_one_key_follow_each_other() {
    let mut s = everglass::test(Talks::default());
    press(&mut s, &["One", "Two"]);
    assert_eq!(log(&mut s), "");
    assert!(s.look().contains("the app plays a sound: voice"));
    s.wait(0.9);
    assert_eq!(log(&mut s), "");
    s.wait(0.2);
    assert_eq!(log(&mut s), "one Ok(()) at 1.0");
    s.wait(1.0);
    assert_eq!(log(&mut s), "one Ok(()) at 1.0, two Ok(()) at 1.5", "the second began when the first was over");
    assert_eq!(s.played().iter().map(|p| (p.0.as_str(), p.1.seconds())).collect::<Vec<_>>(), [("voice", 1.0), ("voice", 0.5)]);
    assert!(!s.look().contains("the app plays"));
}

#[test]
fn it_is_held_goes_on_and_is_cut_off() {
    let mut s = everglass::test(Talks::default());
    press(&mut s, &["One"]);
    s.wait(0.5);
    press(&mut s, &["Hold"]);
    assert!(s.look().contains("the app plays a sound, held: voice"));
    s.wait(5.0);
    assert_eq!(log(&mut s), "");
    press(&mut s, &["On"]);
    s.wait(0.6);
    assert_eq!(log(&mut s), "one Ok(()) at 6.0");
    press(&mut s, &["Two", "One", "Hold", "Stop voice"]);
    s.wait(3.0);
    assert_eq!(log(&mut s), "one Ok(()) at 6.0", "what was cut off is not told");
    press(&mut s, &["Two"]);
    s.wait(1.0);
    assert!(log(&mut s).contains("two"), "it is not held any more");
}

#[test]
fn the_microphone_hears_only_while_it_is_on() {
    let mut s = everglass::test(Talks::default());
    assert!(s.hear("mic", &tone(1.0)).is_err());
    press(&mut s, &["Listen"]);
    assert_eq!(log(&mut s), "Started");
    assert!(s.look().contains("the app listens: mic"));
    s.hear("mic", &tone(1.0)).unwrap();
    assert_eq!(s.find("#heard").unwrap().name, "1.00");
    press(&mut s, &["Stop mic"]);
    assert!(!s.look().contains("the app listens"));
    assert!(s.hear("mic", &tone(1.0)).is_err());
    let file = std::env::temp_dir().join(format!("everglass-{}.wav", std::process::id()));
    std::fs::write(&file, tone(0.5).to_wav()).unwrap();
    press(&mut s, &["Listen"]);
    s.step(&format!("hear mic = {}", file.display())).unwrap();
    std::fs::remove_file(file).unwrap();
    assert_eq!(s.find("#heard").unwrap().name, "1.50");
}

#[test]
fn a_no_ends_it_and_it_can_be_asked_again() {
    let mut s = everglass::test(Talks::default());
    s.microphone(false);
    press(&mut s, &["Listen"]);
    assert_eq!(log(&mut s), "Refused");
    assert!(!s.look().contains("the app listens"));
    s.microphone(true);
    press(&mut s, &["Listen"]);
    assert_eq!(log(&mut s), "Refused, Started");
}

#[test]
fn an_app_that_talks_hears_the_user_too() {
    let mut s = everglass::test(Talks::default());
    press(&mut s, &["Converse", "One"]);
    let look = s.look();
    assert!(look.contains("voice") && look.contains("mic"), "it plays and listens at once: {look}");
    s.hear("mic", &tone(0.5)).unwrap();
    assert_eq!(s.find("#heard").unwrap().name, "0.50");
    press(&mut s, &["Stop mic"]);
    assert!(s.hear("mic", &tone(0.5)).is_err());
}

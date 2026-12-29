//! Sounds that are played, and what the microphone hears.

use everglass::agent::Session;
use everglass::prelude::*;

#[derive(Default)]
struct Talks {
    log: Vec<String>,
    heard: Vec<Sound>,
    page: Option<LiveSound>,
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
    Live(&'static str),
    HoldLive(bool),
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
            Msg::Live(key) => self.page.iter().for_each(|p| cx.play_live(key, p)),
            Msg::HoldLive(yes) => cx.pause("page", yes),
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
            .child(b("Live", Msg::Live("page")))
            .child(b("Live as voice", Msg::Live("voice")))
            .child(b("Hold live", Msg::HoldLive(true)))
            .child(b("Live on", Msg::HoldLive(false)))
            .child(b("Stop live", Msg::Stop("page")))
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

fn with_page() -> (Session, LiveSound, SoundFeed) {
    let (page, feed) = LiveSound::new();
    (everglass::test(Talks { page: Some(page.clone()), ..Talks::default() }), page, feed)
}

#[test]
fn what_is_fed_plays_until_it_is_stopped_and_nothing_of_it_is_kept() {
    let (mut s, page, feed) = with_page();
    press(&mut s, &["Live", "Live"]);
    let other = feed.clone();
    assert!(std::thread::spawn(move || other.push(8000, 1, &[0.5; 1600])).join().unwrap());
    let look = s.look();
    assert_eq!(look.matches("the app plays a sound: page").count(), 1, "{look}");
    s.wait(0.1);
    assert!((page.waiting() - 0.1).abs() < 0.02, "it goes on with the app's clock: {}", page.waiting());
    s.wait(1.0);
    assert_eq!(page.waiting(), 0.0);
    assert!(s.look().contains("the app plays a sound: page"), "more may come");
    press(&mut s, &["Stop live"]);
    assert!(!feed.push(8000, 1, &[0.5; 80]) && page.waiting() == 0.0);
    assert!(!s.look().contains("the app plays"));
    press(&mut s, &["Live"]);
    assert!(feed.push(8000, 1, &[0.5; 80]), "it can be played again");
    assert!(s.played().is_empty() && log(&mut s).is_empty());
}

#[test]
fn a_live_sound_is_over_with_its_feed() {
    let (mut s, _, feed) = with_page();
    press(&mut s, &["Live"]);
    feed.push(8000, 1, &[0.5; 1600]);
    drop(feed);
    s.wait(0.1);
    assert!(s.look().contains("the app plays a sound: page"), "what is left is still played");
    s.wait(0.2);
    assert!(!s.look().contains("the app plays"));
}

#[test]
fn a_live_sound_is_held_and_goes_on() {
    let (mut s, page, feed) = with_page();
    press(&mut s, &["Live"]);
    feed.push(8000, 1, &[0.5; 1600]);
    press(&mut s, &["Hold live"]);
    let waits = page.waiting();
    s.wait(1.0);
    assert!(s.look().contains("the app plays a sound, held: page"));
    assert_eq!(page.waiting(), waits);
    for _ in 0..100 {
        assert!(feed.push(8000, 1, &[0.5; 160]));
    }
    assert_eq!(page.waiting(), 0.5, "no more than half a second waits");
    press(&mut s, &["Live on"]);
    s.wait(1.0);
    assert_eq!(page.waiting(), 0.0);
}

#[test]
fn a_key_has_pieces_or_a_live_sound_and_that_has_one_key() {
    let (mut s, page, feed) = with_page();
    press(&mut s, &["Live"]);
    press(&mut s, &["Hold live"]);
    feed.push(8000, 1, &[0.5; 1600]);
    press(&mut s, &["Live as voice"]);
    let look = s.look();
    assert!(look.contains("the app plays a sound: voice") && !look.contains(": page"), "{look}");
    assert!(page.waiting() > 0.0, "it goes on under the other key");
    press(&mut s, &["One"]);
    assert!(!feed.push(8000, 1, &[0.5; 80]), "the piece took its place");
    s.wait(1.1);
    assert!(log(&mut s).starts_with("one Ok(())"));
    press(&mut s, &["Two", "Live as voice"]);
    s.wait(1.0);
    assert!(!log(&mut s).contains("two"), "and it took the place of a piece");
}

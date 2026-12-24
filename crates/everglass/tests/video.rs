//! Videos: they play on the app's clock, sound and all, go where the app says, and everyone can tell where they are.

use everglass::prelude::*;

/// Ten seconds of ten pictures a second. The red of each says which it is.
struct Numbers;

impl VideoSource for Numbers {
    fn seconds(&self) -> f64 {
        10.0
    }
    fn picture(&self, at: f64, _: bool) -> Option<(Image, f64)> {
        let nth = ((at * 10.0 + 1e-6) as usize).min(99);
        let one = [nth as u8, 0, 0, 255];
        Some((Image::brief(4, 4, one.repeat(16))?, (nth + 1) as f64 / 10.0))
    }
    fn sound(&self, from: f64, seconds: f64) -> Option<Sound> {
        let seconds = seconds.min(10.0 - from);
        // Which second it is can be heard.
        Some(Sound::new(1000, 1, vec![from as f32 / 100.0; (seconds * 1000.0).round() as usize]))
    }
    fn failed(&self) -> Option<String> {
        None
    }
}

struct Player {
    video: Video,
    there: bool,
    plays: bool,
    repeats: bool,
    at: f64,
    log: Vec<String>,
}

#[derive(Clone)]
enum Msg {
    Plays(bool),
    Go(f64),
    Close,
    Video(VideoEvent),
}

impl App for Player {
    type Msg = Msg;
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Plays(yes) => self.plays = yes,
            Msg::Go(to) => cx.seek("clip", to),
            Msg::Close => self.there = false,
            Msg::Video(VideoEvent::At(at)) => self.at = at,
            Msg::Video(e) => {
                self.plays = false;
                self.log.push(format!("{e:?}"));
            }
        }
    }
    fn view(&self, env: &Env) -> El<Msg> {
        let clip = || {
            let v = video(&self.video).key("clip").label("Numbers").size(80.0, 80.0).paused(!self.plays).on_video(Msg::Video);
            if self.repeats { v.repeats() } else { v }
        };
        let b = |name: &str, m| ui::button(&env.theme, name, m);
        col()
            .maybe(self.there.then(clip))
            .child(b("Play", Msg::Plays(true)))
            .child(b("Stop", Msg::Plays(false)))
            .child(b("Near the end", Msg::Go(9.5)))
            .child(b("Back", Msg::Go(2.0)))
            .child(b("Close", Msg::Close))
            .child(text(format!("{:.1} {}", self.at, self.log.join(" "))).key("log"))
    }
}

fn player() -> Player {
    Player { video: Video::new(Numbers).unwrap(), there: true, plays: false, repeats: false, at: 0.0, log: Vec::new() }
}

/// Which picture is seen.
fn seen(s: &mut everglass::agent::Session) -> usize {
    let p = s.picture();
    p.rgba[(20 * p.width as usize + 20) * 4].into()
}

fn press(s: &mut everglass::agent::Session, name: &str) {
    s.click(&format!("button \"{name}\"")).unwrap();
}

fn value(s: &mut everglass::agent::Session) -> String {
    s.find("#clip").unwrap().value.unwrap()
}

#[test]
fn it_plays_stops_and_goes_elsewhere() {
    let mut s = everglass::test(player());
    s.wait(1.0);
    assert_eq!((seen(&mut s), value(&mut s).as_str()), (0, "paused, 0:00 of 0:10"));
    press(&mut s, "Play");
    s.wait(3.05);
    assert_eq!((seen(&mut s), value(&mut s).as_str()), (30, "plays, 0:03 of 0:10"));
    assert!(s.look().contains("video \"Numbers\""), "{}", s.look());
    press(&mut s, "Stop");
    s.wait(5.0);
    assert_eq!(seen(&mut s), 30);
    press(&mut s, "Near the end");
    s.wait(0.1);
    assert_eq!((seen(&mut s), value(&mut s).as_str()), (95, "paused, 0:09 of 0:10"));
    press(&mut s, "Play");
    s.wait(1.0);
    assert_eq!((seen(&mut s), value(&mut s).as_str()), (99, "over, 0:10 of 0:10"));
    assert_eq!(s.find("#log").unwrap().name, "10.0 Over");
    // Going on from the end starts it over.
    press(&mut s, "Play");
    s.wait(1.05);
    assert_eq!(seen(&mut s), 10);
}

#[test]
fn its_sound_goes_with_it() {
    let mut s = everglass::test(player());
    s.wait(0.5);
    assert!(s.played().is_empty(), "it stands still");
    press(&mut s, "Play");
    s.wait(2.0);
    let long = |s: &everglass::agent::Session| s.played().iter().map(|p| p.1.seconds()).sum::<f64>();
    assert!((2.5..4.0).contains(&long(&s)), "a second ahead: {}", long(&s));
    // Each piece begins where the one before it ended.
    let mut at = 0.0;
    for (_, piece) in s.played() {
        assert!((f64::from(piece.samples()[0]) - at / 100.0).abs() < 1e-4);
        at += piece.seconds();
    }
    press(&mut s, "Stop");
    let before = s.played().len();
    s.wait(3.0);
    assert_eq!(s.played().len(), before);
    press(&mut s, "Near the end");
    press(&mut s, "Play");
    s.wait(0.1);
    assert!((s.played()[before].1.samples()[0] - 0.095).abs() < 1e-4, "it goes on where the pictures are");
    press(&mut s, "Close");
    let before = s.played().len();
    s.wait(1.0);
    assert_eq!(s.played().len(), before);
}

#[test]
fn it_can_start_over_by_itself() {
    let mut s = everglass::test(Player { plays: true, repeats: true, ..player() });
    s.wait(12.05);
    assert_eq!(seen(&mut s), 20);
    assert!(!s.find("#log").unwrap().name.contains("Over"));
}

#[test]
fn a_secret_video_is_covered_and_one_without_a_label_is_found() {
    struct Secret(Video);
    impl App for Secret {
        type Msg = ();
        fn update(&mut self, _: (), _: &mut Cx<()>) {}
        fn view(&self, _: &Env) -> El<()> {
            video(&self.0).key("clip").secret().size(80.0, 80.0)
        }
    }
    let mut s = everglass::test(Secret(Video::new(Numbers).unwrap()));
    s.wait(5.05);
    assert_ne!(seen(&mut s), 50);
    assert!(s.audit().iter().any(|f| f.element == "video"), "{:?}", s.audit());
}

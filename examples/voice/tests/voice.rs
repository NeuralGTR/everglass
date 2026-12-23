//! The recorder, used the way a person uses it.

use everglass::Sound;
use everglass::agent::Session;
use voice::Voice;

fn what(s: &mut Session) -> String {
    s.find("#what").unwrap().name
}

fn said(seconds: f64) -> Sound {
    Sound::new(16000, 1, vec![0.2; (seconds * 16000.0) as usize])
}

#[test]
fn what_is_said_is_played_back() {
    let mut s = everglass::test(Voice::default());
    assert!(s.click("button \"Play\"").is_err(), "there is nothing to play");
    s.click("button \"Record\"").unwrap();
    s.hear("voice", &said(1.5)).unwrap();
    assert_eq!(what(&mut s), "Listening, 1.5 seconds");
    s.click("button \"Stop\"").unwrap();
    assert!(s.hear("voice", &said(1.0)).is_err(), "it no longer listens");
    s.click("button \"Play\"").unwrap();
    assert!((s.played()[0].1.seconds() - 1.5).abs() < 0.001);
    s.wait(1.0);
    s.click("button \"Pause\"").unwrap();
    s.wait(3.0);
    assert_eq!(what(&mut s), "Paused");
    s.click("button \"Go on\"").unwrap();
    s.wait(0.6);
    assert_eq!(what(&mut s), "1.5 seconds recorded");
    assert!(s.audit().is_empty(), "{:?}", s.audit());
}

#[test]
fn a_no_says_what_to_do() {
    let mut s = everglass::test(Voice::default());
    s.microphone(false);
    s.click("button \"Record\"").unwrap();
    assert!(s.find("#trouble").unwrap().name.starts_with("Allow the microphone"));
    assert!(s.find("button \"Record\"").is_ok());
}

//! The player, used the way a person uses it, with a real file.

use everglass::agent::Session;
use player::Player;

fn bright(s: &mut Session) -> i32 {
    let p = s.picture();
    p.rgba[(100 * p.width as usize + 360) * 4].into()
}

/// How bright the picture is at this moment. In the file it is 16 and 7 more ten times a second.
fn meant(at: f64) -> i32 {
    ((at * 10.0 + 0.001).floor() * 7.0 * 255.0 / 219.0) as i32
}

#[test]
fn a_file_is_played() {
    let mut s = everglass::test(Player::default());
    assert!(bright(&mut s) < 4);
    s.click("button \"Play\"").unwrap();
    s.wait(1.55);
    assert!((bright(&mut s) - meant(1.5)).abs() < 5, "{} {}", bright(&mut s), meant(1.5));
    assert_eq!(s.find("#time").unwrap().name, "0:01 of 0:03");
    assert_eq!(s.find("#video").unwrap().value.unwrap(), "plays, 0:01 of 0:03");
    assert!(!s.played().is_empty());
    s.wait(2.0);
    assert_eq!(s.find("#video").unwrap().value.unwrap(), "over, 0:03 of 0:03");
    assert!((bright(&mut s) - meant(2.9)).abs() < 5);
    assert!(s.find("button \"Play\"").is_ok());
    assert!(s.audit().is_empty(), "{:?}", s.audit());
}

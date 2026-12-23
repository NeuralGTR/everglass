use everglass::agent::Session;
use everglass::{Input, Point};

fn app() -> Session {
    everglass::test(chat::Chat::default())
}

#[test]
fn a_reply_streams_in_and_can_be_stopped() {
    let mut s = app();
    s.fill("#message", "Hello").unwrap();
    s.click("button \"Send\"").unwrap();
    s.wait(0.5);
    s.click("button \"Stop\"").unwrap();
    let so_far = s.look();
    s.wait(1.0);
    assert_eq!(so_far, s.look());
    assert!(s.find("button \"Send\"").is_ok());
}

#[test]
fn the_newest_words_stay_in_sight_unless_the_user_scrolled_up() {
    let offset = |s: &mut Session| s.find("#messages").unwrap().scroll.unwrap();
    let mut s = app();
    let (at, end) = offset(&mut s);
    assert!((at - end).abs() < 1.0, "it opens at the end: {at} of {end}");
    s.fill("#message", "Hello").unwrap();
    s.click("button \"Send\"").unwrap();
    s.wait(3.0);
    let (at, longer) = offset(&mut s);
    assert!(longer > end && (at - longer).abs() < 1.0, "{at} of {longer}");
    s.scroll("#messages", -300.0).unwrap();
    let (up, _) = offset(&mut s);
    s.fill("#message", "Again").unwrap();
    s.click("button \"Send\"").unwrap();
    s.wait(1.0);
    assert!((offset(&mut s).0 - up).abs() < 1.0);
}

#[test]
fn ten_thousand_rows_cost_as_much_as_the_ones_in_sight() {
    let mut s = app();
    assert!(s.nodes().len() < 200);
    s.scroll("#chats", 230_000.0).unwrap();
    s.click("\"Chat 5005\"").unwrap();
    assert!(s.find("heading \"Chat 5005\"").is_ok());
}

#[test]
fn a_phone_gets_a_drawer() {
    let mut s = app();
    s.set("size 375x812, touch").unwrap();
    assert!(s.find("#sidebar").is_err());
    s.click("button \"Chats\"").unwrap();
    s.click("\"Chat 3\"").unwrap();
    assert!(s.find("#sidebar").is_err());
    assert!(s.find("heading \"Chat 3\"").is_ok());
}

#[test]
fn it_passes_the_audit_everywhere() {
    let found = app().audit_everywhere();
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn misspelled_words_are_marked_and_put_right() {
    let mut s = app();
    s.dictionary(|word, language| {
        assert_eq!(language, "en");
        (word == "teh" || word == "wrod").then(|| if word == "teh" { vec!["the".into(), "tea".into()] } else { Vec::new() })
    });
    let marked = |s: &mut Session| s.find("#message").unwrap().misspelled;
    s.step("type teh").unwrap();
    s.wait(1.0);
    assert!(marked(&mut s).is_empty(), "a word isn't judged while it is written");
    s.app().handle(Input::Text(" best wrod".into()));
    assert_eq!(marked(&mut s), ["teh"], "it is known already");
    s.wait(0.5);
    let plain = s.picture();
    s.app().handle(Input::Text(" is".into()));
    assert_eq!(marked(&mut s), ["teh", "wrod"]);
    assert!(s.look().contains("misspelled: teh, wrod"), "{}", s.look());
    assert!(s.picture() != plain);
    // The other mouse button on it says what may have been meant.
    let field = s.find("#message").unwrap().rect;
    s.app().handle(Input::Context(Point::new(field.x0 + 24.0, field.center().y)));
    s.settle();
    assert!(s.find("menu-item \"tea\"").is_ok(), "{}", s.look());
    s.click("menu-item \"the\"").unwrap();
    assert_eq!(s.find("#message").unwrap().value.unwrap(), "the best wrod is");
    assert_eq!(marked(&mut s), ["wrod"]);
    s.key("primary+z").unwrap();
    assert_eq!(s.find("#message").unwrap().value.unwrap(), "teh best wrod is");
}

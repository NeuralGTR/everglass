use everglass::agent::{Session, Step, serve};
use notes::Notes;

fn app() -> Session {
    everglass::test(Notes::default())
}

#[test]
fn a_note_is_added_ticked_and_deleted() {
    let mut s = app();
    s.fill("#draft", "Buy milk").unwrap();
    s.key("enter").unwrap();
    assert_eq!(s.find("#draft").unwrap().value.as_deref(), Some(""));
    s.click("check-box \"Buy milk\"").unwrap();
    assert!(s.look().contains("check-box \"Buy milk\""));
    s.click("\"Delete Buy milk\"").unwrap();
    s.click("#confirm").unwrap();
    assert!(s.find("\"Buy milk\"").is_err());
}

#[test]
fn a_dialog_keeps_everything_behind_it_out_of_reach() {
    let mut s = app();
    s.click("\"Delete Water the plants\"").unwrap();
    let e = s.click("#add").unwrap_err();
    assert!(e.contains("covered"), "{e}");
    s.key("escape").unwrap();
    assert!(s.find("#dialog").is_err());
    s.click("#add").unwrap();
}

#[test]
fn the_keyboard_stays_in_a_dialog_and_goes_back_after() {
    let mut s = app();
    s.click("#draft").unwrap();
    s.click("\"Delete Water the plants\"").unwrap();
    for _ in 0..4 {
        s.key("tab").unwrap();
        let focused = s.nodes().into_iter().find(|n| n.focused).expect("something has the keyboard");
        assert!(["Keep", "Delete"].contains(&focused.name.as_str()), "{focused}");
    }
    s.key("escape").unwrap();
    let focused = s.nodes().into_iter().find(|n| n.focused).expect("the keyboard went back");
    assert_eq!(focused.name, "Delete Water the plants");
}

#[test]
fn a_secret_is_in_no_text_or_picture_an_agent_gets() {
    let mut a = app();
    a.fill("#pin", "4321").unwrap();
    assert!(!a.look().contains("4321"));
    a.click("#draft").unwrap();
    let one = a.png();
    a.fill("#pin", "8765").unwrap();
    a.click("#draft").unwrap();
    assert!(one == a.png(), "the picture tells two secrets apart");
    assert!(!a.as_test("t").contains("assert_eq!(s.find(\"#pin\")"));
}

#[test]
fn the_same_steps_make_the_same_picture() {
    let play = || {
        let mut s = app();
        for step in ["fill #draft = One", "key enter", "set size 375x812, dark, touch", "wait 0.05"] {
            s.run(Step::parse(step).unwrap()).unwrap();
        }
        s.picture()
    };
    let (a, b) = (play(), play());
    assert!(a == b);
    assert_eq!((a.width, a.height), (375, 812));
}

#[test]
fn every_screen_passes_the_audit_everywhere() {
    let mut s = app();
    let found = s.audit_everywhere();
    assert!(found.is_empty(), "{:#?}", found);
    s.click("\"Delete Water the plants\"").unwrap();
    let found = s.audit_everywhere();
    assert!(found.is_empty(), "{:#?}", found);
}

#[test]
fn steps_survive_being_written_down() {
    for line in ["click button \"Save\"", "fill #a = b = c", "type hi", "key primary+k", "scroll #l -30", "wait 0.5", "set dark, touch"] {
        assert_eq!(Step::parse(line).unwrap().to_string(), line);
    }
    for bad in ["", "click", "jump #a", "fill #a", "wait soon", "scroll #a"] {
        assert!(Step::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn an_agent_uses_it_over_mcp() {
    let ask = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r##"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"do","arguments":{"steps":["fill #draft = Milk","key enter"]}}}"##,
        r##"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"do","arguments":{"steps":["click #nothing"]}}}"##,
        "not json",
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"source","arguments":{"x":40,"y":45}}}"#,
    ];
    let mut out = Vec::new();
    serve(&mut app(), "notes", ask.join("\n").as_bytes(), &mut out).unwrap();
    let out = String::from_utf8(out).unwrap();
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 5, "{out}");
    assert!(lines[1].contains("Milk") && !lines[1].contains("isError"), "{}", lines[1]);
    assert!(lines[2].contains("\"isError\":true"), "{}", lines[2]);
    assert!(lines[3].contains("-32700"), "{}", lines[3]);
    assert!(lines[4].contains("examples/notes/src/lib.rs:"), "{}", lines[4]);
}

#[test]
fn the_audit_sees_what_is_wrong() {
    use everglass::prelude::*;
    struct Bad;
    impl App for Bad {
        type Msg = ();
        fn update(&mut self, (): (), _: &mut Cx<()>) {}
        fn view(&self, _: &Env) -> El<()> {
            col()
                .w_full()
                .h_full()
                .align(Align::Start)
                .child(text("Hard to read").color(Color::from_rgba8(225, 225, 225, 255)))
                .child(row().size(10.0, 10.0).on_press(()))
                .child(row().w(40.0).child(text("Far too long for its box").fixed()))
        }
    }
    let found = everglass::test(Bad).audit();
    let has = |r: Rule| found.iter().any(|f| f.rule == r);
    assert!(has(Rule::Contrast) && has(Rule::SmallTarget) && has(Rule::NoName), "{found:#?}");
}

#[test]
fn assistive_tools_can_press_and_write() {
    use everglass::accesskit::{Action, ActionData, ActionRequest, NodeId, TreeId};
    let mut s = app();
    let ask = |s: &mut Session, who: &str, action, text: Option<&str>| {
        let target_node = NodeId(s.find(who).unwrap().id);
        s.app().access(ActionRequest { action, target_tree: TreeId::ROOT, target_node, data: text.map(|t| ActionData::Value(t.into())) });
        s.settle();
    };
    ask(&mut s, "#draft", Action::SetValue, Some("Buy"));
    ask(&mut s, "#draft", Action::ReplaceSelectedText, Some(" milk"));
    assert_eq!(s.find("#draft").unwrap().value.as_deref(), Some("Buy milk"));
    ask(&mut s, "#add", Action::Click, None);
    assert!(s.find("check-box \"Buy milk\"").is_ok());
}

#[test]
fn one_picture_shows_every_situation_and_no_secret() {
    let mut s = app();
    let was = s.app().env().clone();
    let with = |s: &mut Session, field: &str, words: &str| {
        s.fill(field, words).unwrap();
        s.overview()
    };
    let one = with(&mut s, "#pin", "1111");
    assert_eq!(*s.app().env(), was, "the app is as it was");
    // The corner of the first screen, and of the dark one beside it.
    let at = |x: usize, y: usize| one.rgba[(y * usize::from(one.width) + x) * 4];
    assert!(at(30, 440) > 200, "a phone");
    assert!(at(24 + 188 + 24 + 6, 440) < 60, "a dark phone");
    assert!(with(&mut s, "#pin", "7777") == one, "what is secret is covered");
    assert!(with(&mut s, "#draft", "Milk") != one, "what isn't can be seen");
}

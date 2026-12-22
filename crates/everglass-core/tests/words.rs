#![cfg(feature = "languages")]
//! Translations from files: mistakes are told with their line, and what a language lacks is found.

use everglass_core::{Env, Translations};

#[test]
fn mistakes_in_a_file_are_told_with_their_line() {
    let e = Translations::new().add("en", "one = One\n\ntwo = { $n\n").err().unwrap();
    assert!(e.starts_with("en, line 3") || e.starts_with("en, line 4"), "{e}");
    assert!(Translations::new().add("not a language", "").is_err());
    assert!(Translations::new().add("en", "one = One\none = Again\n").err().unwrap().contains("one"));
}

#[test]
fn what_a_language_lacks_is_found_and_the_first_stands_in() {
    let w = Translations::new().add("en", "hello = Hello { $name }\nbye = Bye\n    .tip = Leaves\nonly = Only\n").unwrap();
    let w = w
        .add(
            "de",
            "hello = { $n ->\n    [one] Hallo { $nam }\n   *[other] Hallo { $name }\n }\nbye = Tschüs\n    .tip = Geht\nmehr = Mehr\n",
        )
        .unwrap();
    let p = w.problems();
    assert_eq!(p.len(), 4, "{p:#?}");
    for part in ["hello uses $n,", "hello uses $nam,", "de has no only", "de has mehr"] {
        assert!(p.iter().any(|p| p.contains(part)), "{part}: {p:#?}");
    }
    let say = w.of(&Env { language: "de-AT".into(), ..Env::default() });
    assert_eq!(
        (say.say("bye"), say.say("bye.tip"), say.say("only"), say.say("nothing")),
        ("Tschüs".into(), "Geht".into(), "Only".into(), "nothing".into())
    );
}

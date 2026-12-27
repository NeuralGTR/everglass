//! The system's dictionary, for fields that mark misspelled words.

use everglass_core::{Drive, SpellAsk};

use crate::{Event, EventLoopProxy};

/// Whether this system has one that can be asked.
const HERE: bool = cfg!(any(target_os = "macos", target_os = "windows", target_os = "linux"));

pub struct Speller {
    /// Where answers go that take a while.
    #[cfg_attr(not(any(target_os = "windows", target_os = "linux")), expect(dead_code, reason = "macOS answers at once"))]
    proxy: EventLoopProxy<Event>,
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    to: Option<std::sync::mpsc::Sender<(String, SpellAsk)>>,
}

impl Speller {
    pub fn new(proxy: EventLoopProxy<Event>) -> Self {
        Self {
            proxy,
            #[cfg(any(target_os = "windows", target_os = "linux"))]
            to: None,
        }
    }

    /// Looks up what a window wants to know.
    pub fn follow(&mut self, window: &str, app: &mut dyn Drive) {
        app.set_spelling(HERE);
        for ask in app.take_spelling() {
            self.look_up(window, app, ask);
        }
    }

    #[cfg(target_os = "macos")]
    fn look_up(&mut self, _: &str, app: &mut dyn Drive, ask: SpellAsk) {
        let found = mac::look_up(&ask);
        app.learn_spelling(ask, found);
    }

    /// Starting a program or a service and reading a dictionary takes too long to wait for here.
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    fn look_up(&mut self, window: &str, _: &mut dyn Drive, ask: SpellAsk) {
        let to = self.to.get_or_insert_with(|| {
            let (to, asked) = std::sync::mpsc::channel::<(String, SpellAsk)>();
            let proxy = self.proxy.clone();
            std::thread::spawn(move || {
                #[cfg(target_os = "windows")]
                let mut windows = windows::Windows::default();
                for (window, ask) in asked {
                    #[cfg(target_os = "windows")]
                    let found = windows.look_up(&ask);
                    #[cfg(target_os = "linux")]
                    let found = program::look_up(&ask);
                    if proxy.send_event(Event::Spelled(window, ask, found)).is_err() {
                        return;
                    }
                }
            });
            to
        });
        // Its thread only ends with the app.
        let _ = to.send((window.to_owned(), ask));
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    fn look_up(&mut self, _: &str, _: &mut dyn Drive, _: SpellAsk) {}
}

#[cfg(target_os = "macos")]
mod mac {
    use everglass_core::SpellAsk;
    use objc2_app_kit::NSSpellChecker;
    use objc2_foundation::{NSRange, NSString};

    pub fn look_up(ask: &SpellAsk) -> Vec<String> {
        let (SpellAsk::Text { text, language } | SpellAsk::Word { word: text, language } | SpellAsk::Learn { word: text, language }) = ask;
        let checker = NSSpellChecker::sharedSpellChecker();
        // It would guess the language of every few words, and miss mistakes that are words somewhere else.
        checker.setAutomaticallyIdentifiesLanguages(false);
        let whole = language.replace('-', "_");
        let short = whole.split('_').next().unwrap_or_default();
        let Some(language) = [&whole, short].map(NSString::from_str).into_iter().find(|l| checker.setLanguage(l)) else {
            return Vec::new();
        };
        let said = NSString::from_str(text);
        if matches!(ask, SpellAsk::Learn { .. }) {
            checker.learnWord(&said);
            return Vec::new();
        }
        if matches!(ask, SpellAsk::Word { .. }) {
            let all = NSRange::new(0, said.length());
            let found = checker.guessesForWordRange_inString_language_inSpellDocumentWithTag(all, &said, Some(&language), 0);
            return found.map_or(Vec::new(), |f| f.iter().map(|w| w.to_string()).collect());
        }
        let mut out = Vec::new();
        let mut at = 0;
        while at < said.length() {
            let found = checker.checkSpellingOfString_startingAt(&said, at as isize);
            // After the last it begins again at the start.
            if found.length == 0 || found.location < at {
                break;
            }
            out.push(said.substringWithRange(found).to_string());
            at = found.location + found.length;
        }
        out
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_system_finds_mistakes() {
            let of = |text: &str, language: &str| look_up(&SpellAsk::Text { text: text.into(), language: language.into() });
            assert_eq!(of("😀 I made a speling mistake in teh text", "en"), ["speling", "teh"]);
            assert_eq!(of("nothing wrong here", "en-US"), [""; 0]);
            assert_eq!(of("wrod", "xx"), [""; 0], "a language it doesn't know");
            let meant = look_up(&SpellAsk::Word { word: "speling".into(), language: "en".into() });
            assert!(meant.iter().any(|w| w == "spelling"), "{meant:?}");
        }
    }
}

#[cfg(target_os = "windows")]
mod windows {
    use everglass_core::SpellAsk;
    use spellkit::Checker;

    /// The dictionary that was asked last, and its language. None for a language that Windows has no dictionary for.
    #[derive(Default)]
    pub struct Windows(Option<(String, Option<Checker>)>);

    impl Windows {
        pub fn look_up(&mut self, ask: &SpellAsk) -> Vec<String> {
            let (SpellAsk::Text { text, language } | SpellAsk::Word { word: text, language } | SpellAsk::Learn { word: text, language }) =
                ask;
            if self.0.as_ref().is_none_or(|(l, _)| l != language) {
                self.0 = Some((language.clone(), open(language)));
            }
            let Some((_, Some(checker))) = &mut self.0 else { return Vec::new() };
            match ask {
                SpellAsk::Text { .. } => checker.check(text).map(|e| e.text().to_owned()).collect(),
                SpellAsk::Word { .. } => checker.suggest(text),
                SpellAsk::Learn { .. } => {
                    // A dictionary that takes no words is no reason to stop: the app remembers it for as long as it runs.
                    let _ = checker.learn(text);
                    Vec::new()
                }
            }
        }
    }

    /// Windows has dictionaries for countries: `en` alone may be none.
    fn open(language: &str) -> Option<Checker> {
        let short = language.split('-').next().unwrap_or_default();
        let country = if short == "en" { "US".to_owned() } else { short.to_uppercase() };
        [language, &format!("{short}-{country}"), short].into_iter().find_map(|l| Checker::with_locale(l).ok())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn windows_finds_mistakes() {
            let mut w = Windows::default();
            let mut of = |text: &str, language: &str| w.look_up(&SpellAsk::Text { text: text.into(), language: language.into() });
            assert_eq!(of("😀 I made a speling mistake in the texxt", "en"), ["speling", "texxt"]);
            assert_eq!(of("nothing wrong here", "en-US"), [""; 0]);
            assert_eq!(of("wrod", "xx"), [""; 0], "a language it doesn't know");
            let meant = w.look_up(&SpellAsk::Word { word: "speling".into(), language: "en".into() });
            assert!(meant.iter().any(|w| w == "spelling"), "{meant:?}");
        }
    }
}

/// `aspell` and `hunspell` are what Linux systems have, and both can be talked to in the same way.
#[cfg(any(target_os = "linux", test))]
mod program {
    use std::io::Write;
    use std::process::{Command, Stdio};

    use everglass_core::SpellAsk;

    #[cfg_attr(not(target_os = "linux"), expect(dead_code, reason = "only what reads the answer is tested elsewhere"))]
    pub fn look_up(ask: &SpellAsk) -> Vec<String> {
        let (SpellAsk::Text { text, language } | SpellAsk::Word { word: text, language } | SpellAsk::Learn { word: text, language }) = ask;
        let whole = language.replace('-', "_");
        let short = whole.split('_').next().unwrap_or_default();
        let country = if short == "en" { "US".to_owned() } else { short.to_uppercase() };
        let aspell = [&whole, short].map(|l| ("aspell", vec!["-a".into(), format!("--lang={l}"), "--encoding=utf-8".into()]));
        let hunspell = [whole.clone(), format!("{short}_{country}"), short.to_owned()]
            .map(|l| ("hunspell", vec!["-a".to_owned(), "-i".into(), "utf-8".into(), "-d".into(), l]));
        let said = aspell.into_iter().chain(hunspell).find_map(|(name, args)| run(name, &args, &line(ask, text))).unwrap_or_default();
        let found = read(&said);
        match ask {
            SpellAsk::Text { .. } => found.into_iter().map(|f| f.0).collect(),
            SpellAsk::Word { .. } => found.into_iter().next().map_or(Vec::new(), |f| f.1),
            SpellAsk::Learn { .. } => Vec::new(),
        }
    }

    /// What a program is given. A `*` before a word adds it to the user's own dictionary, and `#` keeps that; a `^` says that
    /// no word on the line is a command.
    fn line(ask: &SpellAsk, text: &str) -> String {
        match ask {
            // Only letters, so that it is one word and no other command.
            SpellAsk::Learn { .. } if text.chars().all(|c| c.is_alphabetic() || matches!(c, '\'' | '’')) => format!("*{text}\n#\n"),
            SpellAsk::Learn { .. } => "\n".into(),
            _ => format!("^{}\n", text.replace(['\n', '\r'], " ")),
        }
    }

    /// None when it isn't there, or doesn't know the language.
    fn run(name: &str, args: &[String], line: &str) -> Option<String> {
        let mut c = Command::new(name);
        let mut child = c.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        let mut to = child.stdin.take()?;
        let line = line.to_owned();
        let writer = std::thread::spawn(move || to.write_all(line.as_bytes()));
        let out = child.wait_with_output().ok()?;
        (writer.join().is_ok_and(|w| w.is_ok()) && out.status.success()).then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// Each misspelled word, with what may have been meant.
    fn read(said: &str) -> Vec<(String, Vec<String>)> {
        let word = |l: &str| Some(l.get(2..)?.split(' ').next()?.to_owned());
        said.lines()
            .filter_map(|l| match l.as_bytes().first()? {
                b'&' => Some((word(l)?, l.split_once(": ")?.1.split(", ").map(str::to_owned).collect())),
                b'#' => Some((word(l)?, Vec::new())),
                _ => None,
            })
            .collect()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn what_the_programs_say_is_read() {
            let said = "@(#) International Ispell Version 3.1.20\n*\n& speling 2 10: spelling, spieling\n*\n# xqzw 20\n\n";
            let meant = vec!["spelling".to_owned(), "spieling".to_owned()];
            assert_eq!(read(said), [("speling".to_owned(), meant), ("xqzw".to_owned(), Vec::new())]);
        }

        #[test]
        fn a_word_to_learn_is_no_other_command() {
            let learn = |word: &str| line(&SpellAsk::Learn { word: word.into(), language: "en".into() }, word);
            assert_eq!(learn("naïveté"), "*naïveté\n#\n");
            assert_eq!(learn("a\n!"), "\n");
            let text = SpellAsk::Text { text: "*a\n#".into(), language: "en".into() };
            assert_eq!(line(&text, "*a\n#"), "^*a #\n");
        }

        #[cfg(target_os = "linux")]
        #[test]
        fn a_program_finds_mistakes() {
            // CI installs one and says so. Other machines may have none.
            if std::env::var_os("EVERGLASS_HAS_DICTIONARY").is_none() {
                return;
            }
            let of = |text: &str, language: &str| look_up(&SpellAsk::Text { text: text.into(), language: language.into() });
            assert_eq!(of("I made a speling mistake", "en"), ["speling"]);
            assert_eq!(of("*nothing wrong here", "en-US"), [""; 0]);
            assert_eq!(of("wrod", "xx"), [""; 0], "a language it doesn't know");
            let meant = look_up(&SpellAsk::Word { word: "speling".into(), language: "en".into() });
            assert!(meant.iter().any(|w| w == "spelling"), "{meant:?}");
        }
    }
}

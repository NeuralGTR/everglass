//! Which words of a field are misspelled. The runtime knows no dictionary: it says what it wants to know, and the window,
//! a test or an agent's session answers.

use std::collections::{HashMap, HashSet};
use std::hash::BuildHasher;
use std::ops::Range;

use crate::app::App;
use crate::el::{Kind, Span};
use crate::runtime::Runtime;

/// How long nothing has to be typed before a text is looked at.
const QUIET: f64 = 0.4;
/// More texts than this are not remembered as looked at.
const MOST: usize = 4000;
/// The most words that are offered instead of one.
pub(crate) const OFFERED: usize = 5;

/// What a runtime wants to know of a dictionary. The language is a tag such as `en` or `pt-BR`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SpellAsk {
    /// Which words of this text are misspelled?
    Text {
        /// One paragraph.
        text: String,
        /// What it is written in.
        language: String,
    },
    /// What may have been meant by this word?
    Word {
        /// The misspelled word.
        word: String,
        /// What it is written in.
        language: String,
    },
    /// This word is right: the user's dictionary should know it from now on. It needs no answer.
    Learn {
        /// The word.
        word: String,
        /// What it is written in.
        language: String,
    },
}

/// What is known so far.
#[derive(Default)]
pub(crate) struct Spelling {
    on: bool,
    looked_at: HashSet<u64>,
    wrong: HashMap<(String, String), Option<Vec<String>>>,
    /// Each with the field it is for.
    asks: Vec<(u64, SpellAsk)>,
    due: f64,
    /// The field and the start of the word that is being typed, which isn't marked before it is done.
    typing: Option<(u64, usize)>,
    /// Words that the user said are right.
    learned: HashSet<(String, String)>,
    /// The field and the word that the menu was opened on.
    menu: Option<(u64, (String, String))>,
}

/// The words of a text. What looks like an address, a file or a name in a program is left out, and so are scripts that
/// don't put spaces between words.
pub(crate) fn words(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let start = move |part: &str| part.as_ptr() as usize - text.as_ptr() as usize;
    let plain = |part: &&str| {
        let odd = part.contains(['@', '/', '\\', '_', '#']) || part.chars().any(char::is_numeric);
        // A point in the middle, as in `notes.txt`.
        !odd && !part.trim_matches(|c: char| !c.is_alphabetic()).contains('.')
    };
    text.split_whitespace().filter(plain).flat_map(move |part| {
        let from = start(part);
        let mark = |c: char| matches!(c, '\u{300}'..='\u{36f}' | '\u{900}'..='\u{dff}');
        part.split(move |c: char| !(c.is_alphabetic() || mark(c) || c == '\'' || c == '’')).filter_map(move |w| {
            let at = from + (w.as_ptr() as usize - part.as_ptr() as usize);
            let inner = w.trim_matches(['\'', '’']);
            let at = at + (inner.as_ptr() as usize - w.as_ptr() as usize);
            let spaced =
                |c: char| !matches!(c, '\u{e00}'..='\u{eff}' | '\u{1000}'..='\u{109f}' | '\u{1780}'..='\u{17ff}' | '\u{2e80}'..='\u{d7ff}');
            (inner.chars().count() > 1 && inner.chars().all(spaced)).then(|| at..at + inner.len())
        })
    })
}

/// Marks these parts of a text.
pub(crate) fn marked(spans: Vec<Span>, wrong: &[Range<usize>], color: peniko::Color) -> Vec<Span> {
    let mut out = Vec::with_capacity(spans.len() + wrong.len() * 2);
    let mut at = 0;
    for s in spans {
        let all = at..at + s.text.len();
        let mut from = 0;
        for w in wrong.iter().filter(|w| w.start < all.end && w.end > all.start) {
            let (a, b) = (w.start.max(all.start) - at, w.end.min(all.end) - at);
            if a > from {
                out.push(Span { text: s.text[from..a].into(), ..s.clone() });
            }
            out.push(Span { text: s.text[a..b].into(), ..s.clone() }.wavy(color));
            from = b;
        }
        if from < s.text.len() || s.text.is_empty() {
            out.push(Span { text: s.text[from..].into(), ..s.clone() });
        }
        at = all.end;
    }
    out
}

/// The words of a text that a dictionary is asked about, in order.
pub fn spelled_words(text: &str) -> Vec<&str> {
    words(text).map(|w| &text[w]).collect()
}

impl<A: App> Runtime<A> {
    /// What the text of a field is written in, when it is looked at at all.
    fn written_in(&self, i: usize) -> Option<String> {
        let n = &self.nodes[i];
        let language = n.el.spelled.as_ref().filter(|_| self.spelling.on && !n.secret && !n.disabled)?;
        Some(if language.is_empty() { self.env.language.clone() } else { language.clone() })
    }

    /// The words to mark in a field. What isn't known yet is asked for.
    pub(crate) fn misspelled(&mut self, i: usize) -> Vec<Range<usize>> {
        let Some(language) = self.written_in(i) else { return Vec::new() };
        let id = self.nodes[i].id;
        let Kind::Input { value, .. } = &self.nodes[i].el.kind else { return Vec::new() };
        let typing = self.spelling.typing.filter(|t| t.0 == id).map(|t| t.1);
        let mut wrong = Vec::new();
        for w in words(value) {
            if typing != Some(w.start) && self.spelling.wrong.contains_key(&(language.clone(), value[w.clone()].to_owned())) {
                wrong.push(w);
            }
        }
        // What was asked before the last letter is out of date.
        self.spelling.asks.retain(|(of, ask)| *of != id || !matches!(ask, SpellAsk::Text { .. }));
        for text in value.lines().filter(|l| words(l).next().is_some()) {
            if !self.spelling.looked_at.contains(&number(&language, text)) {
                self.spelling.asks.push((id, SpellAsk::Text { text: text.into(), language: language.clone() }));
                self.spelling.due = self.now + QUIET;
            }
        }
        wrong
    }

    /// Sees whether another word is being typed. True when the marks have to be made anew.
    pub(crate) fn follow_typing(&mut self) -> bool {
        if !self.spelling.on {
            return false;
        }
        let word = || {
            let i = self.index(self.focused?)?;
            self.written_in(i)?;
            let Kind::Input { value, .. } = &self.nodes[i].el.kind else { return None };
            let caret = self.states.get(&self.nodes[i].id)?.edit.range(value);
            let word = words(value).find(|w| caret.is_empty() && w.end == caret.end)?;
            Some((self.nodes[i].id, word.start))
        };
        let now = word();
        std::mem::replace(&mut self.spelling.typing, now) != now
    }

    /// The misspelled word that is selected in a field, and its language.
    fn wrong_word(&self, i: usize) -> Option<(String, String)> {
        let language = self.written_in(i)?;
        let Kind::Input { value, .. } = &self.nodes[i].el.kind else { return None };
        let word = value[self.states.get(&self.nodes[i].id)?.edit.range(value)].to_owned();
        Some((language, word)).filter(|k| self.spelling.wrong.contains_key(k))
    }

    /// Asks what may have been meant by the selected word, for the menu that opens on it.
    pub(crate) fn ask_instead(&mut self, i: usize) {
        let id = self.nodes[i].id;
        self.spelling.menu = self.wrong_word(i).map(|key| (id, key));
        if let Some((_, key)) = &self.spelling.menu
            && self.spelling.wrong[key].is_none()
        {
            self.spelling.asks.push((id, SpellAsk::Word { word: key.1.clone(), language: key.0.clone() }));
        }
    }

    /// What may have been meant by the word that the menu of a field was opened on, as far as that is known.
    pub(crate) fn instead(&self, id: u64) -> &[String] {
        let key = self.spelling.menu.as_ref().filter(|m| m.0 == id).map(|m| &m.1);
        key.and_then(|key| self.spelling.wrong.get(key)?.as_deref()).unwrap_or_default()
    }

    /// The misspelled word that the menu of a field was opened on.
    pub(crate) fn misspelled_word(&self, id: u64) -> Option<&str> {
        let (of, key) = self.spelling.menu.as_ref()?;
        (*of == id && self.spelling.wrong.contains_key(key)).then_some(&key.1)
    }

    /// The word that the menu was opened on is right.
    pub(crate) fn learn_word(&mut self) {
        let Some((id, key)) = self.spelling.menu.take() else { return };
        self.spelling.wrong.remove(&key);
        self.spelling.learned.insert(key.clone());
        self.spelling.asks.push((id, SpellAsk::Learn { language: key.0, word: key.1 }));
        self.dirty = true;
    }

    /// When there is something to ask for.
    pub(crate) fn spelling_due(&self) -> Option<f64> {
        let word = self.spelling.asks.iter().any(|(_, a)| !matches!(a, SpellAsk::Text { .. }));
        (!self.spelling.asks.is_empty()).then_some(if word { self.now } else { self.spelling.due })
    }

    pub(crate) fn turn_spelling(&mut self, on: bool) {
        if self.spelling.on != on {
            self.spelling = Spelling { on, learned: std::mem::take(&mut self.spelling.learned), ..Default::default() };
            self.dirty = true;
        }
    }

    pub(crate) fn asked_spelling(&mut self) -> Vec<SpellAsk> {
        self.refresh();
        if self.spelling_due().is_none_or(|due| due > self.now) {
            return Vec::new();
        }
        let quiet = self.spelling.due <= self.now;
        let (now, later) =
            std::mem::take(&mut self.spelling.asks).into_iter().partition(|(_, a)| quiet || !matches!(a, SpellAsk::Text { .. }));
        self.spelling.asks = later;
        let now: Vec<(u64, SpellAsk)> = now;
        // What is asked for isn't asked for again while the answer is on its way.
        for (_, ask) in &now {
            if let SpellAsk::Text { text, language } = ask {
                if self.spelling.looked_at.len() > MOST {
                    self.spelling.looked_at.clear();
                }
                self.spelling.looked_at.insert(number(language, text));
            }
        }
        now.into_iter().map(|(_, a)| a).collect()
    }

    pub(crate) fn told_spelling(&mut self, ask: SpellAsk, answer: Vec<String>) {
        match ask {
            SpellAsk::Text { language, .. } => {
                for key in answer.into_iter().map(|word| (language.clone(), word)) {
                    if !self.spelling.learned.contains(&key) {
                        self.spelling.wrong.entry(key).or_default();
                    }
                }
            }
            SpellAsk::Word { word, language } => {
                if let Some(known) = self.spelling.wrong.get_mut(&(language, word)) {
                    *known = Some(answer.into_iter().take(OFFERED).collect());
                }
            }
            SpellAsk::Learn { .. } => {}
        }
        self.dirty = true;
    }
}

fn number(language: &str, text: &str) -> u64 {
    rustc_hash::FxBuildHasher.hash_one((language, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_found_and_addresses_arent() {
        let of = |s: &'static str| words(s).map(|w| &s[w]).collect::<Vec<_>>();
        assert_eq!(of("Isn't it “fine”, really? A well-known 'thing'."), ["Isn't", "it", "fine", "really", "well", "known", "thing"]);
        assert_eq!(of("see notes.txt, me@example.com, https://example.com/a and foo_bar 3rd end."), ["see", "and", "end"]);
        assert_eq!(of("güzel bir gün 今日は สวัสดี"), ["güzel", "bir", "gün"]);
    }

    #[test]
    fn a_mark_can_go_over_parts() {
        let spans = marked(vec![Span::new("one wr"), Span::new("od two").bold()], &[4..8, 9..12], peniko::Color::BLACK);
        let said: Vec<_> = spans.iter().map(|s| (s.text.as_str(), s.bold, s.wavy.is_some())).collect();
        assert_eq!(said, [("one ", false, false), ("wr", false, true), ("od", true, true), (" ", true, false), ("two", true, true)]);
    }
}

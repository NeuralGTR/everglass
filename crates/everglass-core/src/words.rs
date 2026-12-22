//! An app's words in several languages.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use fluent_syntax::ast::{CallArguments, Entry, Expression, InlineExpression, Pattern, PatternElement};
use intl_memoizer::{IntlLangMemoizer, Memoizable};
use unic_langid::LanguageIdentifier;

use crate::app::Env;
use crate::language::{choose_language, main_part, reads_right_to_left};

/// What an app says, in every language it speaks, read from files in the format of [Project
/// Fluent](https://projectfluent.org), which has plurals for every language. Cheap to clone.
///
/// ```
/// # use everglass_core::{Env, Translations};
/// let words = Translations::new()
///     .add("en", "found = { $count ->\n    [one] One file\n   *[other] { $count } files\n }")?
///     .add("tr", "found = { $count } dosya")?;
/// let env = Env::default();
/// assert_eq!(words.of(&env).with("found", [("count", 1200.into())]), "1,200 files");
/// # Ok::<(), String>(())
/// ```
#[derive(Clone, Default)]
pub struct Translations(Vec<Rc<Language>>);

struct Language {
    name: String,
    bundle: FluentBundle<FluentResource>,
    /// Every text, with what has to be put into it.
    texts: BTreeMap<String, BTreeSet<String>>,
}

/// Something to put into a text.
#[derive(Clone, Debug, PartialEq)]
pub enum Put {
    /// Words, put in as they are.
    Text(String),
    /// Written as the language writes numbers, and what plurals go by.
    Number(f64),
}

impl From<&str> for Put {
    fn from(s: &str) -> Self {
        Self::Text(s.into())
    }
}
impl From<String> for Put {
    fn from(s: String) -> Self {
        Self::Text(s)
    }
}
macro_rules! numbers {
    ($($t:ty)*) => {$(
        impl From<$t> for Put {
            fn from(n: $t) -> Self {
                Self::Number(n as f64)
            }
        }
    )*};
}
numbers!(i32 i64 u32 u64 usize f64);

/// The language the formatter of a bundle is for.
struct Named(String);

impl Memoizable for Named {
    type Args = ();
    type Error = ();
    fn construct(lang: LanguageIdentifier, (): ()) -> Result<Self, ()> {
        Ok(Self(lang.to_string()))
    }
}

fn written(v: &FluentValue<'_>, memo: &IntlLangMemoizer) -> Option<String> {
    let FluentValue::Number(n) = v else { return None };
    memo.with_try_get::<Named, _, _>((), |l| crate::local::digits(&l.0, &n.as_string())).ok()
}

impl Translations {
    /// No languages yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds the words of a language, such as `en` or `pt-BR`. The first one stands in for what the others lack. An error
    /// says in which line a mistake is.
    pub fn add(mut self, language: &str, file: &str) -> Result<Self, String> {
        let id: LanguageIdentifier = language.parse().map_err(|_| format!("{language} isn't the name of a language."))?;
        let read = FluentResource::try_new(file.to_owned()).map_err(|(_, e)| {
            let all = e.iter().map(|e| {
                let line = file.as_bytes()[..e.pos.start.min(file.len())].iter().filter(|b| **b == b'\n').count() + 1;
                format!("{language}, line {line}: {}", e.kind)
            });
            all.collect::<Vec<_>>().join("\n")
        })?;
        let mut texts = BTreeMap::new();
        for e in read.entries() {
            let Entry::Message(m) = e else { continue };
            let mut take = |key: String, p: &Pattern<&str>| {
                let mut needs = BTreeSet::new();
                in_pattern(p, &mut needs);
                texts.insert(key, needs);
            };
            if let Some(p) = &m.value {
                take(m.id.name.into(), p);
            }
            m.attributes.iter().for_each(|a| take(format!("{}.{}", m.id.name, a.id.name), &a.value));
        }
        let mut bundle = FluentBundle::new(vec![id]);
        // The marks that keep what is put in apart from the text around it only matter where the two may be read in
        // different directions.
        bundle.set_use_isolating(reads_right_to_left(language));
        bundle.set_formatter(Some(written));
        bundle.add_builtins().map_err(|e| e.to_string())?;
        bundle.add_resource(read).map_err(|e| {
            let all = e.iter().map(|e| format!("{language}: {e}"));
            all.collect::<Vec<_>>().join("\n")
        })?;
        self.0.push(Rc::new(Language { name: language.into(), bundle, texts }));
        Ok(self)
    }

    /// For [`App::languages`](crate::App::languages).
    pub fn languages(&self) -> Vec<String> {
        self.0.iter().map(|l| l.name.clone()).collect()
    }

    /// The words in the language of the window.
    pub fn of(&self, env: &Env) -> Say {
        let name = choose_language(std::slice::from_ref(&env.language), &self.languages());
        let main = |l: &&Rc<Language>| l.name == name || !l.name.contains('-') && l.name == main_part(&name);
        Say { own: self.0.iter().find(main).or(self.0.first()).cloned(), first: self.0.first().cloned() }
    }

    /// What is wrong with the languages next to the first one: texts they lack, texts it doesn't have, and things put into
    /// a text that it isn't given. Keep it empty with a test.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        let Some((first, others)) = self.0.split_first() else { return out };
        for l in others {
            for (key, given) in &first.texts {
                match l.texts.get(key) {
                    None => out.push(format!("{} has no {key}", l.name)),
                    Some(needs) => out.extend(
                        needs.difference(given).map(|n| format!("{}: {key} uses ${n}, which it doesn't have in {}", l.name, first.name)),
                    ),
                }
            }
            let more = l.texts.keys().filter(|k| !first.texts.contains_key(*k));
            out.extend(more.map(|k| format!("{} has {k}, which {} doesn't", l.name, first.name)));
        }
        out
    }
}

/// The words of one language.
#[derive(Clone)]
pub struct Say {
    own: Option<Rc<Language>>,
    first: Option<Rc<Language>>,
}

impl Say {
    /// A text by its name, or one of its parts as `name.part`. The name itself when there is no such text.
    pub fn say(&self, name: &str) -> String {
        self.with(name, [])
    }

    /// A text with things put into it.
    pub fn with<const N: usize>(&self, name: &str, put: [(&str, Put); N]) -> String {
        let mut args = FluentArgs::new();
        for (key, value) in put {
            args.set(
                key.to_owned(),
                match value {
                    Put::Text(s) => FluentValue::from(s),
                    Put::Number(n) => FluentValue::from(n),
                },
            );
        }
        let (id, part) = name.split_once('.').map_or((name, None), |(id, p)| (id, Some(p)));
        for l in self.own.iter().chain(&self.first) {
            let Some(m) = l.bundle.get_message(id) else { continue };
            let pattern = match part {
                Some(p) => m.get_attribute(p).map(|a| a.value()),
                None => m.value(),
            };
            if let Some(p) = pattern {
                // What is missing is written as its name, so it is seen.
                return l.bundle.format_pattern(p, Some(&args), &mut Vec::new()).into_owned();
            }
        }
        name.to_owned()
    }
}

fn in_pattern(p: &Pattern<&str>, out: &mut BTreeSet<String>) {
    for e in &p.elements {
        if let PatternElement::Placeable { expression } = e {
            in_expression(expression, out);
        }
    }
}

fn in_expression(e: &Expression<&str>, out: &mut BTreeSet<String>) {
    match e {
        Expression::Inline(e) => in_inline(e, out),
        Expression::Select { selector, variants } => {
            in_inline(selector, out);
            variants.iter().for_each(|v| in_pattern(&v.value, out));
        }
    }
}

fn in_inline(e: &InlineExpression<&str>, out: &mut BTreeSet<String>) {
    let mut call = |a: &CallArguments<&str>| {
        a.positional.iter().for_each(|e| in_inline(e, out));
        a.named.iter().for_each(|n| in_inline(&n.value, out));
    };
    match e {
        InlineExpression::VariableReference { id } => {
            out.insert(id.name.into());
        }
        InlineExpression::FunctionReference { arguments, .. } | InlineExpression::TermReference { arguments: Some(arguments), .. } => {
            call(arguments);
        }
        InlineExpression::Placeable { expression } => in_expression(expression, out),
        _ => {}
    }
}

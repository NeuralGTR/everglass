//! An editor for code, with colours, line numbers and a search. The colours are made for lines in sight only.

use std::ops::Range;
use std::sync::Arc;

use everglass::prelude::*;

use crate::Msg;

/// A program of 20,000 lines.
pub fn sample() -> String {
    let one = |i: usize| {
        format!(
            "/// Adds {i}, unless it is too much.\nfn add_{i}(to: u64) -> Option<u64> {{\n    let most = 1_000 * {i};\n    if to > most {{\n        println!(\"too much: {{to}}\");\n        return None;\n    }}\n    // TODO: check it\n    Some(to + {i})\n}}\n"
        )
    };
    (0..2000).map(one).collect()
}

/// The next place these words are at, from the start again after the end.
pub fn next(text: &str, words: &str, from: usize) -> Option<usize> {
    if words.is_empty() {
        return None;
    }
    text[from..].find(words).map(|i| from + i).or_else(|| text.find(words))
}

/// Colours a line, word by word.
fn colours(line: &str, find: &str, t: &Theme) -> Vec<Span> {
    let (green, violet, amber) = if t.dark { (0x9fd8a0, 0xd3b0ff, 0xf0c27a) } else { (0x1f6b2c, 0x7a2fb8, 0x8a5200) };
    let rgb = |c: u32| Color::from_rgba8((c >> 16) as u8, (c >> 8) as u8, c as u8, 255);
    let note = line.find("//").unwrap_or(line.len());
    let mut out = Vec::new();
    let mut rest = &line[..note];
    while let Some(c) = rest.chars().next() {
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let (len, color) = match c {
            '"' => (rest[1..].find('"').map_or(rest.len(), |e| e + 2), Some(rgb(green))),
            c if c.is_ascii_digit() => (rest.find(|c| !word(c)).unwrap_or(rest.len()), Some(rgb(amber))),
            c if word(c) => {
                let len = rest.find(|c| !word(c)).unwrap_or(rest.len());
                let key = matches!(&rest[..len], "fn" | "let" | "if" | "return" | "Some" | "None");
                (len, key.then(|| rgb(violet)))
            }
            c => (c.len_utf8(), None),
        };
        let mut s = Span::new(&rest[..len]);
        s.color = color;
        if !find.is_empty() && s.text == find {
            s = s.behind(t.accent.with_alpha(0.25));
        }
        out.push(s);
        rest = &rest[len..];
    }
    if let Some((before, after)) = line[note..].split_once("TODO") {
        out.extend([before, "TODO", after].map(|s| Span::new(s).italic().color(t.muted)));
        let i = out.len() - 2;
        out[i] = out[i].clone().wavy(t.danger);
    } else {
        out.push(Span::new(&line[note..]).italic().color(t.muted));
    }
    out
}

pub fn editor(env: &Env, source: &Arc<str>, find: &str, caret: &Range<usize>, changes: Option<(&ui::Diff, bool)>) -> El<Msg> {
    let t = env.theme;
    let (line, column) = {
        let before = &source[..source.floor_char_boundary(caret.end)];
        let start = before.rfind('\n').map_or(0, |i| i + 1);
        (before.matches('\n').count() + 1, before[start..].chars().count() + 1)
    };
    let words = find.to_owned();
    let search = input(find)
        .key("find")
        .label("Find")
        .placeholder("Find")
        .on_input(Msg::Find)
        .on_submit(Msg::FindNext)
        .target()
        .grow()
        .min_w(160.0)
        .p(8.0)
        .radius(9.0)
        .fill(t.raised)
        .border(1.0, t.border);
    let place = match caret.len() {
        0 => format!("Line {line}, column {column}"),
        n => format!("Line {line}, column {column}, {n} selected"),
    };
    let head = row()
        .fixed()
        .wrap()
        .gap(12.0)
        .child(search)
        .child(ui::button(&t, "Next", Msg::FindNext))
        .child(text(place).key("place").color(t.muted))
        .child(ui::switch(&t, changes.is_some(), "Changes", Msg::Changes(changes.is_none())))
        .maybe(changes.map(|(_, beside)| ui::switch(&t, beside, "Side by side", Msg::Beside(!beside))));
    let page = match changes {
        Some((d, true)) => d.side_by_side(env, "What changed").key("changes"),
        Some((d, false)) => d.view(env, "What changed").key("changes"),
        None => code(source.clone())
            .key("code")
            .label("The program")
            .on_input(Msg::Source)
            .on_select(Msg::Caret)
            .numbers()
            .highlight(move |_, line| colours(line, &words, &t)),
    };
    let page = page.grow().py(8.0).radius(12.0).fill(t.raised).border(1.0, t.border);
    col().grow().align(Align::Stretch).p(20.0).gap(12.0).child(head).child(page)
}

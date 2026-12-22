//! What a terminal shows: many lines of letters in columns, coloured, with a cursor.

use everglass::prelude::*;

/// How many lines it said before the one with the cursor.
pub const SAID: usize = 20_000;

/// One line, as a program would have written it.
fn said(i: usize, t: &Theme) -> Vec<Span> {
    match i % 6 {
        0 => vec![Span::new("$ ").color(t.muted), Span::new(format!("build --part {}", i / 6)).bold()],
        1 => vec![Span::new("   Compiling").color(t.accent).bold(), Span::new(format!(" part-{} v0.1.0", i / 6))],
        // Letters of other fonts keep to the columns.
        2 => vec![Span::new("│日本語│ två  │ → │ 🙂 │")],
        3 => vec![Span::new("│12345 │ 1234 │ 1 │ 12 │   ")],
        4 => vec![Span::new("error").color(t.danger).bold(), Span::new(": none, this one is only red")],
        _ => Vec::new(),
    }
}

pub fn screen<M: Clone + 'static>(
    env: &Env,
    typed: &str,
    room: impl Fn(usize, usize) -> M + 'static,
    write: fn(String) -> M,
    back: M,
) -> El<M> {
    let t = env.theme;
    let last: Vec<Vec<Span>> = {
        let mut all: Vec<Vec<Span>> = typed.split('\n').map(|l| vec![Span::new("$ ").color(t.muted), Span::new(l)]).collect();
        if let Some(l) = all.last_mut() {
            l.push(Span::new(" ").behind(t.text));
        }
        all
    };
    lines(SAID + last.len(), move |i| if i < SAID { said(i, &t) } else { last[i - SAID].clone() })
        .key("screen")
        .role(Role::Terminal)
        .label("A screen that takes every key")
        .stick_to_end()
        .grow()
        .p(12.0)
        .font_size(13.0)
        .fill(t.surface)
        .radius(12.0)
        .on_letters(room)
        .on_text(write)
        .on_key(move |key, _| match key {
            Key::Enter => Some(write("\n".into())),
            Key::Backspace => Some(back.clone()),
            _ => None,
        })
}

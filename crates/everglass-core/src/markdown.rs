//! Markdown as elements.

use accesskit::Role;
use pulldown_cmark::{Alignment, Event, Options, Parser, Tag, TagEnd};

use crate::app::Env;
use crate::el::{Align, El, Side, Span, col, icon, rich, row, text};
use crate::ui::Glyph;

/// Text written in Markdown: headings, lists, tasks, quotes, code, tables, links and words that stand out. It can be
/// selected and is read out like any other text.
///
/// HTML in it is shown as it is written, and a picture as its description with a link: nothing is loaded. A link opens in
/// the browser, or goes to [`El::on_link`].
#[track_caller]
pub fn markdown<M>(env: &Env, words: &str) -> El<M> {
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut page = Page { env, events: Parser::new_ext(words, options) };
    col().align(Align::Stretch).gap(12.0).children(page.blocks())
}

struct Page<'a> {
    env: &'a Env,
    events: Parser<'a>,
}

#[derive(Clone, Copy, Default)]
struct Style {
    bold: bool,
    italic: bool,
    strike: bool,
}

impl Page<'_> {
    /// What comes until the end of what it is in.
    fn blocks<M>(&mut self) -> Vec<El<M>> {
        let mut out = Vec::new();
        // Words that aren't in a paragraph of their own, as in a short list.
        let mut loose = Vec::new();
        while let Some(e) = self.events.next() {
            if let Event::Start(tag) = &e
                && !matches!(tag, Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. } | Tag::Image { .. })
            {
                self.close(&mut loose, &mut out);
            }
            match e {
                Event::Start(Tag::Paragraph) => {
                    let mut spans = Vec::new();
                    self.words(&mut spans, Style::default(), None);
                    self.close(&mut spans, &mut out);
                }
                Event::Start(Tag::Heading { level, .. }) => {
                    let mut spans = Vec::new();
                    self.words(&mut spans, Style::default(), None);
                    let level = level as usize;
                    let size = [24.0, 20.0, 17.0, 15.0, 14.0, 13.0][level - 1];
                    out.push(rich(spans).fixed().font_size(size).weight(650.0).line_height(1.3).heading(level));
                }
                Event::Start(Tag::BlockQuote(_)) => {
                    let inside = col().align(Align::Stretch).gap(12.0).children(self.blocks());
                    let bar = self.env.theme.border;
                    out.push(inside.fixed().role(Role::Blockquote).ps(14.0).edge(Side::Before, 3.0, bar).color(self.env.theme.muted));
                }
                Event::Start(Tag::CodeBlock(_)) => out.push(self.code()),
                Event::Start(Tag::HtmlBlock) => {
                    let mut words = String::new();
                    for e in self.events.by_ref() {
                        match e {
                            Event::End(TagEnd::HtmlBlock) => break,
                            Event::Html(s) | Event::Text(s) => words.push_str(&s),
                            _ => {}
                        }
                    }
                    out.push(text(words.trim_end().to_owned()).fixed());
                }
                Event::Start(Tag::List(first)) => out.push(self.list(first)),
                Event::Start(Tag::Table(across)) => out.push(self.table(&across)),
                Event::Rule => out.push(crate::ui::divider(&self.env.theme)),
                Event::TaskListMarker(done) => out.push(self.task(done)),
                Event::Start(tag) => self.start(tag, &mut loose, Style::default(), None),
                Event::End(_) => break,
                e => self.word(e, &mut loose, Style::default(), None),
            }
        }
        self.close(&mut loose, &mut out);
        out
    }

    fn close<M>(&self, spans: &mut Vec<Span>, out: &mut Vec<El<M>>) {
        if !spans.is_empty() {
            out.push(rich(std::mem::take(spans)).fixed());
        }
    }

    /// The words until the end of what they are in.
    fn words(&mut self, out: &mut Vec<Span>, style: Style, link: Option<&str>) {
        while let Some(e) = self.events.next() {
            match e {
                Event::Start(tag) => self.start(tag, out, style, link),
                Event::End(_) => return,
                e => self.word(e, out, style, link),
            }
        }
    }

    fn start(&mut self, tag: Tag<'_>, out: &mut Vec<Span>, style: Style, link: Option<&str>) {
        match tag {
            Tag::Emphasis => self.words(out, Style { italic: true, ..style }, link),
            Tag::Strong => self.words(out, Style { bold: true, ..style }, link),
            Tag::Strikethrough => self.words(out, Style { strike: true, ..style }, link),
            Tag::Link { dest_url, .. } => self.words(out, style, Some(&dest_url)),
            Tag::Image { dest_url, .. } => self.words(out, Style { italic: true, ..style }, link.or(Some(&dest_url))),
            _ => self.words(out, style, link),
        }
    }

    fn word(&self, e: Event<'_>, out: &mut Vec<Span>, style: Style, link: Option<&str>) {
        let mut span = match e {
            Event::Text(s) | Event::Html(s) | Event::InlineHtml(s) => Span::new(&*s),
            Event::Code(s) => Span::new(&*s).mono().chip(self.env.theme.surface, self.env.theme.border),
            Event::SoftBreak => Span::new(" "),
            Event::HardBreak => Span::new("\n"),
            _ => return,
        };
        (span.bold, span.italic, span.strike) = (style.bold, style.italic, style.strike);
        out.push(match link {
            Some(url) => span.link(url),
            None => span,
        });
    }

    fn code<M>(&mut self) -> El<M> {
        let mut words = String::new();
        for e in self.events.by_ref() {
            match e {
                Event::End(_) => break,
                Event::Text(s) => words.push_str(&s),
                _ => {}
            }
        }
        let t = &self.env.theme;
        let words = text(words.trim_end_matches('\n').to_owned()).mono().font_size(13.0).fixed();
        // Its lines are as long as they are.
        row()
            .cells()
            .fixed()
            .align(Align::Start)
            .scroll_x()
            .p(12.0)
            .radius(9.0)
            .fill(t.surface)
            .border(1.0, t.border)
            .role(Role::Code)
            .child(words)
    }

    fn list<M>(&mut self, first: Option<u64>) -> El<M> {
        let mut out = Vec::new();
        while let Some(e) = self.events.next() {
            match e {
                Event::Start(Tag::Item) => {
                    let mut inside: Vec<El<M>> = self.blocks();
                    // A task has a box of its own instead of a mark.
                    let mark = if inside.first().is_some_and(|e| e.checked.is_some()) {
                        inside.remove(0)
                    } else {
                        let said = first.map_or("•".to_owned(), |n| format!("{}.", n + out.len() as u64));
                        text(said).color(self.env.theme.muted).fixed().min_w(18.0)
                    };
                    let inside = col().align(Align::Stretch).gap(6.0).grow().children(inside);
                    out.push(row().fixed().align(Align::Start).gap(8.0).role(Role::ListItem).child(mark).child(inside));
                }
                Event::End(_) => break,
                _ => {}
            }
        }
        col().fixed().align(Align::Stretch).gap(6.0).ps(4.0).role(Role::List).children(out)
    }

    fn task<M>(&self, done: bool) -> El<M> {
        let t = &self.env.theme;
        let mark = row().fixed().center().size(16.0, 16.0).margin(2.0, 0.0, 0.0, 0.0).radius(4.0).border(1.0, t.muted);
        // Only shown: what it stands for is in the text.
        mark.role(Role::CheckBox)
            .label(if done { "done" } else { "to do" })
            .checked(done)
            .maybe(done.then(|| icon(Glyph::Check.icon(), 13.0)))
    }

    fn table<M>(&mut self, across: &[Alignment]) -> El<M> {
        let t = self.env.theme;
        let mut out = Vec::new();
        while let Some(e) = self.events.next() {
            let head = matches!(e, Event::Start(Tag::TableHead));
            match e {
                Event::Start(Tag::TableHead | Tag::TableRow) => {
                    let mut cells = Vec::new();
                    while let Some(Event::Start(_)) = self.events.next() {
                        let mut spans = Vec::new();
                        self.words(&mut spans, Style { bold: head, ..Style::default() }, None);
                        let words = rich(spans);
                        let cell = col().share(1.0).px(10.0).py(7.0).role(if head { Role::ColumnHeader } else { Role::Cell });
                        cells.push(cell.child(match across.get(cells.len()) {
                            Some(Alignment::Center) => words.text_center(),
                            Some(Alignment::Right) => words.align_self(Align::End),
                            _ => words,
                        }));
                    }
                    let line = row().fixed().align(Align::Start).role(Role::Row).children(cells);
                    out.push(line.when(head, |l| l.fill(t.surface)).edge(Side::Below, 1.0, t.border));
                }
                Event::End(_) => break,
                _ => {}
            }
        }
        col().fixed().align(Align::Stretch).role(Role::Table).children(out)
    }
}

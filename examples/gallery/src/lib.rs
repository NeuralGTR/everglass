//! Every ready-made control, and what else an app can use: popups, menus, pictures, glass, selecting, dragging, files,
//! typing without a field, a second window, a menu bar and the tray.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use everglass::prelude::*;
use everglass::{Point, Rect, Size};

pub mod board;
pub mod drawing;
pub mod editor;
pub mod files;
pub mod forms;
pub mod rows;
pub mod screen;

const LEAF: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
<path d="M8 56C4 24 24 6 58 6c0 34-18 54-50 50Z" fill="#2f9e5b"/><path d="M8 56 40 24" stroke="#fff" stroke-width="3" stroke-linecap="round"/></svg>"##;

const WRITTEN: &str = "\
### Written in Markdown

Words can be *slanted*, **strong** or ~~gone~~, with `code` between them and [a page](https://example.com/page).

1. First this
2. Then that
   - with a part of its own

- [x] Bought flour
- [ ] Baked the bread

> What someone said.

| Fruit | Price |
|:------|------:|
| Apple | 1.20 |
| Fig | 0.80 |

```
fn main() {}
```
";

/// A dot that grows and shrinks, drawn here so that the gallery needs no files.
fn beating() -> Film {
    let frame = |n: u32| {
        let r = 12.0 + 24.0 * (f64::from(n) / 24.0 * std::f64::consts::PI).sin();
        let dot = (0..96 * 96).flat_map(|i| {
            let far = (f64::from(i % 96) - 47.5).hypot(f64::from(i / 96) - 47.5);
            [36, 87, 214, ((r - far + 0.5).clamp(0.0, 1.0) * 255.0) as u8]
        });
        (Image::from_rgba(96, 96, dot.collect()).expect("as many pixels as its size says"), 0.05)
    };
    Film::from_frames((0..24).map(frame)).expect("frames")
}

pub struct Gallery {
    tab: usize,
    wrap: bool,
    sync: bool,
    size: usize,
    volume: f64,
    fruit: usize,
    asking: bool,
    toast: Option<String>,
    files: Vec<PathBuf>,
    side: f64,
    settings: bool,
    followed: String,
    picture: Image,
    drawn: Image,
    film: Film,
    stopped: bool,
    pin: String,
    /// Files are held over the list.
    held: bool,
    pasted: Option<Image>,
    note: String,
    /// What was typed on the screen, and how many letters fit there.
    typed: String,
    room: (usize, usize),
    pub board: board::Board,
    drawing: drawing::Drawing,
    pub rows: rows::Rows,
    pub forms: forms::Forms,
    pub table: files::Files,
    source: Arc<str>,
    changes: Option<ui::Diff>,
    /// Whether what changed is shown in two columns.
    beside: bool,
    find: String,
    /// What is selected in the source.
    caret: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Tab(usize),
    Wrap,
    Sync,
    Size(usize),
    Volume(f64),
    Fruit(usize),
    Ask(bool),
    Delete,
    Say(&'static str),
    Quiet,
    Film,
    Pick,
    Files(Vec<PathBuf>),
    Held(bool),
    Paste(Pasted),
    Note(String),
    Name(&'static str),
    Typed(String),
    Back,
    Room(usize, usize),
    Put(String, board::To),
    Table(files::Msg),
    Drawing(drawing::Msg),
    Rows(rows::Msg),
    Forms(forms::Msg),
    Source(String),
    Find(String),
    FindNext,
    /// Shows what changed in the source, or the source again.
    Changes(bool),
    Beside(bool),
    Caret(Range<usize>),
    Side(f64),
    Settings(bool),
    Follow(String),
    Pin(String),
    Quit,
    Show(bool),
}

const TABS: [&str; 12] = ["Controls", "Pictures", "Text", "Keys", "Screen", "Code", "Board", "Table", "Charts", "Fields", "Rows", "Log"];
const FRUIT: [&str; 4] = ["Apple", "Banana", "Cherry", "Damson"];
const PEOPLE: [&str; 2] = ["@Ada", "@Grace Hopper"];

impl Default for Gallery {
    fn default() -> Self {
        // A hill at dusk, drawn here so the example needs no file.
        let (w, h) = (320_u32, 200_u32);
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
                let hill = 0.62 + 0.12 * (fx * 6.0).sin();
                let sun = ((fx - 0.7).powi(2) * 2.5 + (fy - 0.4).powi(2)).sqrt() < 0.1;
                let c = match () {
                    () if fy > hill => [40.0, 60.0 + 30.0 * fy, 80.0],
                    () if sun => [255.0, 226.0, 160.0],
                    () => [70.0 + 170.0 * fy, 80.0 + 60.0 * fy, 150.0 - 30.0 * fy],
                };
                pixels.extend(c.map(|v| v as u8));
                pixels.push(255);
            }
        }
        Self {
            tab: 0,
            wrap: true,
            sync: false,
            size: 1,
            volume: 40.0,
            fruit: 0,
            asking: false,
            toast: None,
            files: Vec::new(),
            side: 260.0,
            settings: false,
            followed: String::new(),
            picture: Image::from_rgba(w, h, pixels).expect("as many pixels as its size says"),
            drawn: Image::svg(LEAF.as_bytes()).expect("a drawing"),
            film: beating(),
            stopped: false,
            pin: String::new(),
            held: false,
            pasted: None,
            note: String::new(),
            typed: String::new(),
            room: (0, 0),
            board: board::Board::default(),
            table: files::Files::default(),
            drawing: drawing::Drawing::default(),
            rows: rows::Rows::default(),
            forms: forms::Forms::default(),
            source: editor::sample().into(),
            changes: None,
            beside: false,
            find: String::new(),
            caret: 0..0,
        }
    }
}

impl App for Gallery {
    type Msg = Msg;
    fn languages(&self) -> Vec<String> {
        forms::words().languages()
    }
    fn language(&self) -> Option<String> {
        self.forms.language.clone()
    }

    fn update(&mut self, msg: Msg, cx: &mut Cx<Msg>) {
        match msg {
            Msg::Tab(i) => self.tab = i,
            Msg::Wrap => self.wrap = !self.wrap,
            Msg::Sync => self.sync = !self.sync,
            Msg::Size(i) => self.size = i,
            Msg::Volume(v) => self.volume = v,
            Msg::Fruit(i) => self.fruit = i,
            Msg::Ask(yes) => self.asking = yes,
            Msg::Delete => {
                self.asking = false;
                self.files.clear();
                self.update(Msg::Say("The files were taken off the list"), cx);
            }
            Msg::Say(s) => {
                self.toast = Some(s.into());
                cx.after(3.0, Msg::Quiet);
            }
            Msg::Quiet => self.toast = None,
            Msg::Film => self.stopped = !self.stopped,
            Msg::Pick => {
                let ask = FileAsk { title: "Add files".into(), what: FileKind::Many, ..FileAsk::default() };
                cx.ask_files(ask, Msg::Files);
            }
            Msg::Files(f) => {
                self.files.extend(f);
                if !self.files.is_empty() {
                    cx.notify_then("Files added", format!("{} on the list", self.files.len()), Msg::Tab(0));
                }
            }
            Msg::Held(yes) => self.held = yes,
            Msg::Paste(Pasted::Files(f)) => self.update(Msg::Files(f), cx),
            Msg::Paste(Pasted::Picture(p)) => self.pasted = Some(p),
            Msg::Note(s) => self.note = s,
            Msg::Name(name) => {
                cx.insert("note", move |before, after| {
                    let start = if before.is_empty() || before.ends_with(' ') { "" } else { " " };
                    format!("{start}{name}{}", if after.starts_with(' ') { "" } else { " " })
                });
                cx.focus("note");
            }
            Msg::Typed(s) => self.typed.push_str(&s),
            Msg::Back => drop(self.typed.pop()),
            Msg::Room(wide, tall) => self.room = (wide, tall),
            Msg::Put(card, to) => self.board.put(&card, to),
            Msg::Table(m) => {
                self.table.update(m);
                if let Some(name) = self.table.opened.take() {
                    self.toast = Some(format!("Opened {name}"));
                    cx.after(3.0, Msg::Quiet);
                }
            }
            Msg::Forms(m) => self.forms.update(m, cx),
            Msg::Rows(m) => self.rows.update(m),
            Msg::Drawing(m) => self.drawing.update(m),
            Msg::Source(s) => self.source = s.into(),
            Msg::Find(s) => self.find = s,
            Msg::Beside(on) => self.beside = on,
            Msg::Changes(on) => self.changes = on.then(|| ui::Diff::new(&editor::sample(), &self.source, Some(3))),
            Msg::FindNext => {
                if let Some(at) = editor::next(&self.source, &self.find, self.caret.end) {
                    cx.select("code", at..at + self.find.len());
                }
            }
            Msg::Caret(r) => self.caret = r,
            Msg::Side(w) => self.side = w,
            Msg::Settings(yes) => self.settings = yes,
            Msg::Follow(to) => self.followed = to,
            Msg::Pin(p) => self.pin = p,
            Msg::Quit => cx.quit(),
            Msg::Show(true) => cx.show(),
            Msg::Show(false) => cx.hide(),
        }
    }

    fn menus(&self) -> Vec<Menu<Msg>> {
        vec![
            Menu::new("File")
                .item(Item::new("Add files…", Msg::Pick).keys("primary+o"))
                .item(Item::new("Clear the list…", Msg::Ask(true)).enabled(!self.files.is_empty()))
                .line()
                .item(Item::does(Does::CloseWindow, "Close the window")),
            Menu::new("Edit")
                .item(Item::does(Does::Undo, "Undo"))
                .item(Item::does(Does::Redo, "Redo"))
                .line()
                .item(Item::does(Does::Cut, "Cut"))
                .item(Item::does(Does::Copy, "Copy"))
                .item(Item::does(Does::Paste, "Paste"))
                .item(Item::does(Does::SelectAll, "Select all")),
            Menu::new("View")
                .item(Item::new("Wrap lines", Msg::Wrap).checked(self.wrap))
                .more(FRUIT.iter().enumerate().fold(Menu::new("Fruit"), |m, (i, f)| m.item(Item::new(*f, Msg::Fruit(i))))),
            Menu::new("Window")
                .item(Item::does(Does::Minimize, "Make small"))
                .item(Item::does(Does::Zoom, "Zoom"))
                .item(Item::does(Does::FullScreen, "Full screen"))
                .line()
                .item(Item::does(Does::AllToFront, "All to front")),
        ]
    }

    fn app_menu(&self) -> AppMenu<Msg> {
        let settings = Item::new("Settings…", Msg::Settings(true)).keys("primary+,");
        AppMenu { title: "Gallery".into(), items: vec![settings], version: Some(env!("CARGO_PKG_VERSION").into()), ..AppMenu::default() }
    }

    fn badge(&self) -> Option<String> {
        (!self.files.is_empty()).then(|| self.files.len().to_string())
    }

    fn tray(&self) -> Option<Tray<Msg>> {
        let menu = Menu::new("Gallery")
            .item(Item::new("Show the window", Msg::Show(true)))
            .item(Item::new("Hide the window", Msg::Show(false)))
            .item(Item::new("Settings…", Msg::Settings(true)))
            .line()
            .item(Item::new("Quit", Msg::Quit));
        Some(Tray::new(self.picture.clone(), "Gallery", menu))
    }

    fn global_keys(&self) -> Vec<(String, Msg)> {
        vec![("primary+shift+alt+g".into(), Msg::Tab(0))]
    }

    fn one_copy(&self) -> Option<String> {
        Some("everglass.gallery".into())
    }

    fn opened(&self, words: &[String]) -> Option<Msg> {
        let tab = words.first()?.strip_prefix("gallery://")?;
        TABS.iter().position(|t| t.eq_ignore_ascii_case(tab)).map(Msg::Tab)
    }

    fn windows(&self) -> Vec<Window> {
        self.settings.then(|| Window::new("settings", "Settings", 460.0, 420.0)).into_iter().collect()
    }

    fn closed(&self, _: &str) -> Option<Msg> {
        Some(Msg::Settings(false))
    }

    fn view(&self, env: &Env) -> El<Msg> {
        if env.window == "settings" {
            return self.settings(env);
        }
        let t = &env.theme;
        let head = row()
            .fixed()
            .gap(12.0)
            .px(20.0)
            .py(12.0)
            .wrap()
            .child(text("Gallery").font_size(20.0).weight(700.0).role(Role::Heading))
            .child(spacer())
            .child(ui::tabs(env, &TABS, self.tab, Msg::Tab));
        let page = match self.tab {
            0 => self.controls(env),
            1 => self.pictures(env),
            2 => self.words(env),
            3 => self.keys(env),
            4 => self.screen(env),
            5 => editor::editor(env, &self.source, &self.find, &self.caret, self.changes.as_ref().map(|d| (d, self.beside))),
            6 => board::view(env, &self.board, Msg::Put),
            7 => self.table.view(env).map(Msg::Table),
            8 => self.drawing.view(env).map(Msg::Drawing),
            9 => self.forms.view(env).map(Msg::Forms),
            10 => self.rows.view(env).map(Msg::Rows),
            _ => log(env),
        };
        let body = col().w_full().h_full().align(Align::Stretch).child(head).child(ui::divider(t)).child(page);
        stack()
            .w_full()
            .h_full()
            .child(body)
            .maybe(self.asking.then(|| {
                let buttons = row().gap(8.0).justify(Justify::End).child(ui::button(t, "Keep them", Msg::Ask(false))).child(ui::danger(
                    t,
                    "Clear",
                    Msg::Delete,
                ));
                let inside = col()
                    .align(Align::Stretch)
                    .gap(16.0)
                    .child(text("The files stay where they are. Only this list is cleared."))
                    .child(buttons);
                ui::dialog(t, "Clear the list?", Msg::Ask(false), inside)
            }))
            .maybe(self.toast.as_ref().map(|s| ui::toast(t, s.clone())))
    }
}

fn page() -> El<Msg> {
    col().key("page").role(Role::Main).grow().scroll().align(Align::Stretch).p(20.0).gap(16.0)
}

impl Gallery {
    fn settings(&self, env: &Env) -> El<Msg> {
        let t = &env.theme;
        page()
            .h_full()
            .child(text("Settings").font_size(18.0).bold().role(Role::Heading))
            .child(ui::switch(t, self.sync, "Keep in step", Msg::Sync))
            .child(
                input(self.pin.clone())
                    .key("pin")
                    .label("PIN")
                    .placeholder("PIN")
                    .secret()
                    .on_input(Msg::Pin)
                    .p(10.0)
                    .radius(9.0)
                    .fill(t.raised)
                    .border(1.0, t.border),
            )
            .child(row().child(ui::button(t, "Done", Msg::Settings(false))))
    }

    fn controls(&self, env: &Env) -> El<Msg> {
        let t = env.theme;
        let theme = t;
        let buttons = row()
            .gap(8.0)
            .wrap()
            .child(ui::primary(&t, "Save", Msg::Say("Saved")))
            .child(ui::button(&t, "Add files", Msg::Pick))
            .child(ui::danger(&t, "Clear", Msg::Ask(true)).disabled(self.files.is_empty()))
            .child(ui::icon_button(&t, Glyph::Plus.icon(), "Add", Msg::Pick))
            .child(
                row()
                    .key("more")
                    .center()
                    .size(36.0, 36.0)
                    .target()
                    .radius(9.0)
                    .hover_fill(t.surface)
                    .label("More")
                    .child(icon(Glyph::More.icon(), 18.0))
                    .popup(Side::Below, move || {
                        let inner = theme;
                        ui::menu(&theme)
                            .label("More")
                            .child(ui::menu_item(&theme, "Copy", Msg::Say("Copied")))
                            .child(ui::menu_item(&theme, "Rename", Msg::Say("Renamed")))
                            .child(ui::submenu(&theme, "Send to", move || {
                                ui::menu(&inner)
                                    .label("Send to")
                                    .child(ui::menu_item(&inner, "Phone", Msg::Say("Sent to the phone")))
                                    .child(ui::menu_item(&inner, "Printer", Msg::Say("Sent to the printer")))
                            }))
                    }),
            );
        let choices = ui::card(&t)
            .child(ui::checkbox(&t, self.wrap, "Wrap long lines", Msg::Wrap))
            .child(ui::switch(&t, self.sync, "Keep in step", Msg::Sync))
            .child(ui::divider(&t))
            .children(["Small", "Medium", "Large"].iter().enumerate().map(|(i, s)| ui::radio(&t, self.size == i, *s, Msg::Size(i))));
        let numbers = ui::card(&t)
            .child(
                row()
                    .gap(12.0)
                    .child(text("Volume").grow())
                    .child(ui::badge(&t, format!("{:.0}", self.volume)))
                    .child(ui::spinner(&t, "Working")),
            )
            .child(ui::slider(&t, "Volume", self.volume, (0.0, 100.0), 5.0, Msg::Volume).key("volume"))
            .child(ui::progress(&t, "Done", self.volume / 100.0))
            .child(
                ui::select(&t, "Fruit", FRUIT.iter().enumerate().map(|(i, f)| ((*f).to_owned(), Msg::Fruit(i))).collect(), self.fruit)
                    .key("fruit"),
            );
        let list = if self.files.is_empty() {
            "Drop files here".to_owned()
        } else {
            self.files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join("\n")
        };
        let files = col()
            .key("files")
            .label("Files")
            .role(Role::Group)
            .center()
            .min_h(90.0)
            .p(16.0)
            .radius(14.0)
            .border(1.5, if self.held { t.accent } else { t.border })
            .on_drop(Msg::Files)
            .on_files_over(Msg::Held)
            .context_menu(move || ui::menu(&theme).label("Files").child(ui::menu_item(&theme, "Clear the list", Msg::Ask(true))))
            .gap(10.0)
            .maybe(self.pasted.as_ref().map(|p| image(p).label("The pasted picture").max_h(120.0).radius(8.0)))
            .child(text(list).color(t.muted));
        let columns = if env.class() == SizeClass::Compact { 1 } else { 2 };
        page()
            .on_paste(Msg::Paste)
            .child(buttons)
            .child(grid(columns).gap(16.0).align(Align::Start).child(choices).child(numbers))
            .child(files)
    }

    fn pictures(&self, env: &Env) -> El<Msg> {
        let t = &env.theme;
        let glass = row()
            .absolute(None, Some(16.0), Some(16.0), Some(16.0))
            .p(14.0)
            .radius(14.0)
            .glass(24.0)
            .fill(t.raised.with_alpha(0.72))
            .border(1.0, t.border)
            .child(text("Glass blurs what is behind it").weight(600.0));
        let photo = image(&self.picture).label("A hill at dusk").fit(Fit::Cover).radius(18.0);
        let first = stack().key("photo").fixed().h(260.0).child(photo.w_full().h_full()).child(glass);
        let swatch = |name: &str, angle, stops: [(f32, Color); 2]| {
            col().gap(6.0).align(Align::Stretch).child(row().h(80.0).radius(14.0).gradient(angle, stops)).child(text(name).color(t.muted))
        };
        let blue = Color::from_rgba8(60, 110, 240, 255);
        let pink = Color::from_rgba8(235, 90, 160, 255);
        let leaf = |size: f32| image(&self.drawn).label("A leaf").size(size, size);
        let drawn = row()
            .fixed()
            .wrap()
            .gap(16.0)
            .child(leaf(24.0))
            .child(leaf(96.0))
            .child(film(&self.film).key("film").label("A dot that grows").paused(self.stopped).size(96.0, 96.0));
        let drawn = drawn.child(ui::button(t, if self.stopped { "Go on" } else { "Stop" }, Msg::Film));
        page().child(first).child(drawn).child(
            grid(3)
                .gap(16.0)
                .child(swatch("Across", 0.0, [(0.0, blue), (1.0, pink)]))
                .child(swatch("Down", 90.0, [(0.0, pink), (1.0, blue)]))
                .child(swatch("Aslant", 45.0, [(0.2, blue), (0.8, t.surface)])),
        )
    }

    /// A field with names that go as one.
    fn keys(&self, env: &Env) -> El<Msg> {
        let t = &env.theme;
        let note = input(&self.note)
            .key("note")
            .label("Note")
            .placeholder("Write to someone")
            .whole_words(PEOPLE.map(String::from))
            .on_input(Msg::Note)
            .target()
            .p(10.0)
            .radius(9.0)
            .fill(t.raised)
            .border(1.0, t.border);
        let names = row().gap(8.0).wrap().children(PEOPLE.map(|p| ui::button(t, p, Msg::Name(p))));
        page().child(note).child(names)
    }

    fn screen(&self, env: &Env) -> El<Msg> {
        let (wide, tall) = self.room;
        let screen = screen::screen(env, &self.typed, Msg::Room, Msg::Typed, Msg::Back);
        let below = text(format!("{wide} by {tall} letters fit")).color(env.theme.muted);
        col().grow().align(Align::Stretch).p(20.0).gap(12.0).child(screen).child(below)
    }

    fn words(&self, env: &Env) -> El<Msg> {
        let t = &env.theme;
        let side = col()
            .key("side")
            .fixed()
            .w(self.side as f32)
            .align(Align::Stretch)
            .p(16.0)
            .gap(8.0)
            .child(text("Drag the line").bold())
            .child(text("This side is as wide as you make it.").color(t.muted));
        let page = page()
            .child(text("Select from here").key("first").role(Role::Heading).font_size(18.0).bold())
            .child(
                rich(vec![
                    Span::new("Text can be selected across paragraphs, and "),
                    Span::new("a link").link("https://example.com/a"),
                    Span::new(" can be pressed, tabbed to and found by an agent."),
                ])
                .key("linked")
                .on_link(Msg::Follow),
            )
            .child(text("To here, and copied with one key.").key("last"))
            .maybe((!self.followed.is_empty()).then(|| text(format!("Followed {}", self.followed))))
            .child(
                rich(vec![
                    Span::new("A drawing stands in a line of text: "),
                    fraction("one half", "1", "2"),
                    Span::new(" of a cake, and "),
                    fraction("three quarters", "3", "4").color(t.accent),
                    Span::new(" of an hour. It breaks into lines with the words, and is copied as what it says."),
                ])
                .key("drawn"),
            )
            .child(ui::markdown(env, WRITTEN).key("written").on_link(Msg::Follow));
        if env.class() == SizeClass::Compact {
            return page;
        }
        row()
            .grow()
            .align(Align::Stretch)
            .child(side)
            .child(ui::panel_edge(env, "Width of the side", Side::Before, self.side, (180.0, 420.0), Msg::Side).key("splitter"))
            .child(page)
    }
}

/// Ten thousand rows, each as tall as its words.
fn log(env: &Env) -> El<Msg> {
    let t = env.theme;
    feed(10_000, 40.0, move |i| {
        let words = "It said a little more. ".repeat(i % 7);
        row()
            .gap(12.0)
            .align(Align::Start)
            .py(6.0)
            .child(text(format!("{}", i + 1)).color(t.muted).mono().w(52.0).fixed())
            .child(text(format!("Entry {}. {words}", i + 1)).grow())
    })
    .key("log")
    .role(Role::Log)
    .grow()
    .px(20.0)
    .gap(4.0)
}

/// One number over another, in a line of text.
fn fraction(label: &str, over: &'static str, under: &'static str) -> Span {
    Span::drawn(label, Size::new(12.0, 26.0), 9.0, move |pen| {
        let (middle, color) = (pen.size.width / 2.0, pen.color);
        pen.words(Point::new(middle, 6.0), Align::Center, 11.0, color, over);
        pen.fill(&Rect::new(1.0, 12.5, 11.0, 13.5), color);
        pen.words(Point::new(middle, 20.0), Align::Center, 11.0, color, under);
    })
}

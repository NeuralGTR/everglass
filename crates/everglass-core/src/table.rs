//! Tables and trees: many rows, of which only those in sight are made, used with the arrow keys as one element.

use std::collections::BTreeSet;
use std::rc::Rc;

use accesskit::Role;

use crate::app::Env;
use crate::el::{Align, El, Justify, Pointer, Side, col, icon, list, row, text};
use crate::input::Key;
use crate::theme::over;
use crate::ui::{Glyph, divider, quiet};

/// How far a page goes.
const PAGE: usize = 10;

/// A column of a [`Table`].
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    /// What its head says.
    pub name: String,
    /// How wide it is at first.
    pub width: f32,
    /// Takes the room that is left, and is at least its width.
    pub grows: bool,
    /// Its words are at the end, as numbers are.
    pub end: bool,
}

impl Column {
    /// A column this wide.
    pub fn new(name: impl Into<String>, width: f32) -> Self {
        Self { name: name.into(), width, grows: false, end: false }
    }
    /// Takes the room that is left.
    pub fn grows(mut self) -> Self {
        self.grows = true;
        self
    }
    /// Its text is at the end, as for numbers.
    pub fn end(mut self) -> Self {
        self.end = true;
        self
    }
}

/// Which rows of a [`Table`] are chosen, when it can be several. The app keeps this and hands it what it is told.
///
/// A press chooses one row, with Command or Control one more or one less, and with Shift all up to it. On a touch screen
/// each press is one more or one less. On the keyboard Shift goes with the keys that go to a row, Space chooses or leaves
/// the row that is gone to, and Command or Control with A chooses all.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chosen {
    rows: Rc<BTreeSet<usize>>,
    at: Option<usize>,
    from: Option<usize>,
}

/// What happened to the rows that are [`Chosen`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChosenMsg {
    /// This row and no other.
    Only(usize),
    /// This row too, or no longer.
    Turn(usize),
    /// All between the one that was chosen first and this one.
    UpTo(usize),
    /// All of so many rows.
    All(usize),
}

impl Chosen {
    /// These rows, the keyboard being on the first of them. For when the rows change their order.
    pub fn these(rows: impl IntoIterator<Item = usize>) -> Self {
        let rows: BTreeSet<usize> = rows.into_iter().collect();
        let at = rows.first().copied();
        Self { rows: rows.into(), at, from: at }
    }
    /// The rows, from the top.
    pub fn rows(&self) -> impl ExactSizeIterator<Item = usize> + '_ {
        self.rows.iter().copied()
    }
    /// Whether this row is one of them.
    pub fn has(&self, row: usize) -> bool {
        self.rows.contains(&row)
    }
    /// The row the keyboard is on.
    pub fn at(&self) -> Option<usize> {
        self.at
    }
    /// Takes what happened.
    pub fn update(&mut self, m: ChosenMsg) {
        match m {
            ChosenMsg::Only(r) => *self = Self::these([r]),
            ChosenMsg::Turn(r) => {
                let rows = Rc::make_mut(&mut self.rows);
                if !rows.remove(&r) {
                    rows.insert(r);
                }
                (self.at, self.from) = (Some(r), Some(r));
            }
            ChosenMsg::UpTo(r) => {
                let from = self.from.unwrap_or(r);
                self.rows = Rc::new((from.min(r)..=from.max(r)).collect());
                (self.at, self.from) = (Some(r), Some(from));
            }
            ChosenMsg::All(count) => self.rows = Rc::new((0..count).collect()),
        }
    }
}

type Cell<M> = Rc<dyn Fn(usize, usize) -> El<M>>;
type Pick<M> = Rc<dyn Fn(usize) -> M>;
type Turn<M> = Rc<dyn Fn(ChosenMsg) -> M>;
type Size<M> = Rc<dyn Fn(usize, f32) -> M>;

/// A table of any number of rows, with a head that stays. The app keeps the rows, their order, the widths and which one is
/// chosen.
///
/// Up, Down, Page Up, Page Down, Home and End choose a row, and Enter opens it. A head is pressed to sort, and its end is
/// dragged for another width, or Alt with Left and Right pressed on it.
pub struct Table<M> {
    env: Env,
    label: String,
    columns: Vec<Column>,
    rows: usize,
    cell: Cell<M>,
    sorted: Option<(usize, bool)>,
    sort: Option<Pick<M>>,
    chosen: Option<usize>,
    choose: Option<Pick<M>>,
    many: Option<(Chosen, Turn<M>)>,
    open: Option<Pick<M>>,
    size: Option<Size<M>>,
}

impl<M: Clone + 'static> Table<M> {
    /// `cell` makes what is in a row and a column. Both count from 0.
    pub fn new(
        env: &Env,
        label: impl Into<String>,
        columns: Vec<Column>,
        rows: usize,
        cell: impl Fn(usize, usize) -> El<M> + 'static,
    ) -> Self {
        Self {
            env: env.clone(),
            label: label.into(),
            columns,
            rows,
            cell: Rc::new(cell),
            sorted: None,
            sort: None,
            chosen: None,
            choose: None,
            many: None,
            open: None,
            size: None,
        }
    }
    /// The column the rows are in the order of and whether the smallest comes first, and what pressing a head does.
    pub fn sort(mut self, by: Option<(usize, bool)>, press: impl Fn(usize) -> M + 'static) -> Self {
        self.sorted = by;
        self.sort = Some(Rc::new(press));
        self
    }
    /// The row that is chosen, and what choosing another does.
    pub fn choose(mut self, row: Option<usize>, press: impl Fn(usize) -> M + 'static) -> Self {
        self.chosen = row;
        self.choose = Some(Rc::new(press));
        self
    }
    /// The rows that are chosen, when it can be several.
    pub fn choose_many(mut self, chosen: &Chosen, map: impl Fn(ChosenMsg) -> M + 'static) -> Self {
        self.chosen = chosen.at;
        self.many = Some((chosen.clone(), Rc::new(map)));
        self
    }
    /// What Enter does with the chosen row.
    pub fn open(mut self, press: impl Fn(usize) -> M + 'static) -> Self {
        self.open = Some(Rc::new(press));
        self
    }
    /// A column is to have another width.
    pub fn resize(mut self, to: impl Fn(usize, f32) -> M + 'static) -> Self {
        self.size = Some(Rc::new(to));
        self
    }

    /// The table as an element.
    #[track_caller]
    pub fn view(self) -> El<M> {
        let t = self.env.theme;
        let tall = if self.env.touch { 44.0 } else { 34.0 } * self.env.text_scale.max(1.0);
        let least = self.columns.iter().map(|c| c.width).sum::<f32>();
        let head = self.columns.iter().enumerate().map(|(i, c)| self.head(i, c));
        let head = row().role(Role::Row).fixed().h(tall).fill(over(t.text.with_alpha(0.04), t.raised)).children(head);
        let (columns, cell, choose, chosen) = (self.columns.clone(), self.cell.clone(), self.choose.clone(), self.chosen);
        let (many, touch) = (self.many.clone(), self.env.touch);
        let rows = list(self.rows, tall, move |r| {
            let on = many.as_ref().map_or(chosen == Some(r), |(c, _)| c.has(r));
            let cells = columns.iter().enumerate().map(|(i, c)| place(c).role(Role::Cell).px(10.0).child(cell(r, i)));
            let line = row().role(Role::Row).focusable(false).children(cells).when(on, |l| l.fill(t.selection));
            if let Some((_, f)) = &many {
                let f = f.clone();
                let line = line.checked(on).when(!on, |l| l.hover_fill(quiet(&t)));
                // The keyboard can be on a row that isn't chosen.
                return line.when(!on && chosen == Some(r), |l| l.edge(Side::Before, 3.0, t.accent)).on_press_with(move |mods| {
                    f(match () {
                        () if mods.shift => ChosenMsg::UpTo(r),
                        () if mods.primary() || touch => ChosenMsg::Turn(r),
                        () => ChosenMsg::Only(r),
                    })
                });
            }
            match &choose {
                Some(f) => line.checked(on).when(!on, |l| l.hover_fill(quiet(&t))).on_press(f(r)),
                None => line,
            }
        });
        let (choose, open, last) = (self.choose.clone(), self.open.clone(), self.rows.saturating_sub(1));
        let (many, count) = (self.many.clone(), self.rows);
        let rows = rows
            .when(many.is_some(), El::many)
            .key("rows")
            .label(self.label.clone())
            .role(Role::Grid)
            .grow()
            .align(Align::Stretch)
            .follow_row(chosen)
            .focusable(choose.is_some() || many.is_some())
            .on_key(move |k, mods| {
                if let Some((_, f)) = &many {
                    let to = match k {
                        Key::Char('a') if mods.primary() && count > 0 => Some(ChosenMsg::All(count)),
                        _ if mods.alt || mods.primary() => None,
                        Key::Char(' ') => chosen.map(ChosenMsg::Turn),
                        _ => step(k, chosen, last).map(if mods.shift { ChosenMsg::UpTo } else { ChosenMsg::Only }),
                    };
                    if let Some(m) = to {
                        return Some(f(m));
                    }
                }
                if mods.alt || mods.primary() {
                    return None;
                }
                if *k == Key::Enter {
                    return Some(open.as_ref()?(chosen?));
                }
                Some(choose.as_ref()?(step(k, chosen, last)?))
            });
        let inside = col().align(Align::Stretch).h_full().grow().min_w(least).child(head).child(divider(&t)).child(rows);
        // As wide as its columns, or as the room there is when that is more.
        row().scroll_x().align(Align::Stretch).radius(12.0).fill(t.raised).border(1.0, t.border).child(inside)
    }

    fn head(&self, i: usize, c: &Column) -> El<M> {
        let t = &self.env.theme;
        let up = self.sorted.filter(|s| s.0 == i).map(|s| s.1);
        let words = row().grow().h_full().px(10.0).pe(if self.size.is_some() { 3.0 } else { 10.0 }).gap(4.0).justify(if c.end {
            Justify::End
        } else {
            Justify::Start
        });
        let words = words
            .child(text(c.name.clone()).weight(600.0).font_size(13.0).truncate())
            .maybe(up.map(|up| icon(if up { Glyph::Up } else { Glyph::Down }.icon(), 14.0)));
        let words = match &self.sort {
            Some(f) => words.label(c.name.clone()).sorted(up).radius(6.0).hover_fill(quiet(t)).on_press(f(i)),
            None => words,
        };
        let (width, keys) = (c.width, self.size.clone());
        let words = words.when(keys.is_some(), |w| {
            w.on_key(move |k, mods| {
                let by = match k {
                    Key::Left if mods.alt => -16.0,
                    Key::Right if mods.alt => 16.0,
                    _ => return None,
                };
                Some(keys.as_ref()?(i, (width + by).max(40.0)))
            })
        });
        let edge = self.size.clone().map(|f| {
            let name = format!("{} |", c.name);
            row()
                .key("edge")
                .role(Role::Splitter)
                .label(name)
                .fixed()
                .w(7.0)
                .h_full()
                .center()
                .pointer(Pointer::ResizeX)
                .on_drag(move |d| f(i, (width + d.by.x as f32).max(40.0)))
                .child(row().size(1.0, 14.0).fill(t.border))
        });
        place(c).role(Role::ColumnHeader).label(c.name.clone()).child(words).maybe(edge)
    }
}

/// A box in a column.
fn place<M>(c: &Column) -> El<M> {
    let el = row().w(c.width).fixed().h_full().min_w(c.width).justify(if c.end { Justify::End } else { Justify::Start });
    if c.grows { el.share(1.0) } else { el }
}

/// The row a key leads to.
fn step(k: &Key, on: Option<usize>, last: usize) -> Option<usize> {
    Some(match (k, on) {
        (Key::Down, None) | (Key::Home, _) => 0,
        (Key::Up, None) | (Key::End, _) => last,
        (Key::Down, Some(r)) => (r + 1).min(last),
        (Key::Up, Some(r)) => r.saturating_sub(1),
        (Key::PageDown, r) => (r.unwrap_or(0) + PAGE).min(last),
        (Key::PageUp, r) => r.unwrap_or(0).saturating_sub(PAGE),
        _ => return None,
    })
}

/// A line of a [`tree`].
#[derive(Clone, Debug, PartialEq)]
pub struct Leaf {
    /// Which one it is, for the messages. No other line has it.
    pub id: String,
    /// What it says.
    pub name: String,
    /// The ones at the edge have 0, and what is in them 1.
    pub depth: usize,
    /// It has others in it, and they are shown or not.
    pub open: Option<bool>,
}

impl Leaf {
    /// A line of a tree, so many levels deep.
    pub fn new(id: impl Into<String>, name: impl Into<String>, depth: usize) -> Self {
        Self { id: id.into(), name: name.into(), depth, open: None }
    }
    /// Whether what is in it is shown.
    pub fn open(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }
}

/// Folders and what is in them. The app gives the lines that can be seen, in order: a folder, and what is in it when it is
/// open. `choose` gets the id of the line that is pressed or gone to, `fold` that of one to open or close.
///
/// Up, Down, Home and End choose a line. Right opens a folder and then goes into it, Left closes it or goes to the one it
/// is in, and Enter does either.
#[track_caller]
pub fn tree<M: Clone + 'static>(
    env: &Env,
    label: impl Into<String>,
    lines: Vec<Leaf>,
    chosen: Option<&str>,
    choose: impl Fn(String) -> M + 'static,
    fold: impl Fn(String) -> M + 'static,
) -> El<M> {
    let t = env.theme;
    let tall = if env.touch { 44.0 } else { 30.0 } * env.text_scale.max(1.0);
    let on = chosen.and_then(|id| lines.iter().position(|l| l.id == id));
    let lines: Rc<[Leaf]> = lines.into();
    let (choose, fold) = (Rc::new(choose), Rc::new(fold));
    let (each, pick, turn) = (lines.clone(), choose.clone(), fold.clone());
    let rows = list(lines.len(), tall, move |i| {
        let l = &each[i];
        let mark = row().fixed().center().size(24.0, tall).focusable(false);
        let mark = match l.open {
            Some(open) => mark
                .label(l.name.clone())
                .on_press(turn(l.id.clone()))
                .child(icon(if open { Glyph::Down } else { Glyph::Next }.icon(), 14.0).color(t.muted)),
            None => mark,
        };
        let line = row()
            .key(l.id.clone())
            .role(Role::TreeItem)
            .label(l.name.clone())
            .level(l.depth + 1)
            .checked(on == Some(i))
            .focusable(false)
            .radius(6.0)
            .on_press(pick(l.id.clone()))
            .child(row().fixed().w(l.depth as f32 * 16.0))
            .child(mark)
            .child(text(l.name.clone()).truncate().grow())
            .when(on == Some(i), |r| r.fill(t.selection))
            .when(on != Some(i), |r| r.hover_fill(quiet(&t)));
        match l.open {
            Some(open) => line.expanded(open),
            None => line,
        }
    });
    rows.role(Role::Tree).label(label).align(Align::Stretch).follow_row(on).focusable(true).on_key(move |k, mods| {
        if mods.alt || mods.primary() || lines.is_empty() {
            return None;
        }
        let here = on.map(|i| (i, &lines[i]));
        let to = match (k, here) {
            (Key::Right, Some((_, l))) if l.open == Some(false) => return Some(fold(l.id.clone())),
            (Key::Left, Some((_, l))) if l.open == Some(true) => return Some(fold(l.id.clone())),
            (Key::Enter, Some((_, l))) if l.open.is_some() => return Some(fold(l.id.clone())),
            (Key::Right, Some((i, l))) => lines.get(i + 1).filter(|n| n.depth > l.depth).map(|_| i + 1)?,
            (Key::Left, Some((i, l))) => lines[..i].iter().rposition(|n| n.depth < l.depth)?,
            _ => step(k, on, lines.len() - 1)?,
        };
        Some(choose(lines[to].id.clone()))
    })
}

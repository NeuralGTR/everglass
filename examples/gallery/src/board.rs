//! Cards that are carried from column to column, and up and down in one.

use everglass::prelude::*;

pub const COLUMNS: [&str; 3] = ["To do", "Doing", "Done"];

/// The cards, each with its column, in the order they are shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Board(pub Vec<(usize, String)>);

impl Default for Board {
    fn default() -> Self {
        let cards = [(0, "Buy flour"), (0, "Call the bank"), (0, "Water the plants"), (1, "Bake the bread"), (2, "Sleep")];
        Self(cards.map(|(c, s)| (c, s.to_owned())).into())
    }
}

/// Where a card goes.
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    /// To the end of a column.
    Column(usize),
    /// Before or after another card.
    Card { next_to: String, after: bool },
}

impl Board {
    pub fn put(&mut self, card: &str, to: To) {
        let Some(from) = self.0.iter().position(|c| c.1 == card) else { return };
        let (_, name) = self.0.remove(from);
        match to {
            To::Column(c) => self.0.push((c, name)),
            To::Card { next_to, after } => {
                let at = self.0.iter().position(|c| c.1 == next_to).unwrap_or(0);
                let column = self.0.get(at).map_or(0, |c| c.0);
                self.0.insert(at + usize::from(after), (column, name));
            }
        }
    }
}

pub fn view<M: 'static>(env: &Env, board: &Board, put: impl Fn(String, To) -> M + Clone + 'static) -> El<M> {
    let t = &env.theme;
    let columns = COLUMNS.iter().enumerate().map(|(c, title)| {
        let cards = board.0.iter().filter(|(at, _)| *at == c).map(|(_, name)| {
            let (put, next_to) = (put.clone(), name.clone());
            row()
                .key(name.clone())
                .fixed()
                .min_h(40.0)
                .target()
                .px(12.0)
                .py(8.0)
                .radius(9.0)
                .fill(t.raised)
                .border(1.0, t.border)
                .motion(Spring::snappy())
                .carries(name.clone())
                .takes(move |c| Some(put(c.what.clone(), To::Card { next_to: next_to.clone(), after: c.part.y >= 0.5 })))
                .child(text(name.clone()).grow())
        });
        let put = put.clone();
        col()
            .key(*title)
            .label(*title)
            .role(Role::List)
            .align(Align::Stretch)
            .gap(8.0)
            .p(12.0)
            .min_h(140.0)
            .radius(14.0)
            .fill(t.surface)
            .takes(move |card| Some(put(card.what.clone(), To::Column(c))))
            .child(text(*title).bold().role(Role::Heading))
            .children(cards)
    });
    let across = if env.class() == SizeClass::Compact { 1 } else { 3 };
    col()
        .key("page")
        .grow()
        .scroll()
        .align(Align::Stretch)
        .p(20.0)
        .child(grid(across).fixed().gap(16.0).align(Align::Stretch).children(columns))
}

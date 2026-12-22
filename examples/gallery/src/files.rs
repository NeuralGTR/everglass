//! Folders beside a table of a hundred thousand files.

use std::collections::HashSet;
use std::rc::Rc;

use everglass::prelude::*;
use everglass::ui::{Chosen, ChosenMsg, Column, Leaf, Table, tree};

pub const COUNT: usize = 100_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Choose(ChosenMsg),
    Open(usize),
    Sort(usize),
    Width(usize, f32),
    Folder(String),
    Fold(String),
}

pub struct Files {
    /// The files, in the order they are shown.
    order: Rc<[u32]>,
    sorted: Option<(usize, bool)>,
    widths: [f32; 3],
    chosen: Chosen,
    folder: String,
    open: Vec<String>,
    pub opened: Option<String>,
}

impl Default for Files {
    fn default() -> Self {
        Self {
            order: (0..COUNT as u32).collect(),
            sorted: Some((0, true)),
            widths: [200.0, 110.0, 110.0],
            chosen: Chosen::default(),
            folder: "Pictures".into(),
            open: vec!["Home".into()],
            opened: None,
        }
    }
}

fn name(file: u32) -> String {
    format!("picture-{:06}.png", file + 1)
}

/// Some size that is always the same for a file.
fn size(file: u32) -> u32 {
    file.wrapping_mul(2_654_435_761) % 9_000 + 100
}

/// Every folder: its name, the one it is in, and whether it has others in it.
const FOLDERS: [(&str, &str, bool); 7] = [
    ("Home", "", true),
    ("Pictures", "Home", true),
    ("Holidays", "Pictures", false),
    ("Screens", "Pictures", false),
    ("Letters", "Home", false),
    ("Shared", "", true),
    ("Music", "Shared", false),
];

impl Files {
    pub fn update(&mut self, m: Msg) {
        match m {
            Msg::Choose(m) => self.chosen.update(m),
            Msg::Open(row) => self.opened = self.order.get(row).map(|f| name(*f)),
            Msg::Width(column, width) => self.widths[column] = width,
            Msg::Folder(id) => self.folder = id,
            Msg::Fold(id) => {
                if self.open.contains(&id) {
                    self.open.retain(|o| *o != id);
                } else {
                    self.open.push(id);
                }
            }
            Msg::Sort(column) => {
                let up = self.sorted != Some((column, true));
                let files: HashSet<u32> = self.chosen.rows().map(|r| self.order[r]).collect();
                let mut order: Vec<u32> = (0..COUNT as u32).collect();
                match column {
                    0 => {}
                    _ => order.sort_by_key(|f| size(*f)),
                }
                if !up {
                    order.reverse();
                }
                // The same files stay chosen.
                self.chosen = Chosen::these((0..COUNT).filter(|r| files.contains(&order[*r])));
                (self.order, self.sorted) = (order.into(), Some((column, up)));
            }
        }
    }

    fn folders(&self) -> Vec<Leaf> {
        let mut out: Vec<Leaf> = Vec::new();
        for (name, parent, more) in FOLDERS {
            let above = out.iter().find(|l| l.id == parent);
            if parent.is_empty() || above.is_some_and(|l| l.open == Some(true)) {
                let leaf = Leaf::new(name, name, above.map_or(0, |l| l.depth + 1));
                out.push(if more { leaf.open(self.open.iter().any(|o| o == name)) } else { leaf });
            }
        }
        out
    }

    pub fn view(&self, env: &Env) -> El<Msg> {
        let columns = vec![
            Column::new("Name", self.widths[0]).grows(),
            Column::new("Size", self.widths[1]).end(),
            Column::new("Taken", self.widths[2]).end(),
        ];
        let order = self.order.clone();
        let cell = move |row: usize, column: usize| {
            let file = order[row];
            let words = match column {
                0 => name(file),
                1 => format!("{} KB", size(file)),
                _ => format!("{:04}-{:02}-{:02}", 2010 + file % 16, file % 12 + 1, file % 28 + 1),
            };
            text(words).truncate()
        };
        let table = Table::new(env, "Files", columns, COUNT, cell)
            .choose_many(&self.chosen, Msg::Choose)
            .open(Msg::Open)
            .sort(self.sorted, Msg::Sort)
            .resize(Msg::Width)
            .view();
        let narrow = env.class() == SizeClass::Compact;
        let folders = tree(env, "Folders", self.folders(), Some(&self.folder), Msg::Folder, Msg::Fold).key("folders").fixed();
        let page = if narrow { col() } else { row() };
        page.grow()
            .align(Align::Stretch)
            .p(20.0)
            .gap(16.0)
            .child(if narrow { folders.h(150.0) } else { folders.w(180.0) })
            .child(table.key("files").grow())
    }
}

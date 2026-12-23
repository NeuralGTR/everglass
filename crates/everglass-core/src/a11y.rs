use std::hash::{DefaultHasher, Hash, Hasher};

use accesskit::{Action, HasPopup, Node, NodeId, Rect, Role, SortDirection, Toggled, TreeId, TreeInfo, TreeUpdate};

use crate::app::App;
use crate::el::Kind;
use crate::runtime::Runtime;

impl<A: App> Runtime<A> {
    /// The screen for assistive technology.
    pub(crate) fn describe(&self) -> TreeUpdate {
        let mut nodes = Vec::with_capacity(self.nodes.len());
        let s = self.env.scale;
        for (i, n) in self.nodes.iter().enumerate() {
            let info = self.info(i);
            let role = if i == 0 { Role::Window } else { info.role };
            let mut a = Node::new(role);
            let r = info.rect;
            a.set_bounds(Rect { x0: r.x0 * s, y0: r.y0 * s, x1: r.x1 * s, y1: r.y1 * s });
            a.set_children(
                n.children.iter().map(|c| self.nodes[*c].id).chain(n.links.iter().map(|l| l.id)).map(NodeId).collect::<Vec<_>>(),
            );
            if !info.name.is_empty() {
                // Text is what it says; anything else is named by it.
                if role == Role::Label { a.set_value(info.name) } else { a.set_label(info.name) }
            }
            if let Some(v) = info.value {
                a.set_value(v);
                a.add_action(Action::SetValue);
                a.add_action(Action::ReplaceSelectedText);
            }
            if n.el.live {
                a.set_live(accesskit::Live::Polite);
            }
            self.describe_text(i, &mut a, &mut nodes);
            if let Some(r) = info.range {
                a.set_numeric_value(r.value);
                a.set_min_numeric_value(r.min);
                a.set_max_numeric_value(r.max);
            }
            if n.el.on_set.is_some() {
                a.add_action(Action::SetValue);
                a.add_action(Action::Increment);
                a.add_action(Action::Decrement);
            }
            let wrong = (!info.misspelled.is_empty()).then(|| format!("Misspelled: {}", info.misspelled.join(", ")));
            let about: Vec<String> = info.hint.into_iter().chain(wrong).collect();
            if !about.is_empty() {
                a.set_description(about.join(". "));
            }
            if n.el.popup.as_ref().is_some_and(|p| !p.context) {
                a.set_has_popup(HasPopup::Menu);
                a.set_expanded(self.states.get(&n.id).is_some_and(|s| s.open.is_some()));
            }
            if n.el.suggests.is_some() {
                let options = self.options(i);
                a.set_has_popup(HasPopup::Listbox);
                a.set_expanded(!options.is_empty());
                if let Some(o) = self.states.get(&n.id).and_then(|s| s.option).and_then(|o| options.get(o)) {
                    a.set_active_descendant(NodeId(self.nodes[*o].id));
                }
            }
            if let Some(on) = self.active_in(i) {
                a.set_active_descendant(NodeId(self.nodes[on].id));
            }
            if let Some(s) = n.el.step {
                a.set_numeric_value_step(s);
            }
            if info.disabled {
                a.set_disabled();
            }
            if n.el.many {
                a.set_multiselectable();
            }
            // One of several is chosen; a switch is on.
            let chosen = matches!(role, Role::Tab | Role::Row | Role::TreeItem | Role::ListBoxOption | Role::ListItem | Role::GridCell);
            match info.checked {
                Some(on) if chosen => a.set_selected(on),
                Some(on) => a.set_toggled(if on { Toggled::True } else { Toggled::False }),
                None => {}
            }
            if let Some(up) = info.sorted {
                a.set_sort_direction(if up { SortDirection::Ascending } else { SortDirection::Descending });
            }
            if let Some(l) = info.level {
                a.set_level(l);
            }
            if let Some(open) = info.expanded {
                a.set_expanded(open);
            }
            if let Kind::List { count, .. } = n.el.kind {
                a.set_size_of_set(count);
                // The keyboard is on the list, and in it on the row that is chosen.
                let rows = n.children.iter().filter(|c| !self.nodes[**c].el.layer);
                if let Some(row) = n.el.follow.and_then(|r| rows.clone().nth(r.checked_sub(self.first_row(i))?)) {
                    a.set_active_descendant(NodeId(self.nodes[*row].id));
                }
            }
            if let Some(p) = n.parent.filter(|p| matches!(self.nodes[*p].el.kind, Kind::List { .. })) {
                let at = self.nodes[p].children.iter().position(|c| *c == i).unwrap_or_default();
                a.set_position_in_set(self.first_row(p) + at);
            }
            let lands = info.takes && self.carry.as_ref().is_some_and(|c| c.held);
            if (info.pressable || info.carries || lands) && !info.disabled {
                a.add_action(Action::Click);
            }
            if crate::runtime::focusable(n) {
                a.add_action(Action::Focus);
            }
            if let Some((y, most)) = info.scroll {
                a.set_scroll_y(y);
                a.set_scroll_y_max(most);
                a.add_action(Action::ScrollDown);
                a.add_action(Action::ScrollUp);
            }
            a.add_action(Action::ScrollIntoView);
            nodes.push((NodeId(n.id), a));
            for l in self.link_infos(i) {
                let mut a = Node::new(Role::Link);
                let r = l.rect;
                a.set_bounds(Rect { x0: r.x0 * s, y0: r.y0 * s, x1: r.x1 * s, y1: r.y1 * s });
                a.set_label(l.name);
                if let Some(u) = l.link {
                    a.set_url(u);
                }
                a.add_action(Action::Click);
                a.add_action(Action::Focus);
                nodes.push((NodeId(l.id), a));
            }
        }
        let root = NodeId(self.nodes[0].id);
        TreeUpdate { nodes, tree: Some(TreeInfo::new(root)), tree_id: TreeId::ROOT, focus: self.focused.map_or(root, NodeId) }
    }
}

/// The part of a field on one line, as assistive technology reads it: letter by letter, with where each is.
fn run_id(field: u64, line: usize) -> NodeId {
    let mut h = DefaultHasher::new();
    ("line of a field", field, line).hash(&mut h);
    NodeId(h.finish())
}

impl<A: App> Runtime<A> {
    /// The lines of a field, and where its caret and selection are.
    fn describe_text(&self, i: usize, a: &mut Node, nodes: &mut Vec<(NodeId, Node)>) {
        let n = &self.nodes[i];
        let (Kind::Input { value, .. }, Some(page), Some(s)) = (&n.el.kind, &n.page, self.states.get(&n.id)) else { return };
        // Nothing of a secret, not even how long its words are. And no caret while an input method writes.
        if n.secret || s.edit.composing.is_some() {
            return;
        }
        let (scale, o) = (self.env.scale, self.text_origin(i));
        let lines = if value.is_empty() { Vec::new() } else { page.lines().collect::<Vec<_>>() };
        let mut starts = Vec::new();
        let mut runs = Vec::new();
        for (k, (line, range, down)) in lines.iter().enumerate() {
            let range = range.clone();
            // Where its letters are counted from.
            let first = range.start - line.text_range().start;
            let Some(text) = value.get(range.clone()) else { return };
            let m = line.metrics();
            let mut places: Vec<(usize, usize, f32, f32)> = Vec::new();
            for run in line.runs() {
                for c in run.visual_clusters() {
                    let r = c.text_range();
                    places.push((first + r.start, r.len(), c.visual_offset().unwrap_or_default(), c.advance()));
                }
            }
            places.sort_by_key(|p| p.0);
            // What isn't drawn, such as the end of a line, still is a letter.
            let mut letters = Vec::new();
            let mut at = range.start;
            let mut end = 0.0;
            for (start, len, x, wide) in places {
                letters.extend(value[at.min(start)..start].chars().map(|c| (c.len_utf8(), end, 0.0)));
                letters.push((len, x, wide));
                (at, end) = (start + len, x + wide);
            }
            letters.extend(value[at.min(range.end)..range.end].chars().map(|c| (c.len_utf8(), end, 0.0)));
            let mut run = Node::new(Role::TextRun);
            run.set_value(text);
            run.set_text_direction(accesskit::TextDirection::LeftToRight);
            run.set_character_lengths(letters.iter().map(|l| l.0 as u8).collect::<Vec<_>>());
            run.set_character_positions(letters.iter().map(|l| l.1 * scale as f32).collect::<Vec<_>>());
            run.set_character_widths(letters.iter().map(|l| l.2 * scale as f32).collect::<Vec<_>>());
            let mut byte = range.start;
            let mut words = Vec::new();
            let mut before = true;
            for (nth, l) in letters.iter().enumerate() {
                let space = value[byte..].chars().next().is_none_or(char::is_whitespace);
                if before && !space {
                    words.extend(u8::try_from(nth));
                }
                before = space;
                byte += l.0;
            }
            run.set_word_starts(words);
            let (top, bottom) = (o.y + f64::from(down + m.block_min_coord), o.y + f64::from(down + m.block_max_coord));
            run.set_bounds(Rect { x0: o.x * scale, y0: top * scale, x1: (o.x + f64::from(end)) * scale, y1: bottom * scale });
            let mut ends = vec![range.start];
            for l in &letters {
                ends.push(ends[ends.len() - 1] + l.0);
            }
            starts.push(ends);
            runs.push((run_id(n.id, k), run));
        }
        if runs.is_empty() {
            let mut run = Node::new(Role::TextRun);
            run.set_value("");
            run.set_character_lengths(Vec::new());
            starts.push(vec![0]);
            runs.push((run_id(n.id, 0), run));
        }
        let place = |byte: usize| {
            let line = starts.iter().rposition(|l| l[0] <= byte).unwrap_or_default();
            let character_index = starts[line].iter().position(|b| *b >= byte).unwrap_or(starts[line].len() - 1);
            accesskit::TextPosition { node: run_id(n.id, line), character_index }
        };
        let (anchor, focus) = (s.edit.selection.anchor.index, s.edit.selection.focus.index);
        a.set_text_selection(accesskit::TextSelection { anchor: place(anchor), focus: place(focus) });
        a.add_action(Action::SetTextSelection);
        let mut children = a.children().to_vec();
        children.extend(runs.iter().map(|r| r.0));
        a.set_children(children);
        nodes.extend(runs);
    }

    /// The byte of a field that a place in one of its lines stands for.
    pub(crate) fn text_place(&self, i: usize, p: accesskit::TextPosition) -> Option<usize> {
        let n = &self.nodes[i];
        let (Kind::Input { value, .. }, Some(page)) = (&n.el.kind, &n.page) else { return None };
        let (_, (line, range, _)) = page.lines().enumerate().find(|(k, _)| run_id(n.id, *k) == p.node)?;
        if value.is_empty() {
            return Some(0);
        }
        let mut ends: Vec<usize> = Vec::new();
        let first = range.start - line.text_range().start;
        for run in line.runs() {
            ends.extend(run.visual_clusters().map(|c| first + c.text_range().start));
        }
        ends.sort_unstable();
        Some(ends.get(p.character_index).copied().unwrap_or(range.end).min(value.len()))
    }
}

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
            if let Some(h) = info.hint {
                a.set_description(h);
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
            if let Some(key) = &n.el.active
                && let Some(on) = self.nodes.iter().position(|o| o.el.key.as_ref() == Some(key))
                && self.up(on, |o| o.id == n.id).is_some()
            {
                a.set_active_descendant(NodeId(self.nodes[on].id));
            }
            if let Some(s) = n.el.step {
                a.set_numeric_value_step(s);
            }
            if info.disabled {
                a.set_disabled();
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

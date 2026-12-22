use accesskit::{Action, HasPopup, Node, NodeId, Rect, Role, Toggled, TreeId, TreeInfo, TreeUpdate};

use crate::app::App;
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
            if info.disabled {
                a.set_disabled();
            }
            if let Some(on) = info.checked {
                a.set_toggled(if on { Toggled::True } else { Toggled::False });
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

use accesskit::{Action, Node, NodeId, Rect, Role, Toggled, TreeId, TreeInfo, TreeUpdate};

use crate::runtime::{App, Runtime};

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
            a.set_children(n.children.iter().map(|c| NodeId(self.nodes[*c].id)).collect::<Vec<_>>());
            if !info.name.is_empty() {
                // Text is what it says; anything else is named by it.
                if role == Role::Label { a.set_value(info.name) } else { a.set_label(info.name) }
            }
            if let Some(v) = info.value {
                a.set_value(v);
                a.add_action(Action::SetValue);
                a.add_action(Action::ReplaceSelectedText);
            }
            if info.disabled {
                a.set_disabled();
            }
            if let Some(on) = info.checked {
                a.set_toggled(if on { Toggled::True } else { Toggled::False });
            }
            if info.pressable && !info.disabled {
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
        }
        let root = NodeId(self.nodes[0].id);
        TreeUpdate { nodes, tree: Some(TreeInfo::new(root)), tree_id: TreeId::ROOT, focus: self.focused.map_or(root, NodeId) }
    }
}

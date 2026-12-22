# Accessibility

A screen reader gets the same description of the screen that the window is drawn from. Ready-made controls are complete. For your own:

- **Name it.** An element that is pressed is called what its text says. Give one that only has an icon a `label`. Give every field a `label`: a placeholder goes away when someone types.
- **Say what it is.** `role` says what kind of thing it is, `checked` and `expanded` what state it is in, and `heading(level)` marks a title.
- **Say what changed.** `live` lets a screen reader read an element out when its text changes.

```rust
use everglass::prelude::*;

#[derive(Default)]
struct Star(bool);

impl App for Star {
    type Msg = ();
    fn update(&mut self, _: (), _: &mut Cx<()>) {
        self.0 = !self.0;
    }
    fn view(&self, env: &Env) -> El<()> {
        let color = if self.0 { env.theme.accent } else { env.theme.muted };
        row().size(44.0, 44.0).center().child(icon(ui::Glyph::Plus.icon(), 20.0).color(color))
            .role(Role::CheckBox)
            .label("Favourite")
            .checked(self.0)
            .on_press(())
    }
}

let mut s = everglass::test(Star::default());
assert_eq!(s.find("check-box \"Favourite\"").unwrap().checked, Some(false));
s.click("check-box \"Favourite\"").unwrap();
assert_eq!(s.find("check-box \"Favourite\"").unwrap().checked, Some(true));
```

## The keyboard

Tab goes through everything that can be pressed or typed in, in the order of the code. A dialog keeps the keyboard inside, and gives it back when it closes. `focusable(false)` takes an element out of the order. Then make sure that its work can be done another way.

## The audit

```bash
everglass check
```

It looks at the first screen on phone, tablet and computer sizes, each also dark, with large text, with longer words and right to left. It finds text that is cut off, low contrast, targets that are too small, missing names, overlaps and things outside the window, and names the line of code. Give it steps to reach other screens:

```bash
everglass check -- --do 'click "Settings"'
```

When a finding is meant to be so, `allow(Rule::..., "why")` on the element says it in the code.

The audit doesn't replace trying the app with a screen reader. It can't tell whether a name makes sense.

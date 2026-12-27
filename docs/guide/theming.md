# Theming

`env.theme` has the colours, light or dark as the user's system is. Take colours from it, and both fit. The ready-made controls do the same, so your own theme changes them too:

```rust
use everglass::prelude::*;

struct Green;

impl App for Green {
    type Msg = ();
    fn update(&mut self, _: (), _: &mut Cx<()>) {}
    fn theme(&self, dark: bool) -> Theme {
        if dark {
            Theme { accent: Color::from_rgb8(110, 220, 150), on_accent: Color::from_rgb8(0, 30, 10), ..Theme::dark() }
        } else {
            Theme { accent: Color::from_rgb8(0, 100, 50), ..Theme::light() }
        }
    }
    fn view(&self, env: &Env) -> El<()> {
        col().w_full().h_full().center().fill(env.theme.background).child(ui::primary(&env.theme, "Plant a tree", ()))
    }
}

let found = everglass::test(Green).audit_everywhere();
assert!(found.is_empty(), "{found:#?}");
```

The audit in the last lines measures the contrast of text in the light and in the dark, so a colour that can't be read is found.

`theme` is asked again whenever something happened to the app, so one that lets its user choose a look keeps the choice and answers with it. `dark` is always what the system is.

| colour | for |
|---|---|
| `background` | behind everything |
| `surface` | panels, a little apart from the background |
| `raised` | what lies on top: fields, cards, menus |
| `border` | lines around things |
| `text`, `muted` | text, and text that matters less |
| `accent`, `on_accent` | what stands out, and the text on it |
| `danger` | errors, and what can't be undone |
| `selection` | behind selected text |

## Looks of your own

`fill`, `gradient`, `glass`, `border`, `dashed`, `edge`, `radius`, `corners`, `shadow` and `opacity` are on every element, and `hover_fill` and `press_fill` answer the pointer. `group_hover_fill` is the colour of a part while the pointer is anywhere over the `group` it is in, or without one over what it is directly in: cells with colours of their own light up with their row. `hover_color` and `group_hover_color` do the same for the colour of text and icons, also for all in the element that has no colour of its own: `row().color(t.muted).hover_color(t.text)`. The audit reads a text in that colour too. `focus_border` is the colour of the border while the keyboard is in a field, or in a box around one, and `placeholder_color` that of what an empty field says. A control of your own is a function that returns an `El`. For anything else, `canvas` gives you a pen.

`glass` blurs what is behind an element. On `ui::dialog` that is the whole app: `ui::dialog(t, title, close, inside).glass(12.0)`. Twice the number of `blur()` in CSS looks the same. Glass in front of glass doesn't blur the one behind it.

A fill that lets something through and glass together make a drawer over a dimmed page that is lighter than a solid one, and whose words stay readable: `.fill(t.surface.with_alpha(0.62)).glass(24.0)`.

`App::fonts` brings your own fonts. `icon` draws an `Icon`, which you make from the path of an SVG with `Icon::filled` or `Icon::lines`.

## Motion

`motion(Spring::snappy())` lets an element glide to where it goes next. `enter` and `exit` say how it comes and goes. When the user asked their system for less motion, everything is in its place at once. macOS, Windows and iOS are asked at the start and when a window comes to the front, and Linux tells of a change by itself, over the desktop portal. Android isn't asked yet. What the app moves by itself should look at `env.reduced_motion`.

`shimmer(light, seconds)` lets a light sweep over the letters of a text, again and again, for a line that says what is being waited for: `text("Starting…").color(t.muted).shimmer(t.text, 2.2)`. It is drawn 30 times a second, and not at all while the light is away from the letters. With less motion, the letters keep their own colour.

use peniko::Color;

/// The colours a view reads from [`Env`](crate::Env), so one view serves light and dark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// Whether it is for the dark.
    pub dark: bool,
    /// Behind everything.
    pub background: Color,
    /// Panels, a little apart from the background.
    pub surface: Color,
    /// What lies on top: fields, cards, menus.
    pub raised: Color,
    /// Lines around things.
    pub border: Color,
    /// Text.
    pub text: Color,
    /// Text that matters less.
    pub muted: Color,
    /// What stands out: the main button, links, what is chosen.
    pub accent: Color,
    /// Text on the accent.
    pub on_accent: Color,
    /// What can't be undone, and errors.
    pub danger: Color,
    /// Behind selected text.
    pub selection: Color,
}

const fn rgb(hex: u32) -> Color {
    Color::from_rgba8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255)
}

impl Theme {
    /// The colours for the light.
    pub const fn light() -> Self {
        Self {
            dark: false,
            background: rgb(0xfbfbfa),
            surface: rgb(0xf1f1ef),
            raised: rgb(0xffffff),
            border: rgb(0xdcdcd8),
            text: rgb(0x1b1c1e),
            muted: rgb(0x5f6268),
            accent: rgb(0x2457d6),
            on_accent: rgb(0xffffff),
            danger: rgb(0xb3261e),
            selection: rgb(0xc3d3fb),
        }
    }

    /// The colours for the dark.
    pub const fn dark() -> Self {
        Self {
            dark: true,
            background: rgb(0x141517),
            surface: rgb(0x1c1e21),
            raised: rgb(0x25282c),
            border: rgb(0x363a40),
            text: rgb(0xececee),
            muted: rgb(0xa3a8b0),
            accent: rgb(0x8fb0ff),
            on_accent: rgb(0x10182b),
            danger: rgb(0xff9c94),
            selection: rgb(0x34487a),
        }
    }
}

/// `top` painted over `under`.
pub fn over(top: Color, under: Color) -> Color {
    let ([r, g, b, a], [ur, ug, ub, ua]) = (top.components, under.components);
    let alpha = a + ua * (1.0 - a);
    if alpha <= 0.0 {
        return Color::TRANSPARENT;
    }
    let mix = |t: f32, u: f32| (t * a + u * ua * (1.0 - a)) / alpha;
    Color::new([mix(r, ur), mix(g, ug), mix(b, ub), alpha])
}

/// The WCAG 2 contrast ratio of two opaque colours, 1 to 21.
pub fn contrast(a: Color, b: Color) -> f32 {
    let luminance = |c: Color| {
        let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        let [r, g, b, _] = c.components;
        0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

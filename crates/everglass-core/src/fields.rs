//! Fields for more than text: a number, one of many choices, a date.

use std::rc::Rc;

use accesskit::Role;
use kurbo::{Circle, Point};
use peniko::Color;

use crate::app::Env;
use crate::draw::Paint;
use crate::el::{Align, El, Pointer, Side, canvas, col, icon, input, row, text};
use crate::input::Key;
use crate::ui::{Glyph, icon_button, menu, quiet, slider};

fn boxed<M>(env: &Env, el: El<M>) -> El<M> {
    let t = &env.theme;
    el.min_h(36.0).target().radius(9.0).fill(t.raised).border(1.0, t.border)
}

/// A number that is typed, or changed by `step` with the arrow keys and the two buttons. What is typed counts when Enter
/// is pressed or the field is left; what is no number changes nothing.
#[track_caller]
pub fn number<M: Clone + 'static>(
    env: &Env,
    label: impl Into<String>,
    value: f64,
    range: (f64, f64),
    step: f64,
    set: impl Fn(f64) -> M + Clone + 'static,
) -> El<M> {
    let label = label.into();
    let (min, max) = range;
    let places = (0..6).find(|p| ((step * 10_f64.powi(*p)).round() - step * 10_f64.powi(*p)).abs() < 1e-9).unwrap_or(6) as usize;
    let tidy = move |v: f64| {
        let k = 10_f64.powi(places as i32);
        ((v * k).round() / k).clamp(min, max)
    };
    let (typed, keys, exact) = (set.clone(), set.clone(), set.clone());
    let field = input(format!("{value:.places$}"))
        .role(Role::SpinButton)
        .label(label.clone())
        .range(value, min, max)
        .step(step)
        .on_set(move |v| exact(tidy(v)))
        .on_commit(move |s| {
            let read = s.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite());
            typed(read.map_or(value, |v| v.clamp(min, max)))
        })
        .on_key(move |k, mods| {
            let by = match k {
                Key::Up => step,
                Key::Down => -step,
                Key::PageUp => step * 10.0,
                Key::PageDown => -step * 10.0,
                _ => return None,
            };
            (mods == Default::default()).then(|| keys(tidy(value + by)))
        })
        .target()
        .px(12.0)
        .py(7.0)
        .grow()
        .min_w(40.0);
    let turn = |glyph: Glyph, by: f64| {
        let to = tidy(value + by);
        row()
            .key(if by > 0.0 { "more" } else { "less" })
            .fixed()
            .center()
            .size(30.0, 32.0)
            .target()
            .radius(8.0)
            .hover_fill(quiet(&env.theme))
            .disabled(to == value)
            .label(format!("{label} {}{}", if by > 0.0 { "+" } else { "-" }, step))
            // The arrow keys do it, so Tab needn't stop here.
            .focusable(false)
            .on_press(set(to))
            .child(icon(glyph.icon(), 16.0).color(env.theme.muted))
    };
    boxed(env, row()).pe(2.0).child(field).child(turn(Glyph::Minus, -step)).child(turn(Glyph::Plus, step))
}

/// A time of day as minutes after midnight, typed as `14:30`, `1430` or `2:30 pm`. Up and Down change it by a minute,
/// Page Up and Page Down by an hour. What is typed counts when Enter is pressed or the field is left; what is no time
/// changes nothing.
#[track_caller]
pub fn time<M: Clone + 'static>(env: &Env, label: impl Into<String>, minutes: u16, set: impl Fn(u16) -> M + Clone + 'static) -> El<M> {
    let (typed, keys) = (set.clone(), set);
    let field = input(format!("{:02}:{:02}", minutes / 60, minutes % 60))
        .label(label)
        .on_commit(move |s| typed(read_time(&s).unwrap_or(minutes)))
        .on_key(move |k, mods| {
            let by = match k {
                Key::Up => 1,
                Key::Down => -1,
                Key::PageUp => 60,
                Key::PageDown => -60,
                _ => return None,
            };
            (mods == Default::default()).then(|| keys((i32::from(minutes) + by).rem_euclid(24 * 60) as u16))
        })
        .target()
        .px(12.0)
        .py(7.0)
        .grow()
        .min_w(60.0);
    boxed(env, row()).child(field)
}

fn read_time(s: &str) -> Option<u16> {
    let s = s.trim().to_lowercase().replace('.', "");
    let half = ["am", "pm"].iter().position(|h| s.ends_with(h));
    let s = if half.is_some() { s[..s.len() - 2].trim_end() } else { &s };
    let (h, m) = match s.split_once(':') {
        Some(parts) => parts,
        None if s.len() > 2 && s.is_ascii() => s.split_at(s.len() - 2),
        None => (s, "0"),
    };
    let digits = |s: &str| s.parse::<u16>().ok().filter(|_| s.bytes().all(|b| b.is_ascii_digit()));
    let (h, m) = (digits(h)?, digits(m)?);
    let h = match half {
        Some(half) if (1..=12).contains(&h) => h % 12 + 12 * half as u16,
        None if h < 24 => h,
        _ => return None,
    };
    (m < 60).then_some(h * 60 + m)
}

/// The least strength and lightness of a colour from the plane. It can't be told from none, and the hue isn't lost.
const FAINT: f64 = 0.0001;

/// Hue from 0 to 360, strength and lightness from 0 to 1.
fn hsv(c: Color) -> (f64, f64, f64) {
    let [r, g, b, _] = c.components.map(f64::from);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let wide = most - least;
    let sixth = match most {
        _ if wide <= 0.0 => 0.0,
        m if m == r => ((g - b) / wide).rem_euclid(6.0),
        m if m == g => (b - r) / wide + 2.0,
        _ => (r - g) / wide + 4.0,
    };
    (sixth * 60.0, if most > 0.0 { wide / most } else { 0.0 }, most)
}

fn from_hsv(hue: f64, strong: f64, light: f64) -> Color {
    let part = |n: f64| {
        let k = (n + hue / 60.0).rem_euclid(6.0);
        (light - light * strong * k.min(4.0 - k).clamp(0.0, 1.0)) as f32
    };
    Color::new([part(5.0), part(3.0), part(1.0), 1.0])
}

/// Every strength and lightness of one hue: stronger towards the end of a line, darker towards the bottom.
fn plane<M: 'static>(value: Color, set: impl Fn(Color) -> M + Clone + 'static) -> El<M> {
    let (hue, strong, light) = hsv(value);
    let to = move |s: f64, l: f64| set(from_hsv(hue, s.clamp(FAINT, 1.0), l.clamp(FAINT, 1.0)));
    let key = to.clone();
    canvas(move |pen| {
        let all = pen.size.to_rect();
        let across = if pen.right_to_left { 180.0 } else { 0.0 };
        let fade = |angle, from: Color, to: Color| Paint::Linear { angle, stops: vec![(0.0, from), (1.0, to)] };
        pen.fill_box(all, 8.0, Paint::Solid(from_hsv(hue, 1.0, 1.0)));
        pen.fill_box(all, 8.0, fade(across, Color::WHITE, Color::WHITE.with_alpha(0.0)));
        pen.fill_box(all, 8.0, fade(90.0, Color::BLACK.with_alpha(0.0), Color::BLACK));
        let x = if pen.right_to_left { 1.0 - strong } else { strong };
        let room = pen.size;
        // All of the ring stays inside.
        let at = Point::new((x * room.width).clamp(8.0, room.width - 8.0), ((1.0 - light) * room.height).clamp(8.0, room.height - 8.0));
        pen.fill(&Circle::new(at, 6.0), value.with_alpha(1.0));
        pen.stroke(&Circle::new(at, 7.0), 2.0, Color::WHITE);
        pen.stroke(&Circle::new(at, 8.5), 1.0, Color::BLACK.with_alpha(0.5));
    })
    .key("plane")
    .fixed()
    .w_full()
    .h(140.0)
    .target()
    .role(Role::ColorWell)
    .label(format!("Strength {:.0} %, lightness {:.0} %", strong * 100.0, light * 100.0))
    .focusable(true)
    .pointer(Pointer::Hand)
    .on_drag(move |d| to(d.part.x, 1.0 - d.part.y))
    .on_key(move |k, _| {
        let (s, l) = match k {
            Key::Right => (strong + 0.05, light),
            Key::Left => (strong - 0.05, light),
            Key::Up => (strong, light + 0.05),
            Key::Down => (strong, light - 0.05),
            _ => return None,
        };
        Some(key(s, l))
    })
}

/// A colour, typed as `#2563eb`, or chosen below it: on a plane of how strong and how light it is, with a slider for its
/// hue, or with sliders for red, green and blue.
///
/// Keep the colour as it is given. Rounded to a hex number, a grey forgets which hue the plane was showing.
#[track_caller]
pub fn color<M: Clone + 'static>(env: &Env, label: impl Into<String>, value: Color, set: impl Fn(Color) -> M + Clone + 'static) -> El<M> {
    let label = label.into();
    let rgba = value.to_rgba8();
    let hex = format!("#{:02x}{:02x}{:02x}", rgba.r, rgba.g, rgba.b);
    let typed = set.clone();
    let field = input(hex.clone())
        .label(label.clone())
        .on_commit(move |s| typed(read_color(&s).unwrap_or(value)))
        .target()
        .px(12.0)
        .py(7.0)
        .grow()
        .min_w(80.0);
    let inner = env.clone();
    let open = row()
        .key("swatch")
        .fixed()
        .center()
        .size(32.0, 32.0)
        .target()
        .radius(8.0)
        .hover_fill(quiet(&env.theme))
        .label(format!("{label}, {hex}"))
        .child(row().fixed().size(20.0, 20.0).radius(6.0).fill(value.with_alpha(1.0)).border(1.0, env.theme.border))
        .popup(Side::Below, move || {
            let t = &inner.theme;
            let (hue, strong, light) = hsv(value);
            let turn = set.clone();
            let turn = move |h: f64| turn(from_hsv(h, strong.max(FAINT), light.max(FAINT)));
            let hue = [
                plane(value, set.clone()),
                row()
                    .gap(10.0)
                    .child(text("Hue").fixed().min_w(48.0))
                    .child(slider(t, "Hue", hue.round(), (0.0, 359.0), 1.0, turn).grow().min_h(32.0))
                    .child(text(format!("{hue:.0}°")).fixed().min_w(30.0)),
            ];
            let parts = [("Red", rgba.r), ("Green", rgba.g), ("Blue", rgba.b)];
            let lines = parts.into_iter().enumerate().map(|(i, (name, now))| {
                let set = set.clone();
                let to = move |v: f64| {
                    let mut c = [rgba.r, rgba.g, rgba.b];
                    c[i] = v as u8;
                    set(Color::from_rgb8(c[0], c[1], c[2]))
                };
                row()
                    .gap(10.0)
                    .child(text(name).fixed().min_w(48.0))
                    .child(slider(t, name, f64::from(now), (0.0, 255.0), 1.0, to).grow().min_h(32.0))
                    .child(text(now.to_string()).fixed().min_w(30.0))
            });
            menu(t)
                .role(Role::Dialog)
                .label(label.clone())
                .stays_open()
                .w(280.0)
                .p(12.0)
                .gap(4.0)
                .align(Align::Stretch)
                .children(hue)
                .children(lines)
        });
    boxed(env, row()).pe(2.0).child(field).child(open)
}

fn read_color(s: &str) -> Option<Color> {
    let s = s.trim().trim_start_matches('#');
    let full = match s.len() {
        _ if !s.bytes().all(|b| b.is_ascii_hexdigit()) => return None,
        3 => s.chars().flat_map(|c| [c, c]).collect(),
        6 => s.to_owned(),
        _ => return None,
    };
    let n = u32::from_str_radix(&full, 16).ok()?;
    Some(Color::from_rgb8((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

/// One of many, found by typing. The app keeps what is `typed`, and gives the `choices` that fit it. They are shown below
/// while the keyboard is in the field: Up and Down go through them, Enter or a press takes one, and Escape hides them.
#[track_caller]
pub fn combo<M: Clone + 'static>(
    env: &Env,
    label: impl Into<String>,
    typed: impl Into<String>,
    choices: Vec<String>,
    type_in: impl Fn(String) -> M + 'static,
    choose: impl Fn(usize) -> M + 'static,
) -> El<M> {
    let theme = env.theme;
    let label = label.into();
    let name = label.clone();
    boxed(env, input(typed)).role(Role::ComboBox).label(label).px(12.0).py(7.0).on_input(type_in).suggests(move || {
        let lines = choices.iter().enumerate().map(|(i, c)| {
            row()
                .fixed()
                .min_h(32.0)
                .px(10.0)
                .radius(7.0)
                .target()
                .role(Role::ListBoxOption)
                .label(c.clone())
                .hover_fill(quiet(&theme))
                .on_press(choose(i))
                .child(text(c.clone()).truncate().grow())
        });
        (!choices.is_empty()).then(|| menu(&theme).role(Role::ListBox).label(name.clone()).max_h(280.0).children(lines))
    })
}

/// A day of the calendar in use nearly everywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    /// The year.
    pub year: i32,
    /// 1 to 12.
    pub month: u8,
    /// 1 to 31.
    pub day: u8,
}

impl Date {
    /// None when there is no such day.
    pub fn new(year: i32, month: u8, day: u8) -> Option<Self> {
        ((1..=12).contains(&month) && day >= 1 && day <= days_in(year, month)).then_some(Self { year, month, day })
    }
    /// The day so many days after 1 January 1970, which is what a computer's clock counts from.
    pub fn from_days(days: i64) -> Self {
        // Counted in eras of 400 years, which are all as long, from the first of a March.
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + i64::from(month <= 2);
        Self { year: year as i32, month: month as u8, day: (doy - (153 * mp + 2) / 5 + 1) as u8 }
    }
    /// How many days it is after 1 January 1970.
    pub fn days(self) -> i64 {
        let y = i64::from(self.year) - i64::from(self.month <= 2);
        let era = y.div_euclid(400);
        let yoe = y.rem_euclid(400);
        let m = i64::from(self.month);
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(self.day) - 1;
        era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
    }
    /// 0 is Monday and 6 is Sunday.
    pub fn weekday(self) -> u8 {
        (self.days() + 3).rem_euclid(7) as u8
    }
    /// So many days later, or earlier when negative.
    pub fn plus_days(self, days: i64) -> Self {
        Self::from_days(self.days() + days)
    }
    /// The same day of another month, or the last one there is.
    pub fn plus_months(self, months: i32) -> Self {
        let m = self.year * 12 + i32::from(self.month) - 1 + months;
        let (year, month) = (m.div_euclid(12), m.rem_euclid(12) as u8 + 1);
        Self { year, month, day: self.day.min(days_in(year, month)) }
    }
    /// Reads `2026-12-22`.
    pub fn parse(s: &str) -> Option<Self> {
        let mut parts = s.trim().split('-');
        let (y, m, d) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
        parts.next().is_none().then(|| Self::new(y, m, d))?
    }
}

/// `2026-12-22`
impl std::fmt::Display for Date {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

fn days_in(year: i32, month: u8) -> u8 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// What a [`DateField`] says, for another language.
#[derive(Clone, Debug, PartialEq)]
pub struct DateWords {
    /// The names of the months, January first.
    pub months: [String; 12],
    /// From Monday, as short as they are above a calendar.
    pub days: [String; 7],
    /// What the button for the month before is called.
    pub before: String,
    /// What the button for the month after is called.
    pub after: String,
    /// Weeks begin on this day; 0 is Monday.
    pub first: u8,
}

impl Default for DateWords {
    fn default() -> Self {
        let months =
            ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
        Self {
            months: months.map(Into::into),
            days: ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].map(Into::into),
            before: "The month before".into(),
            after: "The month after".into(),
            first: 0,
        }
    }
}

#[cfg(feature = "languages")]
fn words_of(env: &Env) -> Rc<DateWords> {
    Rc::new(crate::local::date_words(&env.language))
}
#[cfg(not(feature = "languages"))]
fn words_of(_: &Env) -> Rc<DateWords> {
    Rc::default()
}

/// A date, typed as `2026-12-22` or chosen from a calendar. The app keeps this and hands it what it is told.
///
/// In the calendar the arrow keys go to other days, Page Up and Page Down to other months, and Enter takes the day.
#[derive(Clone, Debug, PartialEq)]
pub struct DateField {
    /// The day that is chosen.
    pub value: Date,
    /// The day the keyboard is on in the calendar, which shows its month.
    at: Date,
    /// None for those of the language, with the feature `languages`, or English.
    pub words: Option<Rc<DateWords>>,
}

/// What happened in a [`DateField`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateMsg {
    /// The calendar goes to another day.
    To(Date),
    /// This day was chosen.
    Take(Date),
}

impl DateField {
    /// A field that shows this day.
    pub fn new(value: Date) -> Self {
        Self { value, at: value, words: None }
    }

    /// Takes what happened in the field.
    pub fn update(&mut self, m: DateMsg) {
        match m {
            DateMsg::To(d) => self.at = d,
            DateMsg::Take(d) => (self.at, self.value) = (d, d),
        }
    }

    /// The field, with a calendar that opens below it.
    #[track_caller]
    pub fn view<M: Clone + 'static>(&self, env: &Env, label: impl Into<String>, map: impl Fn(DateMsg) -> M + Clone + 'static) -> El<M> {
        let label = label.into();
        let value = self.value;
        let typed = map.clone();
        let field = input(value.to_string())
            .label(label.clone())
            .on_commit(move |s| typed(DateMsg::Take(Date::parse(&s).unwrap_or(value))))
            .target()
            .px(12.0)
            .py(7.0)
            .grow()
            .min_w(100.0);
        let (this, inner) = (self.clone(), env.clone());
        let open = row()
            .key("calendar")
            .fixed()
            .center()
            .size(32.0, 32.0)
            .target()
            .radius(8.0)
            .hover_fill(quiet(&env.theme))
            .label(format!("{label}, calendar"))
            .child(icon(Glyph::Calendar.icon(), 17.0).color(env.theme.muted))
            .popup(Side::Below, move || this.calendar(&inner).map(map.clone()));
        boxed(env, row()).pe(2.0).child(field).child(open)
    }

    /// Written with the words it was given, or as the language writes it.
    fn day_name(&self, env: &Env, words: &DateWords, d: Date) -> String {
        #[cfg(feature = "languages")]
        if self.words.is_none() {
            return crate::local::date(env, d);
        }
        let _ = env;
        format!("{} {} {}", d.day, words.months[usize::from(d.month) - 1], d.year)
    }
    fn month_name(&self, env: &Env, words: &DateWords) -> String {
        #[cfg(feature = "languages")]
        if self.words.is_none() {
            return crate::local::month(env, self.at);
        }
        let _ = env;
        format!("{} {}", words.months[usize::from(self.at.month) - 1], self.at.year)
    }

    fn calendar(&self, env: &Env) -> El<DateMsg> {
        let t = &env.theme;
        let at = self.at;
        let words = &self.words.clone().unwrap_or_else(|| words_of(env));
        let first = Date { day: 1, ..at };
        let lead = (i64::from(first.weekday()) - i64::from(words.first)).rem_euclid(7);
        let side = if env.touch { 44.0 } else { 34.0 };
        // As wide as the names of the days need, which differs a lot between languages.
        let longest = words.days.iter().map(|d| d.chars().count()).max().unwrap_or(2) as f32;
        let wide = (longest * 7.0 * env.text_scale * if env.pseudo { 1.6 } else { 1.0 }).clamp(side, 48.0);
        let day = |d: Date| {
            let (on, here) = (d == self.value, d == at);
            row()
                .key(d.to_string())
                .fixed()
                .center()
                .size(wide, side)
                .radius(8.0)
                .role(Role::GridCell)
                .label(self.day_name(env, words, d))
                .checked(on)
                .focusable(false)
                .when(on, |r| r.fill(t.accent).color(t.on_accent))
                .when(!on, |r| r.hover_fill(quiet(t)))
                .when(here && !on, |r| r.border(1.5, t.accent))
                .on_press(DateMsg::Take(d))
                .child(text(d.day.to_string()))
        };
        let blank = || row().fixed().size(wide, side);
        let weeks = (0..(lead + i64::from(days_in(at.year, at.month))).div_euclid(7) + 1).map(|w| {
            let days = (0..7).map(|k| first.plus_days(w * 7 + k - lead));
            row().children(days.map(|d| if d.month == at.month { day(d) } else { blank() }))
        });
        let names = (0..7).map(|k| {
            let name = words.days[(usize::from(words.first) + k) % 7].clone();
            blank().child(text(name).truncate().font_size(12.0).color(t.muted)).center()
        });
        let rtl = env.right_to_left;
        let days = col()
            .key("days")
            .role(Role::Grid)
            .label(self.month_name(env, words))
            .radius(8.0)
            .focusable(true)
            .active(at.to_string())
            .autofocus()
            .on_key(move |k, mods| {
                let to = match k {
                    _ if mods.alt || mods.primary() => return None,
                    Key::Left => at.plus_days(if rtl { 1 } else { -1 }),
                    Key::Right => at.plus_days(if rtl { -1 } else { 1 }),
                    Key::Up => at.plus_days(-7),
                    Key::Down => at.plus_days(7),
                    Key::PageUp => at.plus_months(if mods.shift { -12 } else { -1 }),
                    Key::PageDown => at.plus_months(if mods.shift { 12 } else { 1 }),
                    Key::Home => first,
                    Key::End => Date { day: days_in(at.year, at.month), ..at },
                    _ => return None,
                };
                Some(DateMsg::To(to))
            })
            .on_submit(DateMsg::Take(at))
            .child(row().children(names))
            .children(weeks);
        let (back, on) = if rtl { (Glyph::Next, Glyph::Back) } else { (Glyph::Back, Glyph::Next) };
        let head = row()
            .stays_open()
            .child(icon_button(t, back.icon(), words.before.clone(), DateMsg::To(at.plus_months(-1))))
            .child(text(self.month_name(env, words)).weight(600.0).text_center().grow())
            .child(icon_button(t, on.icon(), words.after.clone(), DateMsg::To(at.plus_months(1))));
        menu(t).role(Role::Dialog).label(self.value.to_string()).p(10.0).gap(6.0).align(Align::Stretch).child(head).child(days)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_and_colours_are_read_as_people_type_them() {
        for (s, minutes) in [("14:30", 870), ("1430", 870), ("2:30 pm", 870), ("12 a.m.", 0), ("12pm", 720), ("7", 420), ("930", 570)] {
            assert_eq!(read_time(s), Some(minutes), "{s}");
        }
        for s in ["", "24:00", "12:60", "13 pm", "0 am", "+1:20", "noon", "é1"] {
            assert_eq!(read_time(s), None, "{s}");
        }
        assert_eq!(read_color("#2563eb"), Some(Color::from_rgb8(0x25, 0x63, 0xeb)));
        assert_eq!(read_color("fa0"), Some(Color::from_rgb8(0xff, 0xaa, 0)));
        assert!(["", "#12", "zzz", "#1234567", "é1"].iter().all(|s| read_color(s).is_none()));
    }

    #[test]
    fn days_are_counted_as_calendars_do() {
        for (s, days, weekday) in [("1970-01-01", 0, 3), ("2000-02-29", 11_016, 1), ("2026-12-22", 20_809, 1), ("1969-12-31", -1, 2)] {
            let d = Date::parse(s).unwrap();
            assert_eq!((d.days(), d.weekday(), Date::from_days(days)), (days, weekday, d), "{s}");
        }
        for days in (-800_000..800_000).step_by(37) {
            assert_eq!(Date::from_days(days).days(), days);
        }
        assert_eq!(Date::parse("2026-02-29"), None);
        assert_eq!(Date::parse("2024-01-31").unwrap().plus_months(1).to_string(), "2024-02-29");
        assert_eq!(Date::parse("2024-01-31").unwrap().plus_months(-13).to_string(), "2022-12-31");
    }
}

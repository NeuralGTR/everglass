//! Charts, drawn on a canvas. What each point says is an element of its own, so a pointer, a screen reader and an agent
//! read the same.

use std::rc::Rc;

use accesskit::Role;
use kurbo::{BezPath, Circle, CircleSegment, Line, Point, Rect, RoundedRect};
use peniko::Color;

use crate::app::Env;
use crate::el::{Align, El, Justify, canvas, col, row, stack, text};
use crate::pen::Pen;
use crate::theme::Theme;
use crate::ui::quiet;

/// How a [`chart`] shows its numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plot {
    /// How something changes.
    Line,
    /// A line with the room below it filled a little.
    Area,
    /// How much each one is, side by side.
    Bars,
}

/// One set of numbers in a [`chart`], a number for each name along it. One that isn't finite is a gap.
#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    /// What it is called in the legend and by screen readers.
    pub name: String,
    /// Its numbers, one for each place on the axis.
    pub values: Vec<f64>,
    /// Unless it has one, it gets the next of [`series_color`].
    pub color: Option<Color>,
}

impl Series {
    /// Numbers with a name.
    pub fn new(name: impl Into<String>, values: impl IntoIterator<Item = f64>) -> Self {
        Self { name: name.into(), values: values.into_iter().collect(), color: None }
    }
    /// Its colour, instead of one from the chart's own.
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
}

/// Eight colours that can be told apart next to each other, also by people who see fewer colours. A ninth is grey: put the
/// rest together, or make more charts.
pub fn series_color(t: &Theme, nth: usize) -> Color {
    const LIGHT: [u32; 8] = [0x257de0, 0xf47230, 0x00b894, 0xf2a600, 0xee7fac, 0x008a17, 0x6a4ce2, 0xec4647];
    const DARK: [u32; 8] = [0x338ced, 0xe76624, 0x00a888, 0xd28e05, 0xe24d8b, 0x0aac23, 0x9887ef, 0xeb6263];
    let hex = if t.dark { DARK } else { LIGHT }.get(nth).copied();
    hex.map_or(t.muted, |h| Color::from_rgba8((h >> 16) as u8, (h >> 8) as u8, h as u8, 255))
}

/// Below the plot, for the names.
const FOOT: f64 = 24.0;
const HEAD: f64 = 10.0;
/// More points than this share the places a pointer can rest on.
const PLACES: usize = 120;

/// Round numbers from below the least to above the most, about four of them.
fn ticks(least: f64, most: f64) -> Vec<f64> {
    let most = if most > least { most } else { least + 1.0 };
    let rough = (most - least) / 4.0;
    let ten = 10_f64.powf(rough.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0].map(|k| k * ten).into_iter().find(|s| *s >= rough * 0.999).unwrap_or(ten * 10.0);
    let (from, to) = ((least / step + 1e-9).floor() as i64, (most / step - 1e-9).ceil() as i64);
    (from..=to).map(|k| k as f64 * step).collect()
}

/// `1,284` in full, and `12.9K` or `4.2M` when it is large.
pub fn short_number(v: f64) -> String {
    let (by, end) = match v.abs() {
        a if a >= 1e9 => (1e9, "B"),
        a if a >= 1e6 => (1e6, "M"),
        a if a >= 1e4 => (1e3, "K"),
        _ => (1.0, ""),
    };
    let places = if by > 1.0 { 1 } else { 2 };
    let mut s = format!("{:.places$}", v / by);
    if s.contains('.') {
        s.truncate(s.trim_end_matches('0').trim_end_matches('.').len());
    }
    if by == 1.0 && v.abs() >= 1000.0 {
        let whole = s.find('.').unwrap_or(s.len());
        s.insert(whole - 3, ',');
    }
    if s == "-0" { "0".into() } else { s + end }
}

struct Chart {
    plot: Plot,
    names: Vec<String>,
    /// Each with its colour.
    series: Vec<(Color, Vec<f64>)>,
    ticks: Vec<f64>,
    side: f64,
}

/// A chart of one or more sets of numbers, over one scale. Give it a height, or let it grow. It says its `label` to screen
/// readers and agents, and then each point; resting on one shows what it is.
///
/// More than one set gets a legend. Two measures that differ in size belong in two charts.
#[track_caller]
pub fn chart<M: 'static>(env: &Env, label: impl Into<String>, plot: Plot, names: &[impl AsRef<str>], series: &[Series]) -> El<M> {
    let t = env.theme;
    let names: Vec<String> = names.iter().map(|n| n.as_ref().to_owned()).collect();
    let all = || series.iter().flat_map(|s| s.values.iter().take(names.len()).copied()).filter(|v| v.is_finite());
    let (least, most) = (all().fold(f64::INFINITY, f64::min), all().fold(f64::NEG_INFINITY, f64::max));
    let (least, most) = if least > most { (0.0, 1.0) } else { (least, most) };
    // What has an area starts at nothing, or it would lie. A line may start near its numbers.
    let near = plot == Plot::Line && least > 0.0 && (most - least) < most * 0.4;
    let ticks = ticks(if near { least } else { least.min(0.0) }, most.max(if near { most } else { 0.0 }));
    let widest = ticks.iter().map(|v| short_number(*v).chars().count()).max().unwrap_or(1);
    let side = (widest as f64 * 7.0 + 12.0) * f64::from(env.text_scale);
    let foot = FOOT * f64::from(env.text_scale);
    let colors: Vec<Color> = series.iter().enumerate().map(|(i, s)| s.color.unwrap_or_else(|| series_color(&t, i))).collect();
    let data = Rc::new(Chart {
        plot,
        names: names.clone(),
        series: colors.iter().copied().zip(series.iter().map(|s| s.values.clone())).collect(),
        ticks,
        side,
    });

    let each = names.len().div_ceil(PLACES).max(1);
    let places = (0..names.len()).step_by(each).map(|i| {
        let said = series.iter().map(|s| (s.name.as_str(), s.values.get(i).copied().filter(|v| v.is_finite())));
        let said: Vec<String> = said.map(|(n, v)| format!("{n} {}", v.map_or("–".into(), short_number))).collect();
        row()
            .key(format!("point-{i}"))
            .share(1.0)
            .role(Role::GraphicsSymbol)
            .label(format!("{}: {}", names[i], said.join(", ")))
            .tooltip(format!("{}\n{}", names[i], said.join("\n")))
            .hover_fill(quiet(&t))
    });
    let (start, end) = if env.right_to_left { (0.0, side) } else { (side, 0.0) };
    let places =
        row().absolute(Some(HEAD as f32), Some(end as f32), Some(foot as f32), Some(start as f32)).align(Align::Stretch).children(places);
    let drawn = stack().key("plot").grow().child(canvas(move |pen| data.draw(pen, foot)).w_full().h_full()).child(places);
    let legend = (series.len() > 1).then(|| {
        row().fixed().wrap().gap(14.0).children(series.iter().zip(&colors).map(|(s, c)| {
            row()
                .gap(6.0)
                .child(row().fixed().size(10.0, 10.0).radius(3.0).fill(*c))
                .child(text(s.name.clone()).font_size(12.5).color(t.muted))
        }))
    });
    col().role(Role::GraphicsDocument).label(label).align(Align::Stretch).gap(8.0).min_h(140.0).maybe(legend).child(drawn)
}

/// The parts of a whole, as a ring with what each is beside it: its name, its number and how much of the whole that is.
/// Screen readers and agents read the same. A number below nothing, or one that isn't finite, counts as nothing.
///
/// Few parts are easy to compare, many aren't: put the small ones together, or show them as [`Plot::Bars`].
#[track_caller]
pub fn pie<M: 'static>(env: &Env, label: impl Into<String>, parts: &[(impl AsRef<str>, f64)]) -> El<M> {
    let t = env.theme;
    let sizes: Vec<f64> = parts.iter().map(|p| if p.1.is_finite() { p.1.max(0.0) } else { 0.0 }).collect();
    let all: f64 = sizes.iter().sum();
    let part = move |v: f64| if all > 0.0 { v / all } else { 0.0 };
    let said = parts.iter().zip(&sizes).enumerate().map(|(i, ((name, _), v))| {
        let (name, number) = (name.as_ref(), short_number(*v));
        let share = format!("{:.1} %", part(*v) * 100.0);
        row()
            .key(format!("part-{i}"))
            .gap(8.0)
            .role(Role::GraphicsSymbol)
            .label(format!("{name}: {number}, {share}"))
            .child(row().fixed().size(10.0, 10.0).radius(3.0).fill(series_color(&t, i)))
            .child(text(name).grow())
            .child(text(number).fixed())
            .child(row().fixed().min_w(52.0).justify(Justify::End).child(text(share).color(t.muted)))
    });
    let said = col().grow().min_w(150.0).align(Align::Stretch).gap(6.0).children(said);
    let ring = canvas(move |pen| {
        let middle = Point::new(pen.size.width / 2.0, pen.size.height / 2.0);
        let outer = middle.x.min(middle.y);
        let inner = outer * 0.62;
        // Two pixels between two parts, unless there is only one.
        let gap = if sizes.iter().filter(|v| **v > 0.0).count() > 1 { 2.0 / outer.max(1.0) } else { 0.0 };
        if all <= 0.0 {
            pen.stroke(&Circle::new(middle, (outer + inner) / 2.0), outer - inner, pen.theme.border);
        }
        let mut from = -std::f64::consts::FRAC_PI_2;
        for (i, v) in sizes.iter().enumerate() {
            let wide = part(*v) * std::f64::consts::TAU;
            // However small it is, it can be seen.
            let seen = (wide - gap).max(if *v > 0.0 { 1.0 / outer.max(1.0) } else { 0.0 });
            if seen > 0.0 {
                pen.fill(&CircleSegment::new(middle, outer, inner, from + gap / 2.0, seen), series_color(&t, i));
            }
            from += wide;
        }
    });
    let ring = ring.key("ring").fixed().size(132.0, 132.0);
    row().role(Role::GraphicsDocument).label(label).wrap().gap(20.0).child(ring).child(said)
}

impl Chart {
    fn draw(&self, pen: &mut Pen<'_>, foot: f64) {
        let (wide, tall) = (pen.size.width - self.side, pen.size.height - HEAD - foot);
        let (Some(low), Some(high)) = (self.ticks.first().copied(), self.ticks.last().copied()) else { return };
        if wide <= 0.0 || tall <= 0.0 || self.names.is_empty() {
            return;
        }
        let rtl = pen.right_to_left;
        let slot = wide / self.names.len() as f64;
        let across = |x: f64| if rtl { wide - x } else { self.side + x };
        let x = |i: usize| across(slot * (i as f64 + 0.5));
        let y = |v: f64| HEAD + tall * (1.0 - (v - low) / (high - low));
        let (muted, line, ground) = (pen.theme.muted, pen.theme.border, pen.theme.background);
        for v in &self.ticks {
            let at = y(*v).round() + 0.5;
            pen.stroke(&Line::new((across(0.0), at), (across(wide), at)), 1.0, if *v == 0.0 { muted.with_alpha(0.6) } else { line });
            let (edge, align) = if rtl { (wide + 8.0, Align::Start) } else { (self.side - 8.0, Align::End) };
            pen.words(Point::new(edge, at), align, 12.0, muted, &short_number(*v));
        }
        // As many names as fit side by side.
        let widest = self.names.iter().map(|n| n.chars().count()).max().unwrap_or(1) as f64;
        let every = ((widest * 6.8 + 14.0) * f64::from(pen.text_scale) / slot).ceil().max(1.0) as usize;
        for i in (0..self.names.len()).step_by(every) {
            pen.words(Point::new(x(i), pen.size.height - foot / 2.0), Align::Center, 12.0, muted, &self.names[i]);
        }
        let zero = y(0.0_f64.clamp(low, high));
        for (k, (color, values)) in self.series.iter().enumerate() {
            let points = values.iter().take(self.names.len()).enumerate();
            if self.plot == Plot::Bars {
                let many = self.series.len() as f64;
                let each = ((slot * 0.76 - 2.0 * (many - 1.0)) / many).clamp(1.0, 24.0);
                let left = -(each * many + 2.0 * (many - 1.0)) / 2.0;
                let nth = if rtl { many - 1.0 - k as f64 } else { k as f64 };
                for (i, v) in points.filter(|(_, v)| v.is_finite()) {
                    let x0 = x(i) + left + (each + 2.0) * nth;
                    let (end, r) = (y(*v), (each / 2.0).min(4.0).min((y(*v) - zero).abs()));
                    // Round where it ends, and square where it stands.
                    let bar = if *v >= 0.0 {
                        RoundedRect::from_rect(Rect::new(x0, end, x0 + each, zero), (r, r, 0.0, 0.0))
                    } else {
                        RoundedRect::from_rect(Rect::new(x0, zero, x0 + each, end), (0.0, 0.0, r, r))
                    };
                    pen.fill(&bar, *color);
                }
                continue;
            }
            let runs: Vec<Vec<Point>> = {
                let mut runs = vec![Vec::new()];
                for (i, v) in points {
                    match (v.is_finite(), runs.last_mut()) {
                        (true, Some(run)) => run.push(Point::new(x(i), y(*v))),
                        _ => runs.push(Vec::new()),
                    }
                }
                runs.into_iter().filter(|r| !r.is_empty()).collect()
            };
            for run in runs {
                let mut path = BezPath::new();
                path.move_to(run[0]);
                run[1..].iter().for_each(|p| path.line_to(*p));
                if self.plot == Plot::Area {
                    let mut under = path.clone();
                    under.line_to((run[run.len() - 1].x, zero));
                    under.line_to((run[0].x, zero));
                    under.close_path();
                    pen.fill(&under, color.with_alpha(0.1));
                }
                pen.stroke(&path, 2.0, *color);
                // Where it stands now.
                let last = run[run.len() - 1];
                pen.fill(&Circle::new(last, 6.0), ground);
                pen.fill(&Circle::new(last, 4.0), *color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scale_has_round_numbers_around_what_it_shows() {
        assert_eq!(ticks(0.0, 97.0), [0.0, 25.0, 50.0, 75.0, 100.0]);
        assert_eq!(ticks(-3.0, 9.0), [-5.0, 0.0, 5.0, 10.0]);
        for (a, b) in [(0.0, 0.0), (1.2, 1.3), (0.0, 0.003), (-8e9, 3.0), (5.0, 5.0)] {
            let t = ticks(a, b);
            assert!((2..=8).contains(&t.len()) && t[0] <= a + 1e-9 && t[t.len() - 1] >= b - 1e-9, "{a} {b} {t:?}");
        }
    }

    #[test]
    fn numbers_are_short_when_they_are_large() {
        let said = [0.0, 0.25, 999.0, 1284.0, -1284.5, 12_900.0, 4_200_000.0, -2e9, 100.0].map(short_number);
        assert_eq!(said, ["0", "0.25", "999", "1,284", "-1,284.5", "12.9K", "4.2M", "-2B", "100"]);
    }
}

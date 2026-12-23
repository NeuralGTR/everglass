//! Charts, and a sheet to draw on.

use everglass::kurbo::BezPath;
use everglass::prelude::*;
use everglass::ui::{Plot, Series, chart, pie};
use everglass::{Point, Vec2};

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Draw(Phase, Vec2),
    Zoom(f64),
    Clean,
}

/// The lines that were drawn, in parts of the sheet from 0 to 1, and how many times larger it is shown.
pub struct Drawing(pub Vec<Vec<Vec2>>, f64);

impl Default for Drawing {
    fn default() -> Self {
        Self(Vec::new(), 1.0)
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

impl Drawing {
    pub fn update(&mut self, m: Msg) {
        match m {
            Msg::Draw(Phase::Start, at) => self.0.push(vec![at / self.1]),
            Msg::Draw(_, at) => self.0.last_mut().into_iter().for_each(|l| l.push(at / self.1)),
            Msg::Zoom(by) => self.1 = (self.1 * by).clamp(1.0, 8.0),
            Msg::Clean => *self = Self::default(),
        }
    }

    pub fn view(&self, env: &Env) -> El<Msg> {
        let t = &env.theme;
        let warm = [3.0, 4.0, 8.0, 12.0, 17.0, 20.0, 23.0, 22.0, 18.0, 13.0, 8.0, 4.0];
        let rain = [61.0, 48.0, 52.0, f64::NAN, 44.0, 38.0, 30.0, 33.0, 45.0, 58.0, 66.0, 64.0];
        let visits = [820.0, 932.0, 901.0, 1290.0, 1330.0, 1620.0];
        let bought = [120.0, 182.0, 191.0, 234.0, 290.0, 330.0];
        let titled = |title: &str, el: El<Msg>| col().align(Align::Stretch).gap(8.0).child(text(title).bold()).child(el.fixed().h(200.0));
        let charts = [
            titled(
                "Warmth and rain",
                chart(env, "Degrees and rain by month", Plot::Line, &MONTHS, &[Series::new("Degrees", warm), Series::new("Rain", rain)]),
            ),
            titled(
                "Visits",
                chart(
                    env,
                    "Visits and sales by month",
                    Plot::Bars,
                    &MONTHS[..6],
                    &[Series::new("Visits", visits), Series::new("Sales", bought)],
                ),
            ),
            titled(
                "Up and down",
                chart(env, "Change by month", Plot::Bars, &MONTHS[..6], &[Series::new("Change", [4.0, -2.0, 3.5, -1.0, 0.0, 5.0])]),
            ),
            titled(
                "Where visits come from",
                pie(env, "Visits by way", &[("Search", 5200.0), ("Links", 1800.0), ("Letters", 900.0), ("Other", 310.0)]),
            ),
            titled("Sales", chart(env, "Sales by month", Plot::Area, &MONTHS[..6], &[Series::new("Sales", bought)])),
        ];
        let (lines, ink, zoom) = (self.0.clone(), t.accent, self.1);
        let sheet = canvas(move |pen| {
            for line in &lines {
                let mut path = BezPath::new();
                for (i, p) in line.iter().map(|p| *p * zoom).enumerate() {
                    let across = if pen.right_to_left { 1.0 - p.x } else { p.x };
                    let at = Point::new(across * pen.size.width, p.y * pen.size.height);
                    if i == 0 { path.move_to(at) } else { path.line_to(at) }
                }
                pen.stroke(&path, 3.0, ink);
            }
        });
        let sheet = sheet
            .key("sheet")
            .label(format!("A sheet with {} lines, {:.1} times as large", self.0.len(), self.1))
            .fixed()
            .h(160.0)
            .radius(12.0)
            .fill(t.raised)
            .border(1.0, t.border)
            .pointer(Pointer::Cross)
            .on_zoom(|z| Msg::Zoom(z.by))
            .on_drag(|d| Msg::Draw(d.phase, d.part));
        let across = if env.class() == SizeClass::Compact { 1 } else { 2 };
        col()
            .key("page")
            .grow()
            .scroll()
            .align(Align::Stretch)
            .p(20.0)
            .gap(20.0)
            .child(grid(across).fixed().gap(24.0).children(charts))
            .child(row().fixed().child(text("Draw here").bold().grow()).child(ui::button(t, "Clean", Msg::Clean)))
            .child(sheet)
    }
}

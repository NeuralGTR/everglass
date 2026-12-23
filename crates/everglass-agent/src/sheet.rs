//! One picture of a screen in every situation, itself drawn by an Everglass app.

use everglass_core::{App, Cx, El, Env, Fonts, Image, PaintMode, Runtime, Size, col, image, row, text};
use everglass_paint::Picture;

/// How much smaller each screen is shown.
const PART: f64 = 0.5;
const GAP: f32 = 24.0;
const NAME: f64 = 30.0;

/// A screen in one situation, and how many problems the audit found there.
pub struct Shot {
    pub name: String,
    pub picture: Picture,
    pub problems: usize,
}

struct Sheet(Vec<Vec<(String, usize, Size, Image)>>);

impl App for Sheet {
    type Msg = ();
    fn update(&mut self, (): (), _: &mut Cx<()>) {}
    fn view(&self, env: &Env) -> El<()> {
        let t = &env.theme;
        let shot = |(name, problems, size, picture): &(String, usize, Size, Image)| {
            let said = match problems {
                0 => text("no problems").color(t.muted),
                1 => text("1 problem").color(t.danger),
                n => text(format!("{n} problems")).color(t.danger),
            };
            let words = row().gap(10.0).h(NAME as f32).child(text(name.clone()).bold()).child(said);
            let (w, h) = (size.width as f32, size.height as f32);
            col().fixed().w(w.max(180.0)).child(words).child(image(picture).size(w, h).border(1.0, t.border))
        };
        let device = |shots: &Vec<_>| row().gap(GAP).align(everglass_core::Align::Start).children(shots.iter().map(shot));
        col().p(GAP).gap(GAP).children(self.0.iter().map(device))
    }
}

/// One row for each device.
pub fn sheet(rows: Vec<Vec<Shot>>, scale: f64) -> Picture {
    let mut room = Size::new(0.0, f64::from(GAP));
    let gap = f64::from(GAP);
    let rows: Vec<Vec<_>> = rows
        .into_iter()
        .map(|shots| {
            let shots: Vec<_> = shots
                .into_iter()
                .filter_map(|s| {
                    let size = Size::new(f64::from(s.picture.width), f64::from(s.picture.height)) * (PART / scale);
                    let picture = Image::from_rgba(s.picture.width.into(), s.picture.height.into(), s.picture.rgba)?;
                    Some((s.name, s.problems, size, picture))
                })
                .collect();
            room.width = room.width.max(shots.iter().map(|s| s.2.width.max(180.0) + gap).sum::<f64>() + gap);
            room.height += shots.iter().map(|s| s.2.height).fold(0.0, f64::max) + NAME + gap;
            shots
        })
        .collect();
    let env = Env { size: room, ..Env::default() };
    everglass_paint::picture(&mut Runtime::new(Sheet(rows), env, Fonts::Bundled), PaintMode::Shared)
}

//! Opens real windows at places of its own, steers them, and says whether they are where they should be. With MERGED=1 in the
//! environment they draw in the place of their title bars.

use everglass::prelude::*;
use everglass::{Place, Point, Size};

#[derive(Default)]
struct Windows {
    told: Vec<(String, Place)>,
    merged: bool,
}

#[derive(Clone, Debug)]
enum Msg {
    At(String, Place),
    Hide,
    Show,
    Back,
    Late,
}

fn wanted() -> [Window; 2] {
    let first = Window { at: Some(Point::new(120.0, 90.0)), ..Window::new("", "Windows", 420.0, 300.0) };
    [first, Window { at: Some(Point::new(200.0, 160.0)), ..Window::new("near", "Near", 380.0, 340.0) }]
}

impl App for Windows {
    type Msg = Msg;
    fn start(&mut self, cx: &mut Cx<Msg>) {
        cx.after(20.0, Msg::Late);
    }
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        println!("{:.2} {m:?} in {:?}", cx.now(), cx.window());
        match m {
            Msg::At(key, place) => {
                let before = self.told.len();
                self.told.retain(|(k, _)| *k != key);
                self.told.push((key, place));
                if before == 2 && self.told.len() == 3 {
                    self.check();
                    cx.after(0.3, Msg::Hide);
                }
            }
            Msg::Hide => {
                cx.in_window("near", |cx| cx.hide());
                cx.after(0.5, Msg::Show);
            }
            Msg::Show => cx.in_window("near", |cx| cx.show()),
            Msg::Back => {
                assert_eq!(cx.window(), Some("near"));
                println!("Several windows work.");
                cx.quit();
            }
            Msg::Late => {
                println!("It doesn't work: nothing more came for 20 seconds");
                std::process::exit(1);
            }
        }
    }
    fn placed(&self, window: &str, place: Place) -> Option<Msg> {
        Some(Msg::At(window.into(), place))
    }
    fn came_back(&self) -> Option<Msg> {
        Some(Msg::Back)
    }
    fn merged_title_bar(&self) -> bool {
        self.merged
    }
    fn first_window(&self) -> Window {
        wanted()[0].clone()
    }
    fn windows(&self) -> Vec<Window> {
        // The screen of this one is gone.
        let far = Window { at: Some(Point::new(90_000.0, -70_000.0)), ..Window::new("far", "Far", 360.0, 320.0) };
        vec![wanted()[1].clone(), far]
    }
    fn view(&self, env: &Env) -> El<Msg> {
        // Either the system has its buttons at the start, or Everglass draws them at the end.
        assert_eq!(env.title_room != Size::ZERO || env.title_end != Size::ZERO, self.merged, "{env:?}");
        col().p(20.0).child(text(format!("{:?}", env.window)))
    }
}

impl Windows {
    fn check(&self) {
        let place = |key: &str| self.told.iter().find(|t| t.0 == key).unwrap().1;
        for w in wanted() {
            let p = place(&w.key);
            assert!((p.size.width - w.size.width).abs() <= 1.0 && (p.size.height - w.size.height).abs() <= 1.0, "{p:?}");
            if let (Some(at), Some(wanted)) = (p.at, w.at) {
                assert!((at - wanted).hypot() <= 2.0, "{at:?} instead of {wanted:?}");
            } else {
                println!("This system doesn't tell where a window is.");
            }
        }
        if let Some(at) = place("far").at {
            assert!(at.x < 50_000.0 && at.y > -50_000.0, "it is out of reach at {at:?}");
        }
        assert_eq!(place("far").size, Size::new(360.0, 320.0));
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    everglass::run("Windows", Windows { merged: std::env::var_os("MERGED").is_some(), ..Windows::default() })
}

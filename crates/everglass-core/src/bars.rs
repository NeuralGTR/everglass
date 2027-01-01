//! The bars that say how far a box is scrolled. They are seen while it scrolls and go a moment later, or stay where the
//! user's system says so ([`Env::scroll_bars`](crate::Env::scroll_bars)).

use crate::App;
use crate::runtime::Runtime;

/// How long a bar stays after the last move, and how long it takes to go, in seconds.
const STAYS: f64 = 1.0;
const GOES: f64 = 0.25;

/// When a box was last scrolled, down and across. None once the bar is gone.
#[derive(Default)]
pub(crate) struct Moved {
    down: Option<f64>,
    across: Option<f64>,
}

impl Moved {
    fn each(&self) -> impl Iterator<Item = f64> {
        self.down.into_iter().chain(self.across)
    }
}

impl<A: App> Runtime<A> {
    /// A box was scrolled just now.
    pub(crate) fn show_scroll_bar(&mut self, i: usize, across: bool) {
        let (id, now) = (self.nodes[i].id, self.now);
        if !self.nodes[i].el.look.bar {
            return;
        }
        if let Some(s) = self.states.get_mut(&id) {
            *(if across { &mut s.moved.across } else { &mut s.moved.down }) = Some(now);
        }
    }

    /// How much of the bar is seen, from 0 to 1.
    pub(crate) fn scroll_bar(&self, id: u64, across: bool) -> f32 {
        if self.env.scroll_bars {
            return 1.0;
        }
        let moved = self.states.get(&id).map(|s| &s.moved);
        let Some(at) = moved.and_then(|m| if across { m.across } else { m.down }) else { return 0.0 };
        let gone = self.now - at - STAYS;
        if self.env.reduced_motion { f32::from(gone < 0.0) } else { (1.0 - gone / GOES).clamp(0.0, 1.0) as f32 }
    }

    /// Lets the bars go whose time has come.
    pub(crate) fn hide_scroll_bars(&mut self) {
        let goes = if self.env.reduced_motion { 0.0 } else { GOES };
        for m in self.states.values_mut().map(|s| &mut s.moved) {
            for at in [&mut m.down, &mut m.across] {
                let Some(gone) = at.map(|at| self.now - at - STAYS).filter(|gone| *gone >= 0.0) else { continue };
                self.redraw |= !self.env.scroll_bars;
                if gone >= goes {
                    *at = None;
                }
            }
        }
    }

    /// Whether one is on its way out.
    pub(crate) fn scroll_bars_going(&self) -> bool {
        self.states.values().flat_map(|s| s.moved.each()).any(|at| self.now - at >= STAYS)
    }

    /// When the next one begins to go.
    pub(crate) fn scroll_bar_due(&self) -> Option<f64> {
        self.states.values().flat_map(|s| s.moved.each()).map(|at| at + STAYS).filter(|at| *at > self.now).min_by(f64::total_cmp)
    }
}

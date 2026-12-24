//! Asking the system once where the user is.

use crate::app::{App, Cx, Later};
use crate::runtime::Runtime;

/// The answer to [`Cx::locate`].
#[derive(Clone, Debug, PartialEq)]
pub enum Located {
    /// About there, in degrees: a kilometre off is fine.
    Found {
        /// North is positive, from -90 to 90.
        latitude: f64,
        /// East is positive, from -180 to 180.
        longitude: f64,
    },
    /// The user said no, or doesn't let apps know where they are.
    Refused,
    /// It couldn't be found out, and why.
    Failed(String),
}

pub(crate) type Then<M> = Box<dyn FnOnce(Located) -> M>;

/// Who waits for an answer.
pub(crate) struct Locating<M> {
    next: u64,
    waiting: Vec<(u64, String, Then<M>)>,
    todo: Vec<u64>,
}

impl<M> Default for Locating<M> {
    fn default() -> Self {
        Self { next: 0, waiting: Vec::new(), todo: Vec::new() }
    }
}

impl<M> Locating<M> {
    pub fn ask(&mut self, key: String, then: Then<M>) {
        self.stop(&key);
        self.todo.push(self.next);
        self.waiting.push((self.next, key, then));
        self.next += 1;
    }

    pub fn stop(&mut self, key: &str) {
        self.keep(|k| k != key);
    }

    pub fn stop_all(&mut self, begin: &str) {
        self.keep(|k| !k.starts_with(begin));
    }

    fn keep(&mut self, stays: impl Fn(&str) -> bool) {
        self.waiting.retain(|w| stays(&w.1));
        self.todo.retain(|id| self.waiting.iter().any(|w| w.0 == *id));
    }
}

impl<M: Send + 'static> Cx<M> {
    /// Asks the system once where the user is, and tells `then`. The system asks the user the first time, and not before this
    /// is called, so call it when they pressed something that says what it is for. It gives up about ten seconds after they
    /// said yes. [`stop`](Self::stop) with the same key drops it: `then` isn't told.
    ///
    /// It needs the `location` feature. On macOS only a packaged app can ask, and it has to say why: `location` in its
    /// `Cargo.toml`. Without a window nothing is asked, and a test or an agent gives the answer.
    pub fn locate(&mut self, key: impl Into<String>, then: impl FnOnce(Located) -> M + 'static) {
        self.later.push(Later::Locate(key.into(), Box::new(then)));
    }
}

impl<A: App> Runtime<A> {
    pub(crate) fn locate_orders(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.shared.borrow_mut().locating.todo)
    }

    /// The message for the app, unless it stopped asking in the meantime.
    pub(crate) fn located_at(&mut self, id: u64, place: Located) {
        let then = {
            let waiting = &mut self.shared.borrow_mut().locating.waiting;
            waiting.iter().position(|w| w.0 == id).map(|at| waiting.remove(at).2)
        };
        if let Some(then) = then {
            self.send_from(None, then(place));
        }
    }

    pub(crate) fn who_locates(&self) -> Vec<(u64, String)> {
        self.shared.borrow().locating.waiting.iter().map(|w| (w.0, w.1.clone())).collect()
    }
}

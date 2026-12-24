//! Instead of asking where the user is, when the app is built without it.

use everglass_core::{Drive, Located};

pub struct Locator;

impl Locator {
    pub fn new(_: impl Fn() + Send + Sync + 'static) -> Self {
        Self
    }

    /// Tells the app that no one can be asked.
    pub fn follow(&mut self, app: &mut dyn Drive) {
        for id in app.take_locates() {
            app.located(id, Located::Failed("This app was built without the feature `location`".into()));
        }
    }
}

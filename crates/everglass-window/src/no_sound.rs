//! Instead of the loudspeaker and the microphone, when the app is built without them.

use everglass_core::{Drive, SoundDo, SoundTold};

pub struct Sounds;

impl Sounds {
    pub fn new(_: impl Fn() + Send + Sync + 'static) -> Self {
        Self
    }

    /// Tells the app that there is no sound.
    pub fn follow(&mut self, app: &mut dyn Drive) {
        for what in app.take_sounds() {
            if let SoundDo::Play(id, ..) | SoundDo::PlayLive(id, ..) | SoundDo::Listen(id, ..) = what {
                app.sound_told(id, SoundTold::Failed("This app was built without the feature `sound`".into()));
            }
        }
    }
}

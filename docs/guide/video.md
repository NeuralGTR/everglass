# Video

`video` shows a video in the layout, drawn by Everglass itself: it can be rounded, covered, and lie behind a menu like any picture. Reading MP4 files needs the feature `video`, and hearing them the feature `sound`:

```toml
everglass = { version = "0.2", features = ["video", "sound"] }
```

`everglass::open_video` opens a file and `everglass::read_video` one that is in memory. Both wait for the first picture, so call them in `cx.spawn`.

```rust
use everglass::prelude::*;

#[derive(Default)]
struct Clip {
    video: Option<Video>,
    plays: bool,
    wrong: String,
}

#[derive(Clone)]
enum Msg {
    Opened(Result<Video, String>),
    Plays(bool),
    Video(VideoEvent),
}

impl App for Clip {
    type Msg = Msg;
    fn start(&mut self, cx: &mut Cx<Msg>) {
        cx.spawn(|| Msg::Opened(everglass::open_video("a-film-that-is-not-there.mp4")));
    }
    fn update(&mut self, m: Msg, _: &mut Cx<Msg>) {
        match m {
            Msg::Opened(Ok(v)) => self.video = Some(v),
            Msg::Opened(Err(why)) | Msg::Video(VideoEvent::Failed(why)) => self.wrong = format!("It can't be played: {why}"),
            Msg::Plays(yes) => self.plays = yes,
            Msg::Video(VideoEvent::Over) => self.plays = false,
            // Where it is, for a slider.
            Msg::Video(VideoEvent::At(_)) => {}
        }
    }
    fn view(&self, env: &Env) -> El<Msg> {
        let clip = self.video.as_ref().map(|v| {
            video(v).key("clip").label("How to fold the paper").paused(!self.plays).on_video(Msg::Video).radius(12.0)
        });
        let name = if self.plays { "Stop" } else { "Play" };
        col().maybe(clip).child(ui::button(&env.theme, name, Msg::Plays(!self.plays))).child(text(self.wrong.clone()))
    }
}

let mut s = everglass::test(Clip::default());
assert!(s.look().contains("It can't be played"));
```

A video plays for as long as it is on the screen and isn't `paused`. The buttons are the app's to draw. [`examples/player`](../../examples/player/src/lib.rs) has them all: `cargo run -p player -- film.mp4`, on Linux with `--features sound`.

| | |
|---|---|
| `paused(true)` | stops where it is. Going on from the end starts it over |
| `cx.seek(key, seconds)` | goes there, also while it is stopped |
| `volume(0.5)` | half as loud |
| `repeats()` | starts over at its end |
| `on_video` | `At` a few times a second, `Over`, and `Failed` with why |

Clones of a `Video` are one video at one moment. To show it twice at different moments, open it twice.

Give it a label. Don't let a video with sound start by itself, and start none by itself where `env.reduced_motion` is on.

## Agents and tests

`look`, screen readers and tests get its label and where it is, such as `plays, 0:03 of 0:10`. Without a window it runs on the app's clock, and each picture is waited for, so a test sees the same every time. `s.played()` has its sound. `secret()` covers it in pictures for agents.

## What can be played

MP4 files with H.264 pictures, in 8 or 10 bits, and AAC sound. Anything else gets a message that says what it is. The pictures are decoded on the processor, on a thread of their own, and so is their color. An Apple M4 that was busy with other work took 3 seconds for 10 seconds of 1920 by 1080 with 30 pictures a second, on 2026-12-24. Where a computer is too slow, pictures are left out and the sound goes on. Try yours: `cargo run --release -p everglass-video --example speed -- film.mp4`. Pictures from a phone that was held upright are turned.

Not there: H.265, AV1, VP9 and WebM, sound of other kinds, decoding by the graphics card, subtitles, and addresses on the web. Of sound with more than two channels only the first two are heard.

For another format, or pictures that an app makes itself, implement `VideoSource` and give it to `Video::new`.

H.264 and AAC are covered by patents in some countries. Everglass gives you no license for them: whoever ships an app with this feature has to see to that. Without the feature nothing of it is built.

## Why these packages

[re_mp4](https://github.com/rerun-io/re_mp4) reads the file, [rust_h264](https://crates.io/crates/rust_h264) the pictures and [rusty_aac](https://crates.io/crates/rusty_aac) the sound. All are written in Rust, build on every system without a C compiler, and are under MIT or Apache-2.0.

# Sound

An app can listen to the microphone and play sounds: to take dictation, to read an answer aloud, or to talk with someone. This needs the feature `sound`:

```toml
everglass = { version = "0.2", features = ["sound"] }
```

## Playing

`cx.play` plays a `Sound`. Sounds with the same key follow each other without a gap, so speech that comes in pieces is played as it comes. Different keys play at the same time. The last argument makes a message for when the piece is over, or for why it can't be played.

`cx.pause` holds a key or lets it go on, and `cx.stop` cuts it off. What is cut off is not told.

```rust
use everglass::prelude::*;

#[derive(Default)]
struct Reader {
    reads: bool,
}

#[derive(Clone)]
enum Msg {
    Read,
    Stop,
    Over(Result<(), String>),
}

impl App for Reader {
    type Msg = Msg;
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Read => {
                self.reads = true;
                // Half a second of nothing, in place of real speech.
                cx.play("answer", Sound::new(16000, 1, vec![0.0; 8000]), Msg::Over);
            }
            Msg::Stop => {
                self.reads = false;
                cx.stop("answer");
            }
            Msg::Over(_) => self.reads = false,
        }
    }
    fn view(&self, env: &Env) -> El<Msg> {
        if self.reads { ui::button(&env.theme, "Stop", Msg::Stop) } else { ui::button(&env.theme, "Read aloud", Msg::Read) }
    }
}

let mut s = everglass::test(Reader::default());
s.click("button \"Read aloud\"").unwrap();
assert!(s.look().contains("the app plays a sound: answer"));
s.wait(0.6);
assert!(s.find("button \"Read aloud\"").is_ok());
assert_eq!(s.played()[0].1.seconds(), 0.5);
```

A `Sound` is made from samples with `new` or `from_i16`, or from a WAV file that isn't compressed with `wav`. For MP3 and the like, bring a decoder.

## Listening

`cx.listen` turns the microphone on until `cx.stop` with the same key. The system asks the user the first time, and not before you call it. What comes is a `Heard`:

| | |
|---|---|
| `Started` | it is on; before that the system may be asking the user |
| `Sound` | the next piece, about a twentieth of a second in one channel |
| `Refused` | it isn't allowed, and nothing more comes |
| `Failed` | it doesn't work, and why |

`Sound::join` puts pieces together, `mono(16000)` gives them the rate that speech is often wanted in, and `to_wav` makes a file of them. `loudness` is for a meter that moves while someone speaks. Always show that the app listens.

## Talking with someone

`cx.converse` is `cx.listen` for an app that speaks while it listens. What the app plays is taken out of what it hears, and so is steady noise. Without headphones it would hear itself otherwise, and take its own words for the user's.

It learns the room from what is played, so the first second or two of speech can still come through quietly. It only knows what the app itself plays: music from another app stays in. For music, or anything that has to be kept as it sounds, use `cx.listen`.

It works at every rate that has whole hundredths of a second, which are the usual ones. With any other microphone the app gets `Failed`.

[`examples/voice`](../../examples/voice/src/lib.rs) records and plays back: `cargo run -p voice`, on Linux with `--features sound`.

## Tests and agents

Without a window no real microphone or loudspeaker is used. A piece is over when the app's clock went on for as long as it is.

- `s.hear("voice", &sound)`, or the step `hear voice = hello.wav`, lets the app hear something.
- `s.microphone(false)` is a user who says no.
- `s.played()` has all that was played.
- `look` says which keys play and which listen.

## Systems

| | |
|---|---|
| macOS | works. Playing was tried on a real loudspeaker. The microphone is only compiled and tested without a window |
| Windows | only compiled, but for being told that there is no loudspeaker |
| Linux | works: CI plays, listens and takes out the echo through PulseAudio, with devices that no one hears. It uses ALSA, which PipeWire and PulseAudio stand in for. Building needs `libasound2-dev` |
| iOS, Android | playing is only compiled. Listening gives `Failed` |

On macOS a packaged app has to say why it listens, or macOS would end it. Everglass gives `Failed` before that happens. Write the reason in the app's `Cargo.toml`, and `everglass bundle` puts it where the system looks:

```toml
[package.metadata.everglass]
microphone = "To write down what you say."
```

An app that is started from a terminal asks in the name of the terminal.

Sound goes to what the system uses as its loudspeaker, and comes from what it uses as its microphone. An app can't choose others yet.

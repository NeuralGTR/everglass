# The picture of another program

`live_view` shows a picture that comes from somewhere else, as often as it changes, and hands back what the mouse and the keyboard do on it. The picture may come from another program, such as a browser engine or an emulator that runs on its own, or from another thread of yours. It is an ordinary element: it can be cut off, and menus and dialogs can lie over it.

`Live::new` gives two ends. The `Live` is for the app's state. The `Feed` goes to whatever has the pictures, on any thread.

```rust
use everglass::prelude::*;
use everglass::{Frame, Order};

struct Show {
    live: Live,
    ended: Option<String>,
}

#[derive(Clone)]
enum Msg {
    Ended(String),
    Leave,
}

impl Show {
    fn new() -> Self {
        let (live, feed) = Live::new();
        std::thread::spawn(move || {
            // Two rows of two pixels: blue, green, red, and a byte that isn't used.
            let bytes = [200, 120, 0, 0].repeat(4);
            match Frame::pixels(2, 2, 8, Order::Bgra, &bytes) {
                Ok(frame) => feed.show(frame),
                Err(why) => feed.end(why),
            }
        });
        Self { live, ended: None }
    }
}

impl App for Show {
    type Msg = Msg;
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Ended(why) => self.ended = Some(why),
            Msg::Leave => cx.focus("again"),
        }
    }
    fn view(&self, _: &Env) -> El<Msg> {
        live_view(&self.live)
            .key("page")
            .label("The other program")
            .grow()
            .on_key(|k, m| (*k == Key::Tab && m.ctrl).then_some(Msg::Leave))
            .on_live(|e| match e {
                LiveEvent::Ended(why) => Some(Msg::Ended(why)),
                // Pass everything else on to the other program, right here.
                _ => None,
            })
    }
}

let mut s = everglass::test(Show::new());
s.click("#page").unwrap();
```

## Pictures

- `feed.show` takes a picture, and only the newest counts. A window that is slower than the pictures leaves some out. It returns false when it is time to stop: the app let go of the picture, or it has ended.
- `Frame::pixels` checks the size, the bytes from one row to the next and the length before it copies anything, and gives an error when they don't fit. A side has at most 8192 pixels. Nothing shines through the picture: the fourth byte of a pixel isn't used.
- A picture is drawn pixel for pixel from the upper left corner. `LiveEvent::Size` says how many pixels fill the element. While that changes, an old picture is cut or leaves room; it is never stretched.
- Between two programs, `Frame::write` puts a picture into a pipe or a socket and `feed.read` takes it out, on a thread of its own. At the first thing that isn't a picture it stops and says why.
- A new picture doesn't make the app's view again.

## The mouse and the keyboard

`on_live` gets a `LiveEvent` for each thing. Pass it on right there and return `None`; a message is for what the app itself wants to know. Don't wait there for the other program: it may hang. Hand the event to a thread, as [`examples/screen`](../../examples/screen/src/lib.rs) does.

- Places are in points from the upper left corner of the element. A button that went down on it keeps the pointer until it is let go, also outside.
- A key comes when it goes down, when it repeats and when it is let go. `place` says which one it is on the keyboard, as browsers do: `KeyA`, and whether it is on the block of numbers.
- What an input method is still composing comes as `Composing`, with what is selected in it, counted in bytes. It is empty when the text is done or called off.
- A key that writes is followed by its `Text`. After `Focus(false)` every key counts as let go.
- The app's own keys and menus come first, but a letter by itself always goes to the picture. So do Tab and Escape, so give people another key to leave with. The example takes Control and Tab.
- `feed.caret` says where text is written. Without it there is no input method. `feed.point` says what the mouse pointer looks like.

## When the other program hangs or dies

The app never waits for it. The last picture stays, and `LiveEvent::Ended` comes once: when `feed.end` was called, when the last `Feed` is gone, or when `feed.read` stopped. For one that hangs there is no sign but that `live.pictures()` stays the same, which is also so when nothing changes. To start again, make a new `Live` and show that.

## Without a screen

An agent sees the picture as people do, and `click-at #page 120 40` presses a place in it. `wait 0.5` waits in real time while such a picture is there. With `secret` the picture and its words are covered.

Screen readers and agents can't look into a picture. Give it a label, and let the other program say what it shows with `feed.say`. That is one text: buttons and fields in the picture can't be told one by one yet.

## What it costs

Each picture is copied from the other program and then to the graphics card. [How fast it is](../speed.md#the-picture-of-another-program) has numbers. Memory that both programs and the graphics card share isn't there yet.

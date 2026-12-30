# Everglass

A Rust UI framework for apps that people and AI agents can both use.

You write an app once. It opens in a window drawn by the graphics card, and the same program can be read, used, looked at and checked by an AI agent or a test on a machine with no screen.

![A chat app made with Everglass](docs/images/chat.png)

**Status: early.** The API will change. See [what works today](#what-works-today) before you build on it.

## An app

```rust,no_run
use everglass::prelude::*;

#[derive(Default)]
struct Counter(i32);

impl App for Counter {
    type Msg = i32;
    fn update(&mut self, by: i32, _: &mut Cx<i32>) {
        self.0 += by;
    }
    fn view(&self, env: &Env) -> El<i32> {
        let button = |label, by| text(label).p(12.0).radius(8.0).fill(env.theme.surface).on_press(by);
        row().center().gap(12.0).child(button("Less", -1)).child(text(self.0.to_string())).child(button("More", 1))
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    everglass::run("Counter", Counter::default())
}
```

## Start

```bash
cargo install everglass-cli
```

```bash
everglass new my-app
```

Then, in its folder, `everglass dev` runs it, and builds and restarts it when a file changes. The new one opens on the screen the old one was on, because the steps taken in it are done again. `everglass check` audits it and `everglass bundle` makes the program to ship: a signed app in a disk image on macOS, a `.deb` and an archive on Linux, a plain program on Windows.

The [guide](docs/guide/README.md) goes on from there: layout, text, input, state, theming, accessibility, testing, agents, menus and the tray, web pages in a window, sound, video, several windows, and packaging.

To use it in a project you already have, run `cargo add everglass`. While the API is changing, a new version may need changes in your code.

## Why Everglass

- **One audit for every screen your users have.** `--audit-everywhere` checks a screen on phone, tablet and computer sizes, each also dark, with large text, with longer (translated) words and right to left. It finds cut-off text, low contrast, small targets, missing names, overlaps and things out of the window, and gives the line of code for each.
- **Every situation in one picture.** `--overview` saves a screen on all of those sizes and settings side by side, with the number of problems found in each.
- **Agents need nothing added.** Start any app with `--agent` and it serves the Model Context Protocol, with no window and no graphics card: read the screen, press, type, take a picture, ask what changed.
- **An agent can't press what a person couldn't.** Steps go through the same hit test as a mouse, so a covered button is reported as covered, and by what.
- **What was tried becomes a test.** The steps an agent took can be written out as a Rust test. `--record` writes down what a person does in the real window, and `--replay` does it again without one.
- **From a pixel to the code.** Every element knows the file and line that made it. In a debug build, Command+Shift+I (Control+Shift+I) shows it for what is under the pointer.
- **A clip of any change.** `--clip` saves what the steps do as a moving picture, without a window. It is the same each time.
- **Secrets stay secret.** A field marked `.secret()` is left out of the text, the recordings and the pictures an agent gets.
- **The same everywhere.** Without a window an app has its own clock and built-in fonts, so the same steps make the same picture each time.
- **Motion that can be interrupted.** Springs keep their speed when their target changes and don't depend on the frame rate. What leaves can animate too.
- **Phones are not an afterthought.** Controls grow to 44 pixels under a finger, a long press opens what a right click does, and the audit holds you to it.

## How fast it is

The time one frame takes from a change to what is to be drawn, on an Apple M4 on 2026-12-23. Less is better.

| | Everglass | Rune |
| --- | --- | --- |
| 48 cards, one changes | **0.11 ms** | 0.12 ms |
| 50,000 rows, scrolled and changed | **0.09 ms** | 0.22 ms |
| 1,000 rows all built, one changes | 0.90 ms | **0.41 ms** |
| the same, told what didn't change | **0.32 ms** | 0.34 ms |
| a letter typed into 48 paragraphs | **0.05 ms** | 0.10 ms |
| 48 paragraphs in another width | **0.15 ms** | 0.17 ms |

| A window with the 48 cards | Everglass | Rune | GPUI |
| --- | --- | --- | --- |
| until it is there | 149 ms | **96 ms** | 126 ms |
| memory | 49 to 50 MB | 49 MB | **39 to 40 MB** |
| size of the program | 16.9 MB | 40.8 MB | **8.4 MB** |

| A box that springs, 120 frames a second | Everglass | Rune | GPUI |
| --- | --- | --- | --- |
| frames missed, of about 1,120 | 3 | 4 | 3 |
| graphics card, a frame | 2.5 ms | 1.3 ms | **0.5 ms** |
| processor, ten seconds | 3.5 s | **1.3 s** | 1.7 s |

[docs/speed.md](docs/speed.md) says how this was measured, why GPUI is not in the first table, and how to do it again.

Other frameworks are older and do things this one can't yet. [docs/compare.md](docs/compare.md) says which, and when to pick them.

![The controls that come with it](docs/images/gallery.png)

## Without a screen

```bash
cargo run -p notes -- --look
```

```bash
cargo run -p notes -- --do 'fill #draft = Buy milk' --do 'key enter' --picture notes.png
```

```bash
cargo run -p chat -- --set 'size 375x812, touch, dark' --audit
```

To give an app to an AI agent, add it as an MCP server whose command is your program with `--agent`. In a test:

```rust,ignore
let mut s = everglass::test(Notes::default());
s.fill("#draft", "Buy milk")?;
s.key("enter")?;
s.click("check-box \"Buy milk\"")?;
assert!(s.audit_everywhere().is_empty());
```

See [docs/agents.md](docs/agents.md) for the steps, the tools and how elements are named.

## What works today

| | |
| --- | --- |
| Layout, grids, text, gradients, shadows, clipping, opacity, blur behind elements | works |
| Pictures (PNG, JPEG, WebP, GIF) and drawn icons | works |
| SVG files, sharp in every size, and pictures that move (GIF, WebP, PNG) | tested without a window. No words in an SVG |
| Text written in Markdown | works; no HTML and no pictures in it |
| One running copy, which gets the files and links that another was started with | tried between two programs on macOS; tested on all three. Links that macOS opens, tried with a real app, while it runs and to start it. Files that macOS opens with the app don't reach it yet |
| What changed between two texts, line by line, `ui::Diff` | tested without a window; not yet tried by hand. In one column, or side by side, `side_by_side`, where long lines wrap |
| Fields for a time and for a color, chosen on a plane or with sliders; parts of a page that open and close | tested without a window; not yet tried by hand |
| Keys that work while another app is in front | the system on macOS takes them, not yet pressed by hand; on Linux they need X11 |
| Tabs that scroll, close and are carried, edges of panels that are dragged, buttons seen when the pointer is near | tested without a window; not yet tried by hand |
| Boxes behind words in a text or a field, and lines cut at their start or in the middle | tested without a window |
| Lines of Thai, Lao, Khmer and Burmese broken between words | tested for Thai |
| Several languages: Fluent files with plurals, dates and numbers as each writes them, right to left, the system's language | tested without a window; choosing the system's language not yet tried by hand. Number fields always take a point |
| Text fields: selection, undo, clipboard, input methods, several lines, secrets | works |
| Misspelled words marked in a field, with others offered in its menu and an item to teach the word to the dictionary, `spelled` | tested without a window, and with the dictionaries of macOS and Windows and `aspell` on Linux; not yet tried by hand. That a word is learned is tested in the app, and not yet tried with a real dictionary, since it would keep the word. Linux needs `aspell` or `hunspell` installed. Nothing is marked on phones or in `code` yet |
| An editor for code: colours, line numbers, indenting, undo, moving lines, long lines and many thousand of them | tested without a window; not yet tried by hand. Lines aren't wrapped |
| Text you can select across elements, links, and a menu to cut, copy and paste, and to open or copy a link | works with a mouse. By touch, and the menu: tested without a window, not yet tried by hand |
| Showing selected words in the system's dictionary, and reading a text aloud from a menu | macOS only. Tested without a window; the dictionary's window and the voice only compiled |
| Everything larger or smaller, `App::zoom` | tested without a window; in real windows, with web pages and input methods, not yet tried |
| Two presses close after each other, `on_double_press` | tested without a window; not yet tried by hand. Not by touch or with the keyboard |
| An app's own colours and fonts, code chips in text | works |
| Texts and icons in another colour under the pointer, `hover_color`, and figures that are all as wide, `even_figures` | tested without a window; not yet tried by hand |
| The line under a link in a colour of its own, and in another under the pointer, `hover_underline_color` | tested without a window; not yet tried by hand |
| Buttons, switches, sliders, tabs, menus, selects, tooltips, dialogs, toasts, splitters | works |
| Fields for numbers, dates with a calendar, and choices found while typing | tested without a window; not yet tried by hand |
| Drawing of an app's own, and charts: lines, areas and bars over one scale, and the parts of a whole as a ring, `ui::pie`, each point named for screen readers and agents | tested without a window. No zooming into a chart |
| Work on other threads that sends many messages and can be stopped, and messages that come every so often | works |
| Scrolling, lists of any length with rows of any height, keyboard focus, springs | works |
| Lists that go to a row, tell which ones are seen, and keep rows out of sight that the app names, such as one with a web page; tables with a head that stays, sorting, other widths and any number of rows; trees. All with the arrow keys | tested without a window; not yet tried by hand. One row or several can be chosen |
| What a terminal needs: lines of letters in columns, wide ones and other fonts too, any number of them, selected and copied; taking what is typed and pasted; knowing how many letters fit | tested without a window; not yet tried by hand |
| Files and pictures pasted; files dropped, and shown where they would go while held | tested without a window; not yet tried by hand. On Wayland a program dragged files from another app into a real window |
| Things carried from place to place in a window, with the pointer, the arrow keys, a screen reader or by an agent | tested without a window; not yet tried by hand, or with a finger. Nothing is dragged out to other apps |
| Zooming with two fingers, a trackpad or the wheel; copying pictures | tested without a window; not yet tried by hand |
| A window's title, smallest size, full screen and staying in front, and a question before it closes | the question is tested without a window; the rest is only compiled. Quitting from the Dock doesn't ask |
| Going on without a window, and coming back to the front | tested without a window. macOS: tried in a real one, also as a click in the Dock. macOS, Windows and X11: in CI a real window is shown and hidden many times, and the app has to know each time that it is hidden. On Wayland, which can't hide a window or bring it to the front, it is minimized, or the app ends, which was tried in a real window |
| The app's own items and words in its menu, and items for undo, copy, minimize, full screen and the like | tested without a window. macOS: the system's menus checked in a real app. A drawn bar that waits for Alt on Windows and Linux: not yet tried by hand |
| Letters on the Dock icon, and a tray icon that is only a shape | macOS; the letters checked in a real app, the shape only compiled, and the size of the icon in the menu bar tested without one. Elsewhere there are no letters, and the icon is shown as it is |
| Several windows, menu bar, tray, file dialogs, notifications with a sound or without one | macOS: windows, menu bar, popup menus and notifications tried by hand, the rest, and the sound, only compiled and tested without a window |
| Screen readers, with headings, news and the letters of fields | connected through AccessKit; what they are told is tested, not yet tried with each reader |
| Several windows with a part of the app each, `cx.part`; steering one by its key, `cx.in_window`; opening one where it was, `App::placed` | tested without a window. macOS, Windows and X11: also tried in real windows by a program, on one screen, and on X11 without a window manager. Wayland doesn't tell where a window is. Outside macOS only the first window draws the menu bar |
| A sidebar that shows the desktop, `desktop_fill` | macOS: what is drawn is tested without a window, with the processor and a graphics card; how it looks over a real desktop was not yet seen. Elsewhere, and where the user wants less transparency, it has its usual fill |
| Drawing in the place of the title bar | macOS, with the system's buttons, in the middle of a row as tall as the app says: measured in real windows in CI on macOS 26 after a change of size, also while a hand drags, of the title, of light and dark, of the focus, in full screen and back, and out of the Dock, a press on them and the menu of the green one too, and once on a second screen with a scale of 2. Windows and Linux: Everglass draws them, tested without a window, and in CI in real ones, on Windows also with the mouse on the button for maximizing. The layouts of Windows 11 should show there, but were not yet seen. On Wayland the window has a shadow: seen in sway without a graphics card, at scales of 1, 1.25 and 2, also larger, in full screen and back. With X11 it has none |
| macOS | runs |
| Windows, Linux | compiled and tested in CI; windows not yet tried by hand. Linux with X11 or, without it, with Wayland: there a program tried closing the last window, dropped files, and scales of 1 and 1.25, on a screen no one sees |
| iOS, Android | compile checks only; never run on a phone, no packaging, no file pickers or notifications |
| Web pages in a window, `web`, with the feature `web`: every step of a page is allowed by the app or refused | macOS: loading, going back, refusing, downloads, profiles and messages tried with real pages, and seen cut off, hidden behind a menu and back; clicks and keys not yet tried by hand. Windows and Linux with X11: a page is opened in a real window in CI, on Linux also seen cut off and hidden, not yet used by hand. On Windows a page becomes smaller where it scrolls out of its box, and isn't cut off. Scripts with an answer, pictures of a page, presses, keys, typing and finding, also in a page no one sees, frames that are refused, why a page can't be reached, pages through a proxy, cookies put into a profile, clearing one, downloads that wait for the app's answer, are saved, stopped and refused, a permission answered later, which on macOS is only compiled, and browser extensions, which Linux doesn't have: tried in real windows on each system, the proxy on macOS 14 and later, extensions from macOS 15.4 on. What `Gone` tells after a crash is not tried yet. On Wayland through XWayland, when the app asks for it. Not on phones. Building it on Linux needs WebKitGTK. See [the guide](docs/guide/web.md) |
| Where the user is, asked once, `cx.locate`, with the feature `location` | tested without a window, on Windows in CI with a real place, and on Linux with a desktop that a program stands in for. The question that macOS and Windows show the user, and a no on Windows: not yet seen. Phones: not there |
| Sound, `cx.play` and `cx.listen`, with the feature `sound`: pieces that follow without a gap, `cx.play_live` for what another thread makes while it plays, pausing, and the microphone, asked for only when the app starts it; for talking, `cx.converse` takes what the app plays out of what it hears | tested without a window. macOS: playing tried on a real loudspeaker, the microphone only compiled. Linux: playing, also live, the microphone and taking the echo out tried by CI through PulseAudio, with devices that no one hears. Echo in a real room: not yet tried. Windows: only compiled. Phones: playing only compiled, no microphone. Building it on Linux needs ALSA. See [the guide](docs/guide/sound.md) |
| The picture of another program, `live_view`, and the mouse, keyboard and input method going back to it | tested without a window, also between two real programs, one of which hangs and dies. Not yet tried by hand in a window, nor with a real input method. On Wayland: seen in a real window at a scale of 1.25, and pressed there by a program. Screen readers get its name and one text, not its parts. See [the guide](docs/guide/live.md) |
| That picture from memory that both programs and the graphics card share, `shared`, with the feature `shared` | macOS: tested between two real programs and on a real graphics card, without a window. Windows: tested in CI between two real programs, with Direct3D on the processor, not yet on a real graphics card. Linux: CI only tries that what isn't such memory is refused; a real picture is only compiled, on X11 and on Wayland. Phones: not there, plain pixels work. No wide or HDR colours |
| Video, `video`, with the feature `video`: MP4 with H.264 and AAC, playing, stopping, going elsewhere, volume, and its sound in step | tested without a window with a real file. Not yet watched and heard by a person. Decoded on the processor. No H.265, AV1 or WebM. See [the guide](docs/guide/video.md) |
| Custom shaders, running in a browser, changing code without a restart | not there |
| Contrast of text over a picture | not measured by the audit |

## Crates

| Crate | What it is |
| --- | --- |
| `everglass` | what an app depends on |
| `everglass-core` | the app, layout, text, input, motion and audit; knows no window |
| `everglass-paint` | drawing, on the processor or the graphics card |
| `everglass-window` | windows, touch, clipboard and screen readers |
| `everglass-macos`, `everglass-windows`, `everglass-linux` | the few calls to macOS, to the web view, Direct3D and the frame of a window on Windows, and to Vulkan and Wayland on Linux, that safe Rust can't make; the only `unsafe` here |
| `everglass-agent` | use without a screen, and the MCP server |
| `everglass-cli` | the `everglass` command: new, dev, check, bundle |

It stands on [Taffy](https://github.com/DioxusLabs/taffy), [Parley](https://github.com/linebender/parley), [Vello](https://github.com/linebender/vello), [winit](https://github.com/rust-windowing/winit), [wgpu](https://github.com/gfx-rs/wgpu), [wry](https://github.com/tauri-apps/wry) for web pages, and [AccessKit](https://github.com/AccessKit/accesskit).

## Contributing

Bugs, fixes and reports from real machines are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md). Report security problems [privately](SECURITY.md).

## License

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), as you like. The built-in fonts come from `epaint_default_fonts` and keep their own licenses.

# Working on Everglass

For AI agents and people changing this repository.

## Rules

- One description of a screen drives everything: the window, screen readers, agents and the audit. Never add something that only one of them can see.
- `everglass-core` knows no window, no graphics card and no system clock. Time comes in through `tick`.
- What a window draws and what a picture shows come from the same code in `everglass-paint`. Keep the test that compares them.
- Anything secret is covered in `PaintMode::Shared` and left out of every text. A new output for agents needs a test for that.
- An agent's press goes through the same hit test as a mouse. Never add a way around it.
- Build it here, or use a general library; check that a new dependency's license fits MIT or Apache-2.0.
- Every feature is for every platform. When one can't have it yet, say so in the README's table.
- Say of another framework only what its own pages say, with the date, and never that it lacks something unless they say so.
- Always keep the README and everything in `docs/` up to date, in the same change as the code. The README claims only what was checked.
- No `unsafe`: the workspace forbids it. There are three exceptions, for calls that safe Rust can't make: `everglass-macos`; `everglass-windows` for what web pages need of WebView2; and what the next two rules allow, which is all of `everglass-linux`. Keep them tiny, and say above each use why it is sound. Any other use needs the maintainer's yes first.
- Allowed since 2026-12-25 by the maintainer, for the picture of another program from shared graphics memory and nothing else: IOSurface, Metal and the mach port in `everglass-macos`; the shared D3D handle in `everglass-windows`; the dmabuf through Vulkan in `everglass-linux`. Check every size, format and handle before it is used. Plain pixels stay for where sharing isn't possible.
- Allowed since 2026-12-27 by the maintainer, and exactly these four calls: `from_foreign_display` in `everglass-linux`, for files dropped on Wayland and for a window's shadow there; `SetWindowSubclass`, `DefSubclassProc` and `RemoveWindowSubclass` in `everglass-windows`, for the layouts on the button for maximizing. Keep them small and tested. Any other use needs the maintainer's yes.
- The repository is meant for the public: no names, paths, addresses, keys or private matters in files or commits, and no lines that advertise an AI product.
- Write plainly, in short sentences, without em dashes.

## Checking a change

```bash
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

Then look at it, without a window:

```bash
cargo run -p notes -- --look --picture /tmp/notes.png --audit-everywhere
```

A behaviour change comes with a test that uses the app the way a person would (`everglass::test`), as in `examples/*/tests`.

## Every week

All packages, frameworks and Rust itself stay on their latest stable version. When the last check below is more than seven days ago, do it before other work, and write down the new date.

```bash
rustup update stable && cargo update && cargo update --dry-run --verbose
```

The last command lists what has a newer version that `Cargo.toml` doesn't allow yet: raise it there, and fix what broke. Look at the versions in `.github/workflows` too. Then do everything under "Checking a change". Never take a beta. Write below what has to wait, and why.

Last check: 2026-12-31. Rust 1.101.0. Waiting: wgpu 31, until a vello_gpu uses it; windows 0.101, until webview2-com, wry and wgpu do, whose types we share; generic-array, target-lexicon and the wesl crates, which other packages hold back.

## Layout

```
crates/everglass         what apps depend on; run(), test(), the command line
crates/everglass-core    app, elements, layout, text, editing, input, motion, screen-reader tree, audit
crates/everglass-paint   one drawing code for the processor and the graphics card
crates/everglass-window  winit, wgpu, title bar, touch, clipboard, screen readers, sound
crates/everglass-macos   `unsafe` for macOS: links, a box for a web view, asking for the microphone, shared pictures
crates/everglass-windows `unsafe` for Windows: steering a web page, signing in to a proxy, shared pictures, the layouts of Windows 11
crates/everglass-linux   `unsafe` for Linux: shared pictures, files dropped on Wayland and a window's shadow there
crates/everglass-video   MP4 videos: H.264 pictures and AAC sound
crates/everglass-agent   Session, steps, MCP
crates/everglass-cli     the `everglass` command: new, dev, check, bundle
examples/gallery, notes, chat, browser, voice, player, screen   apps that are also the behaviour tests
docs/guide               the guide; its Rust examples run as tests
docs/agents.md           steps, options and tools
docs/speed.md            how fast it is, beside others, and how that was measured
examples/bench           the scenes behind it
docs/compare.md          other frameworks, from their own pages, dated
```

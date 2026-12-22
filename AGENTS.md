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
- The README claims only what was checked. Update it in the same change as the code.
- No `unsafe`: the workspace forbids it.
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

## Layout

```
crates/everglass         what apps depend on; run(), test(), the command line
crates/everglass-core    app, elements, layout, text, editing, input, motion, screen-reader tree, audit
crates/everglass-paint   one drawing code for the processor and the graphics card
crates/everglass-window  winit, wgpu, title bar, touch, clipboard, screen readers
crates/everglass-agent   Session, steps, MCP
crates/everglass-cli     the `everglass` command: new, dev, check, bundle
examples/gallery, notes, chat   apps that are also the behaviour tests
docs/agents.md           steps, options and tools
docs/compare.md          other frameworks, from their own pages, dated
```

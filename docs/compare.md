# Everglass and other Rust UI frameworks

What each project says about itself on its own pages, read on 2026-12-22, and when to pick it over Everglass. Everglass is new and has not shipped an app; most of these have. Where this page is wrong or out of date, please open an issue.

| | What it says it is | Has, and Everglass doesn't | License |
| --- | --- | --- | --- |
| [GPUI](https://github.com/zed-industries/gpui) | Zed's framework: macOS, Windows, Linux, FreeBSD and the web; iOS experimental | proven in large apps, the web, custom shaders | Apache-2.0 |
| [Rune](https://github.com/anomalyco/rune) | GPU-drawn, for macOS, Windows, Linux, iOS, Android and the web | the web, phones that run, changing code while the app runs, video and sound, packages for every system, spell checking on more of them, more services of the system such as stored passwords, diagrams, and [many more controls](https://github.com/anomalyco/rune/blob/dev/crates/rune-kit/README.md) | MIT |
| [Slint](https://github.com/slint-ui/slint) | its own design language with Rust, C++, JavaScript and Python; desktop, phones, web, embedded | other languages, embedded devices, the web, a live viewer | GPL-3.0, royalty-free or paid |
| [egui](https://github.com/emilk/egui) | immediate mode, simple and portable, in apps and game engines | the web, game engines, a large ecosystem | MIT or Apache-2.0 |
| [Iced](https://github.com/iced-rs/iced) | simple and type-safe, in the style of Elm; Windows, macOS, Linux, web | the web, years of use | MIT |
| [Dioxus](https://github.com/DioxusLabs/dioxus) | web, desktop and phones from one codebase with HTML and CSS | HTML and CSS, server functions, changing code while the app runs, phone packaging | MIT or Apache-2.0 |

## Agents and tests

Everglass is not the only one an agent can use:

- **Slint** has an MCP server built in behind a Cargo feature, with a headless backend.
- **egui** has `egui_inspection` and the `egui_mcp` server for a running app, and `egui_kittest` for tests with pictures.
- **Rune** runs without a screen, takes scripts, pictures and videos, has an MCP adapter for its inspector, and an accessibility audit with contrast.

What Everglass puts together, with nothing to add to an app:

- one command that audits a screen across devices, dark, large text, longer words and right to left, and names the line of code;
- steps that go through the mouse's own hit test and say what is in the way;
- steps, whether an agent's or recorded in the real window, that play again without one; an agent's can be written out as a Rust test;
- a restart after a code change that goes back to the screen you were on.

## Beside Rune

Rune is the nearest to Everglass and does much more: see the table above and [its own overview](https://github.com/anomalyco/rune/blob/dev/crates/rune/README.md), read at commit `4762d04`. Its window [opens sooner](speed.md), it is faster when a thousand rows are all built again, and what moves [costs it less](speed.md#things-that-move) of the processor and the graphics card. What speaks for Everglass:

- It is on crates.io. Rune [asks to pin a commit](https://github.com/anomalyco/rune/blob/dev/README.md#add-it) and calls itself pre-release.
- It takes pull requests. Rune [doesn't](https://github.com/anomalyco/rune/blob/dev/README.md#contributing).
- Its own `unsafe` is in three small crates, for the few calls to macOS, to the web view and Direct3D of Windows, and to Vulkan on Linux that safe Rust can't make. Everything else forbids it. Rune [allows it where a crate asks for it](https://github.com/anomalyco/rune/blob/dev/Cargo.toml).
- In five of six scenes that were [measured](speed.md) a frame took it less time, half as much for a long list and for a letter typed into a long field. Three of the five were close.
- The program that was measured is less than half as large.

## When to pick something else

- You need the web today: Dioxus, egui, Slint, GPUI or Rune.
- You need something proven in a large product: GPUI.
- You make embedded devices, or don't write Rust: Slint.
- You put tools into a game: egui.
- You need phones today: Dioxus or Slint. Everglass has only been compiled for them.

Pick Everglass when agents or automated tests do much of the work on your interface, when it has to hold up on every size, language and text setting, and when you can live with an API that still changes.

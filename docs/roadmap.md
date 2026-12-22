# Roadmap

What Everglass lacks that people who build real apps ask of a UI framework, most useful first. Made on 2026-12-22 from what other frameworks say they have on their own pages: [GPUI component](https://github.com/longbridge/gpui-component), [Slint](https://docs.slint.dev/latest/docs/slint/reference/std-widgets/overview/), [Iced](https://docs.rs/iced/latest/iced/widget/index.html), [egui](https://github.com/emilk/egui), [SwiftUI](https://developer.apple.com/documentation/swiftui), [Flutter](https://docs.flutter.dev/ui/widgets), [Jetpack Compose](https://developer.android.com/develop/ui/compose/components) and [Tauri's plugins](https://v2.tauri.app/plugin/).

An item is done when it has a test that can fail, an example in the gallery where it fits, and a line in the README that says where it was checked.

## To do

1. **Fields for more than text.** A number with steps, choices that are searched while typing, a date.
2. **Drawing of an app's own.** Lines, shapes and words placed by hand, with a name and values for screen readers: charts.
3. **Work that goes on.** Streams of messages, work that can be stopped, and something that happens every so often.
4. **More layout.** Corners and edges one by one, and text on one baseline.
5. **The window.** Its smallest size, full screen, staying in front, and a question before it closes.
6. **SVG files and pictures that move.**
7. **Markdown.**
8. **Selecting text by touch, and gestures of two fingers.**
9. **Copying pictures.**
10. **What only screen readers notice.** News read out by itself, levels of headings, the caret in a field.
11. **Languages.** Words from files, plurals, dates and numbers.
12. **Phones.** Packages, file pickers, notifications, room for the keyboard and the notch.
13. **Installers and updates.** Signed packages, a new version fetched by the app.
14. **System services.** One running copy, links that open the app, keys that work everywhere, starting with the computer.
15. **The web.**
16. **Changing code without a restart.**
17. **Video and custom shaders.**

## Done since this list was made

- **A grid of letters**, `lines`: columns that hold whatever the font, colours, a cursor, and scrollback that can all be selected while only what is in sight is laid out.
- **Editing code**, `code`: colours made for the lines in sight, numbers, filled lines, marks under words, indenting, undo, and `cx.select` and `on_select` for a search.
- **Dragging things inside an app**, `carries` and `takes`: by pointer, finger, keyboard, screen reader and the step `carry`, with lists that scroll at their edge.
- **Lists that can be steered**, `cx.reveal_row`, `follow_row` and `on_rows`, and the step `row`.
- **Tables**, `ui::Table`, and **trees**, `ui::tree`. Choosing several rows at once is not there yet.
- **More layout**: `share`, `w_part`, `grid_of`, `margin`, and room on one side that follows the direction of reading.

# Roadmap

What Everglass lacks that people who build real apps ask of a UI framework, most useful first. Made on 2026-12-22 from what other frameworks say they have on their own pages: [GPUI component](https://github.com/longbridge/gpui-component), [Slint](https://docs.slint.dev/latest/docs/slint/reference/std-widgets/overview/), [Iced](https://docs.rs/iced/latest/iced/widget/index.html), [egui](https://github.com/emilk/egui), [SwiftUI](https://developer.apple.com/documentation/swiftui), [Flutter](https://docs.flutter.dev/ui/widgets), [Jetpack Compose](https://developer.android.com/develop/ui/compose/components) and [Tauri's plugins](https://v2.tauri.app/plugin/).

An item is done when it has a test that can fail, an example in the gallery where it fits, and a line in the README that says where it was checked.

## To do

1. **Editing code.** A field with coloured text, line numbers, a marked line, Tab and Shift+Tab that indent, and marks under words, for files of many thousand lines.
2. **Dragging things inside an app.** A card to another column, a row to another place, seen by agents and done with the keyboard too.
3. **Lists that can be steered.** Go to a row, hear which rows are in sight, load more near the end.
4. **Tables.** Columns that sort and change width, a head that stays, a hundred thousand rows, the arrow keys.
5. **Trees.** Folders that open and close, with the keys and roles that screen readers know.
6. **Fields for more than text.** A number with steps, choices that are searched while typing, a date.
7. **Drawing of an app's own.** Lines, shapes and words placed by hand, with a name and values for screen readers: charts.
8. **Work that goes on.** Streams of messages, work that can be stopped, and something that happens every so often.
9. **More layout.** Shares of the width, columns of different widths, a margin, corners and edges one by one.
10. **The window.** Its smallest size, full screen, staying in front, and a question before it closes.
11. **SVG files and pictures that move.**
12. **Markdown.**
13. **Selecting text by touch, and gestures of two fingers.**
14. **Copying pictures.**
15. **What only screen readers notice.** News read out by itself, levels of headings, the caret in a field.
16. **Languages.** Words from files, plurals, dates and numbers.
17. **Phones.** Packages, file pickers, notifications, room for the keyboard and the notch.
18. **Installers and updates.** Signed packages, a new version fetched by the app.
19. **System services.** One running copy, links that open the app, keys that work everywhere, starting with the computer.
20. **The web.**
21. **Changing code without a restart.**
22. **Video and custom shaders.**

## Done since this list was made

- **A grid of letters**, `lines`: columns that hold whatever the font, colours, a cursor, and scrollback that can all be selected while only what is in sight is laid out.

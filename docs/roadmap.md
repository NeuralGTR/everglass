# Roadmap

What Everglass lacks that people who build real apps ask of a UI framework, most useful first. Made on 2026-12-22 from what other frameworks say they have on their own pages: [GPUI component](https://github.com/longbridge/gpui-component), [Slint](https://docs.slint.dev/latest/docs/slint/reference/std-widgets/overview/), [Iced](https://docs.rs/iced/latest/iced/widget/index.html), [egui](https://github.com/emilk/egui), [SwiftUI](https://developer.apple.com/documentation/swiftui), [Flutter](https://docs.flutter.dev/ui/widgets), [Jetpack Compose](https://developer.android.com/develop/ui/compose/components) and [Tauri's plugins](https://v2.tauri.app/plugin/).

An item is done when it has a test that can fail, an example in the gallery where it fits, and a line in the README that says where it was checked.

## First: what a large app on it needs

Asked for on 2026-12-24 by people who move a big desktop app to Everglass. It comes before the list below it.

- [x] The colour of a field's border with the keyboard and of its placeholder, scrolling sideways without a bar, popups that are never taller than the window.
- [x] Where the user is, asked once: `cx.locate`.
- [x] The middle mouse button, `on_middle_press`, and parts that stay in sight while columns go by, `stays_at_start`.
- [x] **Web pages that can be steered**: a script with its answer, apart from the page's own; a picture of the page; presses and typing that the page takes for real; all of it also for a page nobody sees.
- [x] **Web pages as in a browser**, but for muting on macOS, which has no call for it: stopping, zoom, finding words, muting, the app's own files as a page, a script before the page's own.
- [x] **Web pages through a proxy** with a name and a password, and a test for each way around it.
- [x] **Why a page isn't there**: whether the page or a frame in it wants to go somewhere, why an address couldn't be reached, and that a page's process ended.
- [x] **What a web page keeps**: putting cookies into a profile, and clearing it.
- [x] **Downloads and permissions of a web page that the app answers later**, with how far a download is.
- [x] **Web pages that remember** in a folder that the app chooses, but for macOS, which lets no app choose; and being told when a profile can't be kept.
- [x] **Browser extensions** in a kept profile, on Windows and on macOS 15.4 and later. Linux has none.
- [ ] **The buttons and popups of extensions**.
- [ ] **The boxes of a web page**, `alert`, `confirm` and `prompt`, shown by the app.
- [x] **`hover_color`** and **`group_hover_color`**, the colour of texts and icons while the pointer is over them, beside `hover_fill`; figures of one width, `even_figures`.
- [x] **`underline_color`** and **`hover_underline_color`**, for the line under a link in a text.
- [x] **Drawing in the place of the title bar** on Windows and Linux.
- [x] The system's buttons of macOS in the middle of a row as tall as the app says, `title_bar_height`.
- [x] The layouts of Windows 11 on its button for maximizing.
- [x] A shadow for such windows on Wayland.
- [ ] The same with X11.
- [x] **A sidebar that shows the desktop** on macOS, in the system's own material, `desktop_fill`.
- [ ] The same on Windows, with Mica.
- [x] Scrolling something to the middle, gliding if wanted, `cx.reveal_as`; text that takes the whole width once it wraps, `wrap_wide`; cells that light up with their row, `group_hover_fill`.
- [x] **The picture of another program**, with the mouse, the keyboard and input methods going back to it, `live_view`.
- [x] That picture from memory that both programs and the graphics card share, with the feature `shared`.
- [ ] The same tried on a real graphics card on Windows, where CI has none, and with a real picture on Linux, where that is only compiled.
- [ ] The buttons and fields of that picture for screen readers and agents.
- [ ] Frames inside a page on Windows, and pages of more than 2 MB there.
- [x] Pressing a notification tells the app which one it was: `cx.notify_then`.
- [x] Zoom of the whole window, `App::zoom`; pasting without style, deleting and reading aloud in menus; a menu for links, looking words up and teaching them to the dictionary; notifications without a sound, `cx.notify_as`; two presses, `on_double_press`.
- [ ] Reading aloud and looking words up on Windows and Linux.
- [x] Files dropped on Wayland.
- [x] The program can end when its last window closes on Wayland, `cx.hide_or_quit`, and quitting from the Dock asks first.
- [x] Web pages on Wayland, through a way for an app to choose X11 at its start, `App::prefers_x11`, with what that costs.
- [ ] Less time of the graphics card and of the processor for each frame, [as measured](speed.md).

## To do

Put in this order on 2026-12-22 after a look at Rune, GPUI and the others: first what an app on a computer needs to be shipped and used every day.

1. **Files that macOS opens with an app**, by a double click or on its icon in the Dock. Links are there.
2. **Shipping.** An installer for Windows, an `.rpm` for Linux, a new version fetched by the app.
3. **Spell checking** on phones, and in the editor. In fields on macOS, Windows and Linux it is there.
4. **Text.** Wrapped lines in the editor.
5. **Zoom in charts.**
6. **A preview in a window** that follows the code. In a picture it is there: `--overview`.
7. **Changing code without a restart.** Today a restart goes back to the same screen.
8. **Phones.** Packages, file pickers, notifications, room for the keyboard and the notch.
9. **Apps that run in a browser.**
10. **Custom shaders**, and more of video: other formats, and decoding by the graphics card.
11. **More of sound:** choosing a device, the microphone on phones.

## Done since this list was made

- **A grid of letters**, `lines`: columns that hold whatever the font, colours, a cursor, and scrollback that can all be selected while only what is in sight is laid out.
- **Editing code**, `code`: colours made for the lines in sight, numbers, filled lines, marks under words, indenting, undo, and `cx.select` and `on_select` for a search.
- **Dragging things inside an app**, `carries` and `takes`: by pointer, finger, keyboard, screen reader and the step `carry`, with lists that scroll at their edge.
- **Lists that can be steered**, `cx.reveal_row`, `follow_row`, `on_rows` and `keep_rows`, and the step `row`.
- **Tables**, `ui::Table`, and **trees**, `ui::tree`. One row or several can be chosen, `ui::Chosen`.
- **More layout**: `share`, `w_part`, `grid_of`, `margin`, and room on one side that follows the direction of reading.
- **Fields for more than text**: `ui::number`, `ui::combo` that suggests while you type, `ui::DateField` with a calendar, `ui::time` and `ui::color`. Behind them, for any field: `on_commit` and `suggests`.
- **Several windows**: `cx.part`, `cx.in_window`, `cx.window`, `App::key_in`, `App::menus_in` and `App::placed`.
- **The picture of another program**, `live_view`, from plain pixels, with a `screen` example.
- **Video**, `video`, for MP4 files, with a `player` example.
- **Sound**, `cx.play`, `cx.play_live` for what is made while it plays, `cx.pause`, `cx.listen`, and `cx.converse`, which takes the echo out, with a `voice` example, and the step `hear`.
- **A drawing in a line of text**, `Span::drawn`, for a formula in a sentence.
- **Drawing of an app's own**, `canvas`, and **charts** on it, `ui::chart`: lines, areas and bars, where each point is said and shown when rested on.
- **Work that goes on**: `cx.work` sends many messages and can be stopped, `cx.every` comes back until it is stopped, `cx.after_quiet` waits for a pause. The step `until` waits for what they bring.
- **Finer layout**: `corners`, `edge`, and `baseline` for words of different sizes in a row.
- **The window**, `App::first_window`: title, size, smallest size, full screen, in front. `App::closing` asks before it closes.
- **A menu for any text**: cut, copy, paste and select all on a right click or a long press. A resting finger selects word by word.
- **Two fingers**, `on_zoom`, also from a trackpad and from the wheel with Command or Control. The step `zoom`.
- **Copying pictures**, `cx.copy_image`.
- **For screen readers**: `live`, `heading`, and every letter and the caret of a field. The code editor gives its text, not yet its letters.
- **SVG files**, `Image::svg`, drawn anew for each size, and **pictures that move**, `film`, which stand still for who asked for less motion.
- **Markdown**, `ui::markdown`: text like any other, with links, lists, tasks, tables and code.
- **Languages**, `Translations` with the feature `languages`: Fluent files with plurals, a check for what a language lacks, and `local` for numbers, dates and times.
- **Rows and tabs**: `ui::Tabs`, which close and are carried, `ui::panel_edge`, `on_approach` for buttons seen when the pointer is near, `popup_at_end`.
- **Text**: `Chip` for boxes with their own shape, `parts` for marked words in a field, `cut` at the start or in the middle with all of it as a tip, and line breaks for Thai, Lao, Khmer and Burmese.
- **Long fields**, where a letter shapes its paragraph again and not the whole text, and **`keep`**, which leaves alone what didn't change.
- **Speed**: the layout and the shaped text of what didn't change are kept, fonts and the graphics card are made ready beside the window, and [all of it is measured](speed.md).
- **The system**: `App::one_copy` and `opened`, `App::global_keys`, with the steps `open` and `global`.
- **Going on without a window**: `cx.hide` and `cx.show`, and `App::leaving` for quitting beside `closing`.
- **Menus like the system's own**: `App::app_menu` for the one with the app's name, `Does` for what every app can do, a drawn bar that waits for Alt, `App::badge`, and a tray icon that is only a shape.
- **Links on macOS**, through a small crate of its own for `unsafe`.
- **Web pages in a window**, `web`, on macOS, Windows and Linux with X11, with a `browser` example.
- **Shipping**: `everglass bundle` signs on macOS, makes a disk image and sends it to Apple when told to, and makes an archive on Linux whose desktop entry takes links.
- **What changed between two texts**, `ui::Diff`, in one column or side by side.
- **The parts of a whole**, `ui::pie`, and a plane to choose a color on, in `ui::color`.
- **One picture of a screen in every situation**, `--overview`, also for agents.
- **Misspelled words** marked in fields, with others offered, by the system's own dictionary.
- **A `.deb`** from `everglass bundle`, installed and started in CI.
- **Parts that open and close**, `ui::section`.
- **Clips of what steps do**, `--clip` and `Session::film`.
- **A guide** in `docs/guide`, whose examples run as tests, and documentation for every public item.

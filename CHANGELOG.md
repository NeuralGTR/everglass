# Changes

## Not yet published

- **The bars of what scrolls** are seen while it scrolls and go a second later; before, they always stayed. Where the user asked macOS, Windows or GNOME to keep them in sight, they stay. `Env` has a new field for it, `scroll_bars`, and the step `set bars` tries it.
- **Sound that is made while it plays**, `cx.play_live` with a `LiveSound`, fed by its `SoundFeed` from any thread. At most half a second waits. `SoundDo` has a new variant for it. See [the guide](docs/guide/sound.md#sound-that-is-made-while-it-plays).
- **The line under a link** can have a colour of its own, `Span::underline_color`, and another while the pointer is over the link, `Span::hover_underline_color`. `Span` has two new fields for them.
- **Texts and icons that change their colour under the pointer**, `hover_color` and `group_hover_color`. The audit checks their contrast then, too.
- **Figures that are all as wide**, `even_figures`, for columns of numbers.
- **Drawing in the place of the title bar** on Windows and Linux too, with `App::merged_title_bar`, which did nothing there before. Everglass draws the window's buttons; `Env::title_end` says what they cover, `Env::maximized` how the window is, and `App::window_buttons` has their names. Windows 11 is asked for its layouts on the button for maximizing, and on Wayland the window has a shadow. See [the guide](docs/guide/windows.md#in-the-place-of-the-title-bar).
- **A tray icon on macOS** is 18 points high in the menu bar, as those of other apps are. Most pictures came out at 22.
- **How tall the row with the system's buttons is** on macOS, `App::title_bar_height`, for an app that draws in the place of its title bar. The buttons are then in the middle of it, and `Env::title_room` is as tall.
- **A sidebar that shows the desktop** on macOS, with the system's own material: `App::shows_desktop`, `El::desktop_fill` and `Env::desktop`. See [the guide](docs/guide/desktop.md#a-sidebar-that-shows-the-desktop).
- **Files dropped on Wayland** come to the app as on the other systems, with `on_drop` and `on_files_over`. Nothing has to be turned on.
- **Everything larger**, `App::zoom`, as a browser does with its page, web pages in the app too. `Env::zoom` says how much. See [the guide](docs/guide/desktop.md#everything-larger).
- **Notifications make the system's sound** on macOS and Windows; before, they were silent there. `cx.notify_as` with `Notice::quiet` shows one without. `Notice` has a new field, `quiet`.
- **More for menus**: `Does::PastePlain`, `Does::Delete`, and on macOS `Does::Speak` and `Does::StopSpeaking`. Outside macOS Control+Shift+V in a field pastes only text now, no files or pictures.
- **More in the menu of a text**: opening and copying a link, teaching a misspelled word to the dictionary, and on macOS looking up the selected words. `TextMenu` has a word for each.
- **Two presses close after each other**, `on_double_press`, and the step `double-click`.
- **The picture of another program**, `live_view`, with the mouse, the keyboard and input methods going back to it. It comes as plain pixels from any thread, through a pipe, or, with the feature `shared`, from memory that both programs and the graphics card share. `Input::Preedit` now also says what is selected. The step `click-at` presses a place in it. See [the guide](docs/guide/live.md).
- **Web pages in a window**, `web`, with the feature `web`, on macOS, Windows and Linux with X11. A page may only do what the app allows. The app can run a script in it, take its picture, press and type, find words, and go on with a page no one sees. See [the guide](docs/guide/web.md).
- **Why a page can't be reached**, `WebEvent::Unreachable`, and `WebEvent::Gone` when its process ends. **Whose page is seen**, `WebEvent::Arrived`, also when it never ends loading. Frames in a page are asked about apart, with `WebAsk::Frame`: an app that allowed them with `WebAsk::Go` has to allow that too.
- **Windows that a page opens** know the page that opened them, as signing in with another website needs it: `WebAsk::Window` allows one, `WebEvent::Window` gives its number, `Web::opened` shows it, and `WebEvent::Closed` says that it closed itself. A page can ask only right after a press; before, a script could at any time. An app that took the address from `WebEvent::Window` now finds it in `WebEvent::Refused`. See [the guide](docs/guide/web.md#windows-that-a-page-opens).
- **Downloads and permissions of a page that wait for your answer**: `Web::later` says which, `WebEvent::Asks` and `WebEvent::Download` ask, and `WebDo::Answer`, `WebDo::Save` and `WebDo::Drop` answer. `WebEvent::Downloading` says how far a download is, and `WebEvent::Downloaded` now has its number, `id`. Where the user is, notifications and the clipboard have names of their own in `WebAsk`; before, they were `Other`. A download now ends with its view. One that can't be saved where the app says ends with `worked: false`, and no longer with `Failed`, which had no number. See [the guide](docs/guide/web.md#asking-the-user-first).
- **The folder of a profile that is kept** is the app's to choose, with `Web::profile_in`, but on macOS, where the system chooses. `WebEvent::Kept` says where a profile is, or why it can't be kept; before, a view then forgot everything without a word.
- **A web page that was closed on macOS** stops at once. Before, it could go on asking for things for a while.
- **A delay that begins when a web page did something**, such as `cx.after`, takes as long as it says. In a window where nothing had happened for a while, it was too short.
- **Long lists whose rows have buttons that wait for the pointer** are read out, pressed and tried in tests in a time that grows with their length, not with its square.
- **A press that an agent makes in a web page on Linux** counts as a person's for all that needs one, such as asking to send notifications.
- **A browser extension with a background** no longer runs in a profile that goes through a proxy on macOS. Its background could reach this computer and its network past the proxy.
- **Scrolling stays smooth beside a language model** or another program that gives the graphics card long work. Where only a part of a window changed, such as a column that is scrolled, frames waited behind that work, up to a tenth of a second and more. See [how fast it is](docs/speed.md#beside-a-program-that-keeps-the-graphics-card-busy).
- **What moves costs the graphics card less.** The part that changed is drawn on its own and put in its place, instead of drawing on all of the window. Things that change far apart are drawn apart, not with all that is between them.
- **A computer without a graphics card** gets its windows drawn by the processor. On Windows a whole frame took over a second there, and closing a window waited for the last ones.
- **A web page's `alert`, `confirm` and `prompt`** show nothing, and a page can't keep itself from being left. On Windows they stopped the whole app until someone answered, also where no one saw the page.
- **Notifications on Linux** show `<`, `>` and `&` as they are written, on every desktop.
- **Links to a mail address**, `mailto:`, open the user's mail program. Before, only web addresses were opened, and that is still all else that is. `opens_outside` says whether an address is.
- **Another proxy for a profile** on macOS and Linux: a page that was just closed could send a last request through the new proxy. The new view now waits until it is gone.
- **Another proxy for a profile** on Windows no longer fails when the browser with the old one is still ending, as after an app that was ended starts anew. The view waits for it, up to ten seconds.
- **Web pages through a proxy** with a name and a password, `Web::through`, on macOS 14 and later, Windows and Linux. Ways around it are closed, and tried in CI. When the proxy doesn't take the password, the app is told so in the same words on each system. On macOS a press on a link connected to this computer before the app was asked; now it doesn't. See [the guide](docs/guide/web.md#through-a-proxy).
- **Cookies for a web page**: `WebDo::Cookies` puts them into the profile of a view, and `WebDo::Clear` clears that. Their values are left out of `Debug`. See [the guide](docs/guide/web.md#cookies).
- **Browser extensions** for web pages, `Web::extensions`, on Windows and on macOS 15.4 and later. Linux says that it has none. See [the guide](docs/guide/web.md#extensions).
- **Web pages on Wayland** through XWayland, when the app asks for X11 with `App::prefers_x11`.
- **Sound**, with the feature `sound`: `cx.play`, `cx.pause`, `cx.listen`, and `cx.converse`, which takes what the app plays out of what it hears; and `microphone` for `everglass bundle`. See [the guide](docs/guide/sound.md).
- **Where the user is**, asked once, with the feature `location`: `cx.locate`, the step `locate`, and `location` for `everglass bundle`. See [the guide](docs/guide/desktop.md#where-the-user-is).
- **Video**, `video` and `cx.seek`, and MP4 files with the feature `video`. An app can bring its own source of pictures and sound. See [the guide](docs/guide/video.md).
- **Several windows**: a part of an app with messages of its own, `cx.part`; `cx.in_window` for what is done in another window, and `cx.window` for where a message came from; keys and menus for each window, `key_in` and `menus_in`; and opening a window where it was, `App::placed` and `Window::placed`. `cx.hide` and `cx.show` work for any window. See [the guide](docs/guide/windows.md).
- **What a timer, work or a sound asks to do on screen** is done in the first window unless one is named. Before, it could be whichever was drawn first.
- **A drawing in a line of text**, `Span::drawn`, for formulas and small pictures. It wraps with the words, and its label is read out and copied.
- **Where the pointer is** over an element, `on_point`, and the step `point` for agents and tests. `on_point_in` also tells how large the element is.
- **Dashed borders**, `dashed`.
- **Fields**: `focus_border`, for the field or a box around it, and `placeholder_color`.
- **A notification that was pressed** sends a message, `cx.notify_then`, and the step `notification`.
- **A window that was hidden stays hidden for the app.** On X11 with a window manager, and now and then on macOS, `App::came_back` came right after `cx.hide()`, so an app that ends once its work is done without a window never did.
- **`cx.hide_or_quit`** hides the window, or ends the app where that can't be, as on Wayland.
- **Quitting from the Dock**, or by logging out, asks `App::leaving` as the menu does.
- **Rows of a list that stay while they are out of sight**, `keep_rows`: a web page or a live view in one goes on instead of beginning anew when it comes back. The rows between aren't built.
- **Scrolling to the middle**, at once or gliding: `cx.reveal_as` and `cx.reveal_row_as` with `Reveal`. Several reveals in one update are all done; before, only the last was.
- **Text that takes the whole width** once it has a second line, `wrap_wide`.
- **Text in a box that ends within a pixel**, as when 337 are shared by two columns, is no longer cut off at its last line.
- **A light that sweeps over text**, `shimmer`, for a line that says what is being waited for.
- **Letters closer together or further apart**, `letter_spacing`, as large headings have it.
- **A weight for a part of a text**, `Span::weight`, beside `bold`.
- **What gives way first** where there is too little room, `shrink`.
- **A chip at the start of a line** has its room on the left too, and no longer reaches out of the text.
- **Cells that light up with their row**, `group_hover_fill`.
- **The middle mouse button**, `on_middle_press`, and the step `middle-click`.
- **Parts that stay in sight** at the start of a box that scrolls sideways, `stays_at_start`.
- **From right to left**, a box that scrolls sideways can be scrolled to its end, which was out of reach, and blocks of code start on the left.
- **A popup that is never taller than the room beside it**, `popup_fits`, and scrolling without a bar, `no_bar`.
- **Misspelled words** are marked on Windows too, with the dictionary that Windows has.
- **Less motion**: windows follow what the user asked their system for, on macOS, Windows, Linux and iOS. Before, only an app that set `Env::reduced_motion` itself did.
- **On Windows** a window that moves draws one frame for each of the screen, not as many as the graphics card can.
- **Drawing takes much less of the processor**: letters stay on the graphics card instead of being drawn anew in each frame, on one page of 8 MB. They stand on whole pixels from top to bottom, and on quarters from left to right.
- **Where something small moves, only that part of the window is drawn anew.** While it moves, the window's picture is kept on the graphics card, and let go two seconds later. Windows whose graphics card can't copy onto them are drawn whole, as before.
- **`grow`** keeps a `min_w` or `min_h` that was set before it.
- **Glass** blurs less while its element fades in or out, so a dialog that blurs the app doesn't do it all at once.
- **A web page that scrolls out of its box** is cut off on Linux too, and no longer becomes smaller.
- **A press outside** an element that leaves the keyboard where it is, `on_press_outside`.
- **Words of any weight** in a drawing, `Pen::weight`.
- **Code that is only read** shows no caret once it is pressed. It still does for who goes there by keyboard.
- **Timers started after a quiet while** no longer go off too early: the app's clock is set before each press, key and message of a task.
- **Pressing plain words in a popup** no longer presses the button that opened it.
- **A test no longer goes on before the last message of a task has come**: `Session::settle` could miss one that ended at the wrong moment.

## 0.2.0, 2026-12-23

An app written for 0.1.0 may need small changes: matches on `Item`, `Input` and `Step` have more cases, and `Tray` is made with `Tray::new`.

- **Text**: an editor for code, a terminal's lines of letters, Markdown, differences between two texts, long fields that stay fast, misspelled words marked on macOS and Linux.
- **Lists and data**: tables, trees, tabs that close and are carried, charts, and lists that can be told where to go.
- **Fields** for numbers, dates, times, colors and choices found by typing.
- **Pictures**: SVG, pictures that move, drawing of an app's own, copying pictures.
- **Moving things**: carried by pointer, finger, keyboard, screen reader or agent.
- **Windows**: size, title, full screen, a question before closing, going on without a window, coming back to the front.
- **Menus**: the app's own items and words in the Mac's app menu, items for what every app can do, a drawn bar that can wait for Alt, letters on the Dock icon.
- **The system**: one running copy, links on macOS and Linux, keys that work everywhere.
- **Work that goes on**, timers that repeat, and apps in several languages.
- **Speed**: what didn't change is kept, and [it is measured](docs/speed.md).
- **Agents and tests**: more steps, one picture of a screen in every situation, clips of what steps do.
- **Shipping**: signed disk images on macOS, archives and a `.deb` on Linux.
- **A guide**, whose examples run as tests, and documentation for every public item.

## 0.1.0, 2026-12-22

The first version.

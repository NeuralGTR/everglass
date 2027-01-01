# Using an app without a screen

How AI agents, scripts and tests use an Everglass app.

## Naming an element

| Written | Finds |
| --- | --- |
| `#save` | the element with the key `save` |
| `button "Save"` | a role and a name |
| `"Save"` | a name; a part of it is enough when only one element has it |
| `@k3f9ab` | a reference from `look`, which stays the same while the element does |

When more than one element matches, nothing is done and the answer lists them.

## Steps

| Step | Does |
| --- | --- |
| `click #save` | brings it into sight and presses it |
| `click-at #page 120 40` | presses a place so many pixels right and down from its upper left corner, as in the picture of another program |
| `fill #name = Ada` | replaces the text of a field; `\n` is a new line |
| `type hello` | types where the keyboard is: a field, or something marked `takes keys` |
| `key primary+k` | presses a key; `primary` is Command on macOS and Control elsewhere |
| `scroll #list 300` | scrolls down so many pixels, or up when negative |
| `zoom #map 1.5` | two fingers on it that move so many times apart; under 1 is together |
| `row #list 300` | scrolls a list until its row 300 can be seen; the first is 1 |
| `wait 0.5` | lets the app's clock run. While the picture of another program is there, it waits in real time |
| `until "Ready"` | waits in real time until this can be seen, ten seconds at most: for what comes from work that goes on |
| `shift-click #row`, `primary-click #row` | presses it while Shift, or Command or Control, is held |
| `right-click #file` | opens its context menu |
| `middle-click #tab` | presses it with the middle mouse button, for what is marked `takes a middle-click` |
| `double-click #chat` | presses it twice, one press close after the other, for what is marked `takes a double-click` |
| `hover #save` | puts the pointer over it, as for a tooltip |
| `point #chart 120 40` | puts the pointer so many pixels right and down from its upper left corner |
| `drag #handle 40 0` | drags it so many pixels right and down |
| `carry #card to #done` | picks it up and lets it go on another element; `above` or `below` instead of `to` means its upper or lower half |
| `put #volume = 30` | sets the number of a slider or a number field |
| `drop #photos = a.png, b.png` | lets files go over it |
| `over #photos` | holds files over it without letting go; `over` alone takes them away |
| `paste-files a.png, b.png` | pastes files, as if copied in the system's file window |
| `paste-picture a.png` | pastes the picture in this file, as if copied in another app |
| `hear voice = hello.wav` | lets the app hear a WAV file where it listens with the key `voice`. No real microphone or loudspeaker is ever used without a window |
| `locate 52.52 13.4` | answers the app's question where the user is; `locate refused` is a no, `locate failed` means no one knows. The system is never asked without a window |
| `notification Files added` | presses the latest notification with this title, when the app wants to know. The system never shows one without a window |
| `files a.png` | answers the app's question for files; `files` alone cancels it |
| `choose File > Save` | chooses from the menu bar |
| `tray Open` | chooses from the menu of the tray icon |
| `alt` | presses Alt by itself, which shows a menu bar that waits |
| `global primary+shift+g` | presses keys of the app that work while another app is in front |
| `open notes://today` | starts the app again with these words, for an app that runs in one copy |
| `window settings` | goes to another window of the app; `window main` goes back |
| `close` | closes the window in front; the first one only when the app asks something before it closes |
| `quit` | quits as with the menu or its keys, only when the app asks something first |
| `show` | brings back a window after the app hid it, as a click in the Dock does |
| `set size 375x812, dark` | changes the situation: `size`, `scale`, `text`, `dark`, `language tr`, `touch`, `pseudo`, `rtl`, `still`, `bars` (those of what scrolls stay in sight), `hides` (a window can be hidden), `desktop` (it is seen through what has a `desktop_fill`; a picture is clear there), `buttons` (the window's own are drawn by the app, as on Windows and Linux with `merged_title_bar`), `maximized`; `no dark` undoes one |

After each step the app runs until nothing moves and its background work is back, for at most ten seconds. Work that goes on (`cx.work`) isn't waited for: use `until`.

A field marked `not entered yet` tells the app what was typed when Enter is pressed or another element is chosen.

## On the command line

Any app that starts with `everglass::run` takes these. `--help-agent` lists them.

| Option | Does |
| --- | --- |
| `--agent` | serves the Model Context Protocol on standard input and output |
| `--look` | prints the screen as text |
| `--picture FILE` | saves a PNG |
| `--clip FILE` | saves what the steps do as a PNG that moves (APNG), 20 pictures a second, with a ring for the pointer; browsers show it |
| `--overview FILE` | one picture of the screen on every size and setting that `--audit-everywhere` checks, with the number of problems in each |
| `--audit`, `--audit-everywhere` | prints problems, and fails when there are any |
| `--set`, `--do` | go before these, in any number; situations first, then steps in order |
| `--replay FILE` | does the steps of a recording |
| `--system-fonts` | uses the computer's fonts instead of the built-in ones |

Two more open the real window:

| Option | Does |
| --- | --- |
| `--record FILE` | writes down what is done in the window, as steps for `--replay`; typed secrets are left out |
| `--resume FILE` | does the steps of a recording first, then goes on from there and adds to it; `everglass dev` uses it |

An app served with `--agent` must not print to standard output itself; use standard error.

To leave this out of a release, turn off the `agent` feature.

## Tools over MCP

| Tool | Gives |
| --- | --- |
| `look` | the screen as text |
| `do` | takes steps, and says what changed |
| `picture` | a PNG with secrets covered; with `everywhere` one of every size and setting, side by side |
| `audit` | problems, here or everywhere, with the line of code |
| `source` | what is at a point, or an element, and the code that made it |
| `as_test` | the steps so far as a Rust test |

## What an agent can do

An agent that uses an app does what a person at the keyboard could: the app's own work, such as saving files or sending requests, is real. Copying and opening links are not; they stay inside the session. Give an agent an app with test data when its actions matter.

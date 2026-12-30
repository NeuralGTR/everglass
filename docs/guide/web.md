# Web pages in a window

`web` puts a web page into the layout, in the system's own web view. It needs the `web` feature, which is off by default:

```toml
everglass = { version = "0.2", features = ["web"] }
```

On Linux building it then needs WebKitGTK: `sudo apt install libwebkit2gtk-4.1-dev`. To leave it out there, turn the feature on for the other systems alone:

```toml
[target.'cfg(not(target_os = "linux"))'.dependencies]
everglass = { version = "0.2", features = ["web"] }
```

```rust
use everglass::prelude::*;

#[derive(Default)]
struct Help {
    note: String,
}

#[derive(Clone)]
enum Msg {
    Back,
    Page(WebEvent),
}

impl App for Help {
    type Msg = Msg;
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Back => cx.web("help", WebDo::Back),
            Msg::Page(WebEvent::Refused(ask)) => self.note = format!("Refused: {ask:?}"),
            Msg::Page(_) => {}
        }
    }
    fn view(&self, env: &Env) -> El<Msg> {
        let page = Web::url("https://docs.example.com/")
            .allow(|ask| matches!(ask, WebAsk::Go(url) if url.starts_with("https://docs.example.com/")));
        col()
            .child(ui::button(&env.theme, "Back", Msg::Back))
            .child(web(page).key("help").label("Help").grow().on_web(Msg::Page))
            .child(text(&self.note))
    }
}

let mut s = everglass::test(Help::default());
assert!(s.page_asks("#help", WebAsk::Go("https://docs.example.com/start".into())).unwrap());
assert!(!s.page_asks("#help", WebAsk::Go("https://elsewhere.example/".into())).unwrap());
s.click("button \"Back\"").unwrap();
assert_eq!(s.pages(), [WebDo::Back]);
```

Give it a key, so that it stays the same view while the screen around it changes. When it leaves the screen, the page is gone. In a row of a `list` or a `feed` that would be when the row is scrolled away: name the row in [`keep_rows`](layout.md#what-doesnt-fit), and the page stays, with what was done in it. While it is out of sight the system may let it rest, unless it has `Web::unseen`.

`Web::url` shows an address that begins with `https://` or `http://`. `Web::html` shows HTML of the app's own. When the view gives another one, that is loaded. `cx.web(key, …)` goes to an address, back, forward, or loads again.

`WebEvent::At` says where the page is, whether it loads, and whether there is something to go back or forward to. While it loads, `url` is where it is going, and the old page may still be seen. `WebEvent::Arrived` comes when the new page has taken its place, and `WebEvent::Loaded` when all that belongs to it is there.

A page can keep `Loaded` from ever coming, with one picture that gets no answer. So when you show the user whose page they see, or say who asks for something, take the address from `Arrived`, not from the last `Loaded` or from `At` while it loads.

When it can't be reached, `WebEvent::Unreachable` comes instead, with the address and why: `NoSuchName`, `Refused`, `TimedOut`, `Certificate`, `Offline`, or `Other` with the system's words. A server with a wrong certificate is never opened, and the user isn't offered a way past it. The user's own certificates are never shown to a server. Windows shows the browser's page that says what went wrong; on macOS and Linux the page before it stays.

`WebEvent::Gone` comes when the process that the system runs the page with ends, as after a crash. `WebDo::Reload` brings the page back.

## What a page may do

A page is a stranger. All of this is refused, and told as `WebEvent::Refused`, unless `allow` says yes:

- going to another address, `WebAsk::Go`. Redirects are asked about too: allow what the site needs, such as its address with `www`
- showing an address in a frame of the page, `WebAsk::Frame`, at any depth. Windows may ask the server for the address of a refused frame all the same, but shows nothing of it. So does Linux where your answers for the page and for a frame differ, as it doesn't say beforehand which of them goes. An address that neither may go to is told as `Go` there
- downloads, `WebAsk::Download`. An allowed one goes into the folder for downloads and never replaces a file
- opening a window, `WebAsk::Window`. A page can ask for one only right after the user pressed in it
- the camera and the microphone. The system then asks the user as well
- where the user is and showing notifications, `WebAsk::Location` and `WebAsk::Notifications`, on Windows and Linux, and reading the clipboard, `WebAsk::Clipboard`, on Windows. macOS doesn't ask the app about these

`allow` is asked while the page waits, so it only looks at what the view already knows.

A page can't hold the app up either. `alert`, `confirm` and `prompt` show nothing: `confirm` is always no, and `prompt` gives nothing back. A page can't ask whether it may be left. An address for another app, such as `mailto:`, is asked about as `WebAsk::Go`, and nothing opens it by itself. [`examples/browser/src/bin/dialogs.rs`](../../examples/browser/src/bin/dialogs.rs) tries this, and CI runs it on each system.

### Asking the user first

`later` says what may wait for an answer: downloads and permissions. A page that goes somewhere can't wait. What `allow` already allows isn't asked about, and what neither accepts is refused.

```rust
use everglass::prelude::*;

#[derive(Clone)]
enum Msg {
    Page(WebEvent),
}

fn page() -> El<Msg> {
    let page = Web::url("https://example.com")
        .allow(|ask| matches!(ask, WebAsk::Go(_)))
        .later(|ask| matches!(ask, WebAsk::Download(_) | WebAsk::Location));
    web(page).key("page").label("Page").grow().on_web(Msg::Page)
}

fn told(e: WebEvent, cx: &mut Cx<Msg>) {
    match e {
        // Show the user who asks for what. This app says no.
        WebEvent::Asks { id, .. } => cx.web("page", WebDo::Answer { id, yes: false }),
        // Ask where to, for example with `cx.ask_files`. This app has a folder of its own.
        WebEvent::Download { id, name, .. } => {
            cx.web("page", WebDo::Save { id, to: std::path::Path::new("/files").join(name) });
        }
        _ => {}
    }
}
```

- `WebEvent::Asks` has all that the page wants at once, and who asks. Linux only knows the page, not a frame in it. For a page that keeps nothing, Linux refuses notifications without asking. An answer is for this one time: Everglass doesn't remember it, so an app that should keeps it itself. When the page goes elsewhere first, it was a no.
- `WebEvent::Download` has the name that the website gives, made safe to be the name of a file, and the size if the website says so. `WebDo::Save` needs the whole path, and never replaces a file. When it can't save there, or the download is gone by then, `WebEvent::Downloaded` comes with its number and `worked: false`. `WebDo::Drop` refuses it.
- `WebEvent::Downloading` says how far it is, a few times a second, and `WebEvent::Downloaded` how it ended. `WebDo::Drop` also stops one that goes on, and nothing is left of it. Downloads that `allow` accepts are told and stopped in the same way.
- On Linux, WebKitGTK writes a line with `webkit_download_set_destination` and `CRITICAL` to the console for each download that waits. It means nothing: that is how it is told to wait.
- A download ends with its view. At most 20 of each kind wait in a view, and more are refused.

Pictures, scripts and requests of a page are not asked about. HTML of the app's own that must not reach the web needs to say so itself:

```html
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">
```

## Windows that a page opens

A page never opens a window of the system's. When `allow` says yes to `WebAsk::Window`, the new page is there, but no one sees it, and `WebEvent::Window` gives its number. Show it as a view of its own, in the same window of the app:

```rust
use everglass::prelude::*;

fn opened(id: u64) -> El<WebEvent> {
    let page = Web::opened(id).allow(|ask| matches!(ask, WebAsk::Go(_)));
    web(page).key(format!("opened-{id}")).label("Page").on_web(|e| e)
}
```

The two pages know each other, which signing in with another website often needs. The new one has the profile, the proxy, the messages, the script and the files of the page that opened it. Until it is shown, that page's `allow` decides for it. It is closed when it isn't shown within ten seconds, or when the view that opened it goes before that. `WebEvent::Closed` comes when the page closes itself: take its view away then.

An app that has one place for pages can say no, and take the address from `WebEvent::Refused(WebAsk::Window(url))`.

## Steering a page

An app can read a page, look at it and use it, which is what an agent with a browser needs. Each call is a `WebDo` for `cx.web`, and each answer a `WebEvent` for `on_web`:

| | |
| --- | --- |
| `Run { id, script }` | runs the body of a function in the page, which may `await`. `Ran` brings what it gives back with `return`: text as it is, anything else as JSON, or what went wrong. The script has a world of its own: the page doesn't see it and can't change what it uses. What it reads there is still the page's word. It doesn't look into frames |
| `Picture(id)` | takes a picture of what the page shows, for `Pictured`. `scale` says how many dots of it are one of the page |
| `Press { x, y, clicks }`, `Type(text)`, `Key(key)` | press, write and use a key as the user would. The page can't tell the difference. The keyboard stays with who has it. What comes after waits until the page has taken it |
| `Find { words, back }`, `FindStop` | shows the next place with these words, or the one before, for `Found` |
| `Zoom(2.0)`, `Stop`, `Mute(true)` | makes everything larger, on top of `App::zoom`, stops loading, turns the sound off |

```rust
use everglass::prelude::*;

#[derive(Default)]
struct Reader {
    heading: String,
}

#[derive(Clone)]
enum Msg {
    Page(WebEvent),
}

impl App for Reader {
    type Msg = Msg;
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Page(WebEvent::Loaded) => {
                let script = "return document.querySelector('h1').textContent".into();
                cx.web("page", WebDo::Run { id: 1, script });
            }
            Msg::Page(WebEvent::Ran { id: 1, answer }) => self.heading = answer.unwrap_or_else(|why| why),
            Msg::Page(_) => {}
        }
    }
    fn view(&self, _: &Env) -> El<Msg> {
        // It has no room on screen, so it goes on in this size.
        let page = Web::url("https://docs.example.com/").unseen(1280.0, 860.0);
        col().child(text(&self.heading)).child(web(page).key("page").label("Page").size(0.0, 0.0).on_web(Msg::Page))
    }
}

let mut s = everglass::test(Reader::default());
s.page("#page", WebEvent::Loaded).unwrap();
assert!(matches!(s.pages(), [WebDo::Run { id: 1, .. }]));
s.page("#page", WebEvent::Ran { id: 1, answer: Ok("Welcome".into()) }).unwrap();
assert!(s.look().contains("Welcome"));
```

On Windows a page that was pressed or written in believes from then on that it has the keyboard. A page that has drawn nothing yet takes no press or key there at first, so one that comes right after it has loaded waits, mostly for less than a second.

With `Web::unseen` a page goes on in this size while its element has no room on screen, and all of the above works with it. On macOS its timers then tick about once a second, as in every page there that is out of sight.

What each system can do so far:

| | macOS | Linux | Windows |
| --- | --- | --- | --- |
| `Run`, `Picture`, `Press`, `Type`, `Key` | yes | yes | yes |
| `Find` | yes | yes | with a WebView2 that is new enough |
| `Mute` | no: macOS has no call for it | yes | yes |
| `Zoom`, `Stop`, files of the app's own, `before` | yes | yes | yes |
| How often `Find` found something | not told | told | told |

What can't be done is told, never left out in silence: `Run` and `Picture` answer with why, and the others come back as `WebEvent::Failed`.

## Through a proxy

`Web::through` sends everything a page asks for through an HTTP proxy, with a name and a password if it wants them:

```rust
use everglass::prelude::*;

fn page(port: u16, password: &str) -> El<()> {
    let proxy = Through::new("127.0.0.1", port).sign_in("app", password);
    web(Web::url("https://example.com").through(proxy).allow(|ask| matches!(ask, WebAsk::Go(_) | WebAsk::Frame(_)))).key("page").label("Page")
}
```

That is for an app that wants to decide where pages may go, by a proxy of its own. So it either holds or nothing is loaded: when the proxy can't be reached, doesn't take the password, or the system can't do it, the page stays empty. For a password that isn't taken, `WebEvent::Failed` comes and says so. The password is never written out, also not by `Debug`.

| | macOS 14 and later | Linux and Windows | Older macOS |
| --- | --- | --- | --- |
| Pages, frames, files, films in pieces, redirects, sockets, events, beacons, downloads, workers | through the proxy | through the proxy | `WebEvent::Failed` |
| Names | the proxy looks them up | the proxy looks them up | |
| Addresses of this computer | blocked, as the system would never send them through a proxy: `localhost` and every address made of numbers | through the proxy | |
| Service workers | not tried | through the proxy | |
| Calls between pages, WebRTC | off | off | |
| What the browser asks for ahead, before a link is followed | off | through the proxy | |

On macOS and Linux every connection is asked for with `CONNECT`, also one to `http://`, so the proxy has to allow that for port 80. On Linux the page gets there through a door that Everglass opens on this computer, because the system's network library mixes up addresses when a proxy asks for a password. The door wants a long secret that is made anew each time and that only the web view is given, so other programs don't get to the proxy through it.

On macOS some of the calls that close the ways around are Apple's own and not in its manual. An app for the App Store may be refused for them. Without a proxy they are never made. Views with the same named profile go through one proxy.

On Windows a profile has one browser, which keeps the proxy it was started with until it ends. That takes a moment after its last page is closed, or after the app was ended. A view that comes with another proxy in that time waits for it, up to ten seconds; what the app tells it meanwhile is kept. After that `WebEvent::Failed` comes, as when another view still uses the profile with the old proxy. A page is never loaded with the old proxy, without one, or in another profile. [`anew.rs`](../../examples/browser/src/bin/anew.rs) changes the proxy and ends the app again and again, and fails when a page doesn't come or asks the wrong proxy. CI runs it.

On macOS and Linux a profile has one proxy for all its pages, from the moment it is set. A view that comes with another one waits in the same way until the closed pages with the old one are gone, which can take a second or two. Views of one profile that are open at once should have the same proxy on both.

[`examples/browser/src/bin/through.rs`](../../examples/browser/src/bin/through.rs) opens a page that tries each of these ways, for a name that leads to this computer and for its numbers, and fails when anything arrives past the proxy. CI runs it. [`links.rs`](../../examples/browser/src/bin/links.rs) presses links, forms and scripts that lead to this computer, where the app refuses to go there, and fails when even a connection arrives. What they don't try: HTTP/3 to a real website, and names being looked up ahead without anything being asked of them. The system is told not to do the second.

## Files of the app's own

`Web::served("index.html", |path| …)` shows a page made of files that the app gives: from its own memory, a folder or anywhere else. It is asked for each file and says what is there and what kind it is. Paths never go up and never begin at the root, but a link on disk can still lead out of a folder: the app has to look. The address of such a page is `app://page/index.html`. It may go to the app's other files without being asked about.

`Web::before(script)` runs a script in the page before any of its own does, each time one is loaded. The page can see that one. With `messages` it can send the app what the page writes to its console.

## Cookies

Each view forgets everything when it goes. `Web::profile("work")` keeps cookies and data on disk, for every view with that name. `Web::profile_in(folder)` does the same in a folder that the app chooses. On Windows and Linux the data of a named profile is in the user's folder for app data, under the name of the program. macOS lets no app choose the place: another folder is another profile there, but its data is where the system keeps that of all web views, so removing the folder doesn't remove it. Use `WebDo::Clear` for that.

`WebEvent::Kept` comes first and says where the profile is, if the system tells, or why it can't be kept: on macOS 13 and before, or where nothing can be written. Such a view forgets everything when it goes. The page of a throwaway one leaves nothing there but what the web view itself needs.

An app can put cookies into the profile of a view, for a user who brings their sign-ins along, and it can clear the profile:

```rust
use everglass::prelude::*;

fn bring(cx: &mut Cx<()>, session: String) {
    let cookie = Cookie { below: true, hidden: true, ..Cookie::new("example.com", "session", session) };
    cx.web("page", WebDo::Clear(1));
    cx.web("page", WebDo::Cookies { id: 2, cookies: vec![cookie] });
    cx.web("page", WebDo::Go("https://example.com/".into()));
}
```

Each of these waits for the one before, so the page already has the cookies when it loads. `WebEvent::Cleared` and `WebEvent::Cookies` answer with the number. The second says which cookies were refused: those with something in them that can't be part of a cookie, and those the system doesn't take. A page that is open still has in its hands what it had before, so load it again after clearing.

- `below` makes a cookie count for every name that ends in the website's name. Without it, it is for that name alone.
- `hidden` keeps it from the scripts of the page.
- `across` says whether it goes along when another website leads there: `Across::Always`, `Links` or `Never`.
- `until` is when it ends, in seconds since 1970. Without it, it ends with the program.

A cookie can be as good as a password. Its value is left out of `Debug`, and nothing gives it to agents. A view has to be there for both calls. It may be an empty page without room on screen: `web(Web::html("").profile("work"))` with the size 0.

[`examples/browser/src/bin/kept.rs`](../../examples/browser/src/bin/kept.rs) does all of this with a small website of its own and looks at what that gets. CI runs it on each system.

## Extensions

A profile that is kept can have browser extensions, each a folder with a `manifest.json`:

```rust
use everglass::prelude::*;

fn page(folder: &str, on: bool) -> El<()> {
    let extension = Extension::new(folder);
    let extension = if on { extension } else { extension.off() };
    web(Web::url("https://example.com").profile("work").extensions([extension])).key("page").label("Page")
}
```

The list is all there are. One that is `off` stays with what it keeps but doesn't run, and one that is left out is removed. When the list changes, the profile follows. `WebEvent::Extensions` says for each its name, or why it isn't there, and no page is loaded before that. The app keeps the list itself, and all views of a profile have to give the same one. A page that is open keeps what an extension already did to it until it is loaded again.

An extension gets everything its manifest asks for, and may then read and change what the user does on websites. So show the user what that is and ask first. Only take folders the user chose.

| | |
| --- | --- |
| macOS | From macOS 15.4 on, with WebKit's own extensions. Scripts in pages, the background and messages between them are tried. Buttons, popups and windows of an extension have no place yet |
| Windows | With WebView2's own. The same is tried |
| Linux | WebKitGTK has none for apps. Each is answered with an error, and the page is shown without |

With `Web::through` on macOS, what the pages of an extension ask for goes through the proxy too. Its background would reach this computer and its network past the proxy, and nothing the system offers stops that. So an extension with a background isn't there: it is answered with an error, and the others are. On Windows its own pages can make calls past it, and nothing the browser offers stops them. So a profile that goes through a proxy has no extensions there: each is answered with an error, and those the profile already had don't run. The same trial as for pages covers this.

[`examples/browser/src/bin/extended.rs`](../../examples/browser/src/bin/extended.rs) tries it, and CI runs it on each system.

## Messages

With `Web::messages` the page and the app can send each other text. Without it the page has no way to.

```html
<script>
  window.ipc.postMessage("ready");
  addEventListener("everglass", e => console.log(e.detail));
</script>
```

The app gets `WebEvent::Message` and answers with `cx.web(key, WebDo::Say(text))`. On macOS nothing arrives from HTML of the app's own once its address has a `#` in it, `about:blank#part`: move inside such a page with `scrollIntoView` instead of links to a part. Every frame in the page can send, so check `from`, and treat `text` like anything else that comes from outside.

## In front and behind

The system draws the page in front of everything the app draws. While something of the app is over it, such as a menu or a dialog, the page goes away, and its address is seen on a plain surface. It comes back as it was. A page nobody can see goes on running: take it off the screen when it should stop.

On macOS and Linux the page is cut off where it scrolls out of its box. On Windows it becomes smaller instead. Tab doesn't leave the page yet: a click does, and `cx.focus`.

## Why not on Wayland

A program can put a window of its own into another one with Wayland, as a subsurface, but the page has to be drawn into it by the program itself. WebKitGTK only draws into windows of GTK, and it has no call for being put into a window made by something else. Two ways are left, and neither is good enough yet:

- GTK draws the page where no one sees it, and the app copies the picture into its window. GTK has no safe call for giving such a page clicks and keys, and the picture would go through the processor for each frame.
- WPE WebKit, which is made to be drawn by others. It is another library that people would have to install, there are no safe bindings for it, and wry doesn't use it.

XWayland, which runs apps made for X11, is there on the usual desktops. So an app that shows pages asks for it:

```rust
use everglass::prelude::*;

struct Browser;

impl App for Browser {
    type Msg = ();
    fn update(&mut self, _: (), _: &mut Cx<()>) {}
    fn view(&self, _: &Env) -> El<()> {
        web(Web::url("https://example.com")).key("page").label("Page")
    }
    fn prefers_x11(&self) -> bool {
        true
    }
}
```

It isn't done by itself, as it has a price for the whole app: on a screen with a scale such as 1.25 many desktops draw such windows smaller and make them larger, so all of it looks blurred. Where there is no XWayland the app gets a window of Wayland all the same, and `WebEvent::Failed` for its pages. An app without such pages, or one whose pages are drawn by another program and shown with [`live_view`](live.md), needs none of this: it stays on Wayland, where text is sharp at any scale. CI opens a page this way, on a Wayland screen of its own.

## Agents, pictures and tests

They get the label and the address, not what is on the page, and no page is loaded without a window. `.secret()` covers the address. A test plays the page: `Session::page` tells the app that something happened, `page_asks` gives the app's answer, and `pages` lists what the app told the page to do.

## Systems

| | |
| --- | --- |
| macOS | WebKit, part of the system. An app in a bundle may only load `http://` addresses when its `Info.plist` allows it |
| Windows | WebView2, part of Windows 11. A page is opened in a real window in CI: messages, refusals, its size, going away and coming back. Not yet used by hand. HTML of the app's own can be 2 MB at most |
| Linux | WebKitGTK, with X11. The same check in CI, which also looks at the screen: the page is cut off where it scrolls out of its box, and nothing stays where it was. On Wayland through XWayland, when the app asks for it with `prefers_x11`, else it gets `WebEvent::Failed`. While a page is on screen, the app looks after it a hundred times a second |
| iOS, Android | not there |

Where there is none, or without the feature, the app gets `WebEvent::Failed`, and the address is seen in its place.

## Why wry

The web views come through [wry](https://github.com/tauri-apps/wry), under MIT or Apache-2.0. Bindings of our own would need hundreds of lines of `unsafe` for macOS and more for Windows, and this repository forbids it outside three tiny crates. A hostile page was tried against it: windows without an address, frames without one, odd messages, and downloads with a path in their name. None got through or stopped the app.

It makes a release of the example 0.7 MB larger, 22.4 MB instead of 21.7 on macOS, measured on 2026-12-23. Without the feature nothing of it is built. All it brings is under MIT, Apache-2.0 or licenses as free, but for one small package under MPL-2.0, `option-ext`, on macOS and Linux. That license covers only its own files.

[`examples/browser`](../../examples/browser/src/lib.rs) is a small browser made with it: `cargo run -p browser`, on Linux with `--features web`.

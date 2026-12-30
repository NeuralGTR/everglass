//! Web pages in windows. The system's web view is a view of its own in front of what the app draws; it is moved to where the
//! app's element is, and tells the app what happens on the page.
//!
//! A page is a stranger. Everything it asks for is refused unless the app allows it, no window opens by itself, and it can
//! only send text when the app wants that.

#[cfg(not(all(feature = "web", any(target_os = "macos", target_os = "windows", target_os = "linux"))))]
pub use none::{Webs, late};
#[cfg(all(feature = "web", any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub use real::{Webs, late};

#[cfg(not(all(feature = "web", any(target_os = "macos", target_os = "windows", target_os = "linux"))))]
mod none {
    use everglass_core::{Drive, WebEvent};
    use winit::window::Window;

    /// Tells the app once for each web view that there is none.
    #[derive(Default)]
    pub struct Webs(Vec<u64>);

    /// No page opens a window here.
    pub fn late() -> Option<std::time::Instant> {
        None
    }

    impl Webs {
        /// True when the app was told something.
        pub fn follow(&mut self, app: &mut dyn Drive, _: &Window, _: f64) -> bool {
            let wanted = app.web_views();
            self.0.retain(|id| wanted.iter().any(|w| w.id == *id));
            app.take_web();
            let new: Vec<u64> = wanted.iter().map(|w| w.id).filter(|id| !self.0.contains(id)).collect();
            for id in &new {
                self.0.push(*id);
                let why = if cfg!(feature = "web") {
                    "Everglass can't show web pages in a window on this system yet."
                } else {
                    "This app was built without the web feature of Everglass."
                };
                app.web_told(*id, WebEvent::Failed(why.into()));
            }
            !new.is_empty()
        }

        /// Nothing takes the keyboard here.
        pub fn pressed(&mut self) {}

        /// Nothing has to be looked after.
        pub fn busy(&self) -> bool {
            false
        }

        /// No view waits for its profile.
        pub fn again(&self) -> Option<std::time::Instant> {
            None
        }

        /// Nothing was in front of the window.
        pub fn bared(&mut self) -> bool {
            false
        }
    }
}

#[cfg(all(feature = "web", any(target_os = "macos", target_os = "windows", target_os = "linux")))]
mod real {
    use std::cell::RefCell;
    use std::collections::{HashMap, VecDeque};
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::sync::{Arc, LazyLock, Mutex, PoisonError};
    use std::time::{Duration, Instant};

    #[cfg(not(target_os = "linux"))]
    use everglass_core::Across;
    #[cfg(not(target_os = "macos"))]
    use everglass_core::Vec2;
    use everglass_core::{
        Cookie, Drive, Extension, Page, Profile, Rect, Serve, Through, Unreached, Web, WebAsk, WebAt, WebDo, WebEvent, WebView as Wanted,
    };
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    use everglass_core::{Image, Key};
    #[cfg(target_os = "macos")]
    use everglass_macos::Trouble;
    #[cfg(target_os = "windows")]
    use everglass_windows::Trouble;
    use winit::window::{Window, WindowId};
    #[cfg(not(target_os = "macos"))]
    use wry::WebContext;
    use wry::dpi::{LogicalPosition, LogicalSize};
    use wry::{NewWindowFeatures, NewWindowOpener, NewWindowResponse, PageLoadEvent, WebView, WebViewBuilder};

    #[cfg(target_os = "linux")]
    use crate::relay::Relay;

    /// What a view's page may do, and what it did since the app was last told.
    struct Desk {
        web: Web,
        /// How many times larger the app shows everything.
        zoom: f64,
        /// The address the app gave last, as browsers write it.
        given: Option<String>,
        told: Vec<WebEvent>,
        /// HTML of the app's own is on its way. On Windows it comes as an address with all of it inside.
        own: bool,
        /// The page didn't get where it was going. Some systems say that it is there all the same.
        stopped: bool,
        /// Where the page was going last.
        going: String,
        /// What is asked about next is for a frame in the page. macOS says so beforehand.
        frame: bool,
        /// Where only the page may go, or only a frame, and Linux hasn't said yet which of them it is. True for the page.
        #[cfg(target_os = "linux")]
        unsure: Vec<(String, bool)>,
        loading: bool,
        /// Nothing may be loaded yet, as its proxy isn't ready, or ever, as it can't be had.
        #[cfg(target_os = "macos")]
        held: bool,
        /// The page is still busy with a press or a key. What it is told next has to wait.
        busy: bool,
        /// Cookies or extensions are being put into its profile, or that is being cleared. Until then it is told nothing at all.
        keeping: bool,
        /// For each window the page asked for, whether the user pressed for it. The other systems ask only after a press.
        #[cfg(target_os = "windows")]
        pressed: VecDeque<bool>,
        /// Downloads that wait or go on.
        loads: Vec<Loading>,
        /// What the page wants and the app hasn't answered yet, by its number.
        asks: Vec<(u64, Due<bool>)>,
    }

    /// Someone who waits for an answer. When there never is one, it is a no.
    struct Due<T: Default>(Option<Box<dyn FnOnce(T)>>);

    impl<T: Default> Due<T> {
        fn answer(mut self, what: T) {
            if let Some(f) = self.0.take() {
                f(what);
            }
        }
    }

    impl<T: Default> Drop for Due<T> {
        fn drop(&mut self) {
            if let Some(f) = self.0.take() {
                f(T::default());
            }
        }
    }

    /// How many bytes are there, and of how many.
    type Far = (u64, Option<u64>);

    /// A download, as each system tells of it.
    struct Load {
        url: String,
        name: String,
        size: Option<u64>,
        answer: Box<dyn FnOnce(Option<PathBuf>)>,
        far: Box<dyn Fn() -> Far>,
        stop: Box<dyn Fn()>,
    }

    struct Loading {
        id: u64,
        url: String,
        /// Where to, once that is known.
        to: Option<PathBuf>,
        due: Option<Due<Option<PathBuf>>>,
        far: Box<dyn Fn() -> Far>,
        /// How large it said it is.
        size: Option<u64>,
        /// Gone once it ended.
        stop: Option<Box<dyn Fn()>>,
        /// When the app was last told how far it is, and what.
        told: Option<(Instant, Far)>,
    }

    impl Drop for Loading {
        /// A download goes with its view, as no one would hear of it any more.
        fn drop(&mut self) {
            if self.due.is_none()
                && let Some(stop) = self.stop.take()
            {
                stop();
            }
        }
    }

    /// How often the app is told how far a download is.
    const STEP: Duration = Duration::from_millis(250);

    /// How much of one kind may wait for an answer in a view. A page could ask without end.
    const MANY: usize = 20;

    thread_local! {
        /// By the number of the view. Web views call from the thread that made them, but one of their calls has to be able to
        /// come from any: from another it finds nothing here, and is refused.
        static DESKS: RefCell<HashMap<u64, Desk>> = RefCell::default();
    }

    fn at_desk<T>(n: u64, f: impl FnOnce(&mut Desk) -> T) -> Option<T> {
        DESKS.with_borrow_mut(|d| d.get_mut(&n).map(f))
    }

    /// Asks the app, and tells it when the answer is no.
    fn ask(n: u64, ask: WebAsk) -> bool {
        // The app's answer comes from its own code, which must find the desks free.
        let Some(web) = at_desk(n, |d| d.web.clone()) else { return false };
        let yes = web.allows(&ask);
        if !yes {
            tell(n, WebEvent::Refused(ask));
        }
        yes
    }

    fn tell(n: u64, event: WebEvent) {
        at_desk(n, |d| d.told.push(event));
    }

    /// The next number for something that waits.
    fn next() -> u64 {
        thread_local!(static NEXT: std::cell::Cell<u64> = const { std::cell::Cell::new(1) });
        NEXT.replace(NEXT.get() + 1)
    }

    /// The beginning of an address, which says who is there.
    pub(super) fn origin(url: &str, own: bool) -> String {
        let url = named(url.to_owned(), own);
        let Ok(at) = url::Url::parse(&url) else { return url };
        match (at.host_str(), at.port()) {
            (Some(host), Some(port)) => format!("{}://{host}:{port}", at.scheme()),
            (Some(host), None) => format!("{}://{host}", at.scheme()),
            _ => url,
        }
    }

    /// The page wants all of this: the app allows it, refuses it or lets it wait.
    fn wants(n: u64, mut what: Vec<WebAsk>, from: &str, answer: Box<dyn FnOnce(bool)>) {
        // Whatever happens from here on, there is an answer.
        let due = Due(Some(answer));
        let Some((web, waiting)) = at_desk(n, |d| (d.web.clone(), d.asks.len())) else { return };
        what.retain(|ask| !web.allows(ask));
        let refused: Vec<_> = what.iter().filter(|ask| waiting >= MANY || !web.waits(ask)).cloned().collect();
        if !refused.is_empty() {
            refused.into_iter().for_each(|ask| tell(n, WebEvent::Refused(ask)));
            return;
        }
        if what.is_empty() {
            return due.answer(true);
        }
        let (id, from) = (next(), origin(from, web.served.is_some()));
        // A desk that is gone gives it back here, where that may be a no.
        let mut due = Some(due);
        at_desk(n, |d| {
            d.asks.extend(due.take().map(|due| (id, due)));
            d.told.push(WebEvent::Asks { id, what, from });
        });
    }

    /// The page there was is gone, and with it what it wanted.
    fn forget_asks(n: u64) {
        let gone = at_desk(n, |d| std::mem::take(&mut d.asks));
        // The answers go out once the desks are free.
        drop(gone);
    }

    /// The folder for downloads.
    fn downloads() -> Option<PathBuf> {
        #[cfg(target_os = "linux")]
        return gtk::glib::user_special_dir(gtk::glib::UserDirectory::Downloads).or_else(|| Some(std::env::home_dir()?.join("Downloads")));
        #[cfg(not(target_os = "linux"))]
        Some(std::env::home_dir()?.join("Downloads"))
    }

    /// The page wants to download something. Gives what is done at the end of that.
    fn began(n: u64, load: Load) -> Box<dyn FnOnce(bool)> {
        let Load { url, name, size, answer, far, stop } = load;
        let due = Due(Some(answer));
        let Some((web, waiting)) = at_desk(n, |d| (d.web.clone(), d.loads.iter().filter(|l| l.due.is_some()).count())) else {
            return Box::new(|_| ());
        };
        let (id, ask, name) = (next(), WebAsk::Download(url.clone()), file_name(&name));
        let mut it = Loading { id, url: url.clone(), to: None, due: None, far, size, stop: Some(stop), told: None };
        if web.allows(&ask) {
            // A new user of Linux may have none yet.
            let folder = downloads().filter(|f| std::fs::create_dir_all(f).is_ok());
            let Some(to) = folder.and_then(|folder| free(&folder, &name, |p| p.exists())) else {
                it.stop = None;
                tell(n, WebEvent::Failed("There is no folder for downloads.".into()));
                return Box::new(|_| ());
            };
            it.to = Some(to.clone());
            at_desk(n, |d| d.loads.push(it));
            due.answer(Some(to));
        } else if waiting < MANY && web.waits(&ask) {
            it.due = Some(due);
            at_desk(n, |d| {
                d.loads.push(it);
                d.told.push(WebEvent::Download { id, url, name, size });
            });
        } else {
            // It never began, so there is nothing to stop.
            it.stop = None;
            tell(n, WebEvent::Refused(ask));
            return Box::new(|_| ());
        }
        Box::new(move |worked| ended(n, id, worked))
    }

    /// Takes a download away, and tells how it ended.
    fn ended(n: u64, id: u64, worked: bool) {
        let it = at_desk(n, |d| {
            let at = d.loads.iter().position(|l| l.id == id)?;
            let mut it = d.loads.remove(at);
            it.stop = None;
            d.told.push(WebEvent::Downloaded { id, from: it.url.clone(), to: it.to.clone().unwrap_or_default(), worked });
            Some(it)
        });
        drop(it);
    }

    /// Stops a download, or refuses one that waits.
    fn drop_load(n: u64, id: u64) {
        let it = at_desk(n, |d| {
            let at = d.loads.iter().position(|l| l.id == id)?;
            let it = d.loads.remove(at);
            if let Some(to) = &it.to {
                d.told.push(WebEvent::Downloaded { id, from: it.url.clone(), to: to.clone(), worked: false });
            }
            Some(it)
        });
        // It is stopped as it goes, once the desks are free.
        drop(it);
    }

    /// Lets a download that waits go to a file. When it can't, the download has ended, and the app is told so with its number.
    fn save(n: u64, id: u64, to: PathBuf) {
        // Only a whole path, and never over a file.
        let fits = to.is_absolute() && to.file_name().is_some() && to.symlink_metadata().is_err();
        let due = at_desk(n, |d| {
            let Some(it) = d.loads.iter_mut().find(|l| l.id == id) else {
                // It went before the answer came, as with a view that was made anew.
                d.told.push(WebEvent::Downloaded { id, from: String::new(), to: to.clone(), worked: false });
                return None;
            };
            // One that is being saved already goes on as it is.
            it.due.as_ref()?;
            it.to = Some(to.clone());
            Some(if fits { it.due.take() } else { None })
        });
        match due.flatten() {
            Some(Some(due)) => due.answer(Some(to)),
            Some(None) => drop_load(n, id),
            None => {}
        }
    }

    /// Tells how far the downloads are, now and then.
    fn how_far(n: u64) {
        let mut all = at_desk(n, |d| std::mem::take(&mut d.loads)).unwrap_or_default();
        let mut told = Vec::new();
        for l in all.iter_mut().filter(|l| l.due.is_none()) {
            if l.told.is_some_and(|(at, _)| at.elapsed() < STEP) {
                continue;
            }
            let (got, of) = (l.far)();
            // macOS knows it again only after the first part.
            let far = (got, of.or(l.size));
            if l.told.is_none_or(|(_, was)| was != far) {
                told.push(WebEvent::Downloading { id: l.id, got: far.0, of: far.1 });
            }
            l.told = Some((Instant::now(), far));
        }
        at_desk(n, |d| {
            // One that began meanwhile stays behind them.
            all.append(&mut d.loads);
            d.loads = std::mem::take(&mut all);
            d.told.append(&mut told);
        });
    }

    /// The app's own files, by the number of the view. They are asked for on any thread.
    static SERVED: LazyLock<Mutex<HashMap<String, Serve>>> = LazyLock::new(Mutex::default);

    fn served() -> std::sync::MutexGuard<'static, HashMap<String, Serve>> {
        SERVED.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Where the app's own files are. Windows can't give them a kind of address of their own.
    const OWN: &str = if cfg!(windows) { "http://app.page/" } else { "app://page/" };

    /// Whether a view shows the app's own files.
    fn own(n: u64) -> bool {
        at_desk(n, |d| d.web.served.is_some()) == Some(true)
    }

    /// An address as apps know it: that of the app's own files is the same everywhere. In a view without them it is a website, which
    /// anyone may have.
    pub(super) fn named(url: String, own: bool) -> String {
        match url.strip_prefix(OWN) {
            Some(path) if own && cfg!(windows) => format!("app://page/{path}"),
            _ => url,
        }
    }

    /// The path of one of the app's own files: without what an address adds, and never one that goes up.
    pub(super) fn path(asked: &str) -> Option<String> {
        let (mut out, mut rest) = (Vec::new(), asked.trim_start_matches('/').bytes());
        while let Some(b) = rest.next() {
            out.push(if b == b'%' {
                let digit = |b: u8| char::from(b).to_digit(16);
                (digit(rest.next()?)? * 16 + digit(rest.next()?)?) as u8
            } else {
                b
            });
        }
        let path = String::from_utf8(out).ok()?;
        let up = path.starts_with('/') || path.contains(['\\', '\0', ':']) || path.split('/').any(|p| p == "..");
        (!up).then_some(path)
    }

    /// Gives a page one of the app's own files.
    fn serve(id: &str, asked: &str) -> wry::http::Response<std::borrow::Cow<'static, [u8]>> {
        // The app's own code runs without the lock.
        let from = served().get(id).cloned();
        let file = from.zip(path(asked)).and_then(|(serve, path)| serve(&path));
        let (status, (bytes, kind)) = file.map_or((404, (Vec::new(), "text/plain".to_owned())), |f| (200, f));
        let answer = wry::http::Response::builder().status(status).header("Content-Type", kind).header("X-Content-Type-Options", "nosniff");
        answer.body(bytes.into()).unwrap_or_default()
    }

    /// The body of a function around a script, which gives back text whatever the script gives.
    fn body(script: &str) -> String {
        format!("const it = await (async () => {{\n{script}\n}})(); return typeof it === \"string\" ? it : JSON.stringify(it) ?? \"\";")
    }

    /// The address as browsers write it, when it is one the app may give.
    pub(super) fn address(url: &str) -> Result<String, String> {
        let parsed = url::Url::parse(url).map_err(|e| format!("{url:?} is no web address: {e}."))?;
        if matches!(parsed.scheme(), "http" | "https") {
            Ok(parsed.into())
        } else {
            Err(format!("{url:?} is no web address: it has to begin with https:// or http://."))
        }
    }

    const PAST: &str =
        "macOS doesn't send addresses made of numbers, or this computer's own names, through a proxy. Behind one they are blocked.";

    /// Whether the system would go to this address past a proxy.
    pub(super) fn past_proxy(url: &str) -> bool {
        if !cfg!(target_os = "macos") {
            return false;
        }
        match url::Url::parse(url).ok().as_ref().and_then(|u| u.host()) {
            Some(url::Host::Domain(name)) => {
                let name = name.trim_end_matches('.');
                name == "localhost" || name.ends_with(".localhost")
            }
            Some(_) => true,
            None => false,
        }
    }

    /// What an app is told when the proxy refuses its name and password, on each system.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    const NOT_TAKEN: &str = "The proxy doesn't take this name and password.";
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    const WANTED: &str = "The proxy wants a name and a password.";

    /// The page couldn't get where it was going.
    fn unreachable(n: u64, url: Option<String>, why: Unreached) {
        at_desk(n, |d| {
            d.stopped = true;
            let url = named(url.unwrap_or_else(|| d.going.clone()), d.web.served.is_some());
            d.told.push(WebEvent::Unreachable { url, why });
        });
    }

    /// Why, as an app is told.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn why_of(why: Trouble) -> Unreached {
        match why {
            Trouble::NoSuchName => Unreached::NoSuchName,
            Trouble::Refused => Unreached::Refused,
            Trouble::TimedOut => Unreached::TimedOut,
            Trouble::Certificate => Unreached::Certificate,
            Trouble::Offline => Unreached::Offline,
            #[cfg(target_os = "windows")]
            Trouble::Proxy => Unreached::Other(WANTED.into()),
            #[cfg(target_os = "macos")]
            Trouble::SignIn(words) => Unreached::Other(words),
            Trouble::Other(words) => Unreached::Other(words),
        }
    }

    /// Whether this address is the app's own, or one that it gave.
    fn known(n: u64, url: &str) -> bool {
        matches!(url, "about:blank" | "about:srcdoc")
            || at_desk(n, |d| d.given.as_deref() == Some(url) || url.starts_with(OWN) && d.web.served.is_some()) == Some(true)
    }

    /// Whether a page may go to an address. The app's own pages are at `about:blank`.
    fn goes(n: u64, url: String) -> bool {
        at_desk(n, |d| {
            if url.starts_with("data:text/html") && std::mem::take(&mut d.own) {
                d.given = Some(url.clone());
            }
        });
        let frame = at_desk(n, |d| {
            if !d.frame {
                (d.stopped, d.going) = (false, url.clone());
            }
            d.frame
        });
        if known(n, &url) {
            return true;
        }
        let what = if frame == Some(true) { WebAsk::Frame } else { WebAsk::Go };
        if past_proxy(&url) && at_desk(n, |d| d.web.through.is_some()) == Some(true) {
            tell(n, WebEvent::Refused(what(url)));
            return false;
        }
        #[cfg(target_os = "linux")]
        return linux::goes(n, url);
        #[cfg(not(target_os = "linux"))]
        ask(n, what(url))
    }

    /// The name of a file, from what a website calls it: without the folders in it, and nothing that would hide it.
    pub(super) fn file_name(suggested: &str) -> String {
        let last = suggested.rsplit(['/', '\\']).next().unwrap_or_default();
        let name: String = last.chars().map(|c| if c.is_control() || r#"<>:"|?*"#.contains(c) { '_' } else { c }).collect();
        // Windows leaves out dots and spaces at the end, and then it would be another name.
        let name = name.trim_start_matches(['.', ' ']).trim_end_matches(['.', ' ']);
        if name.is_empty() { "download".into() } else { name.into() }
    }

    /// Where a download goes by itself: into the folder for them, and never over another file.
    pub(super) fn free(folder: &Path, name: &str, exists: impl Fn(&Path) -> bool) -> Option<PathBuf> {
        let (stem, end) = name.split_once('.').map_or((name, String::new()), |(s, e)| (s, format!(".{e}")));
        let names = std::iter::once(name.to_owned()).chain((1..1000).map(|i| format!("{stem} ({i}){end}")));
        names.map(|n| folder.join(n)).find(|p| !exists(p))
    }

    /// Text as a string of JavaScript.
    pub(super) fn quoted(text: &str) -> String {
        let mut out = String::from("\"");
        for c in text.chars() {
            match c {
                '"' | '\\' | '<' | '\u{2028}' | '\u{2029}' => out.push_str(&format!("\\u{:04x}", c as u32)),
                c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            }
        }
        out.push('"');
        out
    }

    /// The website of a cookie, as all systems write it: with a dot in front when it is also for those below.
    fn site(c: &Cookie) -> String {
        format!("{}{}", if c.below { "." } else { "" }, c.site)
    }

    /// Sixteen bytes that stand for a name, the same every time.
    pub(super) fn number(name: &str) -> [u8; 16] {
        // FNV-1a, which is written down and won't change as the one in the standard library may.
        let hash = name.bytes().fold(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d_u128, |h, b| {
            (h ^ u128::from(b)).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b)
        });
        let mut out = hash.to_be_bytes();
        // Marked as made from a name.
        out[6] = (out[6] & 0x0f) | 0x80;
        out[8] = (out[8] & 0x3f) | 0x80;
        out
    }

    /// The same for a profile. A folder is never the same as a name.
    #[cfg(target_os = "macos")]
    pub(super) fn profile_number(profile: &Profile) -> [u8; 16] {
        match profile {
            Profile::Throwaway => number(""),
            Profile::Named(name) => number(name),
            Profile::In(folder) => number(&format!("in {}", folder.display())),
        }
    }

    /// Where a profile is kept, if that is known, or why it can't be.
    fn kept(profile: &Profile) -> Result<Option<PathBuf>, String> {
        if let Profile::In(folder) = profile
            && !folder.is_absolute()
        {
            return Err(format!("A profile needs the whole path of its folder, not {}.", folder.display()));
        }
        #[cfg(target_os = "macos")]
        {
            // Older ones have no profiles of their own, and would put it with all others.
            if objc2::available!(macos = 14.0) { Ok(None) } else { Err("Profiles are kept from macOS 14 on.".into()) }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let folder = folder(profile).ok_or("There is no folder for the data of apps.")?;
            // The web view itself wouldn't say that it can't write there.
            let trial = folder.join(format!("trial-{}", std::process::id()));
            let there =
                std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&trial, "")).and_then(|()| std::fs::remove_file(&trial));
            there.map_err(|e| format!("The profile can't be kept in {}: {e}.", folder.display()))?;
            Ok(Some(folder))
        }
    }

    struct Shown {
        id: u64,
        /// The number of its desk.
        n: u64,
        /// The extensions know of it for as long as it is there.
        #[cfg(target_os = "macos")]
        _opened: Option<everglass_macos::Opened>,
        /// Dropped before the box it is in. On Linux it stays a moment longer, until its page is gone.
        view: Rc<WebView>,
        #[cfg(target_os = "macos")]
        room: everglass_macos::Room,
        /// The extensions of its profile, when it was made for some.
        #[cfg(target_os = "macos")]
        extensions: Option<Rc<everglass_macos::Extensions>>,
        #[cfg(target_os = "windows")]
        steer: everglass_windows::Page,
        /// The number the app's window has in X11.
        #[cfg(target_os = "linux")]
        around: u32,
        /// Its way to the proxy, and how much trouble there had been before it was told of any.
        #[cfg(target_os = "linux")]
        relay: Option<(Relay, u64)>,
        page: Page,
        kind: Kind,
        /// Its profile was to be kept, but can't be.
        forgets: bool,
        at: WebAt,
        /// What the page is told once it is no longer busy.
        waiting: VecDeque<WebDo>,
        /// Where it was put, and which part of that can be seen.
        placed: Option<(Rect, Rect)>,
        /// How many times larger the app shows everything, and how many times larger than that this page is.
        zoom: (f64, f64),
        visible: bool,
        /// Its first page was asked for.
        begun: bool,
        /// The extensions its profile was given, once it was.
        extended: Option<Option<Vec<Extension>>>,
        /// Whether the system has it in the window, seen or not.
        there: bool,
        /// Whether the app and the page had the keyboard on it when last looked.
        keyboard: (bool, bool),
    }

    /// What only another view can have otherwise: its profile, messages, what runs before, whether there are files, its proxy,
    /// and whether there may be extensions.
    type Kind = (Profile, bool, Option<std::sync::Arc<str>>, bool, Option<Through>, bool);

    fn kind(web: &Web) -> Kind {
        (web.profile.clone(), web.messages, web.before.clone(), web.served.is_some(), web.through.clone(), web.extensions.is_some())
    }

    impl Drop for Shown {
        fn drop(&mut self) {
            served().remove(&self.n.to_string());
            #[cfg(target_os = "linux")]
            linux::forget(self.n);
            #[cfg(target_os = "macos")]
            let page = self.room.empty();
            // What waits there is answered as it goes, once the desks are free.
            let desk = DESKS.with_borrow_mut(|d| d.remove(&self.n));
            drop(desk);
            #[cfg(target_os = "linux")]
            let page = (self.kind.0 != Profile::Throwaway).then(|| linux::Leaving::new(&self.view, self.around));
            #[cfg(not(windows))]
            if let Some(page) = page.filter(|_| self.kind.0 != Profile::Throwaway) {
                let left = Left { profile: self.kind.0.clone(), through: self.kind.4.clone(), page, since: Instant::now() };
                LEFT.with_borrow_mut(|all| all.push(left));
            }
        }
    }

    /// A page that was closed and may not be gone yet.
    #[cfg(not(windows))]
    struct Left {
        profile: Profile,
        through: Option<Through>,
        #[cfg(target_os = "macos")]
        page: everglass_macos::Leaving,
        #[cfg(target_os = "linux")]
        page: linux::Leaving,
        since: Instant,
    }

    #[cfg(not(windows))]
    thread_local!(static LEFT: RefCell<Vec<Left>> = RefCell::default());

    /// Whether a page of this profile that had another proxy, or none, is still going. But for Windows, a profile has one
    /// proxy for all that its pages ask for, from the moment it is set. So what such a page still asked for would go through the new
    /// one.
    #[cfg(not(windows))]
    fn still_going(profile: &Profile, through: &Through) -> bool {
        LEFT.with_borrow(|all| all.iter().any(|l| l.profile == *profile && l.through.as_ref() != Some(through)))
    }

    /// Lets go of the pages that are gone, and of one that hangs. That is long after a view gave up waiting for it.
    #[cfg(not(windows))]
    fn let_go() {
        let gone = |l: &mut Left| l.page.gone() || l.since.elapsed() > Again::LONGEST * 6;
        let gone: Vec<_> = LEFT.with_borrow_mut(|all| all.extract_if(.., gone).collect());
        drop(gone);
    }

    /// The web views of a window.
    #[derive(Default)]
    pub struct Webs {
        shown: Vec<Shown>,
        /// Elements whose view can't be made, so that it isn't tried again and again.
        failed: Vec<u64>,
        /// Elements whose view can't be made yet, as their profile is still in use with another proxy.
        later: Vec<Later>,
        /// Where pages were seen when it was last asked.
        lay: Vec<Rect>,
        /// The number of its window in X11.
        #[cfg(target_os = "linux")]
        around: Option<u32>,
    }

    /// Why there is no view.
    struct Refused {
        why: String,
        /// Its profile is still in use with another proxy, which ends by itself. On Windows the browser with it still runs, also
        /// that of a program that was ended. Elsewhere a page that was closed isn't gone yet.
        in_use: bool,
    }

    impl<T: Into<String>> From<T> for Refused {
        fn from(why: T) -> Self {
            Self { why: why.into(), in_use: false }
        }
    }

    /// A view that is made later.
    struct Later {
        id: u64,
        kind: Kind,
        again: Again,
        /// What the page is told once it is there.
        waiting: VecDeque<WebDo>,
    }

    /// When something is tried again that didn't work since then.
    #[derive(Clone, Copy, Debug)]
    pub(super) struct Again {
        since: Instant,
        pub(super) at: Instant,
        step: Duration,
    }

    impl Again {
        /// How long it is tried.
        pub(super) const LONGEST: Duration = Duration::from_secs(10);

        /// The first step and the longest. On Windows each try leaves an empty window behind in the app's own until that closes, so
        /// there are only few. Elsewhere a try only looks whether a page is gone.
        const STEPS: [Duration; 2] =
            if cfg!(windows) { [Duration::from_millis(100), Duration::from_secs(1)] } else { [Duration::from_millis(30); 2] };

        /// The next time after one that didn't work, or nothing when that was long enough. The first come quickly.
        pub(super) fn after(before: Option<Self>, now: Instant) -> Option<Self> {
            let since = before.map_or(now, |b| b.since);
            let step = before.map_or(Self::STEPS[0], |b| (b.step * 2).min(Self::STEPS[1]));
            (now.duration_since(since) < Self::LONGEST).then(|| Self { since, at: now + step, step })
        }
    }

    thread_local! {
        /// Windows that pages opened, until the app shows them.
        static OPENED: RefCell<Vec<Opened>> = RefCell::default();
    }

    struct Opened {
        /// The window of the app that it is in.
        within: WindowId,
        since: Instant,
        /// The number of the view that opened it. It goes with that one.
        by: u64,
        shown: Shown,
    }

    /// How long a window that a page opened waits for the app to show it.
    const WAITS: Duration = Duration::from_secs(10);

    /// Opens a window for a page, when the app allows it. No one sees it until the app shows it.
    fn open(n: u64, url: String, what: NewWindowFeatures, window: &Arc<Window>) -> NewWindowResponse {
        #[cfg(target_os = "windows")]
        if at_desk(n, |d| d.pressed.pop_front()).flatten() != Some(true) {
            return NewWindowResponse::Deny;
        }
        let url = named(url, own(n));
        if !ask(n, WebAsk::Window(url.clone())) {
            return NewWindowResponse::Deny;
        }
        let Some(mut web) = at_desk(n, |d| d.web.clone()) else { return NewWindowResponse::Deny };
        web.page = Page::Opened(0);
        let size = what.size.map(|s| everglass_core::Size::new(s.width.clamp(100.0, 4000.0), s.height.clamp(100.0, 4000.0)));
        web.unseen = Some(size.unwrap_or(everglass_core::Size::new(800.0, 600.0)));
        let mut wanted = Wanted { id: 0, web, place: Rect::ZERO, seen: Rect::ZERO, covered: true, focused: false };
        let mut shown = match Shown::new(&wanted, window, Some(what.opener)) {
            Ok(s) => s,
            Err(why) => {
                tell(n, WebEvent::Failed(why.why));
                return NewWindowResponse::Deny;
            }
        };
        wanted.web.page = Page::Opened(shown.n);
        shown.page = wanted.web.page.clone();
        shown.become_like(&wanted, app_zoom(n));
        #[cfg(target_os = "macos")]
        let webview = objc2::rc::Retained::into_super(wry::WebViewExtMacOS::webview(&*shown.view));
        #[cfg(target_os = "linux")]
        let webview = wry::WebViewExtUnix::webview(&*shown.view);
        #[cfg(target_os = "windows")]
        let webview = wry::WebViewExtWindows::webview(&*shown.view);
        tell(n, WebEvent::Window { id: shown.n, url });
        OPENED.with_borrow_mut(|o| o.push(Opened { within: window.id(), since: Instant::now(), by: n, shown }));
        NewWindowResponse::Create { webview }
    }

    /// When a window that a page opened has waited long enough, or the app is told how far a download is.
    pub fn late() -> Option<Instant> {
        let loads = DESKS.with_borrow(|d| {
            let all = d.values().flat_map(|d| &d.loads).filter(|l| l.due.is_none());
            all.map(|l| l.told.map_or_else(Instant::now, |(at, _)| at) + STEP).min()
        });
        OPENED.with_borrow(|o| o.iter().map(|o| o.since + WAITS).min()).into_iter().chain(loads).min()
    }

    /// How many times larger the app shows this page, for one that it opens.
    fn app_zoom(n: u64) -> f64 {
        at_desk(n, |d| d.zoom).unwrap_or(1.0)
    }

    /// Closes pages in here, so that they end at once. macOS otherwise keeps what it was handed until the next event, and an app
    /// that no one touches gets none: the page would go on asking for things.
    fn at_once(close: impl FnOnce()) {
        #[cfg(target_os = "macos")]
        objc2::rc::autoreleasepool(|_| close());
        #[cfg(not(target_os = "macos"))]
        close();
    }

    impl Webs {
        /// Makes, moves and closes views as the app says, and tells it what happened in them. True when it was told something,
        /// or when a view has to be tried again.
        pub fn follow(&mut self, app: &mut dyn Drive, window: &Arc<Window>, now: f64) -> bool {
            #[cfg(target_os = "linux")]
            {
                self.around = Some(linux::number(window));
                linux::turn(!self.shown.is_empty() || LEFT.with_borrow(|l| !l.is_empty()));
            }
            let wanted = app.web_views();
            let zoom = app.env().zoom;
            self.failed.retain(|id| wanted.iter().any(|w| w.id == *id));
            // What another view was to be told isn't for this one.
            self.later.retain(|l| wanted.iter().any(|w| w.id == l.id && l.kind == kind(&w.web)));
            at_once(|| self.shown.retain(|s| wanted.iter().any(|w| w.id == s.id && s.is(&w.web))));
            #[cfg(not(windows))]
            let_go();
            let mut told = false;
            for w in &wanted {
                if self.failed.contains(&w.id) {
                    continue;
                }
                match self.shown.iter_mut().find(|s| s.id == w.id) {
                    Some(s) => s.become_like(w, zoom),
                    None => {
                        let before = self.later.iter().position(|l| l.id == w.id);
                        if before.is_some_and(|i| self.later[i].again.at > Instant::now()) {
                            continue;
                        }
                        let before = before.map(|i| self.later.remove(i));
                        let again = before.as_ref().map(|l| l.again);
                        let waiting = before.map(|l| l.waiting).unwrap_or_default();
                        match Shown::of(w, window) {
                            Ok(mut s) => {
                                s.waiting = waiting;
                                // Placed first, so that the page finds itself in its size.
                                s.become_like(w, zoom);
                                self.shown.push(s);
                            }
                            Err(no) => {
                                match Again::after(again, Instant::now()).filter(|_| no.in_use) {
                                    Some(again) => self.later.push(Later { id: w.id, kind: kind(&w.web), again, waiting }),
                                    None => {
                                        self.failed.push(w.id);
                                        app.web_told(w.id, WebEvent::Failed(no.why));
                                    }
                                }
                                told = true;
                            }
                        }
                    }
                }
            }
            for (id, what) in app.take_web() {
                if let Some(s) = self.shown.iter_mut().find(|s| s.id == id) {
                    s.waiting.push_back(what);
                } else if let Some(l) = self.later.iter_mut().find(|l| l.id == id) {
                    l.waiting.push_back(what);
                }
            }
            self.shown.iter_mut().for_each(Shown::go_on);
            // Closing a page may call back, so it is done once the others can be had again.
            let gone = |o: &mut Opened| o.since.elapsed() >= WAITS || at_desk(o.by, |_| ()).is_none();
            let late: Vec<_> = OPENED.with_borrow_mut(|o| o.extract_if(.., gone).collect());
            at_once(|| drop(late));
            for s in &mut self.shown {
                told |= s.tell(app, now);
            }
            told
        }

        /// The user pressed on what the app draws, so the keyboard is the app's again. macOS sees to that itself.
        pub fn pressed(&mut self) {
            #[cfg(not(target_os = "macos"))]
            for s in &mut self.shown {
                _ = s.view.focus_parent();
                s.keyboard.1 = false;
            }
        }

        /// Whether the pages need a look every few milliseconds: on Linux they have a loop of their own.
        pub fn busy(&self) -> bool {
            #[cfg(target_os = "linux")]
            return !self.shown.is_empty() || LEFT.with_borrow(|l| !l.is_empty());
            #[cfg(not(target_os = "linux"))]
            false
        }

        /// When a view that couldn't be made yet is tried again.
        pub fn again(&self) -> Option<Instant> {
            self.later.iter().map(|l| l.again.at).min()
        }

        /// Whether a page left a place since the last time, and what the window showed there is gone. X11 keeps nothing of
        /// what is behind a window, and doesn't say that it has to be drawn again.
        pub fn bared(&mut self) -> bool {
            let lie: Vec<Rect> = self.shown.iter().filter(|s| s.visible).filter_map(|s| Some(s.placed?.1)).collect();
            let left = self.lay.iter().any(|was| !lie.contains(was));
            self.lay = lie;
            #[cfg(target_os = "linux")]
            if left {
                linux::settle();
            }
            left && cfg!(target_os = "linux")
        }
    }

    /// A page that is on its way out must not outlive the window it is in.
    #[cfg(target_os = "linux")]
    impl Drop for Webs {
        fn drop(&mut self) {
            let windows: Vec<u32> = self.shown.iter().map(|s| s.around).chain(self.around).collect();
            self.shown.clear();
            LEFT.with_borrow_mut(|all| all.iter_mut().filter(|l| windows.contains(&l.page.around)).for_each(|l| l.page.close()));
        }
    }

    impl Shown {
        /// Whether this is the view for it. One that a page opened can't become another.
        fn is(&self, web: &Web) -> bool {
            match web.page {
                Page::Opened(n) => self.n == n,
                _ => self.kind == kind(web) && !matches!(self.page, Page::Opened(_)),
            }
        }

        /// The view that a page opened, or a new one.
        fn of(w: &Wanted, window: &Arc<Window>) -> Result<Self, Refused> {
            let Page::Opened(n) = w.web.page else { return Self::new(w, window, None) };
            let mine = |o: &Opened| o.within == window.id() && o.shown.n == n;
            let it = OPENED.with_borrow_mut(|all| all.iter().position(mine).map(|i| all.remove(i).shown));
            let mut it = it.ok_or("This window isn't there any more, or it was opened in another window of the app.")?;
            it.id = w.id;
            Ok(it)
        }

        /// A new view, or the one for a window that a page opens.
        fn new(w: &Wanted, window: &Arc<Window>, from: Option<NewWindowOpener>) -> Result<Self, Refused> {
            #[cfg(not(windows))]
            if let Some(through) = w.web.through.as_ref().filter(|t| from.is_none() && still_going(&w.web.profile, t)) {
                let why = format!("A page of this profile that didn't go through {}:{} is still open.", through.host, through.port);
                return Err(Refused { why, in_use: true });
            }
            thread_local!(static NEXT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });
            let n = NEXT.replace(NEXT.get() + 1);
            // One that can't be kept is a throwaway one from here on.
            let kept = (w.web.profile != Profile::Throwaway).then(|| kept(&w.web.profile));
            let mut real = w.clone();
            let forgets = matches!(kept, Some(Err(_)));
            if forgets {
                real.web.profile = Profile::Throwaway;
            }
            let (asked, w) = (kind(&w.web), &real);
            let web = &w.web;
            let desk = Desk {
                web: web.clone(),
                zoom: 1.0,
                given: None,
                told: kept.map(WebEvent::Kept).into_iter().collect(),
                own: false,
                stopped: false,
                going: String::new(),
                frame: false,
                #[cfg(target_os = "linux")]
                unsure: Vec::new(),
                loading: false,
                #[cfg(target_os = "macos")]
                held: web.through.is_some() && from.is_none(),
                busy: false,
                keeping: false,
                #[cfg(target_os = "windows")]
                pressed: VecDeque::new(),
                loads: Vec::new(),
                asks: Vec::new(),
            };
            DESKS.with_borrow_mut(|d| d.insert(n, desk));
            let mut made = Self::make(w, window, n, from).inspect_err(|_| {
                served().remove(&n.to_string());
                DESKS.with_borrow_mut(|d| d.remove(&n));
            })?;
            (made.kind, made.forgets) = (asked, forgets);
            Ok(made)
        }

        #[cfg(target_os = "macos")]
        fn make(w: &Wanted, window: &Arc<Window>, n: u64, from: Option<NewWindowOpener>) -> Result<Self, Refused> {
            Self::build(WebViewBuilder::new(), w, window, n, from)
        }

        #[cfg(not(target_os = "macos"))]
        fn make(w: &Wanted, window: &Arc<Window>, n: u64, from: Option<NewWindowOpener>) -> Result<Self, Refused> {
            #[cfg(target_os = "linux")]
            linux::start(window)?;
            KEPT.with_borrow_mut(|kept| {
                // On Windows the browser of a folder is started once, with its proxy. Views that keep nothing get another one.
                let apart = cfg!(windows) && w.web.profile == Profile::Throwaway;
                let which = (w.web.profile.clone(), w.web.through.clone().filter(|_| apart));
                let new = !kept.contains_key(&which);
                let others = kept.keys().filter(|k| k.0 == which.0 && k.1.is_some()).count();
                let context = kept.entry(which).or_insert_with_key(|(profile, through)| {
                    let own = folder(profile);
                    WebContext::new(if through.is_some() { own.map(|f| f.with_extension(format!("proxy{others}"))) } else { own })
                });
                let builder = WebViewBuilder::new_with_web_context(context);
                // On Linux the views of a profile share this too, and it can be said only once.
                let builder = if new && cfg!(target_os = "linux") { with_files(builder) } else { builder };
                Self::build(builder, w, window, n, from)
            })
        }

        fn build(
            builder: WebViewBuilder<'_>,
            w: &Wanted,
            window: &Arc<Window>,
            n: u64,
            from: Option<NewWindowOpener>,
        ) -> Result<Self, Refused> {
            let opened = from.is_some();
            #[cfg(target_os = "windows")]
            let builder = match &from {
                Some(from) => wry::WebViewBuilderExtWindows::with_environment(builder, from.environment.clone()),
                None => builder,
            };
            #[cfg(target_os = "linux")]
            let builder = match &from {
                Some(from) => wry::WebViewBuilderExtUnix::with_related_view(builder, from.webview.clone()),
                None => builder,
            };
            let around = window.clone();
            #[cfg(target_os = "windows")]
            let builder = {
                use wry::WebViewBuilderExtWindows;
                // The same for all views of a profile, as they share a browser. Behind a proxy not even those it had may run.
                let extensions = w.web.profile != Profile::Throwaway && w.web.through.is_none();
                builder.with_additional_browser_args(options(w.web.through.as_ref())?).with_browser_extensions_enabled(extensions)
            };
            #[cfg(target_os = "linux")]
            let relay = w.web.through.as_ref().map(relay_to).transpose()?;
            #[cfg(target_os = "linux")]
            let builder = match &relay {
                Some(r) => {
                    let (host, port) = r.address();
                    builder.with_proxy_config(wry::ProxyConfig::Socks5(wry::ProxyEndpoint { host, port }))
                }
                None => builder,
            };
            let builder = builder
                .with_visible(false)
                .with_focused(false)
                .with_devtools(false)
                .with_autoplay(false)
                .with_navigation_handler(move |url| goes(n, url))
                .with_new_window_req_handler(move |url, what| open(n, url, what, &around))
                .with_document_title_changed_handler(move |title| tell(n, WebEvent::Title(title)))
                .with_on_page_load_handler(move |event, url| {
                    // On each system this is when the new page takes the place of the old one, not when it is asked for.
                    if matches!(event, PageLoadEvent::Started) {
                        forget_asks(n);
                        tell(n, WebEvent::Arrived(named(url, own(n))));
                    }
                    at_desk(n, |d| {
                        d.loading = matches!(event, PageLoadEvent::Started);
                        // Windows says it apart, with how it ended.
                        if !d.loading && !std::mem::take(&mut d.stopped) && !cfg!(windows) {
                            d.told.push(WebEvent::Loaded);
                        }
                    });
                });
            // Permissions are answered by our own part of each system, which can wait. On macOS this says that there is one, and is a
            // no for whatever would come past it. Elsewhere it would answer first.
            #[cfg(target_os = "macos")]
            let builder = builder.with_permission_handler(|_| wry::PermissionResponse::Deny);
            // The same for downloads, but the web view crate allows every one when it isn't told otherwise. On Windows our own part
            // comes after this no, and lifts it when the app says yes. On Linux only the first answer counts, so it is given here.
            #[cfg(not(target_os = "linux"))]
            let builder = builder.with_download_started_handler(|_, _| false);
            #[cfg(target_os = "linux")]
            let builder = builder.with_download_started_handler(|_, to| linux::decides(to));
            let builder = if w.web.messages {
                builder.with_ipc_handler(move |r| {
                    tell(n, WebEvent::Message { from: named(r.uri().to_string(), own(n)), text: r.body().clone() });
                })
            } else {
                builder
            };
            let name = n.to_string();
            let builder = match &w.web.served {
                Some(files) => {
                    served().insert(name.clone(), files.clone());
                    if cfg!(target_os = "linux") { builder } else { with_files(builder) }
                }
                None => builder,
            };
            let builder = match &w.web.before {
                Some(script) => builder.with_initialization_script_for_main_only(&**script, true),
                None => builder,
            };
            // macOS would stop a page that is not seen for some minutes.
            let builder = match w.web.unseen {
                Some(_) => builder.with_background_throttling(wry::BackgroundThrottlingPolicy::Disabled),
                None => builder,
            };
            let builder = keep(builder.with_id(&name), &w.web.profile);
            #[cfg(target_os = "macos")]
            let builder =
                wry::WebViewBuilderExtDarwin::with_on_web_content_process_terminate_handler(builder, move || tell(n, WebEvent::Gone));
            #[cfg(target_os = "macos")]
            let extensions = extended(&w.web);
            #[cfg(target_os = "macos")]
            let builder = match (&extensions, objc2::MainThreadMarker::new()) {
                _ if let Some(from) = from => wry::WebViewBuilderExtMacos::with_webview_configuration(builder, from.target_configuration),
                (Some(all), Some(main)) => wry::WebViewBuilderExtMacos::with_webview_configuration(builder, all.configuration(main)),
                _ => builder,
            };
            #[cfg(target_os = "macos")]
            let room = objc2::MainThreadMarker::new()
                .and_then(|main| everglass_macos::Room::new(main, window))
                .ok_or("There is no window to show a web page in.")?;
            #[cfg(target_os = "macos")]
            let view = builder.build_as_child(&room);
            #[cfg(not(target_os = "macos"))]
            let view = builder.build_as_child(window);
            let view = view.map_err(|e| {
                #[cfg(target_os = "windows")]
                let in_use = matches!(&e, wry::Error::WebView2Error(e) if everglass_windows::in_use(e));
                #[cfg(not(target_os = "windows"))]
                let in_use = false;
                Refused { why: format!("The system's web view could not be started: {e}."), in_use }
            })?;
            #[cfg(target_os = "macos")]
            if let Some(main) = objc2::MainThreadMarker::new() {
                // Whether there is a proxy, and whether it is given a name and a password.
                let signs = w.web.through.as_ref().map(|t| t.sign_in.is_some());
                let watcher = everglass_macos::Watcher {
                    before: Box::new(move |frame| _ = at_desk(n, |d| d.frame = frame)),
                    failed: Box::new(move |url, why| match (why, signs) {
                        (Trouble::SignIn(_), Some(true)) => {
                            // Or it would count as loaded.
                            at_desk(n, |d| d.stopped = true);
                            tell(n, WebEvent::Failed(NOT_TAKEN.into()));
                        }
                        (Trouble::SignIn(_), Some(false)) => unreachable(n, url, Unreached::Other(WANTED.into())),
                        (why, _) => unreachable(n, url, why_of(why)),
                    }),
                    closed: Box::new(move || tell(n, WebEvent::Closed)),
                    wants: Box::new(move |w| {
                        let what = [(w.camera, WebAsk::Camera), (w.microphone, WebAsk::Microphone)];
                        wants(n, what.into_iter().filter_map(|(yes, ask)| yes.then_some(ask)).collect(), &w.from, w.answer);
                    }),
                    began: Box::new(move |l| {
                        began(n, Load { url: l.url, name: l.name, size: l.size, answer: l.answer, far: l.far, stop: l.stop })
                    }),
                };
                room.watch(main, watcher)?;
            }
            #[cfg(target_os = "macos")]
            match (&w.web.through, objc2::MainThreadMarker::new()) {
                // It has the data of the page that opened it, and with that the proxy. It goes on at once.
                (Some(_), Some(main)) if opened => room.close_ways_around(main, move |done| {
                    if let Err(why) = done {
                        tell(n, WebEvent::Failed(why));
                    }
                })?,
                (Some(t), _) => go_through(&room, &w.web.profile, t, n)?,
                _ => {}
            }
            #[cfg(target_os = "windows")]
            let steer = everglass_windows::Page::new(wry::WebViewExtWindows::webview(&view));
            #[cfg(target_os = "windows")]
            {
                let frame = move |url| {
                    at_desk(n, |d| d.frame = true);
                    let yes = goes(n, url);
                    at_desk(n, |d| d.frame = false);
                    yes
                };
                let signs = w.web.through.as_ref().is_some_and(|t| t.sign_in.is_some());
                let ended = move || -> Box<dyn FnOnce(Option<Trouble>)> {
                    let going = at_desk(n, |d| d.going.clone()).unwrap_or_default();
                    // A download ends the way of the page as well.
                    let load = at_desk(n, |d| d.loads.iter().any(|l| l.url == going)) == Some(true);
                    Box::new(move |why| match why {
                        Some(_) if load => {}
                        // It is being answered, and the page comes by itself then.
                        Some(Trouble::Proxy) if signs => {}
                        Some(why) => unreachable(n, Some(going), why_of(why)),
                        None => tell(n, WebEvent::Loaded),
                    })
                };
                steer.watch(
                    move |yes| _ = at_desk(n, |d| d.pressed.push_back(yes)),
                    frame,
                    ended,
                    move || tell(n, WebEvent::Gone),
                    move || tell(n, WebEvent::Closed),
                )?;
                let asks = move |w: everglass_windows::Wants| {
                    use everglass_windows::Need;
                    let what = match w.what {
                        Need::Camera => WebAsk::Camera,
                        Need::Microphone => WebAsk::Microphone,
                        Need::Location => WebAsk::Location,
                        Need::Notifications => WebAsk::Notifications,
                        Need::Clipboard => WebAsk::Clipboard,
                        Need::Other(name) => WebAsk::Other(name.into()),
                    };
                    wants(n, vec![what], &w.from, w.answer);
                };
                let loads = move |l: everglass_windows::Load| {
                    began(n, Load { url: l.url, name: l.name, size: l.size, answer: l.answer, far: l.far, stop: l.stop })
                };
                steer.ask_first(asks, loads)?;
                steer.no_dialogs()?;
            }
            #[cfg(target_os = "windows")]
            if let Some((t, (name, password))) = w.web.through.as_ref().and_then(|t| Some((t, t.sign_in.as_ref()?))) {
                steer.sign_in(&t.host, t.port, name, password, move || {
                    tell(n, WebEvent::Failed(NOT_TAKEN.into()));
                })?;
            }
            #[cfg(target_os = "linux")]
            linux::listen(&wry::WebViewExtUnix::webview(&view), n, w.web.through.is_some());
            Ok(Self {
                id: w.id,
                n,
                #[cfg(target_os = "macos")]
                _opened: extensions.as_ref().zip(objc2::MainThreadMarker::new()).and_then(|(all, main)| all.open(main, &room)),
                view: Rc::new(view),
                #[cfg(target_os = "macos")]
                room,
                #[cfg(target_os = "macos")]
                extensions,
                #[cfg(target_os = "windows")]
                steer,
                #[cfg(target_os = "linux")]
                around: linux::number(window),
                #[cfg(target_os = "linux")]
                relay: relay.map(|r| (r.clone(), r.trouble().0)),
                page: w.web.page.clone(),
                kind: kind(&w.web),
                forgets: false,
                at: WebAt::default(),
                waiting: VecDeque::new(),
                placed: None,
                zoom: (1.0, 1.0),
                visible: false,
                begun: opened,
                extended: opened.then(|| w.web.extensions.clone()),
                there: false,
                keyboard: (false, false),
            })
        }

        /// Whether nothing may be loaded yet, or ever.
        fn held(&self) -> bool {
            #[cfg(target_os = "macos")]
            return at_desk(self.n, |d| d.held).unwrap_or(true);
            #[cfg(not(target_os = "macos"))]
            false
        }

        fn load(&self) {
            match &self.page {
                Page::Url(url) => self.go(url),
                Page::Opened(_) => {}
                Page::Own(path) => {
                    at_desk(self.n, |d| (d.own, d.loading) = (false, true));
                    if let Err(e) = self.view.load_url(&format!("{OWN}{}", path.trim_start_matches('/'))) {
                        tell(self.n, WebEvent::Failed(e.to_string()));
                    }
                }
                Page::Html(html) => {
                    at_desk(self.n, |d| d.own = cfg!(windows));
                    if let Err(e) = self.view.load_html(html) {
                        tell(self.n, WebEvent::Failed(e.to_string()));
                    }
                }
            }
        }

        fn go(&self, url: &str) {
            let gone = address(url).and_then(|url| {
                if self.kind.4.is_some() && past_proxy(&url) {
                    return Err(PAST.into());
                }
                at_desk(self.n, |d| (d.given, d.own, d.loading) = (Some(url.clone()), false, true));
                self.view.load_url(&url).map_err(|e| e.to_string())
            });
            if let Err(why) = gone {
                tell(self.n, WebEvent::Failed(why));
            }
        }

        fn become_like(&mut self, w: &Wanted, zoom: f64) {
            if self.zoom.0 != zoom {
                self.zoom.0 = zoom;
                _ = self.show_zoom();
            }
            at_desk(self.n, |d| {
                d.zoom = zoom;
                d.web = match w.web.page {
                    Page::Opened(_) => w.web.clone().opened_by(&d.web),
                    _ => w.web.clone(),
                };
            });
            if self.page != w.web.page {
                self.page = w.web.page.clone();
                if self.begun {
                    self.load();
                }
            }
            // Whole points, as the system places it, so that it doesn't tremble.
            let (place, seen) = (w.place.scale_from_origin(zoom).round(), w.seen.scale_from_origin(zoom).round());
            let any = seen.width() >= 1.0 && seen.height() >= 1.0;
            let visible = !w.covered && any;
            if let Some(size) = w.web.unseen.filter(|_| !any) {
                let place = Rect::from_origin_size((0.0, 0.0), (size * zoom).round());
                if self.placed != Some((place, Rect::ZERO)) {
                    self.placed = Some((place, Rect::ZERO));
                    self.put(place, Rect::ZERO);
                }
            }
            if visible && self.placed != Some((place, seen)) {
                self.placed = Some((place, seen));
                self.put(place, seen);
            }
            // On Linux and Windows a page that goes on unseen stays in the window, beside what can be seen of it.
            let there = visible || !cfg!(target_os = "macos") && w.web.unseen.is_some();
            if (visible, there) != (self.visible, self.there) {
                self.there = there;
                self.visible = visible;
                if !visible {
                    self.give_back();
                }
                #[cfg(target_os = "macos")]
                self.room.show(visible);
                _ = self.view.set_visible(there);
                #[cfg(not(target_os = "macos"))]
                if visible {
                    self.put(place, seen);
                } else if let Some((place, _)) = self.placed.filter(|_| there) {
                    self.put(place, Rect::ZERO);
                }
            }
        }

        #[cfg(target_os = "macos")]
        fn put(&self, place: Rect, seen: Rect) {
            // What isn't seen is hidden, but a page has to have room to be drawn.
            let box_ = if seen.is_zero_area() { place } else { seen };
            self.room.place(box_.x0, box_.y0, box_.width(), box_.height());
            _ = self.view.set_bounds(bounds(place - box_.origin().to_vec2()));
        }

        /// The view has a window of the system's for itself, in the app's. Its shape is the part that can be seen: nothing is
        /// drawn or pressed outside of it.
        #[cfg(target_os = "linux")]
        fn put(&self, place: Rect, seen: Rect) {
            use gtk::prelude::WidgetExt;
            let page = wry::WebViewExtUnix::webview(&*self.view);
            // GTK lays the page out again when it is shown, in the size it asks for.
            page.set_size_request(place.width() as i32, place.height() as i32);
            // Beside the window it can't flash up while it is made ready.
            let at = if seen.is_zero_area() { place - Vec2::new(place.x1 + 10.0, 0.0) } else { place };
            _ = self.view.set_bounds(bounds(at));
            let part = if seen.is_zero_area() { Rect::ZERO } else { seen - place.origin().to_vec2() };
            linux::cut(&page, self.around, (seen != place).then_some(part));
        }

        /// Without a box that cuts it off, the page gets the part that can be seen.
        #[cfg(target_os = "windows")]
        fn put(&self, place: Rect, seen: Rect) {
            _ = self.view.set_bounds(bounds(if seen.is_zero_area() { place - Vec2::new(place.x1 + 10.0, 0.0) } else { seen }));
        }

        fn loading(&self) -> bool {
            #[cfg(target_os = "macos")]
            return self.room.loading();
            #[cfg(not(target_os = "macos"))]
            return at_desk(self.n, |d| d.loading).unwrap_or(false);
        }

        fn has_keyboard(&self) -> bool {
            #[cfg(target_os = "macos")]
            return self.room.has_keyboard();
            #[cfg(not(target_os = "macos"))]
            return self.keyboard.1;
        }

        fn give_back(&self) {
            #[cfg(target_os = "macos")]
            if self.room.has_keyboard() {
                self.room.give_back();
            }
            #[cfg(not(target_os = "macos"))]
            if self.keyboard.1 {
                _ = self.view.focus_parent();
            }
        }

        /// Does what each system has calls of its own for.
        fn steer(&self, what: WebDo) {
            let n = self.n;
            let done = self.steered(what);
            if let Err(why) = done {
                tell(n, WebEvent::Failed(why));
            }
        }

        #[cfg(target_os = "macos")]
        fn steered(&self, what: WebDo) -> Result<(), String> {
            let n = self.n;
            let main = objc2::MainThreadMarker::new().ok_or("Web pages are on the main thread.")?;
            let done = move || {
                at_desk(n, |d| d.busy = false);
            };
            match what {
                WebDo::Run { id, script } => self.room.run(main, &body(&script), move |answer| tell(n, WebEvent::Ran { id, answer })),
                WebDo::Picture(id) => {
                    let wide = self.placed.map_or(0.0, |(place, _)| place.width());
                    self.room.picture(main, move |png| {
                        let picture = png.and_then(|png| Image::decode(&png));
                        let scale = picture.as_ref().map_or(1.0, |p| if wide > 0.0 { f64::from(p.width()) / wide } else { 1.0 });
                        tell(n, WebEvent::Pictured { id, picture, scale });
                    });
                }
                WebDo::Press { x, y, clicks } => {
                    at_desk(n, |d| d.busy = true);
                    self.room.press(main, x, y, clicks, done).inspect_err(|_| done())?;
                }
                WebDo::Type(text) => self.room.write(&text)?,
                WebDo::Key(key) => {
                    use everglass_macos::Tap;
                    let tap = match key {
                        Key::Enter => Tap::Enter,
                        Key::Tab => Tap::Tab,
                        Key::Escape => Tap::Escape,
                        Key::Backspace => Tap::Backspace,
                        Key::Delete => Tap::Delete,
                        Key::Left => Tap::Left,
                        Key::Right => Tap::Right,
                        Key::Up => Tap::Up,
                        Key::Down => Tap::Down,
                        Key::Home => Tap::Home,
                        Key::End => Tap::End,
                        Key::PageUp => Tap::PageUp,
                        Key::PageDown => Tap::PageDown,
                        _ => return Err(NO_KEY.into()),
                    };
                    at_desk(n, |d| d.busy = true);
                    self.room.tap(main, tap, done).inspect_err(|_| done())?;
                }
                WebDo::Stop => self.room.stop(),
                WebDo::Find { words, back } => {
                    self.room.find(main, &words, back, move |any| tell(n, WebEvent::Found { any, matches: (!any).then_some(0) }));
                }
                // The words that were found are chosen, as if the user had done it.
                WebDo::FindStop => self.room.run(main, "getSelection().removeAllRanges(); return ''", |_| {}),
                WebDo::Mute(_) => return Err("macOS has no call that turns the sound of a page off.".into()),
                WebDo::Edit(what) => edit(&self.room, what),
                _ => {}
            }
            Ok(())
        }

        #[cfg(target_os = "linux")]
        fn steered(&self, what: WebDo) -> Result<(), String> {
            linux::steer(&wry::WebViewExtUnix::webview(&*self.view), self.n, what)
        }

        #[cfg(target_os = "windows")]
        fn steered(&self, what: WebDo) -> Result<(), String> {
            use everglass_core::Does;
            use everglass_windows::{Edit, Tap};
            let (n, page) = (self.n, &self.steer);
            let wide = self.placed.map_or(0.0, |(place, _)| place.width());
            // What it is told next waits until this is done.
            let busy = || at_desk(n, |d| d.busy = true);
            let done = move |worked: Result<(), String>| {
                at_desk(n, |d| {
                    d.busy = false;
                    d.told.extend(worked.err().map(WebEvent::Failed));
                });
            };
            match what {
                WebDo::Run { id, script } => page.run(&body(&script), move |answer| tell(n, WebEvent::Ran { id, answer })),
                WebDo::Picture(id) => page.picture(move |png| {
                    let picture = png.and_then(|png| Image::decode(&png));
                    let scale = picture.as_ref().map_or(1.0, |p| if wide > 0.0 { f64::from(p.width()) / wide } else { 1.0 });
                    tell(n, WebEvent::Pictured { id, picture, scale });
                }),
                WebDo::Press { x, y, clicks } => {
                    busy();
                    page.press(x, y, clicks, done);
                }
                WebDo::Type(text) => {
                    busy();
                    page.write(&text, done);
                }
                WebDo::Key(key) => {
                    let tap = match key {
                        Key::Enter => Tap::Enter,
                        Key::Tab => Tap::Tab,
                        Key::Escape => Tap::Escape,
                        Key::Backspace => Tap::Backspace,
                        Key::Delete => Tap::Delete,
                        Key::Left => Tap::Left,
                        Key::Right => Tap::Right,
                        Key::Up => Tap::Up,
                        Key::Down => Tap::Down,
                        Key::Home => Tap::Home,
                        Key::End => Tap::End,
                        Key::PageUp => Tap::PageUp,
                        Key::PageDown => Tap::PageDown,
                        _ => return Err(NO_KEY.into()),
                    };
                    busy();
                    page.tap(tap, done);
                }
                WebDo::Stop => self.view.evaluate_script("stop()").map_err(|e| e.to_string())?,
                WebDo::Find { words, back } => {
                    page.find(&words, back, move |many| tell(n, WebEvent::Found { any: many > 0, matches: Some(many) }))?;
                }
                WebDo::FindStop => page.find_stop()?,
                WebDo::Mute(yes) => page.mute(yes)?,
                WebDo::Edit(what) => {
                    let what = match what {
                        Does::Undo => Edit::Undo,
                        Does::Redo => Edit::Redo,
                        Does::Cut => Edit::Cut,
                        Does::Copy => Edit::Copy,
                        Does::Paste => Edit::Paste,
                        Does::PastePlain => Edit::PastePlain,
                        Does::Delete => Edit::Delete,
                        Does::SelectAll => Edit::SelectAll,
                        _ => return Ok(()),
                    };
                    busy();
                    page.edit(what, done);
                }
                _ => {}
            }
            Ok(())
        }

        /// Tells the page what waits, one after another.
        fn go_on(&mut self) {
            let keeping = |n| at_desk(n, |d| d.keeping) == Some(true);
            if self.held() || keeping(self.n) {
                return;
            }
            let wanted = at_desk(self.n, |d| d.web.extensions.clone()).flatten();
            if self.extended.as_ref() != Some(&wanted) {
                self.extended = Some(wanted.clone());
                self.extend(wanted);
                if keeping(self.n) {
                    return;
                }
            }
            if !self.begun {
                self.begun = true;
                self.load();
            }
            // Leaving a page doesn't wait for it, and an answer may be what it waits for.
            let leaves = |w: &WebDo| {
                let answers = matches!(w, WebDo::Answer { .. } | WebDo::Save { .. } | WebDo::Drop(_));
                answers || matches!(w, WebDo::Go(_) | WebDo::Back | WebDo::Forward | WebDo::Reload | WebDo::Stop)
            };
            while let Some(i) = if at_desk(self.n, |d| d.busy) == Some(true) {
                self.waiting.iter().position(leaves)
            } else {
                (!self.waiting.is_empty()).then_some(0)
            } {
                if let Some(what) = self.waiting.remove(i) {
                    self.does(what);
                }
                if keeping(self.n) {
                    return;
                }
            }
        }

        fn show_zoom(&self) -> wry::Result<()> {
            self.view.zoom(self.zoom.0 * self.zoom.1)
        }

        fn does(&mut self, what: WebDo) {
            let done = match what {
                WebDo::Go(url) => return self.go(&url),
                WebDo::Back => self.view.go_back(),
                WebDo::Forward => self.view.go_forward(),
                WebDo::Reload => self.view.reload(),
                WebDo::Say(text) if self.kind.1 => {
                    self.view.evaluate_script(&format!("dispatchEvent(new CustomEvent(\"everglass\", {{ detail: {} }}))", quoted(&text)))
                }
                WebDo::Say(_) => return tell(self.n, WebEvent::Failed("Web::messages is off, so the page was told nothing.".into())),
                WebDo::Zoom(by) => {
                    self.zoom.1 = if by.is_finite() { by.clamp(0.25, 5.0) } else { 1.0 };
                    self.show_zoom()
                }
                WebDo::Cookies { id, cookies } => return self.cookies(id, &cookies),
                WebDo::Answer { id, yes } => {
                    let due = at_desk(self.n, |d| d.asks.iter().position(|a| a.0 == id).map(|at| d.asks.remove(at).1)).flatten();
                    // The page may be gone by now, and then there is nothing to say.
                    return if let Some(due) = due {
                        due.answer(yes)
                    };
                }
                WebDo::Save { id, to } => return save(self.n, id, to),
                WebDo::Drop(id) => return drop_load(self.n, id),
                WebDo::Clear(id) => {
                    let n = self.n;
                    at_desk(n, |d| d.keeping = true);
                    let then = move |done| {
                        at_desk(n, |d| {
                            d.keeping = false;
                            d.told.push(WebEvent::Cleared { id, done });
                        });
                    };
                    if let Err(why) = self.clear(then) {
                        then(Err(why));
                    }
                    return;
                }
                // The app counts in its own points, the view in the window's.
                WebDo::Press { x, y, clicks } => {
                    let zoom = self.zoom.0;
                    return self.steer(WebDo::Press { x: x * zoom, y: y * zoom, clicks });
                }
                other => return self.steer(other),
            };
            if let Err(e) = done {
                tell(self.n, WebEvent::Failed(e.to_string()));
            }
        }

        /// Gives the profile its extensions, and says what became of each.
        fn extend(&self, wanted: Option<Vec<Extension>>) {
            let (n, told) = (self.n, wanted.is_some());
            let all = wanted.unwrap_or_default();
            let refused = |why: &str| vec![Err(why.to_owned()); all.len()];
            let then = move |became: Vec<Result<String, String>>| {
                at_desk(n, |d| {
                    d.keeping = false;
                    if told {
                        d.told.push(WebEvent::Extensions(became));
                    }
                });
            };
            if self.kind.0 == Profile::Throwaway || self.forgets {
                return then(refused("Extensions need a profile that is kept."));
            }
            // Calls from an extension's own pages go past a proxy there, whatever the browser is told.
            if cfg!(windows) && self.kind.4.is_some() {
                return then(refused("On Windows a profile that goes through a proxy can't have extensions."));
            }
            at_desk(n, |d| d.keeping = true);
            #[cfg(target_os = "linux")]
            then(refused("The web view of Linux has no extensions."));
            #[cfg(target_os = "macos")]
            match (&self.extensions, objc2::MainThreadMarker::new()) {
                (Some(own), Some(main)) => {
                    own.set(main, all.into_iter().map(|e| (e.folder, e.on)).collect(), self.kind.4.is_some(), then);
                }
                _ => then(refused("Extensions need macOS 15.4 or newer.")),
            }
            #[cfg(target_os = "windows")]
            {
                // The browser keeps them, and others of its own. So those that came from here are written down.
                let list = folder(&self.kind.0).map(|f| f.with_extension("extensions"));
                let known: Vec<String> = list
                    .iter()
                    .filter_map(|f| std::fs::read_to_string(f).ok())
                    .flat_map(|t| t.lines().map(str::to_owned).collect::<Vec<_>>())
                    .collect();
                if all.is_empty() && known.is_empty() {
                    return then(Vec::new());
                }
                let folders: Vec<_> = all
                    .iter()
                    .map(|e| {
                        let folder = std::path::absolute(&e.folder).unwrap_or_else(|_| e.folder.clone());
                        (folder.to_string_lossy().into_owned(), e.on)
                    })
                    .collect();
                let done = move |became: Vec<everglass_windows::Became>| {
                    let own: Vec<&str> = became.iter().flatten().map(|(id, _)| &**id).collect();
                    let kept = list.map(|f| std::fs::write(f, own.join("\n")));
                    if let Some(Err(e)) = kept {
                        tell(n, WebEvent::Failed(format!("It can't be written down which extensions there are: {e}.")));
                    }
                    then(became.into_iter().map(|b| b.map(|(_, name)| name)).collect());
                };
                if let Err(why) = self.steer.extensions(&folders, known, done) {
                    then(refused(&why));
                }
            }
        }

        /// Puts cookies into the profile, and says when all of them are there.
        fn cookies(&self, id: u64, cookies: &[Cookie]) {
            let n = self.n;
            at_desk(n, |d| d.keeping = true);
            // One more than there are, so that it isn't over before all of them were begun.
            let left = Rc::new(RefCell::new((cookies.len() + 1, Vec::new())));
            let done = move |i: Option<usize>, left: &RefCell<(usize, Vec<usize>)>| {
                let mut left = left.borrow_mut();
                left.0 -= 1;
                left.1.extend(i);
                if left.0 == 0 {
                    let mut refused = std::mem::take(&mut left.1);
                    refused.sort_unstable();
                    at_desk(n, |d| {
                        d.keeping = false;
                        d.told.push(WebEvent::Cookies { id, refused });
                    });
                }
            };
            for (i, c) in cookies.iter().enumerate() {
                let left = left.clone();
                let then = move |worked: bool| done((!worked).then_some(i), &left);
                if c.fits() { self.cookie(c, then) } else { then(false) }
            }
            done(None, &left);
        }

        #[cfg(target_os = "macos")]
        fn cookie(&self, c: &Cookie, then: impl Fn(bool) + 'static) {
            let Some(main) = objc2::MainThreadMarker::new() else { return then(false) };
            let across = c.across.map(|a| match a {
                Across::Always => "none",
                Across::Links => "lax",
                Across::Never => "strict",
            });
            let cookie = everglass_macos::Cookie {
                site: &site(c),
                name: &c.name,
                value: &c.value,
                path: &c.path,
                secure: c.secure,
                hidden: c.hidden,
                across,
                until: c.until,
            };
            self.room.cookie(main, &cookie, then);
        }

        #[cfg(target_os = "macos")]
        fn clear(&self, then: impl Fn(Result<(), String>) + 'static) -> Result<(), String> {
            let main = objc2::MainThreadMarker::new().ok_or("Web pages are on the main thread.")?;
            self.room.clear(main, move || then(Ok(())));
            Ok(())
        }

        #[cfg(target_os = "linux")]
        fn cookie(&self, c: &Cookie, then: impl Fn(bool) + 'static) {
            linux::cookie(&wry::WebViewExtUnix::webview(&*self.view), c, &site(c), then);
        }

        #[cfg(target_os = "linux")]
        fn clear(&self, then: impl Fn(Result<(), String>) + Send + 'static) -> Result<(), String> {
            linux::clear(&wry::WebViewExtUnix::webview(&*self.view), then)
        }

        #[cfg(target_os = "windows")]
        fn cookie(&self, c: &Cookie, then: impl Fn(bool) + 'static) {
            use wry::cookie::{CookieBuilder, SameSite, time::OffsetDateTime};
            let made = CookieBuilder::new(&*c.name, &*c.value).domain(site(c)).path(&*c.path).secure(c.secure).http_only(c.hidden);
            let made = match c.across {
                Some(Across::Always) => made.same_site(SameSite::None),
                Some(Across::Links) => made.same_site(SameSite::Lax),
                Some(Across::Never) => made.same_site(SameSite::Strict),
                None => made,
            };
            let until = c.until.map(|at| i64::try_from(at).ok().and_then(|at| OffsetDateTime::from_unix_timestamp(at).ok()));
            let made = match until {
                Some(Some(at)) => made.expires(at),
                Some(None) => return then(false),
                None => made,
            };
            then(self.view.set_cookie(&made.build()).is_ok());
        }

        #[cfg(target_os = "windows")]
        fn clear(&self, then: impl Fn(Result<(), String>) + 'static) -> Result<(), String> {
            self.steer.clear(then)
        }

        /// Tells the app what happened. True when there was something.
        fn tell(&mut self, app: &mut dyn Drive, now: f64) -> bool {
            how_far(self.n);
            let url = named(self.view.url().unwrap_or_default(), own(self.n));
            let (back, forward) = (self.view.can_go_back().unwrap_or(false), self.view.can_go_forward().unwrap_or(false));
            let at = WebAt { url, loading: self.loading(), back, forward };
            let mut told = at_desk(self.n, |d| std::mem::take(&mut d.told)).unwrap_or_default();
            // Once is enough: a page may ask for a hundred things.
            #[cfg(target_os = "linux")]
            if let Some((_, why)) = self.relay.take_if(|(r, was)| r.trouble().0 > *was).map(|(r, _)| r.trouble()) {
                told.push(WebEvent::Failed(why.into()));
            }
            if at != self.at {
                self.at = at.clone();
                told.insert(0, WebEvent::At(at));
            }
            let any = !told.is_empty();
            if any {
                // After a while without a frame its clock is behind, and what the app is told now may start a timer.
                app.tick(now);
            }
            for e in told {
                let e = match e {
                    WebEvent::Pictured { id, picture, scale } => WebEvent::Pictured { id, picture, scale: scale * self.zoom.0 },
                    e => e,
                };
                app.web_told(self.id, e);
            }
            self.follow_keyboard(app) || any
        }

        /// The keyboard goes where the app or the user moved it since the last look. True when the app has to know.
        fn follow_keyboard(&mut self, app: &mut dyn Drive) -> bool {
            let focused = |app: &mut dyn Drive| app.web_views().iter().any(|w| w.id == self.id && w.focused);
            let (was, now) = (self.keyboard, (focused(app), self.has_keyboard()));
            self.keyboard = now;
            if now.0 == now.1 || !self.visible {
                return false;
            }
            if now.1 != was.1 {
                // The user clicked in the page, or out of it.
                if now.1 {
                    app.focus(self.id);
                    self.keyboard.0 = focused(app);
                }
                return now.1;
            }
            if now.0 {
                _ = self.view.focus();
                self.keyboard.1 = true;
            } else {
                self.give_back();
                self.keyboard.1 = false;
            }
            false
        }
    }

    fn bounds(r: Rect) -> wry::Rect {
        wry::Rect { position: LogicalPosition::new(r.x0, r.y0).into(), size: LogicalSize::new(r.width(), r.height()).into() }
    }

    /// The way to a proxy, the same for all views that go through it.
    #[cfg(target_os = "linux")]
    fn relay_to(t: &Through) -> Result<Relay, String> {
        thread_local!(static OPEN: RefCell<HashMap<Through, Relay>> = RefCell::default());
        if let Some(r) = OPEN.with_borrow(|o| o.get(t).cloned()) {
            return Ok(r);
        }
        let r = Relay::open(t.clone()).map_err(|e| format!("The way to the proxy could not be opened: {e}."))?;
        OPEN.with_borrow_mut(|o| o.insert(t.clone(), r.clone()));
        Ok(r)
    }

    /// Sends a new view's pages through a proxy. Views of a profile have one together, and saying it again would break off
    /// what the others load.
    #[cfg(target_os = "macos")]
    fn go_through(room: &everglass_macos::Room, profile: &Profile, t: &Through, n: u64) -> Result<(), String> {
        thread_local!(static SAID: RefCell<HashMap<Profile, Through>> = RefCell::default());
        let main = objc2::MainThreadMarker::new().ok_or("Web pages are on the main thread.")?;
        let same = SAID.with_borrow(|s| *profile != Profile::Throwaway && s.get(profile) == Some(t));
        let then = move |done: Result<(), String>| {
            at_desk(n, |d| {
                d.held = done.is_err();
                d.told.extend(done.err().map(WebEvent::Failed));
            });
        };
        if same && room.goes_through(main) {
            return room.close_ways_around(main, then);
        }
        room.through(main, &t.host, t.port, t.sign_in.as_ref().map(|(name, password)| (&**name, &**password)), then)?;
        SAID.with_borrow_mut(|s| s.insert(profile.clone(), t.clone()));
        Ok(())
    }

    /// What the browser of WebView2 is started with.
    #[cfg(target_os = "windows")]
    fn options(through: Option<&Through>) -> Result<String, String> {
        // As wry has it: no menu over chosen words, and no address is sent to Microsoft to be judged.
        let mut all = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection".to_owned();
        if let Some(t) = through {
            // It becomes part of a line of options, so it must not add one.
            if !t.host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_:[]".contains(&b)) {
                return Err("The proxy's host has to be a name or a number.".into());
            }
            // Without the second, what is for this computer would go past it, and calls between pages without the others.
            all += &format!(" --proxy-server=http://{}:{} --proxy-bypass-list=<-loopback>", t.host, t.port);
            all += " --force-webrtc-ip-handling-policy=disable_non_proxied_udp --webrtc-ip-handling-policy=disable_non_proxied_udp";
            all += " --disable-quic --dns-prefetch-disable";
        }
        Ok(all)
    }

    const NO_KEY: &str = "This key can't be pressed in a page. Use WebDo::Type for text.";

    /// The extensions of a profile, which all its views share for as long as the app runs.
    #[cfg(target_os = "macos")]
    fn extended(web: &Web) -> Option<Rc<everglass_macos::Extensions>> {
        thread_local!(static ALL: RefCell<HashMap<Profile, Rc<everglass_macos::Extensions>>> = RefCell::default());
        web.extensions.as_ref().filter(|_| web.profile != Profile::Throwaway)?;
        let main = objc2::MainThreadMarker::new()?;
        ALL.with_borrow_mut(|all| {
            if !all.contains_key(&web.profile) {
                all.insert(web.profile.clone(), everglass_macos::Extensions::new(main, profile_number(&web.profile))?);
            }
            all.get(&web.profile).cloned()
        })
    }

    /// The app's own files get addresses.
    fn with_files(builder: WebViewBuilder<'_>) -> WebViewBuilder<'_> {
        builder.with_asynchronous_custom_protocol("app".into(), |id, asked, answer| {
            let (id, path) = (id.to_owned(), asked.uri().path().to_owned());
            std::thread::spawn(move || answer.respond(serve(&id, &path)));
        })
    }

    /// Where the page keeps its data.
    fn keep<'a>(builder: WebViewBuilder<'a>, profile: &Profile) -> WebViewBuilder<'a> {
        #[cfg(not(target_os = "macos"))]
        if *profile != Profile::Throwaway {
            return builder;
        }
        #[cfg(target_os = "macos")]
        if *profile != Profile::Throwaway {
            use wry::WebViewBuilderExtDarwin;
            return builder.with_data_store_identifier(profile_number(profile));
        }
        _ = profile;
        builder.with_incognito(true)
    }

    #[cfg(not(target_os = "macos"))]
    thread_local! {
        /// What the views of a profile share, for as long as the app runs.
        static KEPT: RefCell<HashMap<(Profile, Option<Through>), WebContext>> = RefCell::default();
    }

    /// The folder of a profile, by the name of the program. Windows would put it beside the program, where an installed app
    /// may not write.
    #[cfg(not(target_os = "macos"))]
    fn folder(profile: &Profile) -> Option<PathBuf> {
        let all = if cfg!(windows) {
            PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
        } else {
            let own = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
            own.or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")))?
        };
        let program = std::env::current_exe().ok()?.file_stem()?.to_owned();
        let name = match profile {
            Profile::Throwaway => "throwaway".to_owned(),
            Profile::Named(name) => number(name).iter().map(|b| format!("{b:02x}")).collect(),
            Profile::In(folder) => return Some(folder.join("web")),
        };
        Some(all.join(program).join("web").join(name))
    }

    /// GTK, which the web view of Linux is made with, beside the app's own loop.
    #[cfg(target_os = "linux")]
    mod linux {
        use std::cell::{Cell, RefCell};
        use std::rc::Rc;

        use everglass_core::{Across, Cookie, Does, Image, Key, Rect, Unreached, WebAsk, WebDo, WebEvent};
        use gtk::cairo::ImageSurface;
        use gtk::gdk::{EventButton, EventKey, EventType};
        use gtk::glib::object::ObjectExt;
        use gtk::glib::translate::ToGlibPtr;
        use gtk::prelude::{Cast, SeatExt, WidgetExt};
        use javascriptcore::ValueExt;
        use webkit2gtk::{
            AuthenticationRequestExt, AuthenticationScheme, CookieManagerExt, Download, DownloadExt, FindControllerExt, FindOptions,
            GeolocationPermissionRequest, NetworkError, NotificationPermissionRequest, PermissionRequestExt, PolicyDecisionExt,
            PolicyDecisionType, PolicyError, ResponsePolicyDecision, ResponsePolicyDecisionExt, ScriptDialogType, SettingsExt,
            SnapshotOptions, SnapshotRegion, URIRequestExt, URIResponseExt, UserMediaPermissionRequest, UserMediaPermissionRequestExt,
            WebContext, WebContextExt, WebResourceExt, WebView, WebViewExt, WebsiteDataManagerExt, WebsiteDataManagerExtManual,
        };
        use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
        use winit::window::Window;
        use x11rb::connection::Connection;
        use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
        use x11rb::protocol::xproto::{ClipOrdering, ConnectionExt as _, Rectangle};
        use x11rb::rust_connection::RustConnection;

        thread_local!(static STARTED: Cell<bool> = const { Cell::new(false) });

        pub fn start(window: &Window) -> Result<(), String> {
            let handle = window.display_handle().map_err(|e| e.to_string())?.as_raw();
            let RawDisplayHandle::Xlib(display) = handle else {
                return Err(
                    "Web pages in a window need X11. An app can ask for that with App::prefers_x11, where there is XWayland.".into()
                );
            };
            if STARTED.replace(true) {
                return Ok(());
            }
            gtk::gdk::set_allowed_backends("x11");
            gtk::init().map_err(|e| format!("GTK could not be started: {e}."))?;
            // GTK has a connection of its own to the screen. What goes wrong there isn't for winit, which would stop the app.
            let own = display.display.map_or(0, |d| d.as_ptr() as usize);
            winit::platform::x11::register_xlib_error_hook(Box::new(move |from, _| from as usize != own));
            Ok(())
        }

        /// The number of the app's window.
        pub fn number(window: &Window) -> u32 {
            match window.window_handle().map(|h| h.as_raw()) {
                Ok(RawWindowHandle::Xlib(w)) => w.window as u32,
                _ => 0,
            }
        }

        /// Leaves of a page only this part, or all of it. Nothing is drawn or pressed outside of that. GDK has a call for it
        /// too, but that did nothing for a window that was made by someone else, as this one is.
        pub fn cut(page: &impl WidgetExt, around: u32, seen: Option<Rect>) {
            let scale = f64::from(page.scale_factor());
            let Some(own) = page.window().and_then(|w| w.downcast::<gdkx11::X11Window>().ok()) else { return };
            // What GTK has asked for so far has to have happened.
            page.display().sync();
            // Without an answer the page stays whole.
            let _ = shape(own.xid() as u32, around, seen.map(|r| r.scale_from_origin(scale)));
        }

        fn shape(page: u32, around: u32, seen: Option<Rect>) -> Result<(), Box<dyn std::error::Error>> {
            thread_local!(static X: std::cell::OnceCell<RustConnection> = const { std::cell::OnceCell::new() });
            X.with(|x| {
                if x.get().is_none() {
                    let _ = x.set(x11rb::connect(None)?.0);
                }
                let x = x.get().ok_or("There is no connection.")?;
                // The one that lies in the app's window, with everything else of the page inside.
                let mut own = page;
                loop {
                    let tree = x.query_tree(own)?.reply()?;
                    if tree.parent == around {
                        break;
                    }
                    if tree.parent == tree.root || tree.parent == 0 {
                        return Err("The page isn't in the app's window.".into());
                    }
                    own = tree.parent;
                }
                let (x0, y0, x1, y1) = seen.map_or((0.0, 0.0, 0.0, 0.0), |r| (r.x0, r.y0, r.x1, r.y1));
                let part = [Rectangle { x: x0 as i16, y: y0 as i16, width: (x1 - x0) as u16, height: (y1 - y0) as u16 }];
                // Without any part nothing of it is seen or pressed.
                let part = if x1 - x0 < 1.0 { &[] } else { &part[..] };
                for kind in [SK::BOUNDING, SK::INPUT] {
                    match seen {
                        Some(_) => x.shape_rectangles(SO::SET, kind, ClipOrdering::UNSORTED, own, 0, 0, part)?.check()?,
                        None => x.shape_mask(SO::SET, kind, own, 0, 0, x11rb::NONE)?.check()?,
                    }
                }
                Ok(x.flush()?)
            })
        }

        /// How many places with the same words are counted.
        const MOST: u32 = 1000;

        /// Closes the ways around the proxy.
        fn go_through(page: &WebView) {
            if let Some(s) = WebViewExt::settings(page) {
                s.set_enable_webrtc(false);
                s.set_enable_dns_prefetching(false);
            }
        }

        /// Whether something may go to an address. WebKitGTK doesn't say whether it is the page or a frame in it. It is let
        /// through when one of them may, and [`watch`] stops the wrong one before anything of it is shown.
        pub fn goes(n: u64, url: String) -> bool {
            let Some(web) = super::at_desk(n, |d| d.web.clone()) else { return false };
            let (page, frame) = (web.allows(&WebAsk::Go(url.clone())), web.allows(&WebAsk::Frame(url.clone())));
            if !page && !frame {
                super::tell(n, WebEvent::Refused(WebAsk::Go(url)));
            } else if page != frame {
                super::at_desk(n, |d| d.unsure.push((whole(&url), page)));
            }
            page || frame
        }

        /// An address without its part.
        fn whole(url: &str) -> String {
            url.split('#').next().unwrap_or_default().to_owned()
        }

        /// Tells why a page can't be reached, and stops what [`goes`] couldn't decide.
        fn watch(page: &WebView, n: u64) {
            page.connect_decide_policy(move |page, what, kind| {
                let answer = what.dynamic_cast_ref::<ResponsePolicyDecision>().filter(|_| kind == PolicyDecisionType::Response);
                let Some(url) = answer.and_then(|a| a.request()?.uri()) else { return false };
                // The address of the view is still the old one, but its main resource is what the page itself is going to be.
                let whole = whole(&url);
                let itself = page.main_resource().and_then(|r| r.uri()).is_some_and(|u| self::whole(&u) == whole);
                let may = super::at_desk(n, |d| {
                    let at = d.unsure.iter().position(|u| u.0 == whole)?;
                    Some(d.unsure.remove(at).1)
                });
                if may.flatten().is_none_or(|page| page == itself) {
                    return false;
                }
                super::tell(n, WebEvent::Refused(if itself { WebAsk::Go } else { WebAsk::Frame }(url.into())));
                what.ignore();
                true
            });
            page.connect_load_failed(move |_, _, url, why| {
                match unreached(why) {
                    Some(why) => super::unreachable(n, Some(url.to_owned()), why),
                    None => _ = super::at_desk(n, |d| d.stopped = true),
                }
                // Nothing is shown in its place.
                true
            });
            page.connect_load_failed_with_tls_errors(move |_, url, _, _| {
                super::unreachable(n, Some(url.to_owned()), Unreached::Certificate);
                true
            });
            // The web view crate destroys a page that closes itself. One that the app takes away has no desk any more by then.
            gtk::prelude::WidgetExt::connect_destroy(page, move |_| super::tell(n, WebEvent::Closed));
            page.connect_web_process_terminated(move |_, _| super::tell(n, WebEvent::Gone));
            // The user's own certificates are never offered.
            page.connect_authenticate(|_, ask| {
                let own = ask.scheme() == AuthenticationScheme::ClientCertificateRequested;
                if own {
                    ask.cancel();
                }
                own
            });
        }

        /// Asks about what the page needs a permission for.
        fn permissions(page: &WebView, n: u64) {
            page.connect_permission_request(move |page, asked| {
                let what = if let Some(media) = asked.dynamic_cast_ref::<UserMediaPermissionRequest>() {
                    let both = [(media.is_for_video_device(), WebAsk::Camera), (media.is_for_audio_device(), WebAsk::Microphone)];
                    let what: Vec<_> = both.into_iter().filter_map(|(yes, ask)| yes.then_some(ask)).collect();
                    // Neither of them means the screen.
                    if what.is_empty() { vec![WebAsk::Other("DisplayCapture".into())] } else { what }
                } else if asked.is::<GeolocationPermissionRequest>() {
                    vec![WebAsk::Location]
                } else if asked.is::<NotificationPermissionRequest>() {
                    vec![WebAsk::Notifications]
                } else {
                    vec![WebAsk::Other("Other".into())]
                };
                let asked = asked.clone();
                let answer = move |yes| if yes { asked.allow() } else { asked.deny() };
                super::wants(n, what, &page.uri().unwrap_or_default(), Box::new(answer));
                true
            });
        }

        thread_local! {
            /// The pages there are, by the number of their view.
            static PAGES: RefCell<Vec<(gtk::glib::WeakRef<WebView>, u64)>> = RefCell::default();
            /// What pages share, once their downloads are listened to.
            static HEARD: RefCell<Vec<gtk::glib::WeakRef<WebContext>>> = RefCell::default();
        }

        /// A view is gone.
        pub fn forget(n: u64) {
            PAGES.with_borrow_mut(|all| all.retain(|p| p.1 != n));
        }

        /// Asks about the downloads of the page. They are told to all that share a profile, so each finds its view here.
        fn downloads(page: &WebView, n: u64) {
            PAGES.with_borrow_mut(|all| all.push((page.downgrade(), n)));
            let Some(shared) = page.context() else { return };
            let new = HEARD.with_borrow_mut(|all| {
                all.retain(|c| c.upgrade().is_some());
                let new = !all.iter().any(|c| c.upgrade().as_ref() == Some(&shared));
                if new {
                    all.push(shared.downgrade());
                }
                new
            });
            if new {
                shared.connect_download_started(|_, it| download(it));
            }
        }

        /// What is done at the end of a download.
        type End = Rc<RefCell<Option<Box<dyn FnOnce(bool)>>>>;

        thread_local! {
            /// The download whose answer came last. Right after that it is asked where it goes.
            static ANSWERED: RefCell<Option<(Download, End)>> = RefCell::default();
        }

        /// Says where the download goes that is being asked about, or no. An empty path means that it isn't known yet: WebKit takes
        /// that for a mistake, says so on the console, and goes on waiting. Whatever is odd here is a no.
        pub fn decides(to: &mut std::path::PathBuf) -> bool {
            let Some((it, end)) = ANSWERED.take() else { return false };
            let owner = it
                .web_view()
                .and_then(|page| PAGES.with_borrow(|all| all.iter().find(|p| p.0.upgrade().as_ref() == Some(&page)).map(|p| p.1)));
            // Of a page that is gone.
            let Some(n) = owner else { return false };
            let answer = it.response();
            let size = answer.as_ref().map(|r| r.content_length()).filter(|n| *n > 0);
            let name = answer.and_then(|r| r.suggested_filename()).map(String::from);
            let name = name.or_else(|| Some(to.file_name()?.to_string_lossy().into_owned())).unwrap_or_default();
            // What the app says at once is given back here, and what it says later goes to the download itself.
            let (now, said) = (Rc::new(Cell::new(true)), Rc::new(RefCell::new(None)));
            let (still, says, far, stop) = (now.clone(), said.clone(), it.clone(), it.clone());
            let url = it.request().and_then(|r| r.uri()).unwrap_or_default().into();
            let answer = move |path: Option<std::path::PathBuf>| {
                let path = path.filter(|p| p.is_absolute()).and_then(|p| p.to_str().map(str::to_owned));
                match path {
                    path if still.get() => _ = says.replace(Some(path)),
                    Some(path) => it.set_destination(&path),
                    None => it.cancel(),
                }
            };
            let ends = super::began(
                n,
                super::Load {
                    url,
                    name,
                    size,
                    answer: Box::new(answer),
                    far: Box::new(move || (far.received_data_length(), size)),
                    stop: Box::new(move || stop.cancel()),
                },
            );
            end.replace(Some(ends));
            now.set(false);
            match said.take() {
                Some(Some(path)) => *to = path.into(),
                Some(None) => return false,
                None => to.clear(),
            }
            true
        }

        fn download(it: &Download) {
            let end = End::default();
            let (begins, broken) = (end.clone(), end.clone());
            it.connect_response_notify(move |it| _ = ANSWERED.replace(Some((it.clone(), begins.clone()))));
            // It is told as finished after that as well.
            it.connect_failed(move |_, _| {
                let end = broken.take();
                if let Some(end) = end {
                    end(false);
                }
            });
            it.connect_finished(move |_| {
                let end = end.take();
                if let Some(end) = end {
                    end(true);
                }
            });
        }

        /// Why, by the error of the library it comes from. Nothing when it was only stopped.
        fn unreached(why: &gtk::glib::Error) -> Option<Unreached> {
            use gtk::gio::{IOErrorEnum, ResolverError, TlsError};
            if why.matches(NetworkError::Cancelled) || why.matches(PolicyError::FrameLoadInterruptedByPolicyChange) {
                return None;
            }
            Some(match (why.kind::<IOErrorEnum>(), why.kind::<ResolverError>(), why.kind::<TlsError>()) {
                (Some(IOErrorEnum::ConnectionRefused), ..) => Unreached::Refused,
                (Some(IOErrorEnum::TimedOut), ..) => Unreached::TimedOut,
                (Some(IOErrorEnum::NetworkUnreachable), ..) => Unreached::Offline,
                (_, Some(ResolverError::NotFound | ResolverError::TemporaryFailure), _) => Unreached::NoSuchName,
                (_, _, Some(TlsError::BadCertificate)) => Unreached::Certificate,
                _ => Unreached::Other(why.message().to_owned()),
            })
        }

        /// Tells the app what happens to the page, and what a search found.
        pub fn listen(page: &WebView, n: u64, through: bool) {
            watch(page, n);
            permissions(page, n);
            downloads(page, n);
            // The boxes of `alert` and the like would stop the page until someone answers, also where no one sees it. It gets no answer,
            // and may be left without asking.
            page.connect_script_dialog(|_, box_| {
                if box_.dialog_type() == ScriptDialogType::BeforeUnloadConfirm {
                    box_.confirm_set_confirmed(true);
                }
                true
            });
            if let Some(s) = WebViewExt::settings(page) {
                s.set_javascript_can_open_windows_automatically(false);
            }
            if through {
                go_through(page);
            }
            let Some(find) = page.find_controller() else { return };
            find.connect_found_text(move |_, many| super::tell(n, WebEvent::Found { any: true, matches: Some(many) }));
            find.connect_failed_to_find_text(move |_| super::tell(n, WebEvent::Found { any: false, matches: Some(0) }));
        }

        /// Puts a cookie into the profile of this page.
        pub fn cookie(page: &WebView, c: &Cookie, site: &str, then: impl Fn(bool) + 'static) {
            let Some(jar) = page.website_data_manager().and_then(|m| m.cookie_manager()) else { return then(false) };
            let mut cookie = soup::Cookie::new(&c.name, &c.value, site, &c.path, -1);
            cookie.set_secure(c.secure);
            cookie.set_http_only(c.hidden);
            if let Some(across) = c.across {
                cookie.set_same_site_policy(match across {
                    Across::Always => soup::SameSitePolicy::None,
                    Across::Links => soup::SameSitePolicy::Lax,
                    Across::Never => soup::SameSitePolicy::Strict,
                });
            }
            if let Some(at) = c.until {
                let at = i64::try_from(at).ok().and_then(|at| gtk::glib::DateTime::from_unix_utc(at).ok());
                let Some(at) = at else { return then(false) };
                cookie.set_expires(&at);
            }
            jar.add_cookie(&mut cookie, None::<&gtk::gio::Cancellable>, move |r| then(r.is_ok()));
        }

        /// Forgets all that the profile of this page keeps.
        pub fn clear(page: &WebView, then: impl Fn(Result<(), String>) + Send + 'static) -> Result<(), String> {
            let kept = page.website_data_manager().ok_or("This page has no profile.")?;
            // No span means since ever.
            let ever = gtk::glib::TimeSpan::from_seconds(0);
            kept.clear(webkit2gtk::WebsiteDataTypes::ALL, ever, None::<&gtk::gio::Cancellable>, move |r| {
                then(r.map_err(|e| e.message().to_owned()));
            });
            Ok(())
        }

        pub fn steer(page: &WebView, n: u64, what: WebDo) -> Result<(), String> {
            const NEVER: Option<&gtk::gio::Cancellable> = None;
            match what {
                WebDo::Run { id, script } => {
                    page.call_async_javascript_function(&super::body(&script), None, Some("everglass"), None, NEVER, move |r| {
                        super::tell(n, WebEvent::Ran { id, answer: r.map(|v| v.to_str().into()).map_err(|e| e.message().to_owned()) });
                    });
                }
                WebDo::Picture(id) => {
                    let wide = f64::from(page.allocated_width().max(1));
                    page.snapshot(SnapshotRegion::Visible, SnapshotOptions::NONE, NEVER, move |r| {
                        let picture = r.map_err(|e| e.message().to_owned()).and_then(picture);
                        let scale = picture.as_ref().map_or(1.0, |p| f64::from(p.width()) / wide);
                        super::tell(n, WebEvent::Pictured { id, picture, scale });
                    });
                }
                WebDo::Type(text) => page.execute_editing_command_with_argument("InsertText", &text),
                WebDo::Press { x, y, clicks } => {
                    let clicks = clicks.clamp(1, 3);
                    let at = moment();
                    for k in 0..clicks {
                        button(page, x, y, at + k * 2)?;
                    }
                    taken(page.clone(), n, clicks * 2);
                }
                WebDo::Key(which) => {
                    key(page, which)?;
                    taken(page.clone(), n, 2);
                }
                WebDo::Stop => page.stop_loading(),
                WebDo::Find { words, back } => {
                    let find = page.find_controller().ok_or("This page can't be searched.")?;
                    let again = find.search_text().is_some_and(|t| t == words);
                    match (again, back) {
                        (true, false) => find.search_next(),
                        (true, true) => find.search_previous(),
                        (false, _) => {
                            let mut how = FindOptions::CASE_INSENSITIVE | FindOptions::WRAP_AROUND;
                            how.set(FindOptions::BACKWARDS, back);
                            find.search(&words, how.bits(), MOST);
                        }
                    }
                }
                WebDo::FindStop => {
                    if let Some(find) = page.find_controller() {
                        find.search_finish();
                    }
                }
                WebDo::Mute(yes) => page.set_is_muted(yes),
                WebDo::Edit(what) => page.execute_editing_command(match what {
                    Does::Undo => "Undo",
                    Does::Redo => "Redo",
                    Does::Cut => "Cut",
                    Does::Copy => "Copy",
                    Does::Paste => "Paste",
                    Does::PastePlain => "PasteAsPlainText",
                    Does::Delete => "Delete",
                    Does::SelectAll => "SelectAll",
                    _ => return Ok(()),
                }),
                _ => {}
            }
            Ok(())
        }

        /// The time of the next press, in thousandths of a second. Presses in the same place close after each other count as
        /// one of several clicks, so two of them are never that close.
        fn moment() -> u32 {
            thread_local!(static LAST: Cell<i64> = const { Cell::new(0) });
            let now = (gtk::glib::monotonic_time() / 1000).max(LAST.get() + 2000);
            LAST.set(now);
            // It counts around after 49 days, as the time of X11 does.
            now as u32
        }

        const NOWHERE: &str = "The page has no place on screen, so nothing can be pressed in it.";

        /// Presses the left button here and lets it go, as GTK would tell the page of the user's. The page takes it for real.
        fn button(page: &WebView, x: f64, y: f64, time: u32) -> Result<(), String> {
            let window = page.window().ok_or(NOWHERE)?;
            let pointer = page.display().default_seat().and_then(|s| s.pointer());
            for (kind, time, held) in
                [(EventType::ButtonPress, time, 0), (EventType::ButtonRelease, time + 1, gtk::gdk::ffi::GDK_BUTTON1_MASK)]
            {
                let mut event = gtk::gdk::Event::new(kind);
                event.set_device(pointer.as_ref());
                let mut event = event.downcast::<EventButton>().map_err(|_| NOWHERE)?;
                let (_, left, top) = window.origin();
                let e = event.as_mut();
                // The event lets go of the window when it is dropped.
                e.window = window.to_glib_full();
                (e.time, e.x, e.y, e.button, e.state) = (time, x, y, 1, held);
                (e.x_root, e.y_root) = (f64::from(left) + x, f64::from(top) + y);
                page.event(&event);
            }
            Ok(())
        }

        /// Presses a key and lets it go.
        fn key(page: &WebView, which: Key) -> Result<(), String> {
            use gtk::gdk::keys::constants as k;
            let value = *match which {
                Key::Enter => k::Return,
                Key::Tab => k::Tab,
                Key::Escape => k::Escape,
                Key::Backspace => k::BackSpace,
                Key::Delete => k::Delete,
                Key::Left => k::Left,
                Key::Right => k::Right,
                Key::Up => k::Up,
                Key::Down => k::Down,
                Key::Home => k::Home,
                Key::End => k::End,
                Key::PageUp => k::Page_Up,
                Key::PageDown => k::Page_Down,
                _ => return Err(super::NO_KEY.into()),
            };
            let window = page.window().ok_or(NOWHERE)?;
            let display = page.display();
            let keyboard = display.default_seat().and_then(|s| s.keyboard());
            // Which key that is on this keyboard.
            let place = gtk::gdk::Keymap::for_display(&display).and_then(|m| m.entries_for_keyval(value).into_iter().next());
            let time = moment();
            for (kind, time) in [(EventType::KeyPress, time), (EventType::KeyRelease, time + 1)] {
                let mut event = gtk::gdk::Event::new(kind);
                event.set_device(keyboard.as_ref());
                let mut event = event.downcast::<EventKey>().map_err(|_| NOWHERE)?;
                let e = event.as_mut();
                e.window = window.to_glib_full();
                (e.time, e.keyval) = (time, value);
                e.hardware_keycode = place.as_ref().and_then(|p| u16::try_from(p.keycode()).ok()).unwrap_or(0);
                page.event(&event);
            }
            Ok(())
        }

        /// Lets what comes after wait until the page has taken so many events. It gets one after the other, and answers a question
        /// only after the one before it. That isn't a script, as the page may no longer do what needs a press once one ran.
        fn taken(page: WebView, n: u64, many: u32) {
            const NEVER: Option<&gtk::gio::Cancellable> = None;
            super::at_desk(n, |d| d.busy = many > 0);
            if many == 0 {
                return;
            }
            let next = page.clone();
            page.can_execute_editing_command("Copy", NEVER, move |_| taken(next, n, many - 1));
        }

        /// The colours of a page's picture, which come as blue, green and red, already covered by how clear they are.
        fn picture(drawn: gtk::cairo::Surface) -> Result<Image, String> {
            let mut drawn = ImageSurface::try_from(drawn).map_err(|_| "The picture isn't made of dots.")?;
            let (wide, high, line) = (drawn.width() as usize, drawn.height() as usize, drawn.stride() as usize);
            let from = drawn.data().map_err(|e| e.to_string())?;
            let dots = from.chunks(line.max(1)).take(high).flat_map(|l| l[..wide * 4].as_chunks::<4>().0);
            let whole = |c: u8, a: u8| if a == 0 { 0 } else { (u32::from(c) * 255 / u32::from(a)).min(255) as u8 };
            let pixels = dots.flat_map(|&[b, g, r, a]| [whole(r, a), whole(g, a), whole(b, a), a]).collect();
            Image::from_rgba(wide as u32, high as u32, pixels).ok_or_else(|| "The picture is empty.".into())
        }

        /// A view that no one sees any more, on its way to an empty page. A view that is destroyed only tells its page to end, and no
        /// one hears when that is done. So it is kept until its page is gone. One whose page closed itself is destroyed already.
        pub struct Leaving {
            view: Option<Rc<wry::WebView>>,
            since: std::time::Instant,
            pub around: u32,
        }

        impl Leaving {
            pub fn new(view: &Rc<wry::WebView>, around: u32) -> Self {
                let page = wry::WebViewExtUnix::webview(&**view);
                let there = !destroyed(&page);
                if there {
                    _ = view.set_visible(false);
                    page.load_uri("about:blank");
                }
                Self { view: there.then(|| view.clone()), since: std::time::Instant::now(), around }
            }

            /// Lets go of the view before its page is gone, as when its window closes.
            pub fn close(&mut self) {
                (self.view, self.since) = (None, std::time::Instant::now());
            }

            /// The page it had is gone, and asks for nothing any more. Without its view, some time has to do.
            pub fn gone(&mut self) -> bool {
                let Some(view) = &self.view else { return self.since.elapsed().as_secs() >= 2 };
                let page = wry::WebViewExtUnix::webview(&**view);
                if destroyed(&page) {
                    // It closed itself on the way, and never gets to the empty page.
                    self.close();
                    return false;
                }
                !page.is_loading() && page.uri().is_some_and(|u| u == "about:blank")
            }
        }

        /// Whether a view was destroyed, as the web view crate does when a page closes itself. GTK takes it out of its box then.
        fn destroyed(page: &WebView) -> bool {
            std::env::var_os("EG_OLD").is_none() && page.parent().is_none()
        }

        /// Waits until X11 has done all that GTK has asked for.
        pub fn settle() {
            if let Some(d) = gtk::gdk::Display::default() {
                d.sync();
            }
        }

        /// Lets GTK do what is waiting.
        pub fn turn(any: bool) {
            if !any {
                return;
            }
            // A busy page must not keep the app from its own work.
            for _ in 0..100 {
                if !gtk::events_pending() {
                    break;
                }
                gtk::main_iteration_do(false);
            }
        }
    }

    /// Copies, pastes and so on in the page.
    #[cfg(target_os = "macos")]
    fn edit(room: &everglass_macos::Room, what: everglass_core::Does) {
        use everglass_core::Does;
        use everglass_macos::Edit;
        let what = match what {
            Does::Undo => Edit::Undo,
            Does::Redo => Edit::Redo,
            Does::Cut => Edit::Cut,
            Does::Copy => Edit::Copy,
            Does::Paste => Edit::Paste,
            Does::PastePlain => Edit::PastePlain,
            Does::Delete => Edit::Delete,
            Does::Speak => Edit::Speak,
            Does::StopSpeaking => Edit::StopSpeaking,
            Does::SelectAll => Edit::SelectAll,
            _ => return,
        };
        room.edit(what);
    }
}

#[cfg(all(test, all(feature = "web", any(target_os = "macos", target_os = "windows", target_os = "linux"))))]
mod tests {
    use std::path::Path;

    use super::real::*;

    #[test]
    fn only_web_addresses_are_loaded() {
        assert_eq!(address("https://Example.com").as_deref(), Ok("https://example.com/"));
        for bad in ["file:///etc/passwd", "javascript:alert(1)", "data:text/html,hi", "example.com", ""] {
            assert!(address(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_the_apps_own_page_has_its_address() {
        let website = "http://app.page/a";
        assert_eq!(named(website.into(), false), website);
        assert_eq!(named(website.into(), true), if cfg!(windows) { "app://page/a" } else { website });
        assert_eq!(origin(website, false), "http://app.page");
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_page_behind_a_proxy_stays_away_from_this_computer() {
        for bad in
            ["127.0.0.1:80", "0x7f.1", "2130706433", "[::1]", "[::ffff:10.0.0.1]", "10.0.0.1", "LOCALHOST", "a.localhost.", "u:p@1.2.3.4"]
        {
            assert!(past_proxy(&format!("http://{bad}/")), "{bad}");
        }
        for good in ["example.com", "localhost.example.com", "1.2.3.4.example.com", "notlocalhost"] {
            assert!(!past_proxy(&format!("http://{good}/")), "{good}");
        }
    }

    #[test]
    fn a_profile_in_use_is_tried_again_for_a_limited_time() {
        use std::time::{Duration, Instant};
        let begun = Instant::now();
        let mut now = begun;
        let (mut last, mut tries) = (None, 1);
        while let Some(again) = Again::after(last, now) {
            assert!(again.at > now && again.at - now <= Duration::from_secs(1));
            now = again.at;
            (last, tries) = (Some(again), tries + 1);
        }
        assert!(now - begun >= Again::LONGEST && now - begun <= Again::LONGEST + Duration::from_secs(1));
        let few = if cfg!(windows) { 10..20 } else { 300..400 };
        assert!(few.contains(&tries), "{tries}");
        // The first is soon.
        assert!(Again::after(None, begun).is_some_and(|a| a.at - begun <= Duration::from_millis(100)));
    }

    #[test]
    fn no_path_leaves_the_app_s_files() {
        assert_eq!(path("/a/b%20c.html").as_deref(), Some("a/b c.html"));
        assert_eq!(path("/%C3%BC..css").as_deref(), Some("ü..css"));
        for bad in ["/../a", "/a/%2e%2e/b", "/a%2f..%2fb", "/a%5C..%5Cb", "/%2Fetc/passwd", "/C%3A/a", "/a%00", "/%f", "/%zz", "/%ff"] {
            assert_eq!(path(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_download_stays_in_its_folder_and_replaces_nothing() {
        let to = |name: &str| free(Path::new("/d"), &file_name(name), |p| p == Path::new("/d/a.tar.gz")).unwrap();
        assert_eq!(to("b.txt"), Path::new("/d/b.txt"));
        assert_eq!(to("a.tar.gz"), Path::new("/d/a (1).tar.gz"));
        assert_eq!(to(".zshrc"), Path::new("/d/zshrc"));
        assert_eq!(to("../../up.txt"), Path::new("/d/up.txt"));
        assert_eq!(to("C:\\up\\a:b?.txt. "), Path::new("/d/a_b_.txt"));
        assert_eq!(to(".."), Path::new("/d/download"));
    }

    #[test]
    fn who_asks_is_said_without_the_rest_of_the_address() {
        assert_eq!(origin("https://someone:secret@example.com/deep?token=1#part", false), "https://example.com");
        assert_eq!(origin("http://localhost:8080/", false), "http://localhost:8080");
        assert_eq!(origin("about:blank", false), "about:blank");
    }

    #[test]
    fn text_for_a_page_stays_text() {
        assert_eq!(quoted("a\"</script>\\\n\u{2028}ü"), r#""a\u0022\u003c/script>\u005c\u000a\u2028ü""#);
    }

    #[test]
    fn a_profile_keeps_its_number() {
        assert_eq!(number("work"), number("work"));
        assert_ne!(number("work"), number("home"));
        #[cfg(target_os = "macos")]
        {
            use super::real::profile_number;
            use everglass_core::Profile;
            assert_ne!(profile_number(&Profile::Named("/work".into())), profile_number(&Profile::In("/work".into())));
        }
    }
}

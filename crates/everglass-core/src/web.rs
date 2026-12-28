//! Web pages inside a window, in the system's own web view. The core only knows where a page is and what the app lets it do:
//! what is on the page is drawn by the system, and seen in windows alone.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use kurbo::{Rect, Size};

use crate::app::{App, Cx, Effect};
use crate::el::Kind;
use crate::image::Image;
use crate::input::Key;
use crate::menu::Does;
use crate::runtime::Runtime;

/// The app's own files for its pages: a path, and what is there with its kind, such as `text/html`.
pub type Serve = Arc<dyn Fn(&str) -> Option<(Vec<u8>, String)> + Send + Sync>;

/// What decides about a page.
pub type Allow = Rc<dyn Fn(&WebAsk) -> bool>;

/// A web page for [`web`](crate::web), and what it may do. Whatever isn't allowed is refused: a page that comes from
/// somewhere else is nothing the app can trust.
#[derive(Clone)]
pub struct Web {
    /// What it shows first.
    pub page: Page,
    /// Where cookies and what else a page keeps are kept.
    pub profile: Profile,
    /// Whether the page and the app can send each other text.
    pub messages: bool,
    /// Decides about everything the page wants. Without it all of it is refused.
    pub allow: Option<Allow>,
    /// Which permissions and downloads that `allow` doesn't answer with yes wait for the app's answer, instead of being refused.
    pub later: Option<Allow>,
    /// Runs in the page before anything of its own does.
    pub before: Option<Arc<str>>,
    /// The proxy that everything of the page goes through.
    pub through: Option<Through>,
    /// The app's own files.
    pub served: Option<Serve>,
    /// How large the page is while there is no place for it on screen.
    pub unseen: Option<Size>,
    /// The extensions of its profile.
    pub extensions: Option<Vec<Extension>>,
}

/// A browser extension, for [`Web::extensions`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extension {
    /// The folder with its `manifest.json`.
    pub folder: PathBuf,
    /// Whether it runs.
    pub on: bool,
}

impl Extension {
    /// The extension in this folder.
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self { folder: folder.into(), on: true }
    }
    /// It stays, with what it keeps, but doesn't run.
    pub fn off(mut self) -> Self {
        self.on = false;
        self
    }
}

/// An HTTP proxy for [`Web::through`].
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Through {
    /// Its name or number.
    pub host: String,
    /// Its port.
    pub port: u16,
    /// The name and the password it wants.
    pub sign_in: Option<(String, String)>,
}

impl Through {
    /// The proxy at this name or number.
    pub fn new(host: impl Into<String>, port: u16) -> Self {
        Self { host: host.into(), port, sign_in: None }
    }
    /// The name and the password for it. Only the proxy gets them, when it asks.
    pub fn sign_in(mut self, name: impl Into<String>, password: impl Into<String>) -> Self {
        self.sign_in = Some((name.into(), password.into()));
        self
    }
}

impl std::fmt::Debug for Through {
    /// Without the name and the password, which would end up in a log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}{}", self.host, self.port, if self.sign_in.is_some() { " with a password" } else { "" })
    }
}

/// What a web view shows first. Another one is loaded as soon as the view says so.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    /// An address that begins with `https://` or `http://`.
    Url(String),
    /// HTML of the app's own. Its address is `about:blank`.
    Html(Arc<str>),
    /// One of the files that [`Web::served`] gives. Its address is `app://page/` and this.
    Own(String),
    /// The window that a page asked for, by the number that [`WebEvent::Window`] gave it.
    Opened(u64),
}

/// Where a page keeps its cookies and data.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Profile {
    /// For this view alone, and gone with it.
    #[default]
    Throwaway,
    /// On disk under this name, for every view that has the same. Where that can't be, it is a throwaway one, and
    /// [`WebEvent::Kept`] says so.
    Named(String),
    /// The same in this folder, which needs its whole path. macOS keeps it in a place of its own, and only tells profiles apart
    /// by their folder.
    In(PathBuf),
}

/// Something a page wants to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebAsk {
    /// Go to this address, with the whole page. Redirects are asked about one by one. The address the app gave is not asked
    /// about.
    Go(String),
    /// Show this address in a frame of the page. Redirects are asked about too.
    Frame(String),
    /// Download this address.
    Download(String),
    /// Open a window for this address, right after the user pressed in the page.
    Window(String),
    /// Use the camera.
    Camera,
    /// Use the microphone.
    Microphone,
    /// Know where the user is.
    Location,
    /// Show notifications.
    Notifications,
    /// Read what was copied.
    Clipboard,
    /// Something else that needs a permission, in the system's words.
    Other(String),
}

impl WebAsk {
    /// Whether [`Web::later`] can let it wait. The page itself waits for the others, so they are answered at once.
    pub fn can_wait(&self) -> bool {
        !matches!(self, Self::Go(_) | Self::Frame(_) | Self::Window(_))
    }
}

/// What happened in a web view, for [`El::on_web`](crate::El::on_web).
#[derive(Clone, Debug, PartialEq)]
pub enum WebEvent {
    /// The page went somewhere, or began or ended loading.
    At(WebAt),
    /// Another page came, from this address, and the one before it is gone. What is told after this is of the new one, and what was
    /// told before is of the old one. It may still be loading, and one that never ends doing that never gets to `Loaded`. So when
    /// you show the user whose page they see, take it from here.
    Arrived(String),
    /// The page is there, with all that belongs to it.
    Loaded,
    /// The page can't be reached, or broke off. No `Loaded` comes. A wrong certificate ends here as well: there is no way
    /// past it.
    Unreachable {
        /// The address.
        url: String,
        /// Why.
        why: Unreached,
    },
    /// What the system ran the page with is gone, and the page with it. [`WebDo::Reload`] brings it back.
    Gone,
    /// What the page calls itself. It may say anything.
    Title(String),
    /// The page sent text, with `window.ipc.postMessage(text)`. Only with [`Web::messages`].
    Message {
        /// The address of the page or frame it comes from. Check it.
        from: String,
        /// The text. It may be anything.
        text: String,
    },
    /// The page opened a window for this address, as [`WebAsk::Window`] allowed. It is there, but no one sees it: show it with
    /// [`Web::opened`]. It is closed when that doesn't
    /// happen within ten seconds, or when the view that opened it goes before.
    Window {
        /// Its number.
        id: u64,
        /// What the page said it is for. It may go elsewhere.
        url: String,
    },
    /// The page closed its window. Its view shows nothing any more, so take it away.
    Closed,
    /// The page wanted this, and it was refused.
    Refused(WebAsk),
    /// The view has a profile that is kept, in this folder. macOS doesn't say where. Or it can't be kept, for this reason, and the
    /// view forgets everything when it goes. It comes once, before anything of the page.
    Kept(Result<Option<PathBuf>, String>),
    /// The page wants all of this at once and waits, as [`Web::later`] said. Ask the user, and answer with [`WebDo::Answer`]. When
    /// the page goes before that, it was a no.
    Asks {
        /// The number to answer with.
        id: u64,
        /// What it wants. A camera and a microphone often come together.
        what: Vec<WebAsk>,
        /// Who asks: the beginning of an address, as `https://example.com`. Linux only knows the page, not a frame in it.
        from: String,
    },
    /// The page wants to download this, and that waits, as [`Web::later`] said. Answer with [`WebDo::Save`] or [`WebDo::Drop`].
    Download {
        /// The number to answer with.
        id: u64,
        /// Where it comes from.
        url: String,
        /// What the website calls it: the name of a file, never a path.
        name: String,
        /// How many bytes it has, if the website says so.
        size: Option<u64>,
    },
    /// How far a download is. It comes a few times a second at most.
    Downloading {
        /// Its number.
        id: u64,
        /// How many bytes are there.
        got: u64,
        /// How many there will be, if the website says so.
        of: Option<u64>,
    },
    /// A download ended, or could not be saved where [`WebDo::Save`] said.
    Downloaded {
        /// Its number.
        id: u64,
        /// Where it came from.
        from: String,
        /// Where it is now.
        to: PathBuf,
        /// Whether all of it is there.
        worked: bool,
    },
    /// What a script gave back, for [`WebDo::Run`], or what went wrong in it.
    Ran {
        /// The number it was given.
        id: u64,
        /// The text.
        answer: Result<String, String>,
    },
    /// What the page looks like, for [`WebDo::Picture`].
    Pictured {
        /// The number it was given.
        id: u64,
        /// The picture, or why there is none.
        picture: Result<Image, String>,
        /// How many dots of the picture are one of the page, as [`WebDo::Press`] counts them.
        scale: f64,
    },
    /// Whether the words of [`WebDo::Find`] are there.
    Found {
        /// They are, and the page shows them.
        any: bool,
        /// How often, where the system counts.
        matches: Option<u32>,
    },
    /// What became of each of [`Web::extensions`], in their order: the name of the extension, or why it isn't there. Also on a
    /// system that has none.
    Extensions(Vec<Result<String, String>>),
    /// The cookies of [`WebDo::Cookies`] are in the profile.
    Cookies {
        /// The number it was given.
        id: u64,
        /// Which of them were refused, counted from 0.
        refused: Vec<usize>,
    },
    /// The profile is empty, for [`WebDo::Clear`], or why it isn't.
    Cleared {
        /// The number it was given.
        id: u64,
        /// What went wrong, if anything.
        done: Result<(), String>,
    },
    /// The page can't be shown, and why, or it can't do what it was told. Also where there are no web views.
    Failed(String),
}

/// Why a page can't be reached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unreached {
    /// There is no computer of this name. Without a network, some systems say this too.
    NoSuchName,
    /// The computer doesn't take the connection.
    Refused,
    /// No answer came in time.
    TimedOut,
    /// The computer can't show that it is who it says.
    Certificate,
    /// This computer has no network.
    Offline,
    /// Something else, in the system's words.
    Other(String),
}

/// Where a web view is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebAt {
    /// The address of the page. While it loads, where it is going: the page before it may still be seen, and
    /// [`WebEvent::Arrived`] says when it isn't any more.
    pub url: String,
    /// It is loading.
    pub loading: bool,
    /// There is a page to go back to.
    pub back: bool,
    /// There is a page to go forward to.
    pub forward: bool,
}

/// What an app tells a web view with [`Cx::web`].
#[derive(Clone, Debug, PartialEq)]
pub enum WebDo {
    /// Goes to this address.
    Go(String),
    /// Goes back.
    Back,
    /// Goes forward.
    Forward,
    /// Loads the page again.
    Reload,
    /// Sends the page text. It gets an event: `addEventListener("everglass", e => e.detail)`. Only with [`Web::messages`].
    Say(String),
    /// Runs the body of a function in the page, which may `await`. What it gives back with `return` comes as
    /// [`WebEvent::Ran`]: text as it is, anything else as JSON. The page neither sees the script nor can change what it
    /// uses, but what the script finds in the page is the page's. It doesn't look into frames.
    Run {
        /// Any number, to know the answer by.
        id: u64,
        /// The script.
        script: String,
    },
    /// Takes a picture of what the page shows, which comes as [`WebEvent::Pictured`] with this number.
    Picture(u64),
    /// Presses here in the page, counted from its upper left corner, as the user would.
    Press {
        /// To the right.
        x: f64,
        /// Down.
        y: f64,
        /// Two take a word, three a paragraph.
        clicks: u32,
    },
    /// Writes this where the caret of the page is.
    Type(String),
    /// Presses a key in the page: Enter, Tab, Escape, one that takes a letter or one that moves.
    Key(Key),
    /// Stops loading.
    Stop,
    /// Makes everything on the page larger or smaller, from 0.25 to 5. 1 is as it was made.
    Zoom(f64),
    /// Shows the next place with these words, or the one before. The answer is [`WebEvent::Found`].
    Find {
        /// The words. Capitals make no difference.
        words: String,
        /// The one before.
        back: bool,
    },
    /// Leaves the words that were found.
    FindStop,
    /// Turns the sound of the page off, or on again.
    Mute(bool),
    /// Copies, pastes and so on in the page. Its keys and the menus do this by themselves.
    Edit(Does),
    /// Puts cookies into the profile of this view, for every view that has it. What the view is told next waits until they are
    /// there, so a [`WebDo::Go`] after it already has them. The answer is [`WebEvent::Cookies`].
    Cookies {
        /// Any number, to know the answer by.
        id: u64,
        /// The cookies.
        cookies: Vec<Cookie>,
    },
    /// Forgets all that the profile of this view keeps: cookies, storage, caches, workers. A page that is open goes on with what
    /// it has in its hands, so load it again. What the view is told next waits. The answer is [`WebEvent::Cleared`].
    Clear(u64),
    /// Answers [`WebEvent::Asks`]: true allows all of it.
    Answer {
        /// Its number.
        id: u64,
        /// Whether the page may.
        yes: bool,
    },
    /// Lets a download that waits go to this file, with its whole path. It never replaces one: when there is a file already, it
    /// goes on waiting, and [`WebEvent::Failed`] says so.
    Save {
        /// The number from [`WebEvent::Download`].
        id: u64,
        /// The file.
        to: PathBuf,
    },
    /// Stops a download, or refuses one that waits. [`WebEvent::Downloaded`] comes for one that had begun.
    Drop(u64),
}

/// A cookie, for [`WebDo::Cookies`]. Its value is a secret: `Debug` doesn't write it.
#[derive(Clone, PartialEq, Eq)]
pub struct Cookie {
    /// The name of the website's computer, such as `www.example.com`.
    pub site: String,
    /// Also for every name that ends in this one.
    pub below: bool,
    /// Its name.
    pub name: String,
    /// Its value.
    pub value: String,
    /// The part of the website it is for.
    pub path: String,
    /// Only over connections that are encrypted.
    pub secure: bool,
    /// Scripts in the page don't see it.
    pub hidden: bool,
    /// Whether it goes along when another website leads to this one. Without it the web view decides.
    pub across: Option<Across>,
    /// When it ends, in seconds since 1970. Without it, it ends with the program.
    pub until: Option<u64>,
}

/// When a cookie goes along with what another website asks for. `SameSite` in the words of the web.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Across {
    /// Always. Only for a cookie that is `secure`.
    Always,
    /// When the user follows a link.
    Links,
    /// Never.
    Never,
}

impl Cookie {
    /// A cookie for all of this website, only over encrypted connections, that ends with the program.
    pub fn new(site: impl Into<String>, name: impl Into<String>, value: impl Into<String>) -> Self {
        let (site, name, value) = (site.into(), name.into(), value.into());
        Self { site, below: false, name, value, path: "/".into(), secure: true, hidden: false, across: None, until: None }
    }

    /// Whether it can be one: a web view would take some of the others for something else.
    pub fn fits(&self) -> bool {
        let clean = |s: &str| !s.contains(|c: char| c == ';' || c.is_control());
        let site = !self.site.is_empty() && !self.site.starts_with('.') && !self.site.contains(['/', ':', '@', ',', ' ']);
        let name = !self.name.is_empty() && !self.name.contains(['=', ' ']);
        let across = self.secure || self.across != Some(Across::Always);
        site && name
            && across
            && self.path.starts_with('/')
            && [&self.site, &self.name, &self.value, &self.path].into_iter().all(|s| clean(s))
    }
}

impl std::fmt::Debug for Cookie {
    /// Without the value, which would end up in a log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cookie({:?} for {:?})", self.name, self.site)
    }
}

/// A web view that should be on screen, for whoever shows it.
#[derive(Clone)]
pub struct WebView {
    /// The element.
    pub id: u64,
    /// What it shows.
    pub web: Web,
    /// Where it is in the window.
    pub place: Rect,
    /// The part of that which can be seen.
    pub seen: Rect,
    /// Something is in front of it. The system's view would hide that, so it has to go for as long.
    pub covered: bool,
    /// The keyboard is on it.
    pub focused: bool,
}

impl Web {
    /// The page at an address that begins with `https://` or `http://`.
    pub fn url(url: impl Into<String>) -> Self {
        Self::new(Page::Url(url.into()))
    }
    /// A page of the app's own. It can still load pictures and scripts from the web, unless it forbids that itself with a
    /// `Content-Security-Policy`.
    pub fn html(html: impl Into<Arc<str>>) -> Self {
        Self::new(Page::Html(html.into()))
    }
    /// A page made of the app's own files, beginning with this one. `file` is asked for each: it gets the path after
    /// `app://page/`, as `style/main.css`, and gives what is there and its kind, or nothing. It never gets a path that goes
    /// up. It is asked away from the app's own work, and may take its time.
    pub fn served(first: impl Into<String>, file: impl Fn(&str) -> Option<(Vec<u8>, String)> + Send + Sync + 'static) -> Self {
        Self { served: Some(Arc::new(file)), ..Self::new(Page::Own(first.into())) }
    }
    /// The window that a page opened, with the number from [`WebEvent::Window`]. The two pages know each other, as signing in
    /// with another website needs it. It has the profile, the proxy, the messages, the script and the files of the page that
    /// opened it. Say here what it may do, and its size out of sight.
    pub fn opened(id: u64) -> Self {
        Self::new(Page::Opened(id))
    }
    fn new(page: Page) -> Self {
        Self {
            page,
            profile: Profile::Throwaway,
            messages: false,
            allow: None,
            later: None,
            before: None,
            through: None,
            served: None,
            unseen: None,
            extensions: None,
        }
    }
    /// Runs a script in the page before anything of its own does, each time one is loaded. The page can see it. Another
    /// script makes another view.
    pub fn before(mut self, script: impl Into<Arc<str>>) -> Self {
        self.before = Some(script.into());
        self
    }
    /// Gives the page this size while it has no room on screen: when its element is as small as nothing, or scrolled out of
    /// sight. It goes on, and can be read, pictured and pressed.
    pub fn unseen(mut self, width: f64, height: f64) -> Self {
        self.unseen = Some(Size::new(width, height));
        self
    }
    /// Sends everything the page asks for through this proxy, also what is for this computer itself. Where that can't be, it
    /// fails and loads nothing. Views with the same named profile go through the same one. Another proxy makes another view. On
    /// Windows that one may wait up to ten seconds, until the profile's browser with the old proxy has ended.
    pub fn through(mut self, proxy: Through) -> Self {
        self.through = Some(proxy);
        self
    }
    /// Keeps cookies and data on disk, under this name.
    pub fn profile(mut self, name: impl Into<String>) -> Self {
        self.profile = Profile::Named(name.into());
        self
    }
    /// Keeps cookies and data on disk, in this folder, which needs its whole path and is made when it isn't there. Only this may use
    /// it. macOS lets no app choose: there it is kept in a place of the system's, and another folder is another profile.
    pub fn profile_in(mut self, folder: impl Into<PathBuf>) -> Self {
        self.profile = Profile::In(folder.into());
        self
    }
    /// The browser extensions of the profile, which has to be kept. There are no others: one that is left out is removed. The
    /// answer is [`WebEvent::Extensions`], and nothing is loaded before that. An extension gets everything its manifest asks for,
    /// and may see and change all that the user does on websites, so ask the user first. Views with the same profile have to
    /// give the same ones.
    pub fn extensions(mut self, all: impl IntoIterator<Item = Extension>) -> Self {
        self.extensions = Some(all.into_iter().collect());
        self
    }
    /// Lets the page and the app send each other text. Frames in the page can send too.
    pub fn messages(mut self) -> Self {
        self.messages = true;
        self
    }
    /// Decides about everything the page wants, at once: true allows it. The latest view's answer counts.
    pub fn allow(mut self, f: impl Fn(&WebAsk) -> bool + 'static) -> Self {
        self.allow = Some(Rc::new(f));
        self
    }
    /// Lets permissions and downloads wait for an answer, for an app that asks the user: true for what waits. It is only asked
    /// about what `allow` doesn't allow. The app is told with [`WebEvent::Asks`] or [`WebEvent::Download`]. Pages and windows
    /// can't wait: see [`WebAsk::can_wait`].
    pub fn later(mut self, f: impl Fn(&WebAsk) -> bool + 'static) -> Self {
        self.later = Some(Rc::new(f));
        self
    }
    /// This, with all that a window has from the page that opened it.
    #[doc(hidden)]
    pub fn opened_by(self, web: &Self) -> Self {
        Self { page: self.page, allow: self.allow, later: self.later, unseen: self.unseen, ..web.clone() }
    }
    /// Whether the page may do this.
    pub fn allows(&self, ask: &WebAsk) -> bool {
        self.allow.as_ref().is_some_and(|f| f(ask))
    }
    /// Whether this waits for the app's answer, when it isn't allowed already.
    pub fn waits(&self, ask: &WebAsk) -> bool {
        ask.can_wait() && self.later.as_ref().is_some_and(|f| f(ask))
    }
}

impl<M> Cx<M> {
    /// Tells the web view with this key what to do.
    pub fn web(&mut self, key: impl Into<String>, what: WebDo) {
        self.effects.push(Effect::Web(self.to.clone(), key.into(), what));
    }
}

#[test]
fn a_password_is_never_written_down() {
    let proxy = Through::new("127.0.0.1", 8080).sign_in("someone", "a secret");
    assert_eq!(format!("{proxy:?}"), "127.0.0.1:8080 with a password");
}

#[test]
fn the_value_of_a_cookie_is_never_written_down() {
    let cookie = Cookie::new("example.com", "session", "a secret");
    let told = WebDo::Cookies { id: 1, cookies: vec![cookie.clone()] };
    assert_eq!(format!("{told:?}"), "Cookies { id: 1, cookies: [Cookie(\"session\" for \"example.com\")] }");
    assert!(cookie.fits());
    let wrong = [
        Cookie { value: "a; Domain=other.example".into(), ..cookie.clone() },
        Cookie { name: "a=b".into(), ..cookie.clone() },
        Cookie { name: String::new(), ..cookie.clone() },
        Cookie { site: "https://example.com".into(), ..cookie.clone() },
        Cookie { site: ".example.com".into(), ..cookie.clone() },
        Cookie { path: "part".into(), ..cookie.clone() },
        Cookie { value: "a\nb".into(), ..cookie.clone() },
        Cookie { secure: false, across: Some(Across::Always), ..cookie },
    ];
    assert!(wrong.iter().all(|c| !c.fits()));
}

/// What a key does to a text.
fn edits(c: char, shift: bool) -> Option<Does> {
    Some(match c {
        'c' => Does::Copy,
        'x' => Does::Cut,
        'v' => Does::Paste,
        'a' => Does::SelectAll,
        'z' if shift => Does::Redo,
        'z' => Does::Undo,
        _ => return None,
    })
}

impl<A: App> Runtime<A> {
    /// The address of the page in a web view: the one it went to, or the one it was given.
    pub(crate) fn web_address(&self, i: usize) -> Option<String> {
        let n = &self.nodes[i];
        let Kind::Web(web) = &n.el.kind else { return None };
        if n.secret {
            return Some(crate::snapshot::HIDDEN.to_owned());
        }
        let went = self.states.get(&n.id).and_then(|s| s.web.as_ref()).map(|at| at.url.clone());
        Some(went.filter(|u| !u.is_empty()).unwrap_or_else(|| match &web.page {
            Page::Url(u) => u.clone(),
            Page::Html(_) | Page::Opened(_) => "about:blank".into(),
            Page::Own(path) => format!("app://page/{path}"),
        }))
    }

    /// A key that copies, pastes and so on, while the keyboard is on a web view. True when it was one.
    pub(crate) fn key_in_web(&mut self, key: &crate::Key, mods: crate::Mods) -> bool {
        let Some(i) = self.focused.and_then(|id| self.index(id)).filter(|i| matches!(self.nodes[*i].el.kind, Kind::Web(_))) else {
            return false;
        };
        let crate::Key::Char(c) = key else { return false };
        let Some(what) = edits(*c, mods.shift).filter(|_| (mods.meta || mods.ctrl) && !mods.alt) else { return false };
        let id = self.nodes[i].id;
        self.web_edits.push((id, WebDo::Edit(what)));
        true
    }

    pub(crate) fn webs(&mut self) -> Vec<WebView> {
        self.refresh();
        if !self.nodes.iter().any(|n| matches!(n.el.kind, Kind::Web(_))) {
            return Vec::new();
        }
        let window = Rect::from_origin_size((0.0, 0.0), self.env.size);
        let seen = |i: usize| self.nodes[i].rect.intersect(self.nodes[i].clip).intersect(window);
        let order = self.order();
        let mut out = Vec::new();
        for (at, i) in order.iter().enumerate() {
            let n = &self.nodes[*i];
            let Kind::Web(web) = &n.el.kind else { continue };
            let covered = order[at + 1..].iter().any(|j| {
                let both = seen(*j).intersect(seen(*i));
                both.width() > 0.5 && both.height() > 0.5 && self.shows_something(*j)
            });
            out.push(WebView {
                id: n.id,
                web: (**web).clone(),
                place: crate::runtime::inner(n),
                seen: crate::runtime::inner(n).intersect(seen(*i)),
                covered,
                focused: self.focused == Some(n.id),
            });
        }
        out
    }

    /// Whether anything is drawn for this element itself.
    fn shows_something(&self, i: usize) -> bool {
        let el = &self.nodes[i].el;
        !matches!(el.kind, Kind::Box | Kind::List { .. }) || el.look.fill.is_some() || el.look.paint.is_some() || el.look.border.is_some()
    }

    pub(crate) fn web_orders(&mut self) -> Vec<(u64, WebDo)> {
        self.refresh();
        let mut out = std::mem::take(&mut self.web_edits);
        let here: Vec<(String, u64)> =
            self.nodes.iter().filter(|n| matches!(n.el.kind, Kind::Web(_))).filter_map(|n| Some((n.el.key.clone()?, n.id))).collect();
        // One for a view that is nowhere would be done much later, when it comes.
        let last = self.env.window.is_empty() && self.shared.borrow().app.windows().is_empty();
        let me = self.env.window.clone();
        let found = self.take_effects(|e| match e {
            Effect::Web(to, key, what) if to.as_ref().is_none_or(|w| *w == me) => match here.iter().find(|(k, _)| *k == key) {
                Some((_, id)) => Ok(Some((*id, what))),
                None if last || to.is_some() => Ok(None),
                None => Err(Effect::Web(to, key, what)),
            },
            e => Err(e),
        });
        out.extend(found.into_iter().flatten());
        out
    }

    pub(crate) fn web_event(&mut self, id: u64, event: WebEvent) {
        self.refresh();
        let Some(i) = self.index(id) else { return };
        if !matches!(self.nodes[i].el.kind, Kind::Web(_)) {
            return;
        }
        if let WebEvent::At(at) = &event {
            self.states.entry(id).or_default().web = Some(at.clone());
            (self.dirty, self.redraw) = (true, true);
        }
        if let Some(f) = self.nodes[i].el.on_web.clone() {
            self.send(f(event));
        }
    }
}

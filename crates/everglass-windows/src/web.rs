//! What WebView2 only offers through such calls: signing in to a proxy, and steering a page.
//!
//! What a page is told with the browser's own debugging calls stays in here: an app never names one of them.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    BasicAuthenticationRequestedEventHandler, BrowserExtensionEnableCompletedHandler, BrowserExtensionRemoveCompletedHandler,
    CallDevToolsProtocolMethodCompletedHandler, ClearBrowsingDataCompletedHandler, ClientCertificateRequestedEventHandler,
    DownloadStartingEventHandler, FindStartCompletedHandler, NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, PermissionRequestedEventHandler, ProcessFailedEventHandler, ProfileAddBrowserExtensionCompletedHandler,
    ProfileGetBrowserExtensionsCompletedHandler, ScriptDialogOpeningEventHandler, ServerCertificateErrorDetectedEventHandler,
    StateChangedEventHandler, WindowCloseRequestedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::ERROR_INVALID_STATE;
use windows::core::{BOOL, HSTRING, Interface, PWSTR};

/// What the page is asked for in one go, and what then becomes of the answer.
type Then<T> = Box<dyn FnOnce(Result<T, String>)>;

/// A key that can be pressed in a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Tap {
    Enter,
    Tab,
    Escape,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

/// What can be done to the text of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Edit {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    PastePlain,
    Delete,
    SelectAll,
}

/// Whether a view wasn't made because the browser on the folder of its data still runs with other options. Microsoft names this
/// error for that alone.
pub fn in_use(why: &webview2_com::Error) -> bool {
    matches!(why, webview2_com::Error::WindowsError(e) if e.code() == ERROR_INVALID_STATE.to_hresult())
}

/// Why a page can't be reached.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Trouble {
    NoSuchName,
    Refused,
    TimedOut,
    Certificate,
    Offline,
    /// The proxy wants a name and a password. Until [`Page::sign_in`] has answered, this is no end yet.
    Proxy,
    Other(String),
}

/// What a page needs a permission for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Need {
    Camera,
    Microphone,
    Location,
    Notifications,
    Clipboard,
    /// Something else, in a word.
    Other(&'static str),
}

/// A page wants a permission, and waits.
pub struct Wants {
    /// Who asks: an address.
    pub from: String,
    /// What for.
    pub what: Need,
    /// Whether it may, once. The page waits for as long as it isn't called.
    pub answer: Box<dyn FnOnce(bool)>,
}

/// A download that waits to be told where to go.
pub struct Load {
    /// Where it comes from.
    pub url: String,
    /// What the browser would call it.
    pub name: String,
    /// How many bytes it has, if the website says so.
    pub size: Option<u64>,
    /// Where to, or no. The download waits for as long as it isn't called.
    pub answer: Box<dyn FnOnce(Option<PathBuf>)>,
    /// How many bytes are there, and of how many.
    pub far: Box<dyn Fn() -> (u64, Option<u64>)>,
    /// Stops it.
    pub stop: Box<dyn Fn()>,
}

/// What is done once a download ended, with whether all of it is there.
pub type End = Box<dyn FnOnce(bool)>;

/// The page of a web view. WebView2's own handle isn't `Send`, so neither is this: all of it happens on the thread that made
/// the view, which is what WebView2 asks for.
pub struct Page {
    view: ICoreWebView2,
    /// The words that are looked for now.
    words: RefCell<Option<String>>,
}

/// Tries a call, and gives what is wrong as words.
fn said<T>(r: windows::core::Result<T>) -> Result<T, String> {
    r.map_err(|e| e.message())
}

/// For what an older WebView2 doesn't have.
fn newer<T: Interface>(from: &impl Interface) -> Result<T, String> {
    from.cast().map_err(|_| "The WebView2 of this computer is too old for this.".to_owned())
}

impl Page {
    /// The page in this view.
    pub fn new(view: ICoreWebView2) -> Self {
        Self { view, words: RefCell::default() }
    }

    /// Gives the proxy at this host and port its name and password when it asks, and no one else. `refused` is called once when
    /// it doesn't take them. To be called before anything is loaded.
    pub fn sign_in(&self, host: &str, port: u16, name: &str, password: &str, refused: impl Fn() + 'static) -> Result<(), String> {
        let at = [format!("http://{host}:{port}"), format!("{host}:{port}")].map(|a| a.to_lowercase());
        let (name, password) = (HSTRING::from(name), HSTRING::from(password));
        // A page asks for several things at a time, so the proxy may ask a few times before the browser knows the answer.
        const TRIES: u32 = 4;
        let asked = Cell::new((0, Instant::now()));
        let answer = move |ask: &ICoreWebView2BasicAuthenticationRequestedEventArgs| {
            let from = uri(ask)?;
            if !at.contains(&from.trim_end_matches('/').to_lowercase()) {
                return Ok(());
            }
            let (many, last) = asked.get();
            let many = if last.elapsed() > Duration::from_secs(10) { 1 } else { many + 1 };
            asked.set((many, Instant::now()));
            if many > TRIES {
                if many == TRIES + 1 {
                    refused();
                }
                return cancel(ask);
            }
            give(ask, &name, &password)
        };
        let handler = BasicAuthenticationRequestedEventHandler::create(Box::new(move |_, ask| ask.as_ref().map_or(Ok(()), &answer)));
        let view: ICoreWebView2_10 = newer(&self.view)?;
        let mut token = 0;
        // SAFETY: The view is alive, as we hold a reference to it. The handler counts its own references, and WebView2 keeps
        // one for as long as it may call it. The token is written before the call returns.
        #[allow(unsafe_code)]
        said(unsafe { view.add_BasicAuthenticationRequested(&handler, &mut token) })
    }

    /// Asks `frame` whether a frame in the page may go to an address. `ended` is called when a way of the page ends, and what
    /// it gives back is told how, maybe a moment later: the page is there, or why not. That isn't called for a way that was only
    /// stopped. `gone` is called when the page's process ends.
    ///
    /// A server with a wrong certificate is never opened: the browser would offer the user a way past it. The user's own
    /// certificates are never offered to a server.
    ///
    /// `closed` is called when the page closes its window. `window` is told for each window the page asks for whether the user pressed for it, before anyone is asked about it.
    pub fn watch(
        &self,
        window: impl Fn(bool) + 'static,
        frame: impl Fn(String) -> bool + 'static,
        ended: impl Fn() -> Box<dyn FnOnce(Option<Trouble>)> + 'static,
        gone: impl Fn() + 'static,
        closed: impl Fn() + 'static,
    ) -> Result<(), String> {
        let frames = NavigationStartingEventHandler::create(Box::new(move |_, way| {
            let Some(way) = way else { return Ok(()) };
            let mut to = PWSTR::null();
            // SAFETY: What is asked about is alive while its event is handled. The address is written before the call returns,
            // and `take_pwstr` frees it once.
            #[allow(unsafe_code)]
            let to = unsafe {
                way.Uri(&mut to)?;
                take_pwstr(to)
            };
            let yes = frame(to);
            // SAFETY: As above, and the call takes a plain value.
            #[allow(unsafe_code)]
            unsafe {
                way.SetCancel(!yes)
            }
        }));
        // The browser says of a server that was refused for its certificate only that the connection broke off.
        let refused = Rc::new(Cell::new(false));
        let for_it = refused.clone();
        let page = self.other();
        let ends = NavigationCompletedEventHandler::create(Box::new(move |_, way| {
            let Some(way) = way else { return Ok(()) };
            let (mut worked, mut why) = (BOOL::default(), COREWEBVIEW2_WEB_ERROR_STATUS::default());
            // SAFETY: What is asked about is alive while its event is handled, and both are written before the calls return.
            #[allow(unsafe_code)]
            unsafe {
                way.IsSuccess(&mut worked)?;
                way.WebErrorStatus(&mut why)?;
            }
            let wrong = for_it.take();
            let told = ended();
            if worked.as_bool() {
                told(None);
            } else if wrong {
                told(Some(Trouble::Certificate));
            } else if why == COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN {
                // The browser knows more than it says here: its own page, which is there instead, has the name of the error.
                page.run("return document.documentElement.innerText.match(/ERR_[A-Z0-9_]+/)?.[0] ?? '';", move |name| {
                    told(Some(called(&name.unwrap_or_default())));
                });
            } else if why != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
                told(Some(trouble(why)));
            }
            Ok(())
        }));
        let dies = ProcessFailedEventHandler::create(Box::new(move |_, what| {
            let Some(what) = what else { return Ok(()) };
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            // SAFETY: As above.
            #[allow(unsafe_code)]
            unsafe {
                what.ProcessFailedKind(&mut kind)?;
            }
            if matches!(
                kind,
                COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED | COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED
            ) {
                gone();
            }
            Ok(())
        }));
        let wrong = ServerCertificateErrorDetectedEventHandler::create(Box::new(move |_, what| {
            let Some(what) = what else { return Ok(()) };
            refused.set(true);
            // SAFETY: As above, and the call takes a plain value.
            #[allow(unsafe_code)]
            unsafe {
                what.SetAction(COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL)
            }
        }));
        let own = ClientCertificateRequestedEventHandler::create(Box::new(|_, what| {
            let Some(what) = what else { return Ok(()) };
            // SAFETY: As above. Handled without one that was chosen, the browser goes on without a certificate.
            #[allow(unsafe_code)]
            unsafe {
                what.SetHandled(true)
            }
        }));
        let opens = NewWindowRequestedEventHandler::create(Box::new(move |_, what| {
            let Some(what) = what else { return Ok(()) };
            let mut pressed = BOOL::default();
            // SAFETY: What is asked about is alive while its event is handled, and it is written before the call returns.
            #[allow(unsafe_code)]
            unsafe {
                what.IsUserInitiated(&mut pressed)?;
            }
            window(pressed.as_bool());
            Ok(())
        }));
        let shuts = WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
            closed();
            Ok(())
        }));
        let (five, fourteen): (ICoreWebView2_5, ICoreWebView2_14) = (newer(&self.view)?, newer(&self.view)?);
        let mut token = 0;
        // SAFETY: The view is alive, as we hold references to it. Each handler counts its own references, and WebView2 keeps one
        // for as long as it may call it. The token is written before each call returns.
        #[allow(unsafe_code)]
        said(unsafe {
            self.view
                .add_FrameNavigationStarting(&frames, &mut token)
                .and_then(|()| self.view.add_NavigationCompleted(&ends, &mut token))
                .and_then(|()| self.view.add_ProcessFailed(&dies, &mut token))
                .and_then(|()| self.view.add_NewWindowRequested(&opens, &mut token))
                .and_then(|()| self.view.add_WindowCloseRequested(&shuts, &mut token))
                .and_then(|()| fourteen.add_ServerCertificateErrorDetected(&wrong, &mut token))
                .and_then(|()| five.add_ClientCertificateRequested(&own, &mut token))
        })
    }

    /// Tells `wants` about each permission the page asks for, and `began` about each download, which gives back what is done at
    /// its end. The browser neither asks the user itself nor remembers an answer. To be called before anything is loaded.
    pub fn ask_first(&self, wants: impl Fn(Wants) + 'static, began: impl Fn(Load) -> End + 'static) -> Result<(), String> {
        let asks = PermissionRequestedEventHandler::create(Box::new(move |_, what| what.map_or(Ok(()), |what| permission(what, &wants))));
        let loads = DownloadStartingEventHandler::create(Box::new(move |_, what| what.map_or(Ok(()), |what| download(&what, &began))));
        let four: ICoreWebView2_4 = newer(&self.view)?;
        let mut token = 0;
        // SAFETY: The view is alive, as we hold references to it. Each handler counts its own references, and WebView2 keeps one
        // for as long as it may call it. The token is written before each call returns.
        #[allow(unsafe_code)]
        said(unsafe { self.view.add_PermissionRequested(&asks, &mut token).and_then(|()| four.add_DownloadStarting(&loads, &mut token)) })
    }

    /// Shows nothing for `alert`, `confirm` and `prompt`, which the page gets no answer to, and lets it be left without asking.
    /// The browser's own boxes would stop the page until someone answers, also where no one sees it.
    pub fn no_dialogs(&self) -> Result<(), String> {
        let leaves = ScriptDialogOpeningEventHandler::create(Box::new(|_, what| {
            let Some(what) = what else { return Ok(()) };
            let mut kind = COREWEBVIEW2_SCRIPT_DIALOG_KIND::default();
            // SAFETY: What is asked about is alive while its event is handled, and the kind is written before the call returns.
            #[allow(unsafe_code)]
            unsafe {
                what.Kind(&mut kind)?;
                if kind == COREWEBVIEW2_SCRIPT_DIALOG_KIND_BEFOREUNLOAD { what.Accept() } else { Ok(()) }
            }
        }));
        let mut token = 0;
        // SAFETY: The view is alive, as we hold references to it. The handler counts its own references, and WebView2 keeps one for
        // as long as it may call it. The token is written before the call returns.
        #[allow(unsafe_code)]
        said(unsafe {
            self.view
                .Settings()
                .and_then(|s| s.SetAreDefaultScriptDialogsEnabled(false))
                .and_then(|()| self.view.add_ScriptDialogOpening(&leaves, &mut token))
        })
    }

    /// One of the browser's debugging calls. `then` gets the answer, and is always called, once.
    fn ask(&self, what: &str, about: &Value, then: impl FnOnce(Result<Value, String>) + 'static) {
        let then = Rc::new(Cell::new(Some(then)));
        let later = then.clone();
        let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |worked: windows::core::Result<()>, answer| {
            let answer: Value = serde_json::from_str(&answer).unwrap_or_default();
            if let Some(then) = later.take() {
                then(match worked {
                    Ok(()) => Ok(answer),
                    Err(e) => Err(answer["message"].as_str().map_or_else(|| e.message(), str::to_owned)),
                });
            }
            Ok(())
        }));
        let (what, about) = (HSTRING::from(what), HSTRING::from(about.to_string()));
        // SAFETY: The view is alive. WebView2 copies both texts before the call returns, and they live until then. The handler
        // counts its own references.
        #[allow(unsafe_code)]
        let asked = said(unsafe { self.view.CallDevToolsProtocolMethod(&what, &about, &handler) });
        if let Err(why) = asked
            && let Some(then) = then.take()
        {
            then(Err(why));
        }
    }

    /// Runs the body of a function in a world of its own, which sees the same page but none of the page's scripts.
    pub fn run(&self, body: &str, then: impl FnOnce(Result<String, String>) + 'static) {
        let script = format!("(async () => {{\n{body}\n}})()");
        let (one, two) = (self.other(), self.other());
        self.ask("Page.getFrameTree", &json!({}), move |frames| {
            let frame = match frames {
                Ok(f) => f["frameTree"]["frame"]["id"].clone(),
                Err(why) => return then(Err(why)),
            };
            // Asked for again, it is the same world.
            one.ask("Page.createIsolatedWorld", &json!({ "frameId": frame, "worldName": "everglass" }), move |world| {
                let world = match world {
                    Ok(w) => w["executionContextId"].clone(),
                    Err(why) => return then(Err(why)),
                };
                let about = json!({ "expression": script, "contextId": world, "awaitPromise": true, "returnByValue": true });
                two.ask("Runtime.evaluate", &about, move |answer| then(answer.and_then(|a| ran(&a))));
            });
        });
    }

    fn other(&self) -> Self {
        Self::new(self.view.clone())
    }

    /// What the page shows, as a PNG.
    pub fn picture(&self, then: impl FnOnce(Result<Vec<u8>, String>) + 'static) {
        self.ask("Page.captureScreenshot", &json!({ "format": "png" }), move |answer| {
            then(answer.and_then(|a| a["data"].as_str().and_then(bytes).ok_or_else(|| "The browser gave no picture.".into())));
        });
    }

    /// Tells the browser several things in a row, and stops at the first that doesn't work.
    fn all(&self, mut what: std::vec::IntoIter<(&'static str, Value)>, then: Then<()>) {
        let Some((name, about)) = what.next() else { return then(Ok(())) };
        let next = self.other();
        self.ask(name, &about, move |worked| match worked {
            Ok(_) => next.all(what, then),
            Err(why) => then(Err(why)),
        });
    }

    /// A page that no one looks at takes keys as if it had the keyboard.
    fn awake() -> (&'static str, Value) {
        ("Emulation.setFocusEmulationEnabled", json!({ "enabled": true }))
    }

    /// Goes on once the page takes a press or a key. The browser drops them without a word while a page has drawn nothing, until
    /// about half a second after it came. This never holds one back for more than two seconds.
    fn once_heard(&self, then: impl FnOnce() + 'static) {
        if std::env::var_os("EG_OLD").is_some() {
            return then();
        }
        let script = "const end = performance.now() + 2000;
            while (performance.now() < end && !performance.getEntriesByType('paint').length) {
                const came = performance.getEntriesByType('navigation')[0]?.domContentLoadedEventEnd;
                if (came > 0 && performance.now() - came > 800) break;
                await new Promise(r => setTimeout(r, 20));
            }";
        // A page that can't say so, or that goes to another meanwhile, is pressed all the same.
        self.run(script, move |_| then());
    }

    /// Presses here, as often as said, as a mouse would.
    pub fn press(&self, x: f64, y: f64, clicks: u32, then: impl FnOnce(Result<(), String>) + 'static) {
        let mouse = |kind: &str, held: u32, count: u32| {
            let about = json!({ "type": kind, "x": x, "y": y, "button": "left", "buttons": held, "clickCount": count });
            ("Input.dispatchMouseEvent", about)
        };
        let over = ("Input.dispatchMouseEvent", json!({ "type": "mouseMoved", "x": x, "y": y }));
        let mut all = vec![Self::awake(), over];
        all.extend((1..=clicks.clamp(1, 3)).flat_map(|k| [mouse("mousePressed", 1, k), mouse("mouseReleased", 0, k)]));
        let own = self.other();
        self.once_heard(move || own.all(all.into_iter(), Box::new(then)));
    }

    /// Writes this where the caret is.
    pub fn write(&self, text: &str, then: impl FnOnce(Result<(), String>) + 'static) {
        self.all(vec![Self::awake(), ("Input.insertText", json!({ "text": text }))].into_iter(), Box::new(then));
    }

    /// Presses a key.
    pub fn tap(&self, key: Tap, then: impl FnOnce(Result<(), String>) + 'static) {
        // As pages know it, the number Windows has for it, and the letter it writes.
        let (name, number, writes) = match key {
            Tap::Enter => ("Enter", 13, "\r"),
            Tap::Tab => ("Tab", 9, ""),
            Tap::Escape => ("Escape", 27, ""),
            Tap::Backspace => ("Backspace", 8, ""),
            Tap::Delete => ("Delete", 46, ""),
            Tap::Left => ("ArrowLeft", 37, ""),
            Tap::Right => ("ArrowRight", 39, ""),
            Tap::Up => ("ArrowUp", 38, ""),
            Tap::Down => ("ArrowDown", 40, ""),
            Tap::Home => ("Home", 36, ""),
            Tap::End => ("End", 35, ""),
            Tap::PageUp => ("PageUp", 33, ""),
            Tap::PageDown => ("PageDown", 34, ""),
        };
        let about = |kind: &str, text: &str| json!({ "type": kind, "key": name, "code": name, "windowsVirtualKeyCode": number, "nativeVirtualKeyCode": number, "text": text });
        let down = about(if writes.is_empty() { "rawKeyDown" } else { "keyDown" }, writes);
        let all = vec![Self::awake(), ("Input.dispatchKeyEvent", down), ("Input.dispatchKeyEvent", about("keyUp", ""))];
        let own = self.other();
        self.once_heard(move || own.all(all.into_iter(), Box::new(then)));
    }

    /// Copies, pastes and so on.
    pub fn edit(&self, what: Edit, then: impl FnOnce(Result<(), String>) + 'static) {
        let what = match what {
            Edit::Undo => "undo",
            Edit::Redo => "redo",
            Edit::Cut => "cut",
            Edit::Copy => "copy",
            Edit::Paste => "paste",
            Edit::PastePlain => "pasteAndMatchStyle",
            Edit::Delete => "delete",
            Edit::SelectAll => "selectAll",
        };
        // A key that is none, with something to do.
        let about = json!({ "type": "rawKeyDown", "commands": [what] });
        self.all(vec![Self::awake(), ("Input.dispatchKeyEvent", about)].into_iter(), Box::new(then));
    }

    fn finder(&self) -> Result<ICoreWebView2Find, String> {
        let view: ICoreWebView2_28 = newer(&self.view)?;
        // SAFETY: The view is alive, and the call gives an object that counts its own references.
        #[allow(unsafe_code)]
        said(unsafe { view.Find() })
    }

    /// Shows the next place with these words, or the one before. `then` gets how many there are.
    pub fn find(&self, words: &str, back: bool, then: impl FnOnce(u32) + 'static) -> Result<(), String> {
        let find = self.finder()?;
        let count = {
            let find = find.clone();
            move || {
                let mut many = 0;
                // SAFETY: The object is alive, as the closure holds a reference, and the number is written before it returns.
                #[allow(unsafe_code)]
                let read = unsafe { find.MatchCount(&mut many) };
                read.map_or(0, |()| u32::try_from(many).unwrap_or(0))
            }
        };
        if self.words.borrow().as_deref() == Some(words) {
            // SAFETY: The object is alive, and neither call takes anything.
            #[allow(unsafe_code)]
            said(unsafe { if back { find.FindPrevious() } else { find.FindNext() } })?;
            then(count());
            return Ok(());
        }
        let old: ICoreWebView2_2 = newer(&self.view)?;
        // SAFETY: The view is alive, and the call gives an object that counts its own references.
        #[allow(unsafe_code)]
        let around = said(unsafe { old.Environment() })?;
        let around: ICoreWebView2Environment15 = newer(&around)?;
        let term = HSTRING::from(words);
        let done = FindStartCompletedHandler::create(Box::new(move |_| {
            then(count());
            Ok(())
        }));
        // SAFETY: All objects are alive. The words are copied before the call that takes them returns, and the handler counts
        // its own references.
        #[allow(unsafe_code)]
        said(unsafe {
            let how = said(around.CreateFindOptions())?;
            said(how.SetFindTerm(&term))?;
            // The app shows what it finds itself.
            said(how.SetSuppressDefaultFindDialog(true))?;
            said(how.SetShouldHighlightAllMatches(true))?;
            find.Start(&how, &done)
        })?;
        *self.words.borrow_mut() = Some(words.to_owned());
        Ok(())
    }

    /// Leaves the words that were found.
    pub fn find_stop(&self) -> Result<(), String> {
        *self.words.borrow_mut() = None;
        let find = self.finder()?;
        // SAFETY: The object is alive, and the call takes nothing.
        #[allow(unsafe_code)]
        said(unsafe { find.Stop() })
    }

    /// Turns the sound off, or on again.
    pub fn mute(&self, yes: bool) -> Result<(), String> {
        let view: ICoreWebView2_8 = newer(&self.view)?;
        // SAFETY: The view is alive, and the call takes a plain value.
        #[allow(unsafe_code)]
        said(unsafe { view.SetIsMuted(yes) })
    }

    /// Puts the extensions in these folders into the profile of the view. Those with false are there, but don't run. Of the ones
    /// it had, those with a number in `known` that are in none of the folders are removed. `then` is called once, with the number
    /// and the name of each, or what is wrong with it.
    pub fn extensions(
        &self,
        folders: &[(String, bool)],
        known: Vec<String>,
        then: impl FnOnce(Vec<Became>) + 'static,
    ) -> Result<(), String> {
        let view: ICoreWebView2_13 = newer(&self.view)?;
        // SAFETY: The view is alive, and its profile is counted by its own reference.
        #[allow(unsafe_code)]
        let profile: ICoreWebView2Profile7 = newer(&said(unsafe { view.Profile() })?)?;
        let became = Rc::new(RefCell::new(vec![Err(String::new()); folders.len()]));
        let own = profile.clone();
        let end = {
            let became = became.clone();
            move || {
                let became: Vec<Became> = became.take();
                let gone = known.into_iter().filter(|k| !became.iter().flatten().any(|(id, _)| id == k)).collect();
                remove(&own, gone, move || then(became));
            }
        };
        let one = countdown(folders.len() + 1, end);
        for (i, (folder, on)) in folders.iter().enumerate() {
            let (own, done, on) = (became.clone(), one.clone(), *on);
            let added = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |r, it| {
                let what = said(r).and_then(|()| it.ok_or_else(|| "There is no extension.".to_owned())).and_then(|it| {
                    let called = called_as(&it)?;
                    let done = done.clone();
                    enable(&it, on, move || done())?;
                    Ok(called)
                });
                let wrong = what.is_err();
                own.borrow_mut()[i] = what;
                if wrong {
                    done();
                }
                Ok(())
            }));
            // SAFETY: The profile is alive, and the call copies the text. The handler counts its own references, and WebView2
            // keeps one until it has called it.
            #[allow(unsafe_code)]
            if let Err(why) = said(unsafe { profile.AddBrowserExtension(&HSTRING::from(folder), &added) }) {
                became.borrow_mut()[i] = Err(why);
                one();
            }
        }
        one();
        Ok(())
    }

    /// Forgets all that the profile of the view keeps. `then` is called once, unless this gives an error.
    pub fn clear(&self, then: impl FnOnce(Result<(), String>) + 'static) -> Result<(), String> {
        let view: ICoreWebView2_13 = newer(&self.view)?;
        let done = ClearBrowsingDataCompletedHandler::create(Box::new(move |r| {
            then(said(r));
            Ok(())
        }));
        // SAFETY: The view is alive, and its profile is counted by its own reference. The handler counts its own references, and
        // WebView2 keeps one until it has called it.
        #[allow(unsafe_code)]
        unsafe {
            let profile: ICoreWebView2Profile2 = newer(&said(view.Profile())?)?;
            said(profile.ClearBrowsingDataAll(&done))
        }
    }
}

/// Asks about a permission.
fn permission(what: ICoreWebView2PermissionRequestedEventArgs, wants: &impl Fn(Wants)) -> windows::core::Result<()> {
    let (mut kind, mut from) = (COREWEBVIEW2_PERMISSION_KIND::default(), PWSTR::null());
    // SAFETY: What asks is alive, as we hold a reference to it. Both are written before the calls return, and `take_pwstr` frees
    // the text once. The state is a plain value: until there is an answer it is no.
    #[allow(unsafe_code)]
    let (from, later) = unsafe {
        what.PermissionKind(&mut kind)?;
        what.Uri(&mut from)?;
        what.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
        // The browser would keep the answer for all time, where no one could take it back.
        if let Ok(it) = what.cast::<ICoreWebView2PermissionRequestedEventArgs3>() {
            it.SetSavesInProfile(false)?;
        }
        (take_pwstr(from), what.GetDeferral()?)
    };
    let need = match kind {
        COREWEBVIEW2_PERMISSION_KIND_CAMERA => Need::Camera,
        COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => Need::Microphone,
        COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION => Need::Location,
        COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS => Need::Notifications,
        COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ => Need::Clipboard,
        COREWEBVIEW2_PERMISSION_KIND_OTHER_SENSORS => Need::Other("Sensors"),
        COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS => Need::Other("AutomaticDownloads"),
        COREWEBVIEW2_PERMISSION_KIND_FILE_READ_WRITE => Need::Other("FileSystemAccess"),
        COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY => Need::Other("Autoplay"),
        COREWEBVIEW2_PERMISSION_KIND_LOCAL_FONTS => Need::Other("LocalFonts"),
        COREWEBVIEW2_PERMISSION_KIND_MIDI_SYSTEM_EXCLUSIVE_MESSAGES => Need::Other("Midi"),
        COREWEBVIEW2_PERMISSION_KIND_WINDOW_MANAGEMENT => Need::Other("WindowManagement"),
        _ => Need::Other("Other"),
    };
    let answer = move |yes| {
        // SAFETY: Both objects are alive, as the closure holds references to them. The one that waits is ended once, and what is
        // asked about can be written to until then.
        #[allow(unsafe_code)]
        unsafe {
            if yes {
                _ = what.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW);
            }
            _ = later.Complete();
        }
    };
    wants(Wants { from, what: need, answer: Box::new(answer) });
    Ok(())
}

/// Asks about a download.
fn download(what: &ICoreWebView2DownloadStartingEventArgs, began: &impl Fn(Load) -> End) -> windows::core::Result<()> {
    let (mut from, mut to, mut size) = (PWSTR::null(), PWSTR::null(), 0);
    // SAFETY: What asks is alive while its event is handled, and what it gives out counts its own references. All three are
    // written before the calls return, and `take_pwstr` frees each text once. The browser shows nothing of its own.
    #[allow(unsafe_code)]
    let (it, from, to, later) = unsafe {
        let it = what.DownloadOperation()?;
        it.Uri(&mut from)?;
        let from = take_pwstr(from);
        what.ResultFilePath(&mut to)?;
        let to = take_pwstr(to);
        it.TotalBytesToReceive(&mut size)?;
        what.SetHandled(true)?;
        (it, from, to, what.GetDeferral()?)
    };
    let size = u64::try_from(size).ok().filter(|n| *n > 0);
    let name = PathBuf::from(to).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (own, far, stop) = (what.clone(), it.clone(), it.clone());
    let answer = move |to: Option<PathBuf>| {
        // SAFETY: Both objects are alive, as the closure holds references to them. The path is copied before the call that takes
        // it returns. The one that waits is ended once, and what is asked about can be written to until then.
        #[allow(unsafe_code)]
        unsafe {
            let told = match to {
                // The web view crate has said no before this.
                Some(to) => own.SetResultFilePath(&HSTRING::from(to.as_path())).and_then(|()| own.SetCancel(false)),
                None => own.SetCancel(true),
            };
            if told.is_err() {
                // Never somewhere the app didn't say.
                _ = own.SetCancel(true);
            }
            _ = later.Complete();
        }
    };
    let far = move || {
        let mut got = 0;
        // SAFETY: The download is alive, as the closure holds a reference, and the number is written before the call returns.
        #[allow(unsafe_code)]
        let read = unsafe { far.BytesReceived(&mut got) };
        (read.ok().and_then(|()| u64::try_from(got).ok()).unwrap_or(0), size)
    };
    let stop = move || {
        // SAFETY: The download is alive, as the closure holds a reference, and the call takes nothing.
        #[allow(unsafe_code)]
        unsafe {
            _ = stop.Cancel();
        }
    };
    let end = Cell::new(Some(began(Load { url: from, name, size, answer: Box::new(answer), far: Box::new(far), stop: Box::new(stop) })));
    let changes = StateChangedEventHandler::create(Box::new(move |it, _| {
        let Some(it) = it else { return Ok(()) };
        let mut state = COREWEBVIEW2_DOWNLOAD_STATE::default();
        // SAFETY: The download is alive while its event is handled, and the state is written before the call returns.
        #[allow(unsafe_code)]
        unsafe {
            it.State(&mut state)?;
        }
        if state != COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS
            && let Some(end) = end.take()
        {
            end(state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED);
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: The download is alive, the handler counts its own references, and the token is written before the call returns.
    #[allow(unsafe_code)]
    unsafe {
        it.add_StateChanged(&changes, &mut token)
    }
}

/// The number and the name of an extension, or what is wrong with it.
pub type Became = Result<(String, String), String>;

/// Something that does `end` once, when it was called so many times.
fn countdown(times: usize, end: impl FnOnce() + 'static) -> Rc<dyn Fn()> {
    let (left, end) = (Cell::new(times), Cell::new(Some(end)));
    Rc::new(move || {
        left.set(left.get().saturating_sub(1));
        if left.get() == 0
            && let Some(end) = end.take()
        {
            end();
        }
    })
}

/// The number and the name of an extension.
fn called_as(it: &ICoreWebView2BrowserExtension) -> Result<(String, String), String> {
    let (mut id, mut name) = (PWSTR::null(), PWSTR::null());
    // SAFETY: The extension is alive, as we hold a reference to it. Each call writes a text of its own that is ours to free,
    // which `take_pwstr` does once.
    #[allow(unsafe_code)]
    unsafe {
        said(it.Id(&mut id))?;
        let id = take_pwstr(id);
        said(it.Name(&mut name))?;
        Ok((id, take_pwstr(name)))
    }
}

/// Turns an extension on or off. `then` is called once, unless this gives an error.
fn enable(it: &ICoreWebView2BrowserExtension, on: bool, then: impl FnOnce() + 'static) -> Result<(), String> {
    let done = BrowserExtensionEnableCompletedHandler::create(Box::new(move |_| {
        then();
        Ok(())
    }));
    // SAFETY: As in [`Page::extensions`].
    #[allow(unsafe_code)]
    said(unsafe { it.Enable(on, &done) })
}

/// Removes the extensions with these numbers from a profile. `then` is called once, also when that didn't work.
fn remove(profile: &ICoreWebView2Profile7, gone: Vec<String>, then: impl FnOnce() + 'static) {
    let one = countdown(1, then);
    if gone.is_empty() {
        return one();
    }
    let last = one.clone();
    let listed = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |_, all| {
        let found: Vec<_> = all.iter().flat_map(each).filter(|it| called_as(it).is_ok_and(|(id, _)| gone.contains(&id))).collect();
        let last = last.clone();
        let one = countdown(found.len() + 1, move || last());
        for it in found {
            let left = one.clone();
            let removed = BrowserExtensionRemoveCompletedHandler::create(Box::new(move |_| {
                left();
                Ok(())
            }));
            // SAFETY: As in [`Page::extensions`].
            #[allow(unsafe_code)]
            if unsafe { it.Remove(&removed) }.is_err() {
                one();
            }
        }
        one();
        Ok(())
    }));
    // SAFETY: As in [`Page::extensions`].
    #[allow(unsafe_code)]
    if unsafe { profile.GetBrowserExtensions(&listed) }.is_err() {
        one();
    }
}

/// The extensions in a list.
fn each(all: &ICoreWebView2BrowserExtensionList) -> Vec<ICoreWebView2BrowserExtension> {
    let mut many = 0;
    // SAFETY: The list is alive while it is lent to us. The count is written before the call returns, and no place past it is
    // asked for.
    #[allow(unsafe_code)]
    unsafe {
        if all.Count(&mut many).is_err() {
            return Vec::new();
        }
        (0..many).filter_map(|i| all.GetValueAtIndex(i).ok()).collect()
    }
}

/// Who asks for a name and a password.
fn uri(ask: &ICoreWebView2BasicAuthenticationRequestedEventArgs) -> windows::core::Result<String> {
    let mut out = PWSTR::null();
    // SAFETY: What asks is alive while its event is handled. It writes a text of its own that is ours to free.
    #[allow(unsafe_code)]
    unsafe {
        ask.Uri(&mut out)?;
    }
    // Frees it.
    Ok(take_pwstr(out))
}

fn give(ask: &ICoreWebView2BasicAuthenticationRequestedEventArgs, name: &HSTRING, password: &HSTRING) -> windows::core::Result<()> {
    // SAFETY: What asks is alive while its event is handled, and so is the answer it gives out. Both texts are copied before the
    // calls return.
    #[allow(unsafe_code)]
    unsafe {
        let answer = ask.Response()?;
        answer.SetUserName(name)?;
        answer.SetPassword(password)
    }
}

fn cancel(ask: &ICoreWebView2BasicAuthenticationRequestedEventArgs) -> windows::core::Result<()> {
    // SAFETY: What asks is alive while its event is handled, and the call takes a plain value.
    #[allow(unsafe_code)]
    unsafe {
        ask.SetCancel(true)
    }
}

/// Why, by the name on the browser's own page.
fn called(name: &str) -> Trouble {
    match name.trim_start_matches("ERR_") {
        "NAME_NOT_RESOLVED" => Trouble::NoSuchName,
        "CONNECTION_REFUSED" => Trouble::Refused,
        "TIMED_OUT" | "CONNECTION_TIMED_OUT" => Trouble::TimedOut,
        "INTERNET_DISCONNECTED" => Trouble::Offline,
        n if n.starts_with("CERT_") => Trouble::Certificate,
        "" => Trouble::Other("The browser doesn't say why.".into()),
        _ => Trouble::Other(format!("The browser calls it {name}.")),
    }
}

/// Why, by the browser's number.
fn trouble(why: COREWEBVIEW2_WEB_ERROR_STATUS) -> Trouble {
    match why {
        COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED => Trouble::NoSuchName,
        COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT => Trouble::Refused,
        COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT => Trouble::TimedOut,
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED => Trouble::Certificate,
        COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED => Trouble::Offline,
        COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE => Trouble::Other("There is no way to this server.".into()),
        COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET => {
            Trouble::Other("The connection broke off.".into())
        }
        COREWEBVIEW2_WEB_ERROR_STATUS_ERROR_HTTP_INVALID_SERVER_RESPONSE => {
            Trouble::Other("The server's answer can't be understood.".into())
        }
        COREWEBVIEW2_WEB_ERROR_STATUS_REDIRECT_FAILED => Trouble::Other("The server sends the page on in a circle.".into()),
        COREWEBVIEW2_WEB_ERROR_STATUS_VALID_PROXY_AUTHENTICATION_REQUIRED => Trouble::Proxy,
        other => Trouble::Other(format!("The browser gives the number {} for it.", other.0)),
    }
}

/// What a script gave back, or what went wrong in it.
fn ran(answer: &Value) -> Result<String, String> {
    let wrong = &answer["exceptionDetails"];
    if wrong.is_null() {
        return Ok(answer["result"]["value"].as_str().unwrap_or_default().to_owned());
    }
    let words = wrong["exception"]["description"].as_str().or(wrong["exception"]["value"].as_str()).or(wrong["text"].as_str());
    Err(words.unwrap_or("The script failed.").to_owned())
}

/// Bytes that were written as letters, in Base64.
fn bytes(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut held, mut bits) = (0_u32, 0);
    for b in text.trim_end_matches('=').bytes() {
        let six = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        held = held << 6 | u32::from(six);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
            held &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_of_webview2_say_why() {
        assert_eq!(trouble(COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED), Trouble::NoSuchName);
        assert_eq!(trouble(COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID), Trouble::Certificate);
        assert_eq!(called("ERR_CONNECTION_REFUSED"), Trouble::Refused);
        assert_eq!(called("ERR_CERT_DATE_INVALID"), Trouble::Certificate);
        assert!(matches!(called(""), Trouble::Other(_)));
    }

    #[test]
    fn letters_become_bytes() {
        assert_eq!(bytes("aGVsbG8="), Some(b"hello".to_vec()));
        assert_eq!(bytes("/+8A"), Some(vec![0xff, 0xef, 0]));
        assert_eq!(bytes("no way"), None);
    }

    #[test]
    fn scripts_give_text_or_what_went_wrong() {
        assert_eq!(ran(&json!({ "result": { "type": "string", "value": "yes" } })), Ok("yes".into()));
        let wrong = json!({ "result": {}, "exceptionDetails": { "text": "Uncaught", "exception": { "description": "Error: as told" } } });
        assert_eq!(ran(&wrong), Err("Error: as told".into()));
    }
}

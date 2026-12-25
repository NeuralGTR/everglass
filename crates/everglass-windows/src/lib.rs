//! What WebView2 only offers through calls that Rust can't check: signing in to a proxy, and steering a page. It holds no
//! other `unsafe`, and there is as little of it as possible. On other systems it is empty.
//!
//! What a page is told with the browser's own debugging calls stays in here: an app never names one of them.
#![cfg(target_os = "windows")]
#![warn(missing_docs)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2_2, ICoreWebView2_8, ICoreWebView2_10, ICoreWebView2_28,
    ICoreWebView2BasicAuthenticationRequestedEventArgs, ICoreWebView2Environment15, ICoreWebView2Find,
};
use webview2_com::{
    BasicAuthenticationRequestedEventHandler, CallDevToolsProtocolMethodCompletedHandler, FindStartCompletedHandler, take_pwstr,
};
use windows::core::{HSTRING, Interface, PWSTR};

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
    SelectAll,
}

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

    /// Presses here, as often as said, as a mouse would.
    pub fn press(&self, x: f64, y: f64, clicks: u32, then: impl FnOnce(Result<(), String>) + 'static) {
        let mouse = |kind: &str, held: u32, count: u32| {
            let about = json!({ "type": kind, "x": x, "y": y, "button": "left", "buttons": held, "clickCount": count });
            ("Input.dispatchMouseEvent", about)
        };
        let over = ("Input.dispatchMouseEvent", json!({ "type": "mouseMoved", "x": x, "y": y }));
        let mut all = vec![Self::awake(), over];
        all.extend((1..=clicks.clamp(1, 3)).flat_map(|k| [mouse("mousePressed", 1, k), mouse("mouseReleased", 0, k)]));
        self.all(all.into_iter(), Box::new(then));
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
        self.all(all.into_iter(), Box::new(then));
    }

    /// Copies, pastes and so on.
    pub fn edit(&self, what: Edit, then: impl FnOnce(Result<(), String>) + 'static) {
        let what = match what {
            Edit::Undo => "undo",
            Edit::Redo => "redo",
            Edit::Cut => "cut",
            Edit::Copy => "copy",
            Edit::Paste => "paste",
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

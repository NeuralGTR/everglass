//! What the web view crate doesn't tell: which frame goes somewhere, why a page can't be reached, who asks for a camera, and
//! what becomes of downloads.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSError, NSString};
use objc2_web_kit::{
    WKDownload, WKFrameInfo, WKMediaCaptureType, WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate,
    WKNavigationResponse, WKPermissionDecision, WKSecurityOrigin, WKUIDelegate, WKWebView,
};

use crate::Room;
use crate::load::{End, Load, Loads};

/// Why a page can't be reached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// There is no computer of this name.
    NoSuchName,
    /// The computer doesn't take the connection.
    Refused,
    /// No answer came in time.
    TimedOut,
    /// The computer can't show that it is who it says.
    Certificate,
    /// This computer has no network.
    Offline,
    /// It wants a name and a password, or doesn't take the ones it got. Behind a proxy that is the proxy.
    SignIn(String),
    /// Something else, in the system's words.
    Other(String),
}

type Before = Box<dyn Fn(bool)>;
type Failed = Box<dyn Fn(Option<String>, Trouble)>;

/// A page wants to use the camera or the microphone.
pub struct Wants {
    /// Who asks: the beginning of an address.
    pub from: String,
    /// The camera.
    pub camera: bool,
    /// The microphone.
    pub microphone: bool,
    /// Whether it may. It has to be called, once: the system stops the app when it never gets an answer.
    pub answer: Box<dyn FnOnce(bool)>,
}

/// Who is told what happens to a page.
pub struct Watcher {
    /// Called right before the page's own delegate is asked whether something may go somewhere, with whether that is a frame.
    pub before: Box<dyn Fn(bool)>,
    /// The address, where the system says it, and why it can't be reached.
    pub failed: Box<dyn Fn(Option<String>, Trouble)>,
    /// The page closes its window.
    pub closed: Box<dyn Fn()>,
    /// The page wants a camera or a microphone.
    pub wants: Box<dyn Fn(Wants)>,
    /// A download begins. What it gives back is called at the end.
    pub began: Box<dyn Fn(Load) -> End>,
}

struct Told {
    /// The delegate that was there. It is kept here as well, since a page doesn't keep its own.
    old: Retained<ProtocolObject<dyn WKNavigationDelegate>>,
    before: Before,
    failed: Failed,
    loads: Retained<Loads>,
}

/// Why, by the system's number. Nothing when it was only stopped.
fn trouble(domain: &str, code: isize, words: impl FnOnce() -> String) -> Option<Trouble> {
    match (domain, code) {
        // Stopped, by the app or by going elsewhere.
        ("NSURLErrorDomain", -999) => None,
        // Not allowed, or it became a download.
        ("WebKitErrorDomain", 102) => None,
        ("NSURLErrorDomain", -1003 | -1006) => Some(Trouble::NoSuchName),
        ("NSURLErrorDomain", -1004) => Some(Trouble::Refused),
        ("NSURLErrorDomain", -1001) => Some(Trouble::TimedOut),
        ("NSURLErrorDomain", -1204..=-1201) => Some(Trouble::Certificate),
        ("NSURLErrorDomain", -1009) => Some(Trouble::Offline),
        ("NSURLErrorDomain", -1013) => Some(Trouble::SignIn(words())),
        _ => Some(Trouble::Other(words())),
    }
}

impl Told {
    fn failed(&self, error: &NSError) {
        let words = || error.localizedDescription().to_string();
        let Some(why) = trouble(&error.domain().to_string(), error.code(), words) else { return };
        let at = error.userInfo().objectForKey(&NSString::from_str("NSErrorFailingURLStringKey"));
        (self.failed)(at.and_then(|a| a.downcast::<NSString>().ok()).map(|a| a.to_string()), why);
    }
}

#[allow(unsafe_code)]
mod class {
    use super::*;

    define_class!(
        // SAFETY: NSObject asks nothing of its subclasses, and this one has no Drop.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "EverglassWatch"]
        #[ivars = Told]
        pub(super) struct Watch;

        impl Watch {
            // SAFETY: This is the method of NSObject, which takes a selector and gives a yes or a no.
            #[unsafe(method(respondsToSelector:))]
            fn responds(&self, what: Sel) -> bool {
                // SAFETY: The same method of the class above this one.
                let own: bool = unsafe { msg_send![super(self), respondsToSelector: what] };
                own || self.ivars().old.respondsToSelector(what)
            }

            // SAFETY: This is the method of NSObject, which gives an object that isn't counted for who asks. It lives as long
            // as this one, which keeps it.
            #[unsafe(method(forwardingTargetForSelector:))]
            fn other(&self, _what: Sel) -> *const AnyObject {
                let old: &ProtocolObject<dyn WKNavigationDelegate> = &self.ivars().old;
                std::ptr::from_ref(old).cast()
            }
        }

        // SAFETY: NSObject does all of this.
        unsafe impl NSObjectProtocol for Watch {}

        // SAFETY: These have the forms that WebKit's own headers give them.
        unsafe impl WKNavigationDelegate for Watch {
            #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
            fn goes(&self, page: &WKWebView, action: &WKNavigationAction, answer: &block2::DynBlock<dyn Fn(WKNavigationActionPolicy)>) {
                // SAFETY: Both only read, on the main thread. A new window has no frame yet.
                let frame = unsafe { action.targetFrame().is_some_and(|f| !f.isMainFrame()) };
                (self.ivars().before)(frame);
                // SAFETY: It gets what WebKit sent, unchanged, and calls the answer once, as WebKit wants.
                unsafe { self.ivars().old.webView_decidePolicyForNavigationAction_decisionHandler(page, action, answer) };
            }

            #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
            fn asked_for(&self, _page: &WKWebView, _action: &WKNavigationAction, it: &WKDownload) {
                self.ivars().loads.follow(it);
            }

            #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
            fn turned_out(&self, _page: &WKWebView, _answer: &WKNavigationResponse, it: &WKDownload) {
                self.ivars().loads.follow(it);
            }

            #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
            fn unreachable(&self, _page: &WKWebView, _way: Option<&WKNavigation>, error: &NSError) {
                self.ivars().failed(error);
            }

            #[unsafe(method(webView:didFailNavigation:withError:))]
            fn broke(&self, _page: &WKWebView, _way: Option<&WKNavigation>, error: &NSError) {
                self.ivars().failed(error);
            }
        }
    );

    pub(super) struct Shut {
        /// The delegate that was there, kept as above.
        pub old: Retained<ProtocolObject<dyn WKUIDelegate>>,
        pub closed: Box<dyn Fn()>,
        pub wants: Box<dyn Fn(Wants)>,
    }

    define_class!(
        // SAFETY: NSObject asks nothing of its subclasses, and this one has no Drop.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "EverglassShut"]
        #[ivars = Shut]
        pub(super) struct Shuts;

        impl Shuts {
            // SAFETY: As for `Watch`.
            #[unsafe(method(respondsToSelector:))]
            fn responds(&self, what: Sel) -> bool {
                // SAFETY: The same method of the class above this one.
                let own: bool = unsafe { msg_send![super(self), respondsToSelector: what] };
                own || self.ivars().old.respondsToSelector(what)
            }

            // SAFETY: As for `Watch`.
            #[unsafe(method(forwardingTargetForSelector:))]
            fn other(&self, _what: Sel) -> *const AnyObject {
                let old: &ProtocolObject<dyn WKUIDelegate> = &self.ivars().old;
                std::ptr::from_ref(old).cast()
            }
        }

        // SAFETY: NSObject does all of this.
        unsafe impl NSObjectProtocol for Shuts {}

        // SAFETY: These have the forms that WebKit's own headers give them.
        unsafe impl WKUIDelegate for Shuts {
            #[unsafe(method(webViewDidClose:))]
            fn closed(&self, _page: &WKWebView) {
                (self.ivars().closed)();
            }

            #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
            fn wants(
                &self,
                _page: &WKWebView,
                from: &WKSecurityOrigin,
                _frame: &WKFrameInfo,
                what: WKMediaCaptureType,
                answer: &block2::DynBlock<dyn Fn(WKPermissionDecision)>,
            ) {
                // SAFETY: These only read, on the main thread.
                let (kind, host, port) = unsafe { (from.protocol(), from.host(), from.port()) };
                let port = if port == 0 { String::new() } else { format!(":{port}") };
                let answer = answer.copy();
                (self.ivars().wants)(Wants {
                    from: format!("{kind}://{host}{port}"),
                    // A kind that isn't known yet counts as both.
                    camera: what != WKMediaCaptureType::Microphone,
                    microphone: what != WKMediaCaptureType::Camera,
                    answer: Box::new(move |yes| {
                        answer.call((if yes { WKPermissionDecision::Grant } else { WKPermissionDecision::Deny },));
                    }),
                });
            }
        }
    );

    impl Shuts {
        pub(super) fn new(main: MainThreadMarker, shut: Shut) -> Retained<Self> {
            let this = main.alloc::<Self>().set_ivars(shut);
            // SAFETY: NSObject's `init` can be called on every object that was just made.
            unsafe { msg_send![super(this), init] }
        }
    }

    impl Watch {
        pub(super) fn new(main: MainThreadMarker, told: Told) -> Retained<Self> {
            let this = main.alloc::<Self>().set_ivars(told);
            // SAFETY: NSObject's `init` can be called on every object that was just made.
            unsafe { msg_send![super(this), init] }
        }
    }
}

pub(crate) struct Watching {
    _watch: Retained<class::Watch>,
    _shuts: Retained<class::Shuts>,
}

impl Room {
    /// Tells what happens to the page in it, beside what its own delegate does.
    #[allow(unsafe_code)]
    pub fn watch(&self, main: MainThreadMarker, who: Watcher) -> Result<(), String> {
        let Watcher { before, failed, closed, wants, began } = who;
        let page = self.page().ok_or("There is no page.")?;
        // SAFETY: This only reads a property, on the main thread, where web views are.
        let old = unsafe { page.navigationDelegate() }.ok_or("The page has nobody to ask.")?;
        let watch = class::Watch::new(main, Told { old, before, failed, loads: Loads::new(main, began) });
        // SAFETY: On the main thread, with a plain value. A script may then ask for a window only right after a press.
        unsafe { page.configuration().preferences().setJavaScriptCanOpenWindowsAutomatically(false) };
        // SAFETY: This is the main thread. The page doesn't keep its delegate, but forgets it when it is gone, and the room
        // keeps it until then.
        unsafe { page.setNavigationDelegate(Some(ProtocolObject::from_ref(&*watch))) };
        // SAFETY: As above.
        let old = unsafe { page.UIDelegate() }.ok_or("The page has nobody to ask.")?;
        let shuts = class::Shuts::new(main, class::Shut { old, closed, wants });
        // SAFETY: As above.
        unsafe { page.setUIDelegate(Some(ProtocolObject::from_ref(&*shuts))) };
        self.watching.set(Some(Watching { _watch: watch, _shuts: shuts }));
        Ok(())
    }
}

/// What the room keeps for its page.
pub(crate) type Kept = Cell<Option<Watching>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_of_macos_say_why() {
        let why = |domain, code| trouble(domain, code, || "words".into());
        assert_eq!(why("NSURLErrorDomain", -1003), Some(Trouble::NoSuchName));
        assert_eq!(why("NSURLErrorDomain", -1202), Some(Trouble::Certificate));
        assert_eq!(why("NSURLErrorDomain", -1013), Some(Trouble::SignIn("words".into())));
        assert_eq!(why("NSURLErrorDomain", -1200), Some(Trouble::Other("words".into())));
        assert_eq!(why("NSURLErrorDomain", -999), None);
        assert_eq!(why("WebKitErrorDomain", 102), None);
        assert_eq!(why("NSPOSIXErrorDomain", -1003), Some(Trouble::Other("words".into())));
    }
}

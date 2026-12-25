//! A proxy that everything of a page goes through.

use std::cell::Cell;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::null_mut;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, Sel};
use objc2::{ClassType, MainThreadMarker, msg_send, sel};
use objc2_foundation::{NSArray, NSError, NSString};
use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore, WKPreferences, WKWebView, WKWebViewConfiguration};

use crate::Room;

/// Every address made of numbers and every name of this computer. The system never sends its own addresses through a proxy,
/// whichever way they are written, and it has others than `127.0.0.1`.
const RULES: &str = r#"[
{"trigger": {"url-filter": "^[a-z]+:/+([^/]*@)?[0-9]+\\.[0-9]+\\.[0-9]+\\.[0-9]+[:/]"}, "action": {"type": "block"}},
{"trigger": {"url-filter": "^[a-z]+:/+([^/]*@)?\\["}, "action": {"type": "block"}},
{"trigger": {"url-filter": "^[a-z]+:/+([^/]*[.@])?localhost\\.?[:/]"}, "action": {"type": "block"}}
]"#;

#[allow(unsafe_code)]
// SAFETY: These are the two calls of the system's own library that find another one, as its manual gives them.
unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// Finds a call of the Network library. Linked as usual, an app would not start at all on a macOS that lacks it.
#[allow(unsafe_code)]
fn call(name: &CStr) -> Option<*mut c_void> {
    const NOW: c_int = 2;
    let library = c"/System/Library/Frameworks/Network.framework/Network";
    // SAFETY: Both get texts that end as C wants it, and a library that isn't there gives null, which is looked at. It is
    // the system's own and stays loaded.
    let found = unsafe {
        let library = dlopen(library.as_ptr(), NOW);
        if library.is_null() { null_mut() } else { dlsym(library, name.as_ptr()) }
    };
    (!found.is_null()).then_some(found)
}

type Host = unsafe extern "C" fn(*const c_char, *const c_char) -> *mut NSObject;
type Connect = unsafe extern "C" fn(*mut NSObject, *mut c_void) -> *mut NSObject;
type SignIn = unsafe extern "C" fn(*mut NSObject, *const c_char, *const c_char);
type Around = unsafe extern "C" fn(*mut NSObject, bool);

/// What WebKit does ahead of what a page asks for. It then connects by itself, and the rules for pages don't hold for that: a
/// press on a link to this computer connected to it before anyone was asked whether the page may go there.
const AHEAD: [&str; 3] = ["LinkPreconnect", "LinkPreconnectEarlyHintsEnabled", "SpeculationRulesPrefetchEnabled"];

/// Turns off what WebKit does ahead. False when it has no such switch for links.
#[allow(unsafe_code)]
fn nothing_ahead(how: &WKPreferences) -> bool {
    // SAFETY: On the main thread. The calls are Apple's own, but not in its manual, so each is looked for before it is used. The
    // first gives a list of objects, each with a name, and the last takes a yes or a no and one of these.
    unsafe {
        let class = WKPreferences::class();
        let knows: bool = msg_send![how, respondsToSelector: sel!(_setEnabled:forFeature:)];
        let lists: bool = msg_send![class, respondsToSelector: sel!(_features)];
        if !knows || !lists {
            return false;
        }
        let all: Option<Retained<NSArray<NSObject>>> = msg_send![class, _features];
        let mut links = false;
        for one in all.iter().flat_map(|a| a.iter()) {
            let named: bool = msg_send![&*one, respondsToSelector: sel!(key)];
            let name: Option<Retained<NSString>> = if named { msg_send![&*one, key] } else { None };
            let Some(name) = name.map(|n| n.to_string()).filter(|n| AHEAD.contains(&&**n)) else { continue };
            links |= name == AHEAD[0];
            let () = msg_send![how, _setEnabled: false, forFeature: &*one];
        }
        links
    }
}

/// What the page is made with, and what the pages of its extensions are made with. Each is a copy that has the same
/// preferences and rules as the first.
#[allow(unsafe_code)]
fn pages(page: &WKWebView) -> Vec<Retained<WKWebViewConfiguration>> {
    // SAFETY: These only read, on the main thread, where web views are. The second is there from macOS 15.4 on.
    unsafe {
        let own = page.configuration();
        let extensions = if objc2::available!(macos = 15.4) { own.webExtensionController() } else { None };
        let theirs = extensions.map(|all| all.configuration().webViewConfiguration());
        std::iter::once(own).chain(theirs).collect()
    }
}

impl Room {
    /// Sends all that the page in it asks for through this HTTP proxy, and nothing past it when that can't be reached. It
    /// holds for every page with the same store of data. The system never sends what is for this computer itself through a
    /// proxy, and calls neither. So the page can't make calls, and addresses made of numbers and `localhost` are blocked.
    ///
    /// The page may load something once `then` was called without an error.
    #[allow(unsafe_code)]
    pub fn through(
        &self,
        main: MainThreadMarker,
        host: &str,
        port: u16,
        sign_in: Option<(&str, &str)>,
        then: impl FnOnce(Result<(), String>) + 'static,
    ) -> Result<(), String> {
        const OLD: &str = "A web page needs macOS 14 or newer to go through a proxy.";
        if !objc2::available!(macos = 14.0) {
            return Err(OLD.into());
        }
        let page = self.page().ok_or("There is no page.")?;
        let text = |s: &str| CString::new(s).map_err(|_| "What is said of the proxy has a zero in it.".to_owned());
        let (host, port) = (text(host)?, text(&port.to_string())?);
        let sign_in = sign_in.map(|(name, password)| Ok::<_, String>((text(name)?, text(password)?))).transpose()?;
        let find = |name| call(name).ok_or(OLD);
        let (at, connect) = (find(c"nw_endpoint_create_host")?, find(c"nw_proxy_config_create_http_connect")?);
        let (sign, around) = (find(c"nw_proxy_config_set_username_and_password")?, find(c"nw_proxy_config_set_failover_allowed")?);
        // SAFETY: The four have these forms in the system's `Network/endpoint.h` and `Network/proxy_config.h`. What the first
        // two make is an Objective-C object that is counted once for the caller, which is what `from_raw` takes over. The
        // texts live until the end of this function, and the calls copy them.
        let proxy = unsafe {
            let at = std::mem::transmute::<*mut c_void, Host>(at)(host.as_ptr(), port.as_ptr());
            let at = Retained::from_raw(at).ok_or("This is no address of a proxy.")?;
            let connect = std::mem::transmute::<*mut c_void, Connect>(connect);
            let proxy =
                Retained::from_raw(connect(Retained::as_ptr(&at).cast_mut(), null_mut())).ok_or("This is no address of a proxy.")?;
            let own = Retained::as_ptr(&proxy).cast_mut();
            if let Some((name, password)) = &sign_in {
                std::mem::transmute::<*mut c_void, SignIn>(sign)(own, name.as_ptr(), password.as_ptr());
            }
            std::mem::transmute::<*mut c_void, Around>(around)(own, false);
            proxy
        };
        // SAFETY: This is the main thread, where web views are, and the property is a list of just such objects from macOS 14.
        unsafe {
            let store = page.configuration().websiteDataStore();
            let () = msg_send![&*store, setProxyConfigurations: &*NSArray::from_retained_slice(&[proxy])];
        }
        self.close_ways_around(main, then)
    }

    /// Closes what goes past the proxy, for this page alone.
    #[allow(unsafe_code)]
    pub fn close_ways_around(&self, main: MainThreadMarker, then: impl FnOnce(Result<(), String>) + 'static) -> Result<(), String> {
        let page = self.page().ok_or("There is no page.")?;
        // SAFETY: This is the main thread, where web views are. Both calls are Apple's own, but not in its manual, so they are
        // looked for first. They take a yes or a no.
        unsafe {
            for how in pages(&page) {
                let how = how.preferences();
                let knows = |call: Sel| -> bool { msg_send![&*how, respondsToSelector: call] };
                if !knows(sel!(_setPeerConnectionEnabled:)) || !knows(sel!(_setDNSPrefetchingEnabled:)) {
                    return Err("This macOS has no way to keep a page from calls past the proxy.".into());
                }
                let () = msg_send![&*how, _setPeerConnectionEnabled: false];
                let () = msg_send![&*how, _setDNSPrefetchingEnabled: false];
                if !nothing_ahead(&how) {
                    return Err("This macOS has no way to keep a page from connecting to a link past the proxy.".into());
                }
            }
        }
        let then = Cell::new(Some(then));
        let answer = RcBlock::new(move |rules: *mut WKContentRuleList, error: *mut NSError| {
            // SAFETY: The system hands over the rules or an error, which live as long as the call, on the main thread.
            let done = unsafe {
                match rules.as_ref() {
                    Some(rules) => {
                        for how in pages(&page) {
                            how.userContentController().addContentRuleList(rules);
                        }
                        Ok(())
                    }
                    None => Err(crate::page::why(error)),
                }
            };
            if let Some(then) = then.take() {
                then(done);
            }
        });
        // SAFETY: This is the main thread, and the answer is what the system wants there.
        unsafe {
            let store = WKContentRuleListStore::defaultStore(main).ok_or("The system keeps no rules for pages.")?;
            let (name, rules) = (NSString::from_str("everglass-proxy-1"), NSString::from_str(RULES));
            store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(Some(&name), Some(&rules), Some(&answer));
        }
        Ok(())
    }

    /// Whether the pages of this store go through a proxy already.
    #[allow(unsafe_code)]
    pub fn goes_through(&self, _: MainThreadMarker) -> bool {
        let Some(page) = self.page().filter(|_| objc2::available!(macos = 14.0)) else { return false };
        // SAFETY: As above, and this only reads.
        let all: Option<Retained<NSArray<NSObject>>> = unsafe { msg_send![&*page.configuration().websiteDataStore(), proxyConfigurations] };
        all.is_some_and(|a| a.count() > 0)
    }
}

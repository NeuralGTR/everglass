//! What a web view keeps: putting cookies there, and clearing it.

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{
    NSDate, NSHTTPCookie, NSHTTPCookieDomain, NSHTTPCookieExpires, NSHTTPCookieName, NSHTTPCookiePath, NSHTTPCookiePropertyKey,
    NSHTTPCookieSecure, NSHTTPCookieValue, NSMutableDictionary, NSString, ns_string,
};
use objc2_web_kit::WKWebsiteDataStore;

use crate::Room;

/// A cookie. It has no `Debug`, as its value is a secret.
pub struct Cookie<'a> {
    /// The website. With a dot in front it is for those below it too.
    pub site: &'a str,
    /// Its name.
    pub name: &'a str,
    /// Its value.
    pub value: &'a str,
    /// The part of the website it is for.
    pub path: &'a str,
    /// Only over connections that are encrypted.
    pub secure: bool,
    /// Scripts in the page don't see it.
    pub hidden: bool,
    /// `lax`, `strict` or `none`.
    pub across: Option<&'a str>,
    /// When it ends, in seconds since 1970.
    pub until: Option<u64>,
}

impl Cookie<'_> {
    #[allow(unsafe_code)]
    fn made(&self) -> Option<Retained<NSHTTPCookie>> {
        let all = NSMutableDictionary::<NSHTTPCookiePropertyKey, AnyObject>::new();
        let put = |key: &NSHTTPCookiePropertyKey, value: &str| all.insert(key, &**NSString::from_str(value));
        // SAFETY: These are constants of the system that never change.
        let (name, value, site, path, secure, until) =
            unsafe { (NSHTTPCookieName, NSHTTPCookieValue, NSHTTPCookieDomain, NSHTTPCookiePath, NSHTTPCookieSecure, NSHTTPCookieExpires) };
        put(name, self.name);
        put(value, self.value);
        put(site, self.site);
        put(path, self.path);
        if self.secure {
            put(secure, "TRUE");
        }
        // The names of these two are those the system itself uses. It has a constant for the second only from macOS 10.15 on, and
        // none for the first.
        if self.hidden {
            put(ns_string!("HttpOnly"), "TRUE");
        }
        if let Some(across) = self.across {
            put(ns_string!("SameSite"), across);
        }
        if let Some(at) = self.until {
            all.insert(until, &*NSDate::dateWithTimeIntervalSince1970(at as f64));
        }
        // SAFETY: Every value is a text, or a date where the system wants one.
        unsafe { NSHTTPCookie::cookieWithProperties(&all) }
    }
}

impl Room {
    #[allow(unsafe_code)]
    fn store(&self) -> Option<Retained<WKWebsiteDataStore>> {
        // SAFETY: This only reads properties, on the main thread, where views are.
        self.page().map(|page| unsafe { page.configuration().websiteDataStore() })
    }

    /// Puts a cookie where the web view keeps them. `then` is called once, with whether it was one.
    #[allow(unsafe_code)]
    pub fn cookie(&self, _: MainThreadMarker, cookie: &Cookie<'_>, then: impl Fn(bool) + 'static) {
        let (Some(store), Some(cookie)) = (self.store(), cookie.made()) else { return then(false) };
        let done = RcBlock::new(move || then(true));
        // SAFETY: On the main thread, where the answer comes too. The system keeps the block for as long as it needs it.
        unsafe { store.httpCookieStore().setCookie_completionHandler(&cookie, Some(&done)) }
    }

    /// Forgets all that the web view keeps, and what others with the same store do. `then` is called once.
    #[allow(unsafe_code)]
    pub fn clear(&self, main: MainThreadMarker, then: impl Fn() + 'static) {
        let Some(store) = self.store() else { return then() };
        let done = RcBlock::new(then);
        let always = NSDate::dateWithTimeIntervalSince1970(0.0);
        // SAFETY: As above.
        unsafe { store.removeDataOfTypes_modifiedSince_completionHandler(&WKWebsiteDataStore::allWebsiteDataTypes(main), &always, &done) }
    }
}

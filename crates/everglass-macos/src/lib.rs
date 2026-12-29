//! What macOS only offers through calls that Rust can't check. Such calls are only here and in the crates for
//! Windows and Linux, and there are as few as possible. On other systems it is empty.
#![cfg(target_os = "macos")]
#![warn(missing_docs)]

#[cfg(feature = "sound")]
mod microphone;
#[cfg(feature = "sound")]
pub use microphone::ask_microphone;
#[cfg(feature = "location")]
mod place;
#[cfg(feature = "location")]
pub use place::{Locating, Whereabouts, locate};
#[cfg(feature = "shared")]
mod shared;
#[cfg(feature = "shared")]
pub use shared::{Arrived, Port, Sender, Surface};
#[cfg(feature = "web")]
mod extend;
#[cfg(feature = "web")]
pub use extend::{Extensions, Opened};
#[cfg(feature = "web")]
mod load;
#[cfg(feature = "web")]
pub use load::{End, Load};
#[cfg(feature = "web")]
mod page;
#[cfg(feature = "web")]
pub use page::Tap;
#[cfg(feature = "web")]
mod room;
#[cfg(feature = "web")]
pub use room::{Edit, Leaving, Room};
#[cfg(feature = "web")]
mod store;
#[cfg(feature = "web")]
pub use store::Cookie;
#[cfg(feature = "web")]
mod through;
#[cfg(feature = "web")]
mod watch;
#[cfg(feature = "web")]
pub use watch::{Trouble, Wants, Watcher};

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, define_class, msg_send, sel};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager};

/// Four letters as the system counts them.
const fn code(letters: [u8; 4]) -> u32 {
    u32::from_be_bytes(letters)
}

/// "Get URL", as the kind of event and as the event.
const GET_URL: u32 = code(*b"GURL");
/// What an event is about.
const DIRECT: u32 = code(*b"----");
/// What every app is told, and "Quit" of that.
const APP: u32 = code(*b"aevt");
const QUIT: u32 = code(*b"quit");

struct Told {
    link: Box<dyn Fn(String)>,
    quit: Box<dyn Fn()>,
}

#[allow(unsafe_code)]
mod listener {
    use super::*;

    define_class!(
        // SAFETY: NSObject asks nothing of its subclasses, and this one has no Drop.
        #[unsafe(super(NSObject))]
        #[name = "EverglassLinks"]
        #[ivars = Told]
        pub(super) struct Links;

        impl Links {
            // SAFETY: The system calls this with the event and its reply, both descriptors, and expects nothing back.
            #[unsafe(method(open:reply:))]
            fn open(&self, event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
                if let Some(link) = event.paramDescriptorForKeyword(DIRECT).and_then(|d| d.stringValue()) {
                    (self.ivars().link)(link.to_string());
                }
            }

            // SAFETY: As above.
            #[unsafe(method(quit:reply:))]
            fn quit(&self, _event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
                (self.ivars().quit)();
            }
        }
    );

    impl Links {
        pub(super) fn new(told: Told) -> Retained<Self> {
            let this = Self::alloc().set_ivars(told);
            // SAFETY: This is how an NSObject is made ready.
            unsafe { msg_send![super(this), init] }
        }
    }

    pub(super) fn listen(links: Retained<Links>, quit: bool) {
        let events = NSAppleEventManager::sharedAppleEventManager();
        // The manager doesn't keep it, so it is never given back: it listens as long as the app runs.
        let links: &'static Links = Box::leak(Box::new(links));
        let (what, class, event) = if quit { (sel!(quit:reply:), APP, QUIT) } else { (sel!(open:reply:), GET_URL, GET_URL) };
        // SAFETY: Both are methods of this class that take the two descriptors, and the object lives on.
        unsafe { events.setEventHandler_andSelector_forEventClass_andEventID(links, what, class, event) };
    }
}

/// Tells about every link of the app's own kind that macOS opens with this app. The one that started it comes too, when
/// this is called before the app runs. The latest call counts.
pub fn on_link(_: MainThreadMarker, link: impl Fn(String) + 'static) {
    listener::listen(listener::Links::new(Told { link: Box::new(link), quit: Box::new(|| {}) }), false);
}

/// Tells when the system wants the app to quit: from the Dock, or as the user logs out. The app then ends itself, or asks
/// first. Call it once the app runs, as the system puts its own answer there when it starts: that would end the app at once.
pub fn on_quit(_: MainThreadMarker, quit: impl Fn() + 'static) {
    listener::listen(listener::Links::new(Told { link: Box::new(|_| {}), quit: Box::new(quit) }), true);
}

#[cfg(test)]
#[allow(unsafe_code)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use objc2_foundation::NSString;

    use super::*;

    #[test]
    fn a_link_is_told_and_nothing_else() {
        let got = Rc::new(RefCell::new(Vec::new()));
        let to = got.clone();
        let links = listener::Links::new(Told { link: Box::new(move |l| to.borrow_mut().push(l)), quit: Box::new(|| {}) });
        let event = || {
            NSAppleEventDescriptor::appleEventWithEventClass_eventID_targetDescriptor_returnID_transactionID(GET_URL, GET_URL, None, -1, 0)
        };
        let open = |event: &NSAppleEventDescriptor| {
            // SAFETY: The method takes two descriptors and gives nothing back.
            let _: () = unsafe { msg_send![&*links, open: event, reply: &*NSAppleEventDescriptor::nullDescriptor()] };
        };
        open(&event());
        assert!(got.borrow().is_empty(), "an event about nothing");
        let about = event();
        about.setParamDescriptor_forKeyword(&NSAppleEventDescriptor::descriptorWithString(&NSString::from_str("notes://a/ü?b=1")), DIRECT);
        open(&about);
        assert_eq!(*got.borrow(), ["notes://a/ü?b=1"]);
    }
}

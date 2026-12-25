//! Downloads of a page: where they go is asked, maybe answered later, and how far they are can be seen.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_foundation::{NSData, NSError, NSProgressReporting, NSString, NSURL, NSURLResponse};
use objc2_web_kit::{WKDownload, WKDownloadDelegate};

/// A download that waits to be told where to go.
pub struct Load {
    /// Where it comes from.
    pub url: String,
    /// What the website calls it. It may be anything.
    pub name: String,
    /// How many bytes it has, if the website says so.
    pub size: Option<u64>,
    /// Where to, or no. It has to be called, once: the system stops the app when it never gets an answer.
    pub answer: Box<dyn FnOnce(Option<PathBuf>)>,
    /// How many bytes are there, and of how many.
    pub far: Box<dyn Fn() -> (u64, Option<u64>)>,
    /// Stops it, and removes what there is of it. Its end isn't told then.
    pub stop: Box<dyn Fn()>,
}

/// What is done once a download ended, with whether all of it is there.
pub type End = Box<dyn FnOnce(bool)>;

pub(crate) type Going = Rc<RefCell<Vec<(Retained<WKDownload>, Place, End)>>>;

/// Where a download goes, once that is known.
type Place = Rc<RefCell<Option<PathBuf>>>;

pub(crate) struct Told {
    began: Box<dyn Fn(Load) -> End>,
    going: Going,
}

/// Takes a download out of the list of those that go on.
fn taken(going: &Going, which: &WKDownload) -> Option<(Place, End)> {
    let mut all = going.borrow_mut();
    let at = all.iter().position(|(d, ..)| **d == *which)?;
    let (_, place, end) = all.remove(at);
    Some((place, end))
}

/// Removes the part that is there of a download that didn't end well, as the other systems do. Before anything came of it, a file
/// in its place is someone else's.
fn clear(it: &WKDownload, place: &Place) {
    if it.progress().completedUnitCount() > 0
        && let Some(file) = place.take()
    {
        _ = std::fs::remove_file(file);
    }
}

/// A number of bytes, where the system has one.
fn many(n: i64) -> Option<u64> {
    u64::try_from(n).ok().filter(|n| *n > 0)
}

#[allow(unsafe_code)]
mod class {
    use super::*;

    define_class!(
        // SAFETY: NSObject asks nothing of its subclasses, and this one has no Drop.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "EverglassLoads"]
        #[ivars = Told]
        pub(crate) struct Loads;

        // SAFETY: NSObject does all of this.
        unsafe impl NSObjectProtocol for Loads {}

        // SAFETY: These have the forms that WebKit's own headers give them.
        unsafe impl WKDownloadDelegate for Loads {
            #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
            fn begins(&self, it: &WKDownload, from: &NSURLResponse, name: &NSString, answer: &block2::DynBlock<dyn Fn(*mut NSURL)>) {
                let told = self.ivars();
                // SAFETY: This only reads, on the main thread.
                let asked = unsafe { it.originalRequest() }.and_then(|r| r.URL());
                let url = asked.or_else(|| from.URL()).and_then(|u| u.absoluteString()).map(|u| u.to_string()).unwrap_or_default();
                let answer = answer.copy();
                let (own, stopped, going) = (it.retain(), it.retain(), told.going.clone());
                let place = Place::default();
                let chosen = place.clone();
                let end = (told.began)(Load {
                    url,
                    name: name.to_string(),
                    size: many(from.expectedContentLength()),
                    answer: Box::new(move |to| {
                        chosen.replace(to.clone());
                        let to = to.map(|to| NSURL::fileURLWithPath_isDirectory(&NSString::from_str(&to.to_string_lossy()), false));
                        // The address lives until the call is over, and nothing means no.
                        answer.call((to.as_deref().map_or(std::ptr::null_mut(), |to| std::ptr::from_ref(to).cast_mut()),));
                    }),
                    far: Box::new(move || {
                        let far = own.progress();
                        (many(far.completedUnitCount()).unwrap_or(0), many(far.totalUnitCount()))
                    }),
                    stop: Box::new(move || {
                        let place = taken(&going, &stopped).map(|(place, _)| place).unwrap_or_default();
                        let it = stopped.clone();
                        let then = block2::RcBlock::new(move |_rest: *mut NSData| clear(&it, &place));
                        // SAFETY: On the main thread, where the download is and where this is called once it stopped. No one
                        // wants to know where it could go on.
                        unsafe { stopped.cancel(Some(&then)) };
                    }),
                });
                told.going.borrow_mut().push((it.retain(), place, end));
            }

            #[unsafe(method(downloadDidFinish:))]
            fn done(&self, it: &WKDownload) {
                if let Some((_, end)) = taken(&self.ivars().going, it) {
                    end(true);
                }
            }

            #[unsafe(method(download:didFailWithError:resumeData:))]
            fn broke(&self, it: &WKDownload, _why: &NSError, _rest: Option<&NSData>) {
                if let Some((place, end)) = taken(&self.ivars().going, it) {
                    clear(it, &place);
                    end(false);
                }
            }
        }
    );

    impl Loads {
        /// `began` is asked about each download, and gives back what is done at its end.
        pub(crate) fn new(main: MainThreadMarker, began: Box<dyn Fn(Load) -> End>) -> Retained<Self> {
            let this = main.alloc::<Self>().set_ivars(Told { began, going: Rc::default() });
            // SAFETY: NSObject's `init` can be called on every object that was just made.
            unsafe { msg_send![super(this), init] }
        }

        /// Asks about this download.
        pub(crate) fn follow(&self, it: &WKDownload) {
            // SAFETY: On the main thread. The download doesn't keep its delegate, but forgets it when it is gone.
            unsafe { it.setDelegate(Some(ProtocolObject::from_ref(self))) };
        }
    }
}

pub(crate) use class::Loads;

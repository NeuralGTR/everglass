//! A box in a window that cuts off what is in it, for a view of the system's.

use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::NSView;
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSURL, NSURLRequest};
use objc2_web_kit::WKWebView;
use raw_window_handle::{AppKitWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle};

/// A box in a window. A view put into it is cut off at its edge. It leaves the window when it is dropped.
pub struct Room {
    view: Retained<NSView>,
    /// The window's own view, which has the keyboard otherwise.
    around: Retained<NSView>,
    /// Who tells what happens to the page.
    pub(crate) watching: crate::watch::Kept,
}

impl Room {
    /// An empty box in this window. None when it is no window of macOS.
    #[allow(unsafe_code)]
    pub fn new(main: MainThreadMarker, window: &impl HasWindowHandle) -> Option<Self> {
        let handle = window.window_handle().ok()?;
        let RawWindowHandle::AppKit(raw) = handle.as_raw() else { return None };
        // SAFETY: The handle is borrowed from the window, so its pointer is to an NSView that lives, and this is the main
        // thread, where views are used. From here on it is kept alive by counting this use of it.
        let around = unsafe { Retained::retain(raw.ns_view.as_ptr().cast::<NSView>()) }?;
        let view = NSView::initWithFrame(NSView::alloc(main), NSRect::ZERO);
        view.setClipsToBounds(true);
        around.addSubview(&view);
        Some(Self { view, around, watching: Default::default() })
    }

    /// Moves it to here, from the window's upper left corner.
    pub fn place(&self, x: f64, y: f64, width: f64, height: f64) {
        let y = if self.around.isFlipped() { y } else { self.around.frame().size.height - y - height };
        self.view.setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(width, height)));
    }

    /// Shows or hides it with what is in it.
    pub fn show(&self, yes: bool) {
        self.view.setHidden(!yes);
    }

    /// The web view in it.
    pub(crate) fn page(&self) -> Option<Retained<WKWebView>> {
        self.view.subviews().iter().find_map(|v| v.downcast::<WKWebView>().ok())
    }

    /// Leaves its page for an empty one, before both are dropped. The system may hold on to a web view for a while after that, and
    /// the page would go on asking for things. That takes a moment: what is given says when the page is gone.
    #[allow(unsafe_code)]
    pub fn empty(&self) -> Option<Leaving> {
        let (page, url) = (self.page()?, NSURL::URLWithString(&NSString::from_str("about:blank"))?);
        // SAFETY: On the main thread, where web views are, and nothing is a delegate that both may have. Without this WebKit would
        // wait for ever for an answer from the one that goes now.
        unsafe {
            page.setNavigationDelegate(None);
            page.setUIDelegate(None);
        }
        // SAFETY: As above, with a request that lives until the call is over.
        unsafe { page.loadRequest(&NSURLRequest::requestWithURL(&url)) };
        Some(Leaving(page))
    }

    /// Whether a web view in it is loading. It also ends when the page can't be reached.
    pub fn loading(&self) -> bool {
        self.page().is_some_and(|v| loads(&v))
    }

    /// Whether the keyboard is on something in it.
    pub fn has_keyboard(&self) -> bool {
        let first = self.view.window().and_then(|w| w.firstResponder());
        first.and_then(|r| r.downcast::<NSView>().ok()).is_some_and(|v| v.isDescendantOf(&self.view))
    }

    /// Gives the keyboard back to the window.
    pub fn give_back(&self) {
        if let Some(w) = self.view.window() {
            w.makeFirstResponder(Some(&self.around));
        }
    }
}

#[allow(unsafe_code)]
fn loads(page: &WKWebView) -> bool {
    // SAFETY: This only reads a property, on the main thread, where views are: a web view can't be sent to another.
    unsafe { page.isLoading() }
}

/// A web view that is on its way to an empty page. It is kept until then, or no one could tell.
pub struct Leaving(Retained<WKWebView>);

impl Leaving {
    /// The page it had is gone, and asks for nothing any more.
    pub fn gone(&self) -> bool {
        !loads(&self.0)
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        if self.has_keyboard() {
            self.give_back();
        }
        self.view.removeFromSuperview();
    }
}

impl HasWindowHandle for Room {
    #[allow(unsafe_code)]
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let raw = AppKitWindowHandle::new(std::ptr::NonNull::from(&*self.view).cast());
        // SAFETY: The pointer is to the view of this box, which lives as long as the box this borrows from.
        Ok(unsafe { WindowHandle::borrow_raw(raw.into()) })
    }
}

#[allow(unsafe_code)]
impl Room {
    /// Tells the page to do this, wherever the keyboard is. False when it can't.
    pub fn edit(&self, what: Edit) -> bool {
        // SAFETY: These are the system's own actions. They take who sends them, which may be no one.
        self.page().is_some_and(|page| unsafe { page.tryToPerform_with(what.action(), None) })
    }
}

/// What the system's own views do to a text.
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
    Speak,
    StopSpeaking,
    SelectAll,
}

impl Edit {
    fn action(self) -> Sel {
        match self {
            Edit::Undo => sel!(undo:),
            Edit::Redo => sel!(redo:),
            Edit::Cut => sel!(cut:),
            Edit::Copy => sel!(copy:),
            Edit::Paste => sel!(paste:),
            Edit::PastePlain => sel!(pasteAsPlainText:),
            Edit::Delete => sel!(delete:),
            Edit::Speak => sel!(startSpeaking:),
            Edit::StopSpeaking => sel!(stopSpeaking:),
            Edit::SelectAll => sel!(selectAll:),
        }
    }
}

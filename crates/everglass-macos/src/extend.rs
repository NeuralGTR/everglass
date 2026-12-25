//! Browser extensions for the pages of a profile, from macOS 15.4 on.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSError, NSString, NSURL, NSUUID};
use objc2_web_kit::{
    WKWebExtension, WKWebExtensionContext, WKWebExtensionContextPermissionStatus, WKWebExtensionController,
    WKWebExtensionControllerConfiguration, WKWebViewConfiguration, WKWebsiteDataStore,
};

use crate::Room;

/// What became of each folder: the name of its extension, or what is wrong.
type Became = Vec<Result<String, String>>;

/// Views as extensions know them: tabs of one window. Without these a script in a page can't talk to its own extension.
#[allow(unsafe_code)]
mod class {
    use std::cell::RefCell;

    use objc2::rc::{Retained, Weak};
    use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
    use objc2_foundation::NSArray;
    use objc2_web_kit::{
        WKWebExtensionContext, WKWebExtensionController, WKWebExtensionControllerDelegate, WKWebExtensionTab, WKWebExtensionWindow,
        WKWebView,
    };

    pub(super) struct Shows {
        page: Weak<WKWebView>,
        around: Weak<Around>,
    }

    define_class!(
        // SAFETY: NSObject asks nothing of its subclasses, and this one has no Drop.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "EverglassTab"]
        #[ivars = Shows]
        pub(super) struct Tab;

        // SAFETY: NSObject does all of this.
        unsafe impl NSObjectProtocol for Tab {}

        // SAFETY: These have the forms that WebKit's own headers give them.
        unsafe impl WKWebExtensionTab for Tab {
            #[unsafe(method_id(windowForWebExtensionContext:))]
            fn window(&self, _: &WKWebExtensionContext) -> Option<Retained<ProtocolObject<dyn WKWebExtensionWindow>>> {
                self.ivars().around.load().map(ProtocolObject::from_retained)
            }

            #[unsafe(method_id(webViewForWebExtensionContext:))]
            fn page(&self, _: &WKWebExtensionContext) -> Option<Retained<WKWebView>> {
                self.ivars().page.load()
            }
        }
    );

    define_class!(
        // SAFETY: As above.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "EverglassTabs"]
        #[ivars = RefCell<Vec<Retained<Tab>>>]
        pub(super) struct Around;

        // SAFETY: As above.
        unsafe impl NSObjectProtocol for Around {}

        // SAFETY: As above.
        unsafe impl WKWebExtensionWindow for Around {
            #[unsafe(method_id(tabsForWebExtensionContext:))]
            fn tabs(&self, _: &WKWebExtensionContext) -> Retained<NSArray<ProtocolObject<dyn WKWebExtensionTab>>> {
                let all: Vec<_> = self.ivars().borrow().iter().cloned().map(ProtocolObject::from_retained).collect();
                NSArray::from_retained_slice(&all)
            }

            #[unsafe(method_id(activeTabForWebExtensionContext:))]
            fn active(&self, _: &WKWebExtensionContext) -> Option<Retained<ProtocolObject<dyn WKWebExtensionTab>>> {
                self.ivars().borrow().last().cloned().map(ProtocolObject::from_retained)
            }
        }

        // SAFETY: As above.
        unsafe impl WKWebExtensionControllerDelegate for Around {
            #[unsafe(method_id(webExtensionController:openWindowsForExtensionContext:))]
            fn windows(
                &self,
                _: &WKWebExtensionController,
                _: &WKWebExtensionContext,
            ) -> Retained<NSArray<ProtocolObject<dyn WKWebExtensionWindow>>> {
                NSArray::from_slice(&[ProtocolObject::from_ref(self)])
            }
        }
    );

    impl Tab {
        pub(super) fn new(main: MainThreadMarker, page: &WKWebView, around: &Around) -> Retained<Self> {
            let this = main.alloc::<Self>().set_ivars(Shows { page: Weak::new(page), around: Weak::new(around) });
            // SAFETY: NSObject's `init` can be called on every object that was just made.
            unsafe { msg_send![super(this), init] }
        }
    }

    impl Around {
        pub(super) fn new(main: MainThreadMarker) -> Retained<Self> {
            let this = main.alloc::<Self>().set_ivars(RefCell::default());
            // SAFETY: As above.
            unsafe { msg_send![super(this), init] }
        }
    }
}

/// A view that the extensions of its profile know. They forget it when this is dropped.
pub struct Opened {
    tab: Retained<class::Tab>,
    of: Rc<Extensions>,
}

#[allow(unsafe_code)]
impl Drop for Opened {
    fn drop(&mut self) {
        self.of.around.ivars().borrow_mut().retain(|t| !std::ptr::eq(&**t, &*self.tab));
        // SAFETY: On the main thread, as neither of the two can leave it.
        unsafe { self.of.all.didCloseTab_windowIsClosing(ProtocolObject::from_ref(&*self.tab), false) }
    }
}

/// The extensions of a profile. All of its views share them.
pub struct Extensions {
    store: Retained<WKWebsiteDataStore>,
    all: Retained<WKWebExtensionController>,
    /// The controller doesn't keep it.
    around: Retained<class::Around>,
    on: RefCell<HashMap<PathBuf, (String, Retained<WKWebExtensionContext>)>>,
}

#[allow(unsafe_code)]
impl Extensions {
    /// None yet, for the profile with this number. Nothing on a macOS that has no extensions for apps.
    pub fn new(main: MainThreadMarker, profile: [u8; 16]) -> Option<Rc<Self>> {
        if !objc2::available!(macos = 15.4) {
            return None;
        }
        let number = NSUUID::from_bytes(profile);
        // SAFETY: This is the main thread, where all of these are used, and they are there from macOS 15.4 on. Pages of
        // extensions get the store of the profile, and with it the proxy that this may have.
        let (store, all) = unsafe {
            let store = WKWebsiteDataStore::dataStoreForIdentifier(&number, main);
            let how = WKWebExtensionControllerConfiguration::configurationWithIdentifier(&number, main);
            let pages = WKWebViewConfiguration::new(main);
            pages.setWebsiteDataStore(&store);
            how.setWebViewConfiguration(Some(&pages));
            how.setDefaultWebsiteDataStore(Some(&store));
            (store, WKWebExtensionController::initWithConfiguration(WKWebExtensionController::alloc(main), &how))
        };
        let around = class::Around::new(main);
        // SAFETY: As above. What is given is kept for as long as the controller.
        unsafe {
            all.setDelegate(Some(ProtocolObject::from_ref(&*around)));
            all.didOpenWindow(ProtocolObject::from_ref(&*around));
        }
        Some(Rc::new(Self { store, all, around, on: RefCell::default() }))
    }

    /// Tells the extensions of the page in this box.
    pub fn open(self: &Rc<Self>, main: MainThreadMarker, room: &Room) -> Option<Opened> {
        let tab = class::Tab::new(main, &*room.page()?, &self.around);
        self.around.ivars().borrow_mut().push(tab.clone());
        // SAFETY: On the main thread. The tab is among those of its window already.
        unsafe { self.all.didOpenTab(ProtocolObject::from_ref(&*tab)) }
        Some(Opened { tab, of: self.clone() })
    }

    /// What a view of this profile is made with.
    pub fn configuration(&self, main: MainThreadMarker) -> Retained<WKWebViewConfiguration> {
        // SAFETY: As above.
        unsafe {
            let view = WKWebViewConfiguration::new(main);
            view.setWebsiteDataStore(&self.store);
            view.setWebExtensionController(Some(&self.all));
            view
        }
    }

    /// Has the extensions in these folders and no others. Those with false are looked at, but don't run. An extension gets
    /// everything its manifest asks for. `then` is called once.
    ///
    /// With `proxy`, one that has a background isn't there: macOS lets that reach this computer and its network past the
    /// proxy, and the rules that stop pages don't hold for it.
    pub fn set(self: &Rc<Self>, main: MainThreadMarker, folders: Vec<(PathBuf, bool)>, proxy: bool, then: impl FnOnce(Became) + 'static) {
        self.on.borrow_mut().retain(|folder, (_, context)| {
            // SAFETY: On the main thread. This reads what the manifest of an extension says that is there.
            let past = proxy && unsafe { context.webExtension().hasBackgroundContent() };
            let stays = !past && folders.iter().any(|(f, on)| *on && f == folder);
            if !stays {
                // SAFETY: On the main thread. What isn't there any more gives an error, and is gone all the same.
                _ = unsafe { self.all.unloadExtensionContext_error(context) };
            }
            stays
        });
        let became: Rc<RefCell<Became>> = Rc::new(RefCell::new(vec![Err(String::new()); folders.len()]));
        let (left, then) = (Rc::new(Cell::new(folders.len() + 1)), Rc::new(Cell::new(Some(then))));
        let one = {
            let became = became.clone();
            move || {
                left.set(left.get() - 1);
                if left.get() == 0
                    && let Some(then) = then.take()
                {
                    then(became.take());
                }
            }
        };
        for (i, (folder, on)) in folders.into_iter().enumerate() {
            if let Some((name, _)) = self.on.borrow().get(&folder) {
                became.borrow_mut()[i] = Ok(name.clone());
                one();
                continue;
            }
            let (own, became, one, at) = (self.clone(), became.clone(), one.clone(), folder.clone());
            let read = RcBlock::new(move |it: *mut WKWebExtension, error: *mut NSError| {
                // SAFETY: The system hands over an extension or an error, which live as long as the call, on the main thread.
                let what = unsafe { it.as_ref() }.ok_or_else(|| crate::page::why(error));
                became.borrow_mut()[i] = what.and_then(|it| own.add(&at, it, on, proxy));
                one();
            });
            let folder = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(&folder.to_string_lossy()), true);
            // SAFETY: On the main thread. The system keeps the block until it has called it.
            unsafe { WKWebExtension::extensionWithResourceBaseURL_completionHandler(&folder, &read, main) }
        }
        one();
    }

    fn add(&self, folder: &Path, it: &WKWebExtension, on: bool, proxy: bool) -> Result<String, String> {
        // SAFETY: On the main thread. These read what the manifest says.
        let (name, back) = unsafe { (it.displayName().map(|n| n.to_string()).unwrap_or_default(), it.hasBackgroundContent()) };
        if proxy && back {
            return Err(format!("macOS lets the background of {name} past the proxy, so it can't be there."));
        }
        // Another view may have asked for the same one meanwhile.
        if !on || self.on.borrow().contains_key(folder) {
            return Ok(name);
        }
        // What it keeps is found again by its name.
        let own: String = folder.to_string_lossy().bytes().map(|b| format!("{b:02x}")).collect();
        let yes = WKWebExtensionContextPermissionStatus::GrantedExplicitly;
        // SAFETY: On the main thread, with the values the calls are made for. The context isn't loaded yet, so its name may be set.
        let context = unsafe {
            let context = WKWebExtensionContext::contextForExtension(it);
            context.setUniqueIdentifier(&NSString::from_str(&own));
            for p in it.requestedPermissions() {
                context.setPermissionStatus_forPermission(yes, &p);
            }
            for p in it.allRequestedMatchPatterns() {
                context.setPermissionStatus_forMatchPattern(yes, &p);
            }
            self.all.loadExtensionContext_error(&context).map_err(|e| e.localizedDescription().to_string())?;
            context
        };
        self.on.borrow_mut().insert(folder.to_owned(), (name.clone(), context));
        Ok(name)
    }
}

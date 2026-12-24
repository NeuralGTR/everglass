use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, define_class, msg_send};
use objc2_core_location::{
    CLAuthorizationStatus, CLError, CLLocation, CLLocationManager, CLLocationManagerDelegate, kCLLocationAccuracyKilometer,
};
use objc2_foundation::{NSArray, NSBundle, NSError, ns_string};

/// What came of asking where the user is.
#[derive(Clone, Debug, PartialEq)]
pub enum Whereabouts {
    /// At this latitude and longitude, about.
    At(f64, f64),
    /// The user doesn't want to say.
    Refused,
    /// Why no one knows.
    Failed(String),
}

type Tell = Box<dyn Fn(Whereabouts)>;

/// A question that waits for its answer. Dropping it takes the question back.
pub struct Locating {
    _manager: Retained<CLLocationManager>,
    _listener: Retained<listener::Listener>,
}

/// Asks once where the user is, about to a kilometre, and tells `then` on the main thread. The first time macOS asks the user.
/// `then` may be told more than once: the first counts.
pub fn locate(_: MainThreadMarker, then: impl Fn(Whereabouts) + 'static) -> Result<Locating, String> {
    let me = NSBundle::mainBundle();
    // macOS says nothing at all to these, and would keep them waiting.
    if me.bundleIdentifier().is_none() {
        return Err("On macOS only a packaged app can ask where the user is: `everglass bundle` makes one".into());
    }
    if me.objectForInfoDictionaryKey(ns_string!("NSLocationUsageDescription")).is_none() {
        return Err("The app doesn't say why it asks: give `location` in its Cargo.toml and bundle it again".into());
    }
    Ok(listener::start(Box::new(then)))
}

#[allow(unsafe_code)]
mod listener {
    use super::*;

    define_class!(
        // SAFETY: NSObject asks nothing of its subclasses, and this one has no Drop.
        #[unsafe(super(NSObject))]
        #[name = "EverglassPlace"]
        #[ivars = Tell]
        pub struct Listener;

        // SAFETY: It asks for nothing that has to be kept to.
        unsafe impl NSObjectProtocol for Listener {}

        // SAFETY: The three methods have the names and the arguments that the protocol gives them.
        unsafe impl CLLocationManagerDelegate for Listener {
            #[unsafe(method(locationManagerDidChangeAuthorization:))]
            fn allowed(&self, manager: &CLLocationManager) {
                // SAFETY: Plain questions and orders to a manager that lives, on the thread it was made on: it calls there.
                let refused = unsafe {
                    let may = manager.authorizationStatus();
                    match may {
                        CLAuthorizationStatus::NotDetermined => manager.requestWhenInUseAuthorization(),
                        CLAuthorizationStatus::Denied | CLAuthorizationStatus::Restricted => {}
                        _ => manager.requestLocation(),
                    }
                    may == CLAuthorizationStatus::Denied || may == CLAuthorizationStatus::Restricted
                };
                if refused {
                    (self.ivars())(Whereabouts::Refused);
                }
            }

            #[unsafe(method(locationManager:didUpdateLocations:))]
            fn found(&self, _manager: &CLLocationManager, places: &NSArray<CLLocation>) {
                if let Some(place) = places.lastObject() {
                    // SAFETY: A location doesn't change, and this only reads it.
                    let at = unsafe { place.coordinate() };
                    (self.ivars())(Whereabouts::At(at.latitude, at.longitude));
                }
            }

            #[unsafe(method(locationManager:didFailWithError:))]
            fn failed(&self, _manager: &CLLocationManager, error: &NSError) {
                let refused = error.code() == CLError::Denied.0;
                let why = || Whereabouts::Failed(error.localizedDescription().to_string());
                (self.ivars())(if refused { Whereabouts::Refused } else { why() });
            }
        }
    );

    impl Listener {
        pub(super) fn new(tell: Tell) -> Retained<Self> {
            let this = Self::alloc().set_ivars(tell);
            // SAFETY: This is how an NSObject is made ready.
            unsafe { msg_send![super(this), init] }
        }
    }

    pub(super) fn start(tell: Tell) -> Locating {
        let listener = Listener::new(tell);
        // SAFETY: Made on the main thread, whose loop calls the listener. The manager holds it weakly, and forgets it by itself
        // when it goes. The accuracy is a constant of the framework this links, set before any code runs.
        let manager = unsafe {
            let manager = CLLocationManager::new();
            manager.setDesiredAccuracy(kCLLocationAccuracyKilometer);
            // From here on it tells whether it may, and `allowed` goes on.
            manager.setDelegate(Some(ProtocolObject::from_ref(&*listener)));
            manager
        };
        Locating { _manager: manager, _listener: listener }
    }
}

#[cfg(test)]
#[allow(unsafe_code)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use objc2_foundation::NSString;

    use super::*;

    /// Tells the listener what macOS would, without asking anyone.
    #[test]
    fn what_macos_says_is_understood() {
        let got = Rc::new(RefCell::new(Vec::new()));
        let to = got.clone();
        let listener = listener::Listener::new(Box::new(move |w| to.borrow_mut().push(w)));
        // SAFETY: A manager without a delegate asks no one. The place and the errors are made as their classes say, and the
        // methods take a manager and one of them.
        unsafe {
            let manager = CLLocationManager::new();
            let place = CLLocation::initWithLatitude_longitude(CLLocation::alloc(), 52.52, -13.4);
            listener.locationManager_didUpdateLocations(&manager, &NSArray::from_retained_slice(&[place]));
            for code in [CLError::Denied, CLError::LocationUnknown] {
                let error = NSError::errorWithDomain_code_userInfo(&NSString::from_str("kCLErrorDomain"), code.0, None);
                listener.locationManager_didFailWithError(&manager, &error);
            }
        }
        let got = got.borrow();
        assert_eq!(got[..2], [Whereabouts::At(52.52, -13.4), Whereabouts::Refused]);
        assert!(matches!(got[2], Whereabouts::Failed(_)) && got.len() == 3, "{got:?}");
    }
}

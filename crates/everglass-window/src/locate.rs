//! Asks the system where the user is, when the app asks.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use everglass_core::{Drive, Located};

pub struct Locator {
    wake: Arc<dyn Fn() + Send + Sync>,
    tell: Sender<(u64, Located)>,
    told: Receiver<(u64, Located)>,
    /// The questions that macOS has.
    #[cfg(target_os = "macos")]
    asked: Vec<(u64, everglass_macos::Locating)>,
}

impl Locator {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (tell, told) = channel();
        Self {
            wake: Arc::new(wake),
            tell,
            told,
            #[cfg(target_os = "macos")]
            asked: Vec::new(),
        }
    }

    /// Tells the app what the system said, and passes on what it asks.
    pub fn follow(&mut self, app: &mut dyn Drive) {
        for (id, place) in self.told.try_iter() {
            app.located(id, place);
        }
        for id in app.take_locates() {
            let (tell, wake) = (self.tell.clone(), self.wake.clone());
            self.ask(id, move |place| {
                // No one waits when the app is closing.
                let _ = tell.send((id, place));
                wake();
            });
        }
        // What was answered or dropped needs no question any more.
        #[cfg(target_os = "macos")]
        if !self.asked.is_empty() {
            let waiting = app.locating();
            self.asked.retain(|a| waiting.iter().any(|w| w.0 == a.0));
        }
    }

    #[cfg(target_os = "macos")]
    fn ask(&mut self, id: u64, then: impl Fn(Located) + 'static) {
        use everglass_macos::Whereabouts;
        let then = std::rc::Rc::new(then);
        let later = then.clone();
        let asked = objc2_foundation::MainThreadMarker::new().ok_or_else(|| "Windows are on the main thread".to_owned()).and_then(|main| {
            everglass_macos::locate(main, move |place| {
                later(match place {
                    Whereabouts::At(latitude, longitude) => Located::Found { latitude, longitude },
                    Whereabouts::Refused => Located::Refused,
                    Whereabouts::Failed(why) => Located::Failed(why),
                })
            })
        });
        match asked {
            Ok(asked) => self.asked.push((id, asked)),
            Err(why) => then(Located::Failed(why)),
        }
    }

    #[cfg(target_os = "windows")]
    fn ask(&mut self, _: u64, then: impl Fn(Located) + Send + 'static) {
        use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};
        use windows::Foundation::TimeSpan;
        use windows::Security::Authorization::AppCapabilityAccess::{AppCapability, AppCapabilityAccessStatus as Access};

        // Once the user has decided, there is nothing to ask.
        let known = AppCapability::Create(&"location".into()).and_then(|c| c.CheckAccess());
        if matches!(known, Ok(Access::DeniedByUser | Access::DeniedBySystem)) {
            return then(Located::Refused);
        }
        eprintln!("known {known:?}");
        // Windows wants to be asked on the thread of the window. Its answers may be waited for on any other.
        let may = (known != Ok(Access::Allowed)).then(Geolocator::RequestAccessAsync);
        std::thread::spawn(move || {
            let seconds = |s: i64| TimeSpan { Duration: s * 10_000_000 };
            let find = || {
                if let Some(may) = may
                    && may?.join()? == GeolocationAccessStatus::Denied
                {
                    return Ok(Located::Refused);
                }
                // One that is up to an hour old will do.
                let found = Geolocator::new()?.GetGeopositionAsyncWithAgeAndTimeout(seconds(if std::env::var_os("EG_FRESH").is_some() { 0 } else { 3600 }), seconds(10))?.join()?;
                let at = found.Coordinate()?.Point()?.Position()?;
                Ok(Located::Found { latitude: at.Latitude, longitude: at.Longitude })
            };
            then(find().unwrap_or_else(|e: windows::core::Error| Located::Failed(e.to_string())));
        });
    }

    #[cfg(target_os = "linux")]
    fn ask(&mut self, id: u64, then: impl Fn(Located) + Send + 'static) {
        std::thread::spawn(move || {
            let found = zbus::block_on(portal::ask(id));
            then(found.unwrap_or_else(|e| Located::Failed(format!("This desktop doesn't tell where the user is: {e}"))));
        });
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    fn ask(&mut self, _: u64, then: impl Fn(Located) + 'static) {
        then(Located::Failed("On phones this can't be asked yet".into()));
    }
}

/// The part of a Linux desktop that knows where it is, and that asks the user first, over D-Bus.
#[cfg(target_os = "linux")]
mod portal {
    use std::collections::HashMap;
    use std::future::poll_fn;
    use std::pin::pin;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::task::Poll;
    use std::time::Duration;

    use zbus::OwnedObjectPath;
    use zbus::export::futures_core::Stream;
    use zbus::{Connection, OwnedVariant, Proxy, Variant};

    use super::*;

    const DESKTOP: &str = "org.freedesktop.portal.Desktop";
    type Facts = HashMap<String, OwnedVariant>;

    pub(super) async fn ask(id: u64) -> zbus::Result<Located> {
        let bus = Connection::session().await?;
        let portal = Proxy::new(&bus, DESKTOP, "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Location").await?;
        let name = format!("everglass{id}");
        // Listening comes first, so that no answer is lost in between.
        let mut places = pin!(portal.receive_signal("LocationUpdated").await?);
        // 3 is the neighbourhood.
        let how = HashMap::from([("session_handle_token", Variant::from(name.as_str())), ("accuracy", Variant::from(3_u32))]);
        let session: OwnedObjectPath = portal.call("CreateSession", &(how,)).await?;
        let me = bus.unique_name().map(|n| n.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
        let request = format!("/org/freedesktop/portal/desktop/request/{me}/{name}");
        let request = Proxy::new(&bus, DESKTOP, request, "org.freedesktop.portal.Request").await?;
        let mut answers = pin!(request.receive_signal("Response").await?);
        let how = HashMap::from([("handle_token", Variant::from(name.as_str()))]);
        portal.call::<_, _, OwnedObjectPath>("Start", &(&session, "", how)).await?;
        // The user may take their time.
        let Some(answer) = poll_fn(|cx| answers.as_mut().poll_next(cx)).await else { return Ok(gone()) };
        let place = match answer.body().deserialize::<(u32, Facts)>()?.0 {
            0 => within(Duration::from_secs(10), place(&mut places, &session)).await,
            1 => return Ok(Located::Refused),
            _ => return Ok(Located::Failed("The desktop could not find out where it is".into())),
        };
        // It would go on telling otherwise. Going away closes it too.
        if let Ok(session) = Proxy::new(&bus, DESKTOP, &session, "org.freedesktop.portal.Session").await {
            let _ = session.call_noreply("Close", &()).await;
        }
        place.unwrap_or_else(|| Ok(Located::Failed("The desktop didn't find out where it is in ten seconds".into())))
    }

    fn gone() -> Located {
        Located::Failed("The desktop went away".into())
    }

    /// The first place that is told for this session.
    async fn place<S: Stream<Item = zbus::Message> + Unpin>(places: &mut S, session: &OwnedObjectPath) -> zbus::Result<Located> {
        while let Some(told) = poll_fn(|cx| std::pin::Pin::new(&mut *places).poll_next(cx)).await {
            let body = told.body();
            let (of, facts): (OwnedObjectPath, Facts) = body.deserialize()?;
            let number = |k: &str| facts.get(k).and_then(|v| if let Variant::F64(n) = &**v { Some(*n) } else { None });
            if of == *session
                && let (Some(latitude), Some(longitude)) = (number("Latitude"), number("Longitude"))
            {
                return Ok(Located::Found { latitude, longitude });
            }
        }
        Ok(gone())
    }

    /// Waits no longer than this.
    async fn within<T>(long: Duration, what: impl Future<Output = T>) -> Option<T> {
        let mut what = pin!(what);
        let over = Arc::new(AtomicBool::new(false));
        let mut begun = false;
        poll_fn(|cx| {
            if let Poll::Ready(v) = what.as_mut().poll(cx) {
                return Poll::Ready(Some(v));
            }
            if over.load(Ordering::Acquire) {
                return Poll::Ready(None);
            }
            if !std::mem::replace(&mut begun, true) {
                let (over, waker) = (over.clone(), cx.waker().clone());
                std::thread::spawn(move || {
                    std::thread::sleep(long);
                    over.store(true, Ordering::Release);
                    waker.wake();
                });
            }
            Poll::Pending
        })
        .await
    }

    #[test]
    fn waiting_ends() {
        assert_eq!(zbus::block_on(within(Duration::from_millis(20), std::future::pending::<()>())), None);
        assert_eq!(zbus::block_on(within(Duration::from_secs(60), async { 5 })), Some(5));
    }
}

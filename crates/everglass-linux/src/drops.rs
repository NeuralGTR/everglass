//! Files dropped on the windows of an app on Wayland. winit doesn't tell of them, so a thread of its own listens on the
//! connection that winit has: only there are the app's own windows known.

use std::ffi::OsString;
use std::io::{self, PipeReader, PipeWriter, Read};
use std::os::fd::AsFd;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use wayland_backend::client::Backend;
use wayland_client::protocol::wl_data_device::{self, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::{DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::{self, WlDataOffer};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop, event_created_child};

/// How files are named by the program they come from.
const FILES: &str = "text/uri-list";
/// A list of files is never longer, in bytes.
const MOST: u64 = 16 << 20;
/// So long the other program has to name them.
const PATIENCE: Duration = Duration::from_secs(5);

/// What happens to files over a window.
#[derive(Clone, Debug, PartialEq)]
pub enum Held {
    /// They are held over it.
    Over {
        /// The window, as the number of its `wl_surface`: where that is in memory.
        surface: usize,
        /// From the left, in logical pixels.
        x: f64,
        /// From the top.
        y: f64,
    },
    /// They are no longer.
    Gone,
    /// They were let go.
    Dropped {
        /// The window, as above.
        surface: usize,
        /// From the left, in logical pixels.
        x: f64,
        /// From the top.
        y: f64,
        /// All of them.
        files: Vec<PathBuf>,
    },
}

/// Listens until it is dropped, which waits for its thread.
#[derive(Debug)]
pub struct Drops {
    /// Closing it ends the thread.
    stop: Option<PipeWriter>,
    thread: Option<JoinHandle<()>>,
}

impl Drops {
    /// Tells from another thread what is held over the app's windows. None where the display isn't one of Wayland.
    pub fn listen(display: impl HasDisplayHandle + Send + 'static, tell: impl Fn(Held) + Send + 'static) -> io::Result<Option<Self>> {
        if !matches!(display.display_handle().map(|h| h.as_raw()), Ok(RawDisplayHandle::Wayland(_))) {
            return Ok(None);
        }
        let (stopped, stop) = io::pipe()?;
        let work = move || {
            // It ends when the connection does. The window has the same one, and tells why.
            let _ = follow(&display, stopped, tell);
        };
        let thread = std::thread::Builder::new().name("dropped files".into()).spawn(work)?;
        Ok(Some(Self { stop: Some(stop), thread: Some(thread) }))
    }
}

impl Drop for Drops {
    fn drop(&mut self) {
        self.stop.take();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

type End = Result<(), Box<dyn std::error::Error>>;

#[allow(unsafe_code)]
fn follow(display: &impl HasDisplayHandle, stopped: PipeReader, tell: impl Fn(Held) + 'static) -> End {
    let Ok(handle) = display.display_handle() else { return Ok(()) };
    let RawDisplayHandle::Wayland(raw) = handle.as_raw() else { return Ok(()) };
    // SAFETY: `handle` promises a valid `wl_display` for as long as it lives. It borrows from `display`, which the thread owns, so
    // no one can close the connection before this function returns. `backend` and all that is made with it stay in here, and
    // are dropped before `handle`, as they were made after it. libwayland lets several threads use one display, and all that is
    // made here has a queue of its own.
    let backend = unsafe { Backend::from_foreign_display(raw.display.as_ptr().cast()) };
    let connection = Connection::from_backend(backend);
    let mut queue = connection.new_event_queue();
    let mut here = Here { tell: Box::new(tell), stopped, connection, seats: Vec::new(), manager: None, offers: Vec::new(), over: None };
    here.connection.display().get_registry(&queue.handle(), ());
    loop {
        queue.dispatch_pending(&mut here)?;
        // What doesn't fit now goes with the next.
        let _ = queue.flush();
        let Some(reading) = queue.prepare_read() else { continue };
        let ready = wait(reading.connection_fd(), &here.stopped, None)?;
        match ready {
            Ready::Stopped => return Ok(()),
            Ready::Read => match reading.read() {
                Err(wayland_backend::client::WaylandError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {}
                read => drop(read?),
            },
            Ready::Late => {}
        }
    }
}

enum Ready {
    Read,
    Stopped,
    Late,
}

/// Waits until there is something to read, or the app is closing.
fn wait(from: impl AsFd, stopped: &PipeReader, until: Option<Instant>) -> io::Result<Ready> {
    loop {
        let mut both = [PollFd::new(&from, PollFlags::IN), PollFd::new(stopped, PollFlags::IN)];
        let rest = until.map(|u| u.saturating_duration_since(Instant::now()));
        let rest = rest.map(|r| Timespec { tv_sec: r.as_secs() as _, tv_nsec: r.subsec_nanos() as _ });
        match poll(&mut both, rest.as_ref()) {
            Err(rustix::io::Errno::INTR) => continue,
            Err(e) => return Err(e.into()),
            Ok(0) => return Ok(Ready::Late),
            // The other end of it was closed.
            Ok(_) if !both[1].revents().is_empty() => return Ok(Ready::Stopped),
            Ok(_) => return Ok(Ready::Read),
        }
    }
}

/// Something that another program offers.
struct Offer {
    offer: WlDataOffer,
    files: bool,
    action: DndAction,
}

struct Here {
    tell: Box<dyn Fn(Held)>,
    stopped: PipeReader,
    connection: Connection,
    /// Each with what tells of drops there, once there is a manager.
    seats: Vec<(WlSeat, Option<WlDataDevice>)>,
    manager: Option<WlDataDeviceManager>,
    offers: Vec<Offer>,
    /// The files that are held: their offer, the window and where.
    over: Option<(WlDataOffer, usize, f64, f64)>,
}

impl Here {
    fn listen(&mut self, queue: &QueueHandle<Self>) {
        let Some(m) = &self.manager else { return };
        for (seat, device) in &mut self.seats {
            device.get_or_insert_with(|| m.get_data_device(seat, queue, ()));
        }
    }

    /// Lets go of an offer.
    fn forget(&mut self, offer: &WlDataOffer) {
        self.offers.retain(|o| o.offer != *offer);
        offer.destroy();
    }

    /// The names of the files. Empty when the other program doesn't give them.
    fn receive(&self, offer: &WlDataOffer) -> io::Result<Vec<PathBuf>> {
        let (mut from, to) = io::pipe()?;
        offer.receive(FILES.into(), to.as_fd());
        self.connection.flush().map_err(io::Error::other)?;
        // Else it would never end.
        drop(to);
        let (until, mut list) = (Instant::now() + PATIENCE, Vec::new());
        let mut part = [0; 4096];
        while let Ready::Read = wait(&from, &self.stopped, Some(until))? {
            match from.read(&mut part)? {
                0 => return Ok(files(&list)),
                n => list.extend_from_slice(&part[..n]),
            }
            if list.len() as u64 > MOST {
                break;
            }
        }
        Ok(Vec::new())
    }
}

/// The files of a list of addresses, one a line. Those on other computers are left out.
fn files(list: &[u8]) -> Vec<PathBuf> {
    let name = rustix::system::uname();
    let here = |host: &[u8]| host.is_empty() || host == b"localhost" || host == name.nodename().to_bytes();
    let file = |line: &[u8]| {
        let rest = line.trim_ascii().strip_prefix(b"file://")?;
        let (host, path) = rest.split_at(rest.iter().position(|b| *b == b'/')?);
        here(host).then(|| plain(path)).flatten()
    };
    list.split(|b| *b == b'\n').filter_map(file).collect()
}

/// A path without its `%20`. None when it isn't one.
fn plain(path: &[u8]) -> Option<PathBuf> {
    let mut out = Vec::with_capacity(path.len());
    let mut rest = path.iter();
    while let Some(b) = rest.next() {
        out.push(match b {
            b'%' => {
                let mut half = || char::from(*rest.next()?).to_digit(16);
                (half()? * 16 + half()?) as u8
            }
            b => *b,
        });
    }
    (!out.contains(&0)).then(|| OsString::from_vec(out).into())
}

impl Dispatch<WlRegistry, ()> for Here {
    fn event(here: &mut Self, all: &WlRegistry, event: wl_registry::Event, _: &(), _: &Connection, queue: &QueueHandle<Self>) {
        let wl_registry::Event::Global { name, interface, version } = event else { return };
        if interface == WlSeat::interface().name {
            here.seats.push((all.bind(name, 1, queue, ()), None));
        } else if interface == WlDataDeviceManager::interface().name {
            here.manager = Some(all.bind(name, version.min(3), queue, ()));
        }
        here.listen(queue);
    }
}

impl Dispatch<WlDataDevice, ()> for Here {
    fn event(here: &mut Self, _: &WlDataDevice, event: wl_data_device::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_data_device::Event::DataOffer { id } => {
                // One that came to nothing, such as words that were held over a window.
                let held = here.over.as_ref().map(|o| o.0.clone());
                let (keep, old) = std::mem::take(&mut here.offers).into_iter().partition(|o| Some(&o.offer) == held.as_ref());
                here.offers = keep;
                old.into_iter().for_each(|o: Offer| o.offer.destroy());
                here.offers.push(Offer { offer: id, files: false, action: DndAction::empty() });
            }
            wl_data_device::Event::Enter { serial, surface, x, y, id: Some(offer) } => {
                if here.offers.iter().any(|o| o.offer == offer && o.files) {
                    offer.accept(serial, Some(FILES.into()));
                    if offer.version() >= 3 {
                        // Never moving them: the other program would take its own away.
                        offer.set_actions(DndAction::Copy, DndAction::Copy);
                    }
                    let surface = surface.id().as_ptr() as usize;
                    here.over = Some((offer, surface, x, y));
                    (here.tell)(Held::Over { surface, x, y });
                } else {
                    offer.accept(serial, None);
                }
            }
            wl_data_device::Event::Motion { x, y, .. } => {
                if let Some(over) = &mut here.over {
                    (over.2, over.3) = (x, y);
                    (here.tell)(Held::Over { surface: over.1, x, y });
                }
            }
            wl_data_device::Event::Leave => {
                if let Some((offer, ..)) = here.over.take() {
                    here.forget(&offer);
                    (here.tell)(Held::Gone);
                }
            }
            wl_data_device::Event::Drop => {
                let Some((offer, surface, x, y)) = here.over.take() else { return };
                let files = here.receive(&offer).unwrap_or_default();
                let taken = here.offers.iter().any(|o| o.offer == offer && !o.action.is_empty());
                if taken && !files.is_empty() && offer.version() >= 3 {
                    offer.finish();
                }
                here.forget(&offer);
                (here.tell)(if files.is_empty() { Held::Gone } else { Held::Dropped { surface, x, y, files } });
            }
            // What was copied somewhere is nothing for here.
            wl_data_device::Event::Selection { id: Some(offer) } => here.forget(&offer),
            _ => {}
        }
    }

    event_created_child!(Here, WlDataDevice, [wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ())]);
}

impl Dispatch<WlDataOffer, ()> for Here {
    fn event(here: &mut Self, offer: &WlDataOffer, event: wl_data_offer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        let Some(o) = here.offers.iter_mut().find(|o| o.offer == *offer) else { return };
        match event {
            wl_data_offer::Event::Offer { mime_type } => o.files |= mime_type == FILES,
            wl_data_offer::Event::Action { dnd_action: WEnum::Value(action) } => o.action = action,
            _ => {}
        }
    }
}

delegate_noop!(Here: ignore WlSeat);
delegate_noop!(Here: ignore WlDataDeviceManager);

#[cfg(test)]
mod tests;

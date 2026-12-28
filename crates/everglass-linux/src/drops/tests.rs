//! With a desktop of the test's own at the other end, which drags files over a window as a real one does.

use std::io::Write;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use raw_window_handle::{DisplayHandle, HandleError};
use wayland_client::protocol::{wl_compositor, wl_surface};
use wayland_protocols::wp::viewporter::server::{wp_viewport as s_view, wp_viewporter as s_viewporter};
use wayland_server::protocol::{
    wl_buffer as s_buffer, wl_compositor as s_compositor, wl_data_device as s_device, wl_data_device_manager as s_manager,
    wl_data_offer as s_offer, wl_data_source as s_source, wl_keyboard as s_keyboard, wl_region as s_region, wl_seat as s_seat,
    wl_shm as s_shm, wl_shm_pool as s_pool, wl_subcompositor as s_below, wl_subsurface as s_place, wl_surface as s_surface,
};
use wayland_server::{Client, DataInit, Display, DisplayHandle as Server, GlobalDispatch, New, Resource};

use super::*;

/// What the desktop does next.
enum Do {
    /// Files are held over the window, then a little further.
    Hold(&'static str, Vec<u8>),
    Leave,
    Drop,
    /// The keyboard comes to the window.
    Focus,
    /// The desktop ends.
    End,
}

#[derive(Default)]
struct Desktop {
    /// The window's. All others are of its shadow.
    surface: Option<s_surface::WlSurface>,
    keyboard: Option<s_keyboard::WlKeyboard>,
    /// What was asked for the shadow.
    around: Arc<Mutex<Around>>,
    device: Option<s_device::WlDataDevice>,
    offer: Option<s_offer::WlDataOffer>,
    names: Vec<u8>,
    /// The other program never names its files.
    silent: bool,
    kept: Vec<OwnedFd>,
    asked: Arc<Mutex<Vec<&'static str>>>,
}

/// What the desktop knows of the shadow.
#[derive(Default)]
struct Around {
    surfaces: usize,
    gone: usize,
    places: Vec<(i32, i32)>,
    sizes: Vec<(i32, i32)>,
    /// Pictures that were given, and taken away.
    given: usize,
    taken: usize,
    pictures: usize,
    /// How long the memory of the pictures is, in bytes.
    long: u64,
}

macro_rules! global {
    ($($t:ty),*) => {$(
        impl GlobalDispatch<$t, ()> for Desktop {
            fn bind(_: &mut Self, _: &Server, _: &Client, new: New<$t>, _: &(), init: &mut DataInit<'_, Self>) {
                init.init(new, ());
            }
        }
    )*};
}
global!(s_compositor::WlCompositor, s_manager::WlDataDeviceManager, s_below::WlSubcompositor, s_shm::WlShm, s_viewporter::WpViewporter);
impl GlobalDispatch<s_seat::WlSeat, ()> for Desktop {
    fn bind(_: &mut Self, _: &Server, _: &Client, new: New<s_seat::WlSeat>, _: &(), init: &mut DataInit<'_, Self>) {
        init.init(new, ()).capabilities(s_seat::Capability::Keyboard);
    }
}

macro_rules! hears {
    ($t:ty, |$here:ident, $r:ident, $init:ident| $does:expr) => {
        impl wayland_server::Dispatch<$t, ()> for Desktop {
            fn request(
                $here: &mut Self,
                _: &Client,
                _: &$t,
                $r: <$t as Resource>::Request,
                _: &(),
                _: &Server,
                $init: &mut DataInit<'_, Self>,
            ) {
                $does
            }
        }
    };
}
hears!(s_compositor::WlCompositor, |here, r, init| match r {
    s_compositor::Request::CreateSurface { id } => {
        let new = init.init(id, ());
        if here.surface.is_none() {
            here.surface = Some(new);
        } else {
            here.around.lock().unwrap().surfaces += 1;
        }
    }
    s_compositor::Request::CreateRegion { id } => drop(init.init(id, ())),
    _ => {}
});
hears!(s_surface::WlSurface, |here, r, _init| match r {
    s_surface::Request::Attach { buffer: Some(_), .. } => here.around.lock().unwrap().given += 1,
    s_surface::Request::Attach { .. } => here.around.lock().unwrap().taken += 1,
    s_surface::Request::Destroy => here.around.lock().unwrap().gone += 1,
    _ => {}
});
hears!(s_seat::WlSeat, |here, r, init| if let s_seat::Request::GetKeyboard { id } = r {
    here.keyboard = Some(init.init(id, ()));
});
hears!(s_keyboard::WlKeyboard, |_here, _r, _init| ());
hears!(s_region::WlRegion, |_here, _r, _init| ());
hears!(s_buffer::WlBuffer, |_here, _r, _init| ());
hears!(s_shm::WlShm, |here, r, init| if let s_shm::Request::CreatePool { id, fd, .. } = r {
    here.around.lock().unwrap().long = std::fs::File::from(fd).metadata().unwrap().len();
    init.init(id, ());
});
hears!(s_pool::WlShmPool, |here, r, init| if let s_pool::Request::CreateBuffer { id, offset, width, height, stride, .. } = r {
    // A desktop ends the connection, and with it the app, when it isn't so.
    let mut a = here.around.lock().unwrap();
    assert!(offset >= 0 && width > 0 && height > 0 && stride >= 4 * width);
    assert!((offset + stride * height) as u64 <= a.long, "it ends within the memory");
    a.pictures += 1;
    init.init(id, ());
});
hears!(s_below::WlSubcompositor, |here, r, init| if let s_below::Request::GetSubsurface { id, parent, .. } = r {
    assert_eq!(Some(&parent), here.surface.as_ref());
    init.init(id, ());
});
hears!(s_place::WlSubsurface, |here, r, _init| if let s_place::Request::SetPosition { x, y } = r {
    here.around.lock().unwrap().places.push((x, y));
});
hears!(s_viewporter::WpViewporter, |_here, r, init| if let s_viewporter::Request::GetViewport { id, .. } = r {
    init.init(id, ());
});
hears!(s_view::WpViewport, |here, r, _init| if let s_view::Request::SetDestination { width, height } = r {
    here.around.lock().unwrap().sizes.push((width, height));
});
hears!(s_source::WlDataSource, |_here, _r, _init| ());
hears!(s_device::WlDataDevice, |_here, _r, _init| ());
hears!(s_manager::WlDataDeviceManager, |here, r, init| match r {
    s_manager::Request::GetDataDevice { id, .. } => here.device = Some(init.init(id, ())),
    s_manager::Request::CreateDataSource { id } => drop(init.init(id, ())),
    _ => {}
});
hears!(s_offer::WlDataOffer, |here, r, _init| match r {
    s_offer::Request::Receive { fd, .. } if here.silent => here.kept.push(fd),
    s_offer::Request::Receive { fd, .. } => std::fs::File::from(fd).write_all(&here.names).unwrap(),
    s_offer::Request::SetActions { .. } => {
        here.offer.as_ref().unwrap().action(s_manager::DndAction::Copy);
        here.asked.lock().unwrap().push("copy");
    }
    s_offer::Request::Accept { mime_type, .. } => here.asked.lock().unwrap().push(if mime_type.is_some() { "yes" } else { "no" }),
    s_offer::Request::Finish => here.asked.lock().unwrap().push("finish"),
    s_offer::Request::Destroy => here.asked.lock().unwrap().push("destroy"),
    _ => {}
});

impl Desktop {
    fn does(&mut self, what: Do, server: &Server) {
        let device = self.device.clone().unwrap();
        match what {
            Do::Hold(kind, names) => {
                let client = device.client().unwrap();
                let offer = client.create_resource::<s_offer::WlDataOffer, (), Self>(server, device.version(), ()).unwrap();
                device.data_offer(&offer);
                offer.offer("text/plain".into());
                offer.offer(kind.into());
                device.enter(1, self.surface.as_ref().unwrap(), 10.0, 20.0, Some(&offer));
                device.motion(2, 30.5, 40.0);
                (self.offer, self.names) = (Some(offer), names);
            }
            Do::Leave => device.leave(),
            Do::Drop => device.drop(),
            Do::Focus => self.keyboard.as_ref().unwrap().enter(1, self.surface.as_ref().unwrap(), Vec::new()),
            Do::End => {}
        }
    }
}

/// The connection of an app, which says when it was let go.
struct Owner(Backend, Arc<AtomicBool>);
impl HasDisplayHandle for Owner {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        self.0.display_handle()
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        self.1.store(true, Ordering::SeqCst);
    }
}

/// The part of an app that has the window.
struct App;
delegate_noop!(App: ignore wl_compositor::WlCompositor);
delegate_noop!(App: ignore wl_surface::WlSurface);
impl Dispatch<WlRegistry, Sender<wl_surface::WlSurface>> for App {
    fn event(
        _: &mut Self,
        all: &WlRegistry,
        e: wl_registry::Event,
        to: &Sender<wl_surface::WlSurface>,
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global { name, interface, .. } = e
            && interface == "wl_compositor"
        {
            to.send(all.bind::<wl_compositor::WlCompositor, _, _>(name, 1, queue, ()).create_surface(queue, ())).unwrap();
        }
    }
}

struct Trial {
    desktop: Sender<Do>,
    told: Receiver<Held>,
    shadows: Receiver<Shadow>,
    around: Arc<Mutex<Around>>,
    asked: Arc<Mutex<Vec<&'static str>>>,
    /// The connection is no longer used.
    free: Arc<AtomicBool>,
    drops: Option<Drops>,
    window: Option<(Connection, wl_surface::WlSurface)>,
    surface: usize,
}

fn trial(silent: bool) -> Trial {
    let (ours, theirs) = UnixStream::pair().unwrap();
    let (desktop, orders) = channel();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let around = Arc::new(Mutex::new(Around::default()));
    let mut state = Desktop { silent, asked: asked.clone(), around: around.clone(), ..Desktop::default() };
    let (ready, is_ready) = channel();
    std::thread::spawn(move || {
        let mut display = Display::<Desktop>::new().unwrap();
        let mut server = display.handle();
        server.create_global::<Desktop, s_compositor::WlCompositor, ()>(1, ());
        // The manager comes before the seat, as it may.
        server.create_global::<Desktop, s_manager::WlDataDeviceManager, ()>(3, ());
        server.create_global::<Desktop, s_seat::WlSeat, ()>(3, ());
        server.create_global::<Desktop, s_below::WlSubcompositor, ()>(1, ());
        server.create_global::<Desktop, s_shm::WlShm, ()>(1, ());
        server.create_global::<Desktop, s_viewporter::WpViewporter, ()>(1, ());
        server.insert_client(theirs, Arc::new(())).unwrap();
        let mut said = false;
        loop {
            display.dispatch_clients(&mut state).unwrap();
            if state.device.is_some() && state.keyboard.is_some() && state.surface.is_some() && !std::mem::replace(&mut said, true) {
                ready.send(()).unwrap();
            }
            match orders.recv_timeout(Duration::from_millis(2)) {
                Ok(Do::End) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                Ok(what) => state.does(what, &server),
                Err(_) => {}
            }
            display.flush_clients().unwrap();
        }
    });
    let connection = Connection::from_backend(Backend::connect(ours).unwrap());
    let mut queue = connection.new_event_queue::<App>();
    let (to, made) = channel();
    connection.display().get_registry(&queue.handle(), to);
    queue.roundtrip(&mut App).unwrap();
    let surface = made.recv().unwrap();
    connection.flush().unwrap();
    let free = Arc::new(AtomicBool::new(false));
    let (tell, told) = channel();
    let (give, shadows) = channel();
    let owner = Owner(connection.backend(), free.clone());
    let drops = Drops::listen(owner, move |h| drop(tell.send(h)), move |s| drop(give.send(s))).unwrap().unwrap();
    // The window goes on reading, as winit does.
    let reads = connection.clone();
    std::thread::spawn(move || {
        let mut queue = reads.new_event_queue::<App>();
        while queue.roundtrip(&mut App).is_ok() {
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    is_ready.recv_timeout(Duration::from_secs(10)).unwrap();
    let number = surface.id().as_ptr() as usize;
    Trial { desktop, told, shadows, around, asked, free, drops: Some(drops), window: Some((connection, surface)), surface: number }
}

impl Trial {
    fn next(&self) -> Held {
        self.told.recv_timeout(Duration::from_secs(10)).unwrap()
    }
    fn held(&self, surface: usize) {
        assert_eq!(self.next(), Held::Over { surface, x: 10.0, y: 20.0 });
        assert_eq!(self.next(), Held::Over { surface, x: 30.5, y: 40.0 });
    }
    fn asked(&self, last: &str) -> Vec<&'static str> {
        for _ in 0..5000 {
            if self.asked.lock().unwrap().last() == Some(&last) {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        std::mem::take(&mut self.asked.lock().unwrap())
    }
}

const LIST: &[u8] = b"file:///tmp/a%20b.txt\r\nfile:///tmp/%C3%BC\r\n";

#[test]
fn files_are_held_over_the_window_and_dropped() {
    let t = trial(false);
    // They come back after they left.
    for _ in 0..2 {
        t.desktop.send(Do::Hold(FILES, LIST.into())).unwrap();
        t.held(t.surface);
        t.desktop.send(Do::Leave).unwrap();
        assert_eq!(t.next(), Held::Gone);
        assert_eq!(t.asked("destroy"), ["yes", "copy", "destroy"]);
    }
    t.desktop.send(Do::Hold(FILES, LIST.into())).unwrap();
    t.held(t.surface);
    // A desktop only lets go of what was taken by then.
    assert_eq!(t.asked("copy"), ["yes", "copy"]);
    t.desktop.send(Do::Drop).unwrap();
    let files = vec!["/tmp/a b.txt".into(), "/tmp/ü".into()];
    assert_eq!(t.next(), Held::Dropped { surface: t.surface, x: 30.5, y: 40.0, files });
    assert_eq!(t.asked("destroy"), ["finish", "destroy"], "the other program hears that they were taken");
}

#[test]
fn words_are_not_files() {
    let t = trial(false);
    t.desktop.send(Do::Hold("text/html", LIST.into())).unwrap();
    assert_eq!(t.asked("no"), ["no"]);
    t.desktop.send(Do::Leave).unwrap();
    t.desktop.send(Do::Hold(FILES, LIST.into())).unwrap();
    t.held(t.surface);
}

#[test]
fn the_connection_is_free_once_the_app_stops_listening() {
    // Nothing happens, files are held, or the other program is slow to name them.
    for doing in 0..3 {
        let mut t = trial(true);
        if doing > 0 {
            t.desktop.send(Do::Hold(FILES, Vec::new())).unwrap();
            t.held(t.surface);
        }
        if doing > 1 {
            t.desktop.send(Do::Drop).unwrap();
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!t.free.load(Ordering::SeqCst));
        let start = Instant::now();
        t.drops.take();
        assert!(t.free.load(Ordering::SeqCst), "its thread has ended by then");
        assert!(start.elapsed() < PATIENCE / 2, "and it doesn't wait for anyone");
    }
}

#[test]
fn a_window_that_goes_first_leaves_the_connection_open() {
    // As when the app ends by an error.
    let mut t = trial(false);
    let surface = t.surface;
    t.desktop.send(Do::Hold(FILES, LIST.into())).unwrap();
    t.held(surface);
    let (connection, _) = t.window.take().unwrap();
    drop(connection);
    t.desktop.send(Do::Drop).unwrap();
    assert!(matches!(t.next(), Held::Dropped { .. }));
    t.drops.take();
    assert!(t.free.load(Ordering::SeqCst));
}

#[test]
fn a_desktop_that_ends_ends_the_thread() {
    let mut t = trial(false);
    t.desktop.send(Do::End).unwrap();
    for _ in 0..5000 {
        if t.free.load(Ordering::SeqCst) {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(t.free.load(Ordering::SeqCst));
    t.drops.take();
}

#[test]
fn only_files_of_this_computer_are_taken() {
    let name = rustix::system::uname().nodename().to_str().unwrap().to_owned();
    let list = format!(
        "# a note\nfile://{name}/a\nfile://localhost/b%25\nfile://elsewhere/c\nhttps://example.com/d\nfile:///e%zz\nfile:///f%00\n/g\n"
    );
    assert_eq!(files(list.as_bytes()), [PathBuf::from("/a"), PathBuf::from("/b%")]);
    assert!(files(b"").is_empty());
}

impl Trial {
    fn shadow(&self) -> Shadow {
        self.desktop.send(Do::Focus).unwrap();
        self.shadows.recv_timeout(Duration::from_secs(10)).unwrap()
    }
    /// Waits until the desktop knows it.
    fn around(&self, known: impl Fn(&Around) -> bool) -> std::sync::MutexGuard<'_, Around> {
        self.window.as_ref().unwrap().0.flush().unwrap();
        for _ in 0..5000 {
            let a = self.around.lock().unwrap();
            if known(&a) {
                return a;
            }
            drop(a);
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("the desktop never heard of it")
    }
}

#[test]
fn a_shadow_goes_around_the_window_that_the_keyboard_comes_to() {
    let t = trial(false);
    let mut s = t.shadow();
    assert_eq!(s.surface(), t.surface);
    assert!(s.fit(Some((400, 300))) && !s.fit(Some((400, 300))), "the same size asks for nothing");
    {
        let a = t.around(|a| a.given == 8 && a.sizes.len() == 8);
        assert_eq!((a.surfaces, a.places[0], a.places[7]), (8, (-24, -24), (400, 300)));
        assert_eq!(a.sizes[1], (400, 25), "along the top, and one pixel under the window");
        assert_eq!(a.pictures, 8);
    }
    assert!(s.fit(Some((500, 200))));
    assert_eq!(t.around(|a| a.sizes.len() == 16).given, 8, "it only moves");
    // The window fills the screen, and no longer.
    assert!(s.fit(None) && !s.fit(None));
    assert_eq!(t.around(|a| a.taken == 8).surfaces, 8);
    assert!(s.fit(Some((400, 300))));
    assert_eq!(t.around(|a| a.given == 16).surfaces, 8);
    // Another window has the same pictures.
    let mut other = t.shadow();
    assert!(other.fit(Some((10, 10))));
    assert_eq!(t.around(|a| a.given == 24).pictures, 8);
    drop((s, other));
    drop(t.around(|a| a.gone == 16));
}

#[test]
fn a_shadow_does_nothing_without_its_window_or_connection() {
    let t = trial(false);
    let (mut late, mut never) = (t.shadow(), t.shadow());
    assert!(late.fit(Some((400, 300))));
    drop(t.around(|a| a.given == 8));
    t.window.as_ref().unwrap().1.destroy();
    assert!(!late.fit(Some((500, 300))) && !never.fit(Some((400, 300))), "the window is closed");
    drop((late, never));
    let mut t = trial(false);
    let mut s = t.shadow();
    assert!(s.fit(Some((400, 300))));
    t.drops.take();
    assert!(t.free.load(Ordering::SeqCst), "a shadow doesn't hold the connection");
    assert!(!s.fit(Some((500, 300))));
}

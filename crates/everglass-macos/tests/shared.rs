//! Pictures from one program to another. This program starts itself again as the other one, so it has no harness.

#[cfg(target_os = "macos")]
fn main() {
    use everglass_macos::{Port, Sender, Surface};
    use std::process::Command;
    use std::time::{Duration, Instant};

    let picture = |blue: u8| Surface::new(3, 2, &[blue, 20, 30, 255].repeat(6)).expect("a picture");
    let long = Duration::from_secs(10);
    let args: Vec<String> = std::env::args().collect();
    if let [_, what, name] = &args[..]
        && what == "--send"
    {
        let to = Sender::find(name).expect("the port is there");
        for k in 1..=2 {
            to.send(&picture(k), u64::from(k) << 40, long).expect("it is taken");
        }
        return;
    }

    // What can't be a picture isn't one.
    assert!(Surface::new(0, 2, &[]).is_none());
    assert!(Surface::new(2, 2, &[0; 15]).is_none());
    assert!(Surface::new(8193, 1, &[0; 8193 * 4]).is_none());
    assert_eq!(picture(9).size(), (3, 2));

    let port = Port::open().expect("a port");
    assert_ne!(port.name(), Port::open().expect("another").name());
    let start = || Command::new(std::env::current_exe().expect("a path")).args(["--send", port.name()]).spawn().expect("it starts");
    let mut child = start();
    for k in 1..=2_u64 {
        let got = port.receive(child.id(), long).expect("the port works").expect("a picture");
        assert_eq!((got.surface.size(), got.number), ((3, 2), k << 40));
    }
    child.wait().expect("it ends");

    // Another program that knows the name gets nothing shown, though its pictures are fine.
    let mine = Sender::find(port.name()).expect("the port is there");
    let mut child = start();
    child.wait().expect("it ends");
    let sent = std::thread::spawn(move || mine.send(&picture(7), 7, long).map(|()| mine));
    let got = port.receive(std::process::id(), long).expect("the port works").expect("a picture");
    let mine = sent.join().expect("it ends").expect("it is taken");
    assert_eq!(got.number, 7, "those of the other one before it are thrown away");

    // No one waits longer than was said, and one that isn't read doesn't fill up for ever.
    let began = Instant::now();
    assert!(port.receive(std::process::id(), Duration::from_millis(50)).expect("the port works").is_none());
    assert!(began.elapsed() < Duration::from_secs(5));
    let full = (0..10_000).position(|k| mine.send(&picture(1), k, Duration::from_millis(5)).is_err());
    assert!(full.is_some());
    drop(port);
    assert!(mine.send(&picture(1), 1, Duration::from_millis(5)).is_err());
    println!("shared: ok");
}

#[cfg(not(target_os = "macos"))]
fn main() {}

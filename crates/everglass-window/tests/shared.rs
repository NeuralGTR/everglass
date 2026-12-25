//! A picture from the memory of another program, on the graphics card and back. On Windows this program starts itself again as
//! the other one, so it has no harness. `everglass-macos` has the same for macOS.

#[cfg(target_os = "windows")]
fn main() {
    use std::io::{BufRead, BufReader, Read};
    use std::process::{Command, Stdio};

    use everglass_core::Live;
    use everglass_window::shared::Handles;

    const SIZE: (u32, u32) = (70, 3);
    let blue = |i: usize| (i % 251) as u8;
    let many = (SIZE.0 * SIZE.1) as usize;
    if std::env::args().nth(1).as_deref() == Some("--send") {
        let mut about = wgpu::InstanceDescriptor::new_without_display_handle();
        about.backends = wgpu::Backends::DX12;
        let adapter = pollster::block_on(wgpu::Instance::new(about).request_adapter(&wgpu::RequestAdapterOptions::default())).unwrap();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
        let (texture, handle) = everglass_windows::shared_texture(&device, SIZE.0, SIZE.1).unwrap();
        let bytes: Vec<u8> = (0..many).flat_map(|i| [blue(i), 20, 30, 7]).collect();
        let rows = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(SIZE.0 * 4), rows_per_image: None };
        queue.write_texture(texture.as_image_copy(), &bytes, rows, texture.size());
        queue.submit([]);
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        println!("{}", std::os::windows::io::AsRawHandle::as_raw_handle(&handle) as usize);
        // It has the picture until it is told to end.
        let _ = std::io::stdin().read(&mut [0]);
        return;
    }
    let mut child =
        Command::new(std::env::current_exe().unwrap()).arg("--send").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let handle: u64 = line.trim().parse().unwrap();
    let theirs = Handles::of(&child).unwrap();
    for bad in [0, 0x7fff_fff0, u64::MAX, u64::MAX - 1] {
        assert!(theirs.take(bad).is_err(), "{bad}");
    }
    let (live, feed) = Live::new();
    feed.show(theirs.take(handle).unwrap());
    // It is a copy: the other program may go.
    drop(child.stdin.take());
    child.wait().unwrap();
    assert!(theirs.take(handle).is_err());
    let picture = live.picture().unwrap();
    assert_eq!(picture.is_shared().unwrap().size(), SIZE);
    let want: Vec<u8> = (0..many).flat_map(|i| [30, 20, blue(i), 255]).collect();
    assert!(**picture.pixels() == want);
    println!("shared: ok");
}

#[cfg(target_os = "linux")]
fn main() {
    use everglass_window::shared::{Layout, take};

    // What isn't shared memory is refused, whatever is said about it. A real picture needs a real graphics card.
    let path = std::env::temp_dir().join(format!("everglass-shared-{}", std::process::id()));
    std::fs::write(&path, [0; 4096]).unwrap();
    let layout = Layout { width: 16, height: 16, stride: 64, offset: 0, modifier: 0, blue_first: true };
    for modifier in [0, 1, u64::MAX] {
        let file = std::fs::File::open(&path).unwrap();
        assert!(take(file.into(), Layout { modifier, ..layout }).is_err());
    }
    std::fs::remove_file(&path).unwrap();
    println!("shared: ok");
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn main() {}

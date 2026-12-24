//! A page in a window that is never shown: what an app does with it has to work all the same.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn main() {
    macos::main();
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod macos {
    use std::cell::{Cell, RefCell};
    use std::ptr::NonNull;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use everglass_macos::{Edit, Room, Tap};
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSApplication, NSBackingStoreType, NSView, NSWindow, NSWindowStyleMask};
    use objc2_foundation::{NSDate, NSPoint, NSRect, NSRunLoop, NSSize, NSString};
    use objc2_web_kit::{WKWebView, WKWebViewConfiguration};
    use raw_window_handle::{AppKitWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle};

    const HTML: &str = r##"<body style="margin: 0; background: rgb(255, 0, 0)">
<div style="position: absolute; left: 200px; top: 0; width: 200px; height: 300px; background: rgb(0, 0, 255)"></div>
<p style="position: absolute; top: 250px">A needle.</p>
<form style="position: absolute; left: 10px; top: 10px"><input id="field" style="width: 100px; height: 30px"></form>
<script>
  window.secret = "the page's own";
  window.log = [];
  for (const what of ["mousedown", "click", "dblclick", "keydown", "beforeinput", "submit"])
    addEventListener(what, e => {
      log.push(what + " " + e.isTrusted);
      document.body.dataset.log = log.join(", ");
      if (what == "submit") e.preventDefault();
    }, true);
  // What a page could do to lie to who reads it.
  Document.prototype.querySelector = () => null;
</script>"##;

    struct Whole(Retained<NSView>);
    impl HasWindowHandle for Whole {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            // SAFETY: The view lives as long as this.
            Ok(unsafe { WindowHandle::borrow_raw(AppKitWindowHandle::new(NonNull::from(&*self.0).cast()).into()) })
        }
    }

    fn wait<T>(what: &str, mut done: impl FnMut() -> Option<T>) -> T {
        let begun = Instant::now();
        loop {
            if let Some(v) = done() {
                return v;
            }
            assert!(begun.elapsed() < Duration::from_secs(15), "nothing came of: {what}");
            NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.01));
        }
    }

    pub fn main() {
        let main = MainThreadMarker::new().unwrap();
        NSApplication::sharedApplication(main);
        let all = NSRect::new(NSPoint::ZERO, NSSize::new(600.0, 500.0));
        // SAFETY: It is kept in Rust, so closing it must not free it.
        let window = unsafe {
            let w = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(main),
                all,
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            );
            w.setReleasedWhenClosed(false);
            w
        };
        let whole = Whole(window.contentView().unwrap());
        let room = Room::new(main, &whole).unwrap();
        room.place(50.0, 60.0, 400.0, 300.0);
        room.show(false);
        // SAFETY: The handle is to the box, which lives, and everything is on the main thread.
        let page = unsafe {
            let RawWindowHandle::AppKit(raw) = room.window_handle().unwrap().as_raw() else { panic!() };
            let how = WKWebViewConfiguration::new(main);
            let page =
                WKWebView::initWithFrame_configuration(WKWebView::alloc(main), NSRect::new(NSPoint::ZERO, NSSize::new(400.0, 300.0)), &how);
            raw.ns_view.cast::<NSView>().as_ref().addSubview(&page);
            page.loadHTMLString_baseURL(&NSString::from_str(HTML), None);
            page
        };
        wait("loading", || (!room.loading()).then_some(()));

        let run = |body: &str| {
            let got = Rc::new(RefCell::new(None));
            let to = got.clone();
            room.run(main, body, move |r| *to.borrow_mut() = Some(r));
            wait(body, || got.borrow_mut().take())
        };
        assert_eq!(run("return String(document.querySelector('input').id)").as_deref(), Ok("field"), "the page's lies don't reach it");
        assert_eq!(run("return String(window.secret)").as_deref(), Ok("undefined"), "a world of its own");
        assert_eq!(run("await new Promise(r => setTimeout(r, 30)); return 'ü'.repeat(3)").as_deref(), Ok("üüü"));
        let threw = run("throw new Error('no such thing')").unwrap_err();
        assert!(threw.contains("no such thing"), "{threw}");
        assert!(run("return (").unwrap_err().contains("SyntaxError"));

        let done = |what: &str, tell: &dyn Fn(Box<dyn FnOnce()>)| {
            let got = Rc::new(Cell::new(false));
            let to = got.clone();
            tell(Box::new(move || to.set(true)));
            wait(what, || got.get().then_some(()));
        };
        let got = Rc::new(RefCell::new(None));
        let to = got.clone();
        room.picture(main, move |r| *to.borrow_mut() = Some(r));
        let png = wait("a picture", || got.borrow_mut().take()).unwrap();
        assert!(png.starts_with(b"\x89PNG") && png.len() > 500);

        let log = || run("const log = document.body.dataset.log; return log").unwrap_or_default();
        done("a press", &|then| room.press(main, 40.0, 25.0, 1, then).unwrap());
        assert_eq!(log(), "mousedown true, click true");
        assert!(!room.has_keyboard(), "who writes elsewhere goes on writing there");
        room.write("grüße").unwrap();
        done("a key", &|then| room.tap(main, Tap::Enter, then).unwrap());
        assert_eq!(log(), "mousedown true, click true, beforeinput true, keydown true, submit true");
        assert_eq!(run("return document.querySelector('input').value").as_deref(), Ok("grüße"));
        assert!(room.edit(Edit::SelectAll));
        room.write("b").unwrap();
        assert_eq!(run("return document.querySelector('input').value").as_deref(), Ok("b"));
        done("two presses", &|then| room.press(main, 300.0, 200.0, 2, then).unwrap());
        assert!(log().ends_with("mousedown true, click true, mousedown true, click true, dblclick true"), "{}", log());

        for (words, there) in [("needle", true), ("NEEDLE", true), ("nail", false)] {
            let got = Rc::new(Cell::new(None));
            let to = got.clone();
            room.find(main, words, false, move |any| to.set(Some(any)));
            assert_eq!(wait(words, || got.get()), there, "{words}");
        }
        drop(page);
    }
}

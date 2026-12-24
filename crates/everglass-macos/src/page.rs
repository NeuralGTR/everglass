//! What an app does with the page in its web view: running a script, taking a picture, pressing and typing.

use std::cell::Cell;
use std::collections::VecDeque;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, MainThreadMarker, msg_send};
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSColorRenderingIntent, NSColorSpace, NSEvent, NSEventModifierFlags, NSEventType, NSImage,
};
use objc2_foundation::{NSDictionary, NSError, NSNotFound, NSPoint, NSRange, NSString};
use objc2_web_kit::{WKContentWorld, WKFindConfiguration, WKFindResult, WKSnapshotConfiguration, WKWebView};

use crate::Room;

/// A key that does something in a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Tap {
    Enter,
    Tab,
    Escape,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

impl Tap {
    /// What the key writes, and its number on the keyboard.
    fn code(self) -> (char, u16) {
        match self {
            Tap::Enter => ('\r', 36),
            Tap::Tab => ('\t', 48),
            Tap::Escape => ('\u{1b}', 53),
            Tap::Backspace => ('\u{7f}', 51),
            Tap::Delete => ('\u{f728}', 117),
            Tap::Left => ('\u{f702}', 123),
            Tap::Right => ('\u{f703}', 124),
            Tap::Up => ('\u{f700}', 126),
            Tap::Down => ('\u{f701}', 125),
            Tap::Home => ('\u{f729}', 115),
            Tap::End => ('\u{f72b}', 119),
            Tap::PageUp => ('\u{f72c}', 116),
            Tap::PageDown => ('\u{f72d}', 121),
        }
    }
}

const GONE: &str = "There is no page.";

/// What went wrong, in the system's words.
pub(crate) fn why(error: *mut NSError) -> String {
    // SAFETY: The system hands its answers nothing or an error that lives as long as the call.
    #[allow(unsafe_code)]
    let error = unsafe { error.as_ref() };
    let Some(error) = error else { return "The system doesn't say why.".into() };
    // What a script threw is only there.
    let thrown = error.userInfo().objectForKey(&NSString::from_str("WKJavaScriptExceptionMessage"));
    thrown.and_then(|t| t.downcast::<NSString>().ok()).unwrap_or_else(|| error.localizedDescription()).to_string()
}

#[allow(unsafe_code)]
impl Room {
    /// Runs the body of a function in the page, in a world that the page can't see or change, and hands over the text it
    /// gives back.
    pub fn run(&self, main: MainThreadMarker, body: &str, then: impl FnOnce(Result<String, String>) + 'static) {
        match self.page() {
            Some(page) => run(&page, main, body, then),
            None => then(Err(GONE.into())),
        }
    }

    /// What the page shows, as a PNG file. Also when it is out of sight.
    pub fn picture(&self, main: MainThreadMarker, then: impl FnOnce(Result<Vec<u8>, String>) + 'static) {
        let Some(page) = self.page() else { return then(Err(GONE.into())) };
        let then = Cell::new(Some(then));
        let told = RcBlock::new(move |image: *mut NSImage, error: *mut NSError| {
            // SAFETY: Nothing, or a picture that lives as long as the call.
            let image = unsafe { image.as_ref() };
            let png = image.map_or_else(|| Err(why(error)), |i| png(i).ok_or_else(|| "The picture is empty.".to_owned()));
            if let Some(then) = then.take() {
                then(png);
            }
        });
        // SAFETY: On the main thread, and the answer comes on this thread.
        unsafe {
            let how = WKSnapshotConfiguration::new(main);
            page.takeSnapshotWithConfiguration_completionHandler(Some(&how), &told);
        }
    }

    /// Presses here in the page, from its upper left corner, as a mouse would. Twice takes a word, three times a paragraph.
    /// Tells when the page has taken it.
    pub fn press(&self, main: MainThreadMarker, x: f64, y: f64, clicks: u32, then: impl FnOnce() + 'static) -> Result<(), String> {
        let page = self.page().ok_or(GONE)?;
        let y = if page.isFlipped() { y } else { page.bounds().size.height - y };
        let at = page.convertPoint_toView(NSPoint::new(x, y), None);
        let number = page.window().map_or(0, |w| w.windowNumber());
        let clicks = (1..=clicks.clamp(1, 3)).flat_map(|n| [(n, NSEventType::LeftMouseDown, 1.0), (n, NSEventType::LeftMouseUp, 0.0)]);
        let events = clicks.map(|(n, what, force)| {
            NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                what,
                at,
                NSEventModifierFlags::empty(),
                now(),
                number,
                None,
                0,
                n as isize,
                force,
            )
        });
        let events = events.collect::<Option<_>>().ok_or("The system made no press.")?;
        // The page takes the keyboard with it. It isn't the user who pressed, so it goes back to where it was.
        let window = page.window();
        let had = window.as_ref().and_then(|w| w.firstResponder());
        let then = move || {
            if let Some(window) = window
                && window.firstResponder() != had
            {
                window.makeFirstResponder(had.as_deref());
            }
            then();
        };
        send(page, main, events, Box::new(then));
        Ok(())
    }

    /// Writes this where the caret of the page is.
    pub fn write(&self, text: &str) -> Result<(), String> {
        let page = self.page().ok_or(GONE)?;
        let anywhere = NSRange::new(NSNotFound as usize, 0);
        // SAFETY: Every web view takes text like this, as a string and where it goes, and gives nothing back.
        let _: () = unsafe { msg_send![&*page, insertText: &*NSString::from_str(text), replacementRange: anywhere] };
        Ok(())
    }

    /// Presses a key in the page, and tells when the page has taken it.
    pub fn tap(&self, main: MainThreadMarker, key: Tap, then: impl FnOnce() + 'static) -> Result<(), String> {
        let page = self.page().ok_or(GONE)?;
        let (letter, code) = key.code();
        let letters = NSString::from_str(letter.encode_utf8(&mut [0; 4]));
        let events = [NSEventType::KeyDown, NSEventType::KeyUp].map(|what| {
            NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                what,
                NSPoint::ZERO,
                NSEventModifierFlags::empty(),
                now(),
                page.window().map_or(0, |w| w.windowNumber()),
                None,
                &letters,
                &letters,
                false,
                code,
            )
        });
        send(page, main, events.into_iter().collect::<Option<_>>().ok_or("The system made no key.")?, Box::new(then));
        Ok(())
    }

    /// Stops loading.
    pub fn stop(&self) {
        if let Some(page) = self.page() {
            // SAFETY: On the main thread, where the view is.
            unsafe { page.stopLoading() }
        }
    }

    /// Shows the next place with these words, or the one before, and says whether there is any.
    pub fn find(&self, main: MainThreadMarker, words: &str, back: bool, then: impl Fn(bool) + 'static) {
        let Some(page) = self.page() else { return then(false) };
        // SAFETY: On the main thread, and the answer comes on this thread with a result that lives as long as the call.
        unsafe {
            let told = RcBlock::new(move |found: std::ptr::NonNull<WKFindResult>| then(found.as_ref().matchFound()));
            let how = WKFindConfiguration::new(main);
            how.setBackwards(back);
            page.findString_withConfiguration_completionHandler(&NSString::from_str(words), Some(&how), &told);
        }
    }
}

#[allow(unsafe_code)]
fn run(page: &WKWebView, main: MainThreadMarker, body: &str, then: impl FnOnce(Result<String, String>) + 'static) {
    let then = Cell::new(Some(then));
    let told = RcBlock::new(move |value: *mut AnyObject, error: *mut NSError| {
        // SAFETY: Nothing, or an object that lives as long as the call.
        let value = unsafe { value.as_ref() };
        let text = match value.and_then(|v| v.downcast_ref::<NSString>()) {
            Some(text) if error.is_null() => Ok(text.to_string()),
            _ => Err(why(error)),
        };
        if let Some(then) = then.take() {
            then(text);
        }
    });
    // SAFETY: On the main thread, without arguments whose kind could be wrong, and the answer comes on this thread.
    unsafe {
        let own = WKContentWorld::worldWithName(&NSString::from_str("everglass"), main);
        page.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
            &NSString::from_str(body),
            None,
            None,
            &own,
            Some(&told),
        );
    }
}

/// Gives a page one event after another. It takes them in a time of its own, so an empty script goes after each: once that is
/// answered, the page is done with the event.
fn send(page: Retained<WKWebView>, main: MainThreadMarker, mut events: VecDeque<Retained<NSEvent>>, then: Box<dyn FnOnce()>) {
    let Some(event) = events.pop_front() else { return then() };
    match event.r#type() {
        NSEventType::LeftMouseDown => page.mouseDown(&event),
        NSEventType::LeftMouseUp => page.mouseUp(&event),
        NSEventType::KeyDown => page.keyDown(&event),
        _ => page.keyUp(&event),
    }
    let on = page.clone();
    run(&page, main, "return ''", move |_| send(on, main, events, then));
}

/// Seconds since the computer started, as events have them.
fn now() -> f64 {
    objc2_foundation::NSProcessInfo::processInfo().systemUptime()
}

/// A picture in the colours that all pictures of Everglass are in.
#[allow(unsafe_code)]
fn png(image: &NSImage) -> Option<Vec<u8>> {
    let drawn = NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &*image.TIFFRepresentation()?)?;
    let drawn =
        drawn.bitmapImageRepByConvertingToColorSpace_renderingIntent(&NSColorSpace::sRGBColorSpace(), NSColorRenderingIntent::Default)?;
    // SAFETY: Nothing is asked for, so nothing has the wrong kind.
    let file: Retained<_> = unsafe { drawn.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
    Some(file.to_vec())
}

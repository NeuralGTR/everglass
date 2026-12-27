use everglass_core::{Image, Pasted};

/// The system's clipboard; the app's own where there is none to reach.
#[derive(Default)]
pub(crate) struct Clipboard {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    system: Option<arboard::Clipboard>,
    own: Option<String>,
}

impl Clipboard {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    fn system(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.system.is_none() {
            self.system = arboard::Clipboard::new().ok();
        }
        self.system.as_mut()
    }

    pub fn set(&mut self, text: String) {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        if self.system().is_some_and(|c| c.set_text(text.clone()).is_ok()) {
            self.own = None;
            return;
        }
        self.own = Some(text);
    }

    pub fn set_image(&mut self, image: &Image) {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        if let Some(c) = self.system() {
            // It takes colours that alpha hasn't been worked into.
            let plain = image.plain_pixels();
            let _ = c.set_image(arboard::ImageData { width: image.width() as usize, height: image.height() as usize, bytes: plain.into() });
            self.own = None;
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        let _ = image;
    }

    pub fn get(&mut self) -> Option<String> {
        if self.own.is_some() {
            return self.own.clone();
        }
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        return self.system()?.get_text().ok();
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        None
    }
}

/// What an app that takes files and pictures is given: files that were copied, or a picture when there is no text with it.
/// Spreadsheets and documents put a picture of their text beside it.
impl Clipboard {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn thing(&mut self) -> Option<Pasted> {
        if self.own.is_some() {
            return None;
        }
        let c = self.system()?;
        if let Some(files) = c.get().file_list().ok().filter(|f| !f.is_empty()) {
            return Some(Pasted::Files(files));
        }
        if c.get_text().is_ok_and(|t| !t.is_empty()) {
            return None;
        }
        let i = c.get_image().ok()?;
        let (w, h) = (u32::try_from(i.width).ok()?, u32::try_from(i.height).ok()?);
        Image::from_rgba(w, h, i.bytes.into_owned()).map(Pasted::Picture)
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    pub fn thing(&mut self) -> Option<Pasted> {
        None
    }
}

/// Opens a web address in the user's browser. Anything else is refused: a link must not be able to start a program.
pub(crate) fn open(url: &str) {
    let web = url.starts_with("https://") || url.starts_with("http://");
    if !web || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return;
    }
    #[cfg(target_os = "macos")]
    let command = Some(("open", vec![url]));
    #[cfg(target_os = "linux")]
    let command = Some(("xdg-open", vec![url]));
    // Not through cmd, which would read parts of an address as commands.
    #[cfg(target_os = "windows")]
    let command = Some(("rundll32", vec!["url.dll,FileProtocolHandler", url]));
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    let command: Option<(&str, Vec<&str>)> = None;
    if let Some((program, args)) = command
        && let Ok(mut child) = std::process::Command::new(program).args(args).spawn()
    {
        std::thread::spawn(move || child.wait());
    }
}

/// Shows words in the system's dictionary, which only macOS has. They go into an address of its own, with everything written
/// out that means something in one.
pub(crate) fn look_up(words: &str) {
    #[cfg(target_os = "macos")]
    if let Ok(mut child) = std::process::Command::new("open").arg(dictionary(words)).spawn() {
        std::thread::spawn(move || child.wait());
    }
    #[cfg(not(target_os = "macos"))]
    let _ = words;
}

#[cfg(target_os = "macos")]
fn dictionary(words: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric();
    words
        .bytes()
        .fold("dict://".to_owned(), |to, b| if plain(b) { to + char::from(b).encode_utf8(&mut [0; 4]) } else { format!("{to}%{b:02X}") })
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn words_for_the_dictionary_are_only_words() {
    assert_eq!(dictionary("glass"), "dict://glass");
    assert_eq!(dictionary("a b/../c?d#é -x"), "dict://a%20b%2F%2E%2E%2Fc%3Fd%23%C3%A9%20%2Dx");
}

/// The voice that reads a text aloud, made when it is first needed. Only macOS has one here.
#[derive(Default)]
#[cfg_attr(
    target_os = "macos",
    expect(deprecated, reason = "what replaces it speaks through the app's own sound, and needs another framework")
)]
pub(crate) struct Voice {
    #[cfg(target_os = "macos")]
    of: Option<objc2::rc::Retained<objc2_app_kit::NSSpeechSynthesizer>>,
}

impl Voice {
    /// Reads this instead of what is being read, or ends that.
    #[cfg(target_os = "macos")]
    #[expect(deprecated, reason = "as above")]
    pub fn say(&mut self, text: Option<String>) {
        if let Some(v) = &self.of {
            v.stopSpeaking();
        }
        if let Some(text) = text {
            let v = self.of.get_or_insert_with(objc2_app_kit::NSSpeechSynthesizer::new);
            v.startSpeakingString(&objc2_foundation::NSString::from_str(&text));
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[expect(clippy::unused_self, reason = "as on macOS")]
    pub fn say(&mut self, _: Option<String>) {}
}

/// Hides the app with its windows, so that a click on its icon in the Dock brings them back. False where a system has
/// nothing like it.
#[cfg(target_os = "macos")]
pub(crate) fn hide_app() -> bool {
    let Some(main) = objc2_foundation::MainThreadMarker::new() else { return false };
    objc2_app_kit::NSApplication::sharedApplication(main).hide(None);
    true
}

/// Whether the system has hidden the app by now.
#[cfg(target_os = "macos")]
pub(crate) fn app_hidden() -> bool {
    let main = objc2_foundation::MainThreadMarker::new();
    main.is_some_and(|m| objc2_app_kit::NSApplication::sharedApplication(m).isHidden())
}

/// Brings the app back from where [`hide_app`] or the user put it.
#[cfg(target_os = "macos")]
pub(crate) fn show_app() {
    if let Some(main) = objc2_foundation::MainThreadMarker::new() {
        let app = objc2_app_kit::NSApplication::sharedApplication(main);
        if app.isHidden() {
            app.unhide(None);
        }
    }
}

/// False where a system has nothing like it.
#[cfg(target_os = "macos")]
pub(crate) fn all_to_front() -> bool {
    let Some(main) = objc2_foundation::MainThreadMarker::new() else { return false };
    objc2_app_kit::NSApplication::sharedApplication(main).arrangeInFront(None);
    true
}

/// A few letters on the app's icon in the Dock.
#[cfg(target_os = "macos")]
pub(crate) fn badge(words: Option<&str>) {
    if let Some(main) = objc2_foundation::MainThreadMarker::new() {
        let words = words.map(objc2_foundation::NSString::from_str);
        objc2_app_kit::NSApplication::sharedApplication(main).dockTile().setBadgeLabel(words.as_deref());
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn hide_app() -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn show_app() {}

#[cfg(not(target_os = "macos"))]
pub(crate) fn app_hidden() -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn all_to_front() -> bool {
    false
}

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

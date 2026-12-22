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

//! Everglass: a Rust UI framework for apps that people and AI agents can both use.
//!
//! ```
//! use everglass::prelude::*;
//!
//! #[derive(Default)]
//! struct Counter(i32);
//!
//! impl App for Counter {
//!     type Msg = i32;
//!     fn update(&mut self, by: i32, _: &mut Cx<i32>) {
//!         self.0 += by;
//!     }
//!     fn view(&self, env: &Env) -> El<i32> {
//!         let button = |label, by| {
//!             text(label).p(12.0).radius(8.0).fill(env.theme.surface).on_press(by)
//!         };
//!         row().center().gap(12.0).child(button("Less", -1)).child(text(self.0.to_string())).child(button("More", 1))
//!     }
//! }
//!
//! // The same app, without a window.
//! let mut s = everglass::test(Counter::default());
//! s.click("button \"More\"").unwrap();
//! assert!(s.find("\"1\"").is_ok());
//! ```
//!
//! `everglass::run("Counter", Counter::default())` opens it in a window. The same program started with `--agent`
//! serves an AI agent instead.
#![warn(missing_docs)]

// `cargo test --workspace` has all of these; a test of this crate alone needs `--features languages,video`.
#[cfg(all(doctest, feature = "agent", feature = "window", feature = "languages", feature = "video"))]
mod guide;

pub use everglass_core::*;

#[cfg(feature = "agent")]
pub use everglass_agent as agent;

#[cfg(all(feature = "shared", any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub use everglass_window::shared;

#[cfg(feature = "video")]
pub use everglass_video::{open as open_video, read as read_video};

/// What most views use.
pub mod prelude {
    pub use everglass_core::{
        Across, Align, App, AppMenu, Carried, Chip, Color, Cookie, Cut, Cx, Does, Drag, El, Enter, Env, Extension, FileAsk, FileKind, Film,
        Fit, Heard, Icon, Image, Item, Justify, Key, Live, LiveEvent, LiveSound, Located, Menu, Mods, Pasted, Pen, Phase, Place, Pointer,
        Reveal, Role, Rule, Side, SizeClass, Sound, SoundFeed, Span, Spring, Theme, Through, Track, Tray, Unreached, Video, VideoEvent,
        VideoSource, Web, WebAsk, WebDo, WebEvent, Window, canvas, code, col, feed, film, grid, grid_of, icon, image, input, lines, list,
        live_view, rich, row, spacer, stack, text, ui, ui::Glyph, video, web,
    };
}

/// An app to test: no window, its own clock, and the same letters on every machine.
#[cfg(feature = "agent")]
pub fn test<A: App>(app: A) -> agent::Session {
    let env = Env { size: app.first_window().size, ..Env::default() };
    agent::Session::new(Runtime::new(app, env, Fonts::Bundled))
}

/// Opens the app in a window, or without one when the program was started with one of the options for agents.
pub fn run<A: App>(name: &str, app: A) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(feature = "agent")]
    let app = match command::without_screen(name, app)? {
        Some(app) => app,
        None => return Ok(()),
    };
    #[cfg(all(feature = "window", feature = "agent"))]
    if let Some(file) = command::option("--resume")? {
        let (app, recorder) = command::resume(app, &file)?;
        return Ok(everglass_window::run_begun(name, app, Some(recorder))?);
    }
    #[cfg(all(feature = "window", feature = "agent"))]
    return Ok(everglass_window::run_watched(name, app, command::recorder()?)?);
    #[cfg(all(feature = "window", not(feature = "agent")))]
    return Ok(everglass_window::run(name, app)?);
    #[cfg(not(feature = "window"))]
    {
        let _ = app;
        Err(format!("{name} was built without windows. Start it with --agent, --look, --picture or --audit.").into())
    }
}

#[cfg(feature = "agent")]
mod command {
    use everglass_agent::{Session, Step, serve, situation};
    use everglass_core::{App, Env, Fonts, Runtime};

    pub const HELP: &str = "Without a window:
  --agent              serve an AI agent over the Model Context Protocol, on standard input and output
  --look               print the screen as text
  --picture FILE       save a picture of it as a PNG
  --overview FILE      one picture of it on phone, tablet and computer sizes, dark, with large text, translated, right to left
  --clip FILE          save what the steps do as a PNG that moves
  --audit              print problems on it; the program fails when there are any
  --audit-everywhere   the same on phone, tablet and computer sizes, dark, with large text, translated, right to left
First, in any number:
  --set WORDS          size 375x812, scale 2, text 1.5, dark, touch, language tr, pseudo, rtl, still
  --do STEP            click #save | fill #name = Ada | type hello | key enter | scroll #list 300 | wait 0.5
  --replay FILE        do the steps of a recording
  --system-fonts       use this computer's fonts, not the built-in ones that look the same everywhere
With a window:
  --resume FILE        do the steps of a recording first, then go on from there and add to it (everglass dev uses this)
  --record FILE        write down what is done in the window, as steps for --replay; typed secrets are left out";

    /// Writes down what happens in the window, when the program was started with `--record`.
    #[cfg(feature = "window")]
    pub fn recorder() -> Result<Option<everglass_window::Watch>, Box<dyn std::error::Error>> {
        let Some(file) = option("--record")? else { return Ok(None) };
        let out = std::fs::File::create(&file).map_err(|e| format!("{file}: {e}"))?;
        Ok(Some(watch(file, out)))
    }

    /// What follows an option of ours.
    #[cfg(feature = "window")]
    pub fn option(name: &str) -> Result<Option<String>, String> {
        let mut args = std::env::args().skip(1);
        if !args.any(|a| a == name) {
            return Ok(None);
        }
        args.next().map(Some).ok_or_else(|| format!("{name} needs a file."))
    }

    /// Brings the app to where a recording ends. A step that no longer works ends it there: the code just changed.
    #[cfg(feature = "window")]
    pub fn resume<A: App>(app: A, file: &str) -> Result<(Box<dyn everglass_core::Drive>, everglass_window::Watch), std::io::Error> {
        let lines =
            std::fs::read_to_string(file).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(String::new()) } else { Err(e) })?;
        let mut s = Session::new(Runtime::new(app, everglass_window::environment(), Fonts::System));
        let mut kept = String::new();
        for line in lines.lines() {
            if let Err(e) = s.replay(line) {
                eprintln!("The last run was followed up to {line:?}: {e}");
                break;
            }
            kept.push_str(line);
            kept.push('\n');
        }
        // A question for files can't be answered again: its answer isn't an input.
        while s.app().asked_files().is_some() {
            s.app().answer_files(Vec::new());
        }
        if kept.contains("window ") {
            // The recorder takes the first window to be in front until it hears otherwise.
            kept.push_str("window main\n");
        }
        std::fs::write(file, &kept)?;
        let out = std::fs::OpenOptions::new().append(true).open(file)?;
        Ok((s.into_app(), watch(file.to_owned(), out)))
    }

    #[cfg(feature = "window")]
    fn watch(file: String, out: std::fs::File) -> everglass_window::Watch {
        let mut r = everglass_agent::Recorder::new(out);
        let mut told = false;
        Box::new(move |app, input| {
            if let Err(e) = r.saw(app, input)
                && !std::mem::replace(&mut told, true)
            {
                eprintln!("The recording stopped: {file}: {e}");
            }
        })
    }

    enum Then {
        Look,
        Picture(String),
        Overview(String),
        Audit,
        Everywhere,
    }

    /// Gives the app back when a window should be opened.
    pub fn without_screen<A: App>(name: &str, app: A) -> Result<Option<A>, Box<dyn std::error::Error>> {
        let mut args = std::env::args().skip(1);
        let (mut env, mut fonts, mut steps, mut then, mut agent) =
            (Env { size: app.first_window().size, ..Env::default() }, Fonts::Bundled, Vec::new(), Vec::new(), false);
        let (mut ours, mut replay, mut clip) = (false, None, None);
        while let Some(a) = args.next() {
            let mut value = || args.next().ok_or_else(|| format!("{a} needs something after it.\n\n{HELP}"));
            match a.as_str() {
                "--agent" => agent = true,
                "--look" => then.push(Then::Look),
                "--picture" => then.push(Then::Picture(value()?)),
                "--overview" => then.push(Then::Overview(value()?)),
                "--clip" => clip = Some(value()?),
                "--audit" => then.push(Then::Audit),
                "--audit-everywhere" => then.push(Then::Everywhere),
                "--set" => env = situation(&env, &value()?)?,
                "--do" => steps.push(Step::parse(&value()?)?),
                "--replay" => {
                    let file = value()?;
                    replay = Some(std::fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))?);
                }
                "--system-fonts" => fonts = Fonts::System,
                "--help-agent" => {
                    println!("{HELP}");
                    return Ok(None);
                }
                // The app's own options are its own business.
                _ => continue,
            }
            ours = true;
        }
        if !ours {
            return Ok(Some(app));
        }
        if !agent && then.is_empty() && replay.is_none() && clip.is_none() {
            return Err(format!("Say what to do with it: --look, --picture, --overview, --clip, --audit or --agent.\n\n{HELP}").into());
        }
        let mut s = Session::new(Runtime::new(app, env, fonts));
        if clip.is_some() {
            s.film();
        }
        for step in steps {
            let said = step.to_string();
            s.run(step).map_err(|e| format!("{said}: {e}"))?;
        }
        if let Some(lines) = replay {
            s.replay(&lines)?;
        }
        if let (Some(file), Some(bytes)) = (clip, s.clip()) {
            std::fs::write(&file, bytes).map_err(|e| format!("{file}: {e}"))?;
        }
        let mut problems = 0;
        for t in then {
            match t {
                Then::Look => print!("{}", s.look()),
                Then::Picture(file) => std::fs::write(&file, s.png()).map_err(|e| format!("{file}: {e}"))?,
                Then::Overview(file) => {
                    std::fs::write(&file, everglass_agent::png(&s.overview())).map_err(|e| format!("{file}: {e}"))?;
                }
                Then::Audit => {
                    let found = s.audit();
                    problems += found.len();
                    found.iter().for_each(|f| println!("{f}"));
                }
                Then::Everywhere => {
                    let found = s.audit_everywhere();
                    problems += found.len();
                    found.iter().for_each(|e| println!("{} [{}]", e.finding, e.situations.join("; ")));
                }
            }
        }
        if agent {
            serve(&mut s, name, std::io::stdin().lock(), std::io::stdout().lock())?;
        }
        if problems > 0 {
            return Err(format!("{problems} found.").into());
        }
        Ok(None)
    }
}

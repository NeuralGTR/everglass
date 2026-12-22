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

pub use everglass_core::*;

#[cfg(feature = "agent")]
pub use everglass_agent as agent;

/// What most views use.
pub mod prelude {
    pub use everglass_core::{
        Align, App, Color, Cx, El, Enter, Env, Justify, Key, Mods, Role, Rule, SizeClass, Span, Spring, Theme, col, input, list, rich, row,
        spacer, stack, text,
    };
}

/// An app to test: no window, its own clock, and the same letters on every machine.
#[cfg(feature = "agent")]
pub fn test<A: App>(app: A) -> agent::Session {
    agent::Session::new(Runtime::new(app, Env::default(), Fonts::Bundled))
}

/// Opens the app in a window, or without one when the program was started with one of the options for agents.
pub fn run<A: App>(name: &str, app: A) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(feature = "agent")]
    let app = match command::without_screen(name, app)? {
        Some(app) => app,
        None => return Ok(()),
    };
    #[cfg(feature = "window")]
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
  --audit              print problems on it; the program fails when there are any
  --audit-everywhere   the same on phone, tablet and computer sizes, dark, with large text, translated, right to left
First, in any number:
  --set WORDS          size 375x812, scale 2, text 1.5, dark, touch, pseudo, rtl, still
  --do STEP            click #save | fill #name = Ada | type hello | key enter | scroll #list 300 | wait 0.5
  --system-fonts       use this computer's fonts, not the built-in ones that look the same everywhere";

    enum Then {
        Look,
        Picture(String),
        Audit,
        Everywhere,
    }

    /// Gives the app back when a window should be opened.
    pub fn without_screen<A: App>(name: &str, app: A) -> Result<Option<A>, Box<dyn std::error::Error>> {
        let mut args = std::env::args().skip(1);
        let (mut env, mut fonts, mut steps, mut then, mut agent) = (Env::default(), Fonts::Bundled, Vec::new(), Vec::new(), false);
        let mut ours = false;
        while let Some(a) = args.next() {
            let mut value = || args.next().ok_or_else(|| format!("{a} needs something after it.\n\n{HELP}"));
            match a.as_str() {
                "--agent" => agent = true,
                "--look" => then.push(Then::Look),
                "--picture" => then.push(Then::Picture(value()?)),
                "--audit" => then.push(Then::Audit),
                "--audit-everywhere" => then.push(Then::Everywhere),
                "--set" => env = situation(&env, &value()?)?,
                "--do" => steps.push(Step::parse(&value()?)?),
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
        if !agent && then.is_empty() {
            return Err(format!("Say what to do with it: --look, --picture, --audit or --agent.\n\n{HELP}").into());
        }
        let mut s = Session::new(Runtime::new(app, env, fonts));
        for step in steps {
            let said = step.to_string();
            s.run(step).map_err(|e| format!("{said}: {e}"))?;
        }
        let mut problems = 0;
        for t in then {
            match t {
                Then::Look => print!("{}", s.look()),
                Then::Picture(file) => std::fs::write(&file, s.png()).map_err(|e| format!("{file}: {e}"))?,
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

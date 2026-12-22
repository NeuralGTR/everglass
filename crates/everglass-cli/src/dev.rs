use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, SystemTime};

use crate::Package;

/// Runs the app, and builds and restarts it whenever a source file changes. The app writes down what is done in it, and
/// the new one does the same steps first, so it opens where the old one was.
pub fn dev(p: &Package, args: &[String]) -> Result<(), String> {
    let steps = p.target.join(format!("everglass-{}.steps", p.name));
    // A new start, not a go-on from yesterday.
    if steps.exists() {
        std::fs::remove_file(&steps).map_err(|e| format!("{}: {e}", steps.display()))?;
    }
    let mut seen = newest(&p.folder);
    let mut app = start(p, &steps, args);
    if let Err(e) = &app {
        eprintln!("{e}");
    }
    println!("Watching {}. What is done in the app is done again after a change, so don't point it at real data.", p.folder.display());
    loop {
        std::thread::sleep(Duration::from_millis(300));
        let now = newest(&p.folder);
        if now > seen {
            seen = now;
            match build_then(p, &steps, args, &mut app) {
                Ok(()) => println!("Restarted."),
                // The old one goes on running, so there is something to look at while it is fixed.
                Err(e) => eprintln!("{e}"),
            }
        } else if let Ok(a) = &mut app
            && let Ok(Some(status)) = a.try_wait()
        {
            if status.success() {
                return Ok(());
            }
            app = Err("The app stopped. It starts again after the next change.".into());
            if let Err(e) = &app {
                eprintln!("{e}");
            }
        }
    }
}

fn build_then(p: &Package, steps: &Path, args: &[String], app: &mut Result<Child, String>) -> Result<(), String> {
    p.build(false)?;
    if let Ok(old) = app {
        // It may have been closed in the meantime.
        let _ = old.kill();
        let _ = old.wait();
    }
    *app = start(p, steps, args);
    app.as_ref().map(|_| ()).map_err(Clone::clone)
}

fn start(p: &Package, steps: &Path, args: &[String]) -> Result<Child, String> {
    Command::new(p.build(false)?).arg("--resume").arg(steps).args(args).spawn().map_err(|e| format!("The app could not be started: {e}"))
}

/// When a file of the package was last changed.
fn newest(folder: &Path) -> SystemTime {
    let Ok(entries) = std::fs::read_dir(folder) else { return SystemTime::UNIX_EPOCH };
    let of = |e: std::fs::DirEntry| {
        let name = e.file_name();
        let name = name.to_string_lossy();
        let kind = e.file_type().ok()?;
        match () {
            () if name.starts_with('.') || name == "target" => None,
            () if kind.is_dir() => Some(newest(&e.path())),
            () => e.metadata().ok()?.modified().ok(),
        }
    };
    entries.flatten().filter_map(of).max().unwrap_or(SystemTime::UNIX_EPOCH)
}

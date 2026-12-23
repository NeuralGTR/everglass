//! `everglass new`, `dev`, `check` and `bundle`.

mod bundle;
mod dev;
mod new;

use std::path::PathBuf;
use std::process::Command;

const HELP: &str = "everglass new NAME      start an app in a new folder, with a test
everglass dev           run the app, and build and restart it when a file changes, back on the screen it was on
everglass check         audit it on phone, tablet and computer sizes, dark, with large text, translated, right to left
everglass bundle        a release build: an .app in a disk image on macOS, a folder with a desktop entry, an
                        archive of it and a .deb on Linux, an .exe on Windows. On macOS EVERGLASS_SIGN names who signs it
                        (the name of a Developer ID certificate), and EVERGLASS_NOTARY the notarytool profile that sends
                        it to Apple

dev, check and bundle work on the package in this folder. -p NAME picks another of the workspace.
What follows -- goes to the app.";

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let command = args.next().unwrap_or_default();
    let mut rest: Vec<String> = args.collect();
    let theirs = rest.iter().position(|a| a == "--").map_or(Vec::new(), |i| rest.split_off(i).split_off(1));
    match command.as_str() {
        "new" => match rest.as_slice() {
            [name] => new::new(name),
            _ => Err("Give the app a name: everglass new my-app".into()),
        },
        "dev" | "check" | "bundle" => {
            let package = match rest.as_slice() {
                [] => None,
                [p, name] if p == "-p" => Some(name.as_str()),
                _ => return Err(format!("{command} doesn't know {}.\n\n{HELP}", rest.join(" "))),
            };
            let package = Package::find(package)?;
            match command.as_str() {
                "dev" => dev::dev(&package, &theirs),
                "check" => {
                    let status = Command::new(package.build(false)?).arg("--audit-everywhere").args(&theirs).status();
                    match status.map_err(|e| e.to_string())?.success() {
                        true => {
                            println!(
                                "No problems found on the first screen. Give steps to reach others: everglass check -- --do 'click #open'"
                            );
                            Ok(())
                        }
                        false => Err("There are problems.".into()),
                    }
                }
                _ => bundle::bundle(&package),
            }
        }
        "" | "help" | "--help" | "-h" => {
            println!("{HELP}");
            Ok(())
        }
        other => Err(format!("There is no command {other}.\n\n{HELP}")),
    }
}

/// The app's package, as cargo knows it.
struct Package {
    name: String,
    version: String,
    description: String,
    folder: PathBuf,
    target: PathBuf,
    binary: String,
    /// `[package.metadata.everglass]`: `name`, `id`, `icon`, `links` and `maker`.
    ours: serde_json::Value,
}

impl Package {
    /// The links that open the app: `links = ["notes"]` for `notes://...`.
    fn links(&self) -> impl Iterator<Item = &str> {
        let fits = |l: &&str| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c));
        self.ours["links"].as_array().into_iter().flatten().filter_map(serde_json::Value::as_str).filter(fits)
    }

    fn find(name: Option<&str>) -> Result<Self, String> {
        let out = Command::new("cargo").args(["metadata", "--no-deps", "--format-version", "1"]).output();
        let out = out.map_err(|e| format!("cargo could not be started: {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).into_owned());
        }
        let m: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("cargo said something odd: {e}"))?;
        let here = std::env::current_dir().map_err(|e| e.to_string())?;
        let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
        let folder = |p: &serde_json::Value| PathBuf::from(text(&p["manifest_path"])).parent().map(PathBuf::from).unwrap_or_default();
        let packages = m["packages"].as_array().ok_or("cargo gave no packages.")?;
        let p = packages
            .iter()
            .filter(|p| name.map_or_else(|| here.starts_with(folder(p)), |n| p["name"] == n))
            // The innermost, when one package's folder is in another's.
            .max_by_key(|p| folder(p).components().count())
            .ok_or("There is no package here. Go to its folder, or name it with -p.")?;
        let binary = p["targets"].as_array().into_iter().flatten().find(|t| t["kind"][0] == "bin");
        Ok(Self {
            name: text(&p["name"]),
            version: text(&p["version"]),
            description: text(&p["description"]),
            folder: folder(p),
            target: text(&m["target_directory"]).into(),
            binary: binary.map(|b| text(&b["name"])).ok_or_else(|| format!("{} is a library, not an app.", text(&p["name"])))?,
            ours: p["metadata"]["everglass"].clone(),
        })
    }

    /// Builds it and says where the program is.
    fn build(&self, release: bool) -> Result<PathBuf, String> {
        let mut c = Command::new("cargo");
        c.args(["build", "-p", &self.name, "--bin", &self.binary]);
        if release {
            c.arg("--release");
        }
        if !c.status().map_err(|e| format!("cargo could not be started: {e}"))?.success() {
            return Err("It didn't build.".into());
        }
        let folder = self.target.join(if release { "release" } else { "debug" });
        Ok(folder.join(format!("{}{}", self.binary, std::env::consts::EXE_SUFFIX)))
    }
}

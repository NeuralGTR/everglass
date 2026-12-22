use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Package;

/// Makes what a user opens.
pub fn bundle(p: &Package) -> Result<(), String> {
    let program = p.build(true)?;
    let name = p.ours["name"].as_str().unwrap_or(&p.name);
    let id = p.ours["id"]
        .as_str()
        .ok_or("Give the app an id in Cargo.toml:\n\n[package.metadata.everglass]\nname = \"My App\"\nid = \"com.example.my-app\"")?;
    let fits = |s: &str, more: &str| !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || more.contains(c));
    if !fits(id, ".-") || !fits(name, " .-_") {
        return Err("The id is letters, digits, dots and dashes; the name may also have spaces.".into());
    }
    let icon = p.ours["icon"].as_str().map(|i| p.folder.join(i));
    let out = p.target.join("bundle");
    let made = match std::env::consts::OS {
        "macos" => mac(p, &program, name, id, icon.as_deref(), &out),
        "linux" => linux(p, &program, name, id, icon.as_deref(), &out),
        _ => copy(&program, &out.join(format!("{name}.exe"))),
    };
    let made = made.map_err(|e| format!("The bundle could not be written: {e}"))?;
    println!("{}", made.display());
    match std::env::consts::OS {
        "macos" => {
            // Signed for this computer only when no one is named: then others have to allow the app by hand.
            sign(&made, var("EVERGLASS_SIGN").as_deref())?;
            let image = disk_image(&made, name, &p.version, &out)?;
            if let Some(profile) = var("EVERGLASS_NOTARY") {
                run("xcrun", &["notarytool", "submit", &image.to_string_lossy(), "--keychain-profile", &profile, "--wait"])?;
                run("xcrun", &["stapler", "staple", &image.to_string_lossy()])?;
            }
            println!("{}", image.display());
        }
        "linux" => {
            let file = out.join(format!("{}-{}.tar.gz", p.name, p.version));
            run("tar", &["-czf", &file.to_string_lossy(), "-C", &out.to_string_lossy(), &p.name])?;
            println!("{}", file.display());
        }
        _ => {}
    }
    Ok(())
}

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    let out = Command::new(program).args(args).output().map_err(|e| format!("{program} could not be started: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let said = [out.stdout, out.stderr].map(|s| String::from_utf8_lossy(&s).trim().to_owned()).join("\n");
    Err(format!("{program} {} failed:\n{said}", args.first().unwrap_or(&"")))
}

fn sign(app: &Path, who: Option<&str>) -> Result<(), String> {
    let app = app.to_string_lossy();
    match who {
        // What Apple asks of an app before it is notarized.
        Some(who) => run("codesign", &["--force", "--timestamp", "--options", "runtime", "--sign", who, &app]),
        None => run("codesign", &["--force", "--sign", "-", &app]),
    }?;
    run("codesign", &["--verify", "--strict", &app])
}

/// The app beside a way to the Applications folder, as people know it from other Mac apps.
fn disk_image(app: &Path, name: &str, version: &str, out: &Path) -> Result<PathBuf, String> {
    let stage = out.join(format!("{name} {version}"));
    let failed = |e: std::io::Error| format!("The disk image could not be written: {e}");
    if stage.exists() {
        fs::remove_dir_all(&stage).map_err(failed)?;
    }
    fs::create_dir_all(&stage).map_err(failed)?;
    let inside = stage.join(app.file_name().unwrap_or_default());
    run("ditto", &[&app.to_string_lossy(), &inside.to_string_lossy()])?;
    #[cfg(unix)]
    std::os::unix::fs::symlink("/Applications", stage.join("Applications")).map_err(failed)?;
    let image = out.join(format!("{name} {version}.dmg"));
    let folder = stage.to_string_lossy();
    run("hdiutil", &["create", "-quiet", "-ov", "-format", "UDZO", "-volname", name, "-srcfolder", &folder, &image.to_string_lossy()])?;
    fs::remove_dir_all(&stage).map_err(failed)?;
    Ok(image)
}

fn copy(from: &Path, to: &Path) -> std::io::Result<PathBuf> {
    fs::create_dir_all(to.parent().unwrap_or(to))?;
    fs::copy(from, to)?;
    Ok(to.to_owned())
}

fn escaped(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn mac(p: &Package, program: &Path, name: &str, id: &str, icon: Option<&Path>, out: &Path) -> std::io::Result<PathBuf> {
    let app = out.join(format!("{name}.app"));
    copy(program, &app.join("Contents/MacOS").join(&p.binary))?;
    let mut keys = vec![
        ("CFBundleExecutable", p.binary.as_str()),
        ("CFBundleIdentifier", id),
        ("CFBundleName", name),
        ("CFBundlePackageType", "APPL"),
        ("CFBundleShortVersionString", &p.version),
        ("CFBundleVersion", &p.version),
    ];
    if let Some(i) = icon {
        copy(i, &app.join("Contents/Resources/icon.icns"))?;
        keys.push(("CFBundleIconFile", "icon"));
    }
    let keys: String = keys.iter().map(|(k, v)| format!("  <key>{k}</key><string>{}</string>\n", escaped(v))).collect();
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\n{keys}  <key>NSHighResolutionCapable</key><true/>\n</dict></plist>\n"
    );
    fs::write(app.join("Contents/Info.plist"), plist)?;
    Ok(app)
}

fn linux(p: &Package, program: &Path, name: &str, id: &str, icon: Option<&Path>, out: &Path) -> std::io::Result<PathBuf> {
    let root = out.join(&p.name);
    copy(program, &root.join("bin").join(&p.binary))?;
    let mut entry = format!("[Desktop Entry]\nType=Application\nName={name}\nExec={} %U\n", p.binary);
    if !p.description.is_empty() {
        entry.push_str(&format!("Comment={}\n", p.description.replace('\n', " ")));
    }
    let links: String = p.links().map(|l| format!("x-scheme-handler/{l};")).collect();
    if !links.is_empty() {
        entry.push_str(&format!("MimeType={links}\n"));
    }
    if let Some(i) = icon {
        let ending = i.extension().and_then(|e| e.to_str()).unwrap_or("png");
        copy(i, &root.join(format!("share/icons/hicolor/512x512/apps/{id}.{ending}")))?;
        entry.push_str(&format!("Icon={id}\n"));
    }
    let desktop = root.join(format!("share/applications/{id}.desktop"));
    fs::create_dir_all(desktop.parent().unwrap_or(&root))?;
    fs::write(desktop, entry)?;
    Ok(root)
}

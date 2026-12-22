use std::fs;
use std::path::{Path, PathBuf};

use crate::Package;

/// Makes what a user opens. It is not signed: that needs the keys of whoever ships it.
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
    println!("{}", made.map_err(|e| format!("The bundle could not be written: {e}"))?.display());
    Ok(())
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
    let mut entry = format!("[Desktop Entry]\nType=Application\nName={name}\nExec={}\n", p.binary);
    if !p.description.is_empty() {
        entry.push_str(&format!("Comment={}\n", p.description.replace('\n', " ")));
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

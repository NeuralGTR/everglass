use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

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
            sign(&made, var("EVERGLASS_SIGN").as_deref(), &rights(&p.ours), &out)?;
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
            println!("{}", debian(p, &made, name, &out)?.display());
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

/// What the system asks the user about: what it is called in an app's `Cargo.toml`, where macOS looks for the words it shows,
/// and what an app that is signed for others has to hold for it.
const ASKED: [(&str, &[&str], &str); 2] = [
    ("microphone", &["NSMicrophoneUsageDescription"], "com.apple.security.device.audio-input"),
    (
        "location",
        &["NSLocationUsageDescription", "NSLocationWhenInUseUsageDescription"],
        "com.apple.security.personal-information.location",
    ),
];

/// The questions this app says a reason for, with it.
fn reasons(ours: &Value) -> impl Iterator<Item = (&str, &'static [&'static str], &'static str)> {
    ASKED.iter().filter_map(|(name, keys, right)| Some((ours[*name].as_str().filter(|w| !w.trim().is_empty())?, *keys, *right)))
}

/// What the app may do besides what every app may, as macOS reads it. Nothing when that is nothing.
fn rights(ours: &Value) -> String {
    let all: String = reasons(ours).map(|(_, _, right)| format!("  <key>{right}</key><true/>\n")).collect();
    if all.is_empty() {
        return all;
    }
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\n{all}</dict></plist>\n")
}

fn sign(app: &Path, who: Option<&str>, may: &str, out: &Path) -> Result<(), String> {
    let app = app.to_string_lossy();
    let rights = out.join("rights.plist");
    let said = rights.to_string_lossy();
    let mut args = vec!["--force"];
    if !may.is_empty() {
        fs::write(&rights, may).map_err(|e| format!("The bundle could not be written: {e}"))?;
        args.extend(["--entitlements", &said]);
    }
    match who {
        // What Apple asks of an app before it is notarized.
        Some(who) => args.extend(["--timestamp", "--options", "runtime", "--sign", who]),
        None => args.extend(["--sign", "-"]),
    }
    args.push(&app);
    let signed = run("codesign", &args);
    if !may.is_empty() {
        // It is in the signature now.
        let _ = fs::remove_file(&rights);
    }
    signed?;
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

/// What a program for a window loads when it starts, by the names Debian and Ubuntu give it.
const NEEDS: &str = "libfontconfig1, libvulkan1, libwayland-client0, libwayland-cursor0, libx11-6, libxcursor1, libxi6, \
                     libxkbcommon0, libxkbcommon-x11-0";

/// A package for Debian, Ubuntu and what is made from them. `root` is what goes into `/usr`.
fn debian(p: &Package, root: &Path, name: &str, out: &Path) -> Result<PathBuf, String> {
    let failed = |e: std::io::Error| format!("The package could not be written: {e}");
    let kind = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => return Err(format!("There is no Debian package for {other} yet.")),
    };
    // It runs with the C library it was built with, or a newer one.
    let libc = Command::new("getconf").arg("GNU_LIBC_VERSION").output().map_err(failed)?;
    let libc = String::from_utf8_lossy(&libc.stdout).split_whitespace().last().unwrap_or("2.31").to_owned();
    let stage = out.join("debian");
    fs::create_dir_all(&stage).map_err(failed)?;
    let program = fs::read(root.join("bin").join(&p.binary)).map_err(failed)?;
    let size = program.len() as u64 / 1024;
    // Only one with sound loads this. Its name changed with Ubuntu 24.04 and Debian 13.
    let sound = if has(&program, b"libasound.so.2") { ", libasound2 | libasound2t64" } else { "" };
    let needs = format!("libc6 (>= {libc}), {NEEDS}{sound}");
    let maker = p.ours["maker"].as_str().unwrap_or(name);
    let about = control(&p.name, &p.version, kind, maker, size, &needs, if p.description.is_empty() { name } else { &p.description });
    fs::write(stage.join("control"), about).map_err(failed)?;
    let pack = |file: &str, folder: &Path, more: &[&str]| {
        let to = stage.join(file);
        let (to_said, folder) = (to.to_string_lossy(), folder.to_string_lossy());
        // Everything belongs to root, and anyone can read it.
        let mut args = vec!["--owner=0", "--group=0", "--numeric-owner", "--mode=u=rwX,go=rX", "-czf", &to_said, "-C", &folder];
        args.extend(more);
        run("tar", &args)?;
        fs::read(&to).map_err(failed)
    };
    let parts = [
        ("debian-binary", b"2.0\n".to_vec()),
        ("control.tar.gz", pack("control.tar.gz", &stage, &["./control"])?),
        ("data.tar.gz", pack("data.tar.gz", root, &["--transform=s,^\\.,./usr,", "."])?),
    ];
    let file = out.join(format!("{}_{}_{kind}.deb", debian_name(&p.name), p.version.replacen('-', "~", 1)));
    fs::write(&file, archive(&parts)).map_err(failed)?;
    fs::remove_dir_all(&stage).map_err(failed)?;
    Ok(file)
}

fn debian_name(name: &str) -> String {
    name.to_lowercase().replace('_', "-")
}

fn control(name: &str, version: &str, kind: &str, maker: &str, size: u64, needs: &str, about: &str) -> String {
    let line = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    format!(
        "Package: {}\nVersion: {}\nArchitecture: {kind}\nMaintainer: {}\nInstalled-Size: {size}\nDepends: {needs}\n\
         Section: misc\nPriority: optional\nDescription: {}\n",
        debian_name(name),
        // A version before the real one has to come before it.
        version.replacen('-', "~", 1),
        line(maker),
        line(about),
    )
}

fn has(all: &[u8], part: &[u8]) -> bool {
    all.windows(part.len()).any(|w| w == part)
}

/// Files one after the other, each after a line about it: the old `ar` format that Debian's packages are in.
fn archive(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = b"!<arch>\n".to_vec();
    for (name, bytes) in files {
        out.extend(format!("{name:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n", 0, 0, 0, 100_644, bytes.len()).bytes());
        out.extend(bytes);
        if bytes.len() % 2 == 1 {
            out.push(b'\n');
        }
    }
    out
}

fn copy(from: &Path, to: &Path) -> std::io::Result<PathBuf> {
    fs::create_dir_all(to.parent().unwrap_or(to))?;
    fs::copy(from, to)?;
    Ok(to.to_owned())
}

fn escaped(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Tells macOS which links open the app.
fn link_types<'a>(id: &str, links: impl Iterator<Item = &'a str>) -> String {
    let links: String = links.map(|l| format!("<string>{l}</string>")).collect();
    if links.is_empty() {
        return links;
    }
    let id = escaped(id);
    format!(
        "  <key>CFBundleURLTypes</key><array><dict><key>CFBundleURLName</key><string>{id}</string><key>CFBundleURLSchemes</key><array>{links}</array></dict></array>\n"
    )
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
    for (why, names, _) in reasons(&p.ours) {
        keys.extend(names.iter().map(|name| (*name, why)));
    }
    let keys: String = keys.iter().map(|(k, v)| format!("  <key>{k}</key><string>{}</string>\n", escaped(v))).collect();
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\n{keys}{}  <key>NSHighResolutionCapable</key><true/>\n</dict></plist>\n",
        link_types(id, p.links())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_debian_package_says_what_it_is() {
        let about = control(
            "My_App",
            "1.2.0-beta.1",
            "amd64",
            "A Maker <a@example.com>",
            12,
            "libc6 (>= 2.39), libfontconfig1, more",
            "Two\nlines",
        );
        assert!(about.starts_with("Package: my-app\nVersion: 1.2.0~beta.1\nArchitecture: amd64\n"), "{about}");
        assert!(about.contains("\nDepends: libc6 (>= 2.39), libfontconfig1, "), "{about}");
        assert!(about.ends_with("\nDescription: Two lines\n"), "{about}");
        assert!(about.lines().all(|l| l.contains(": ")), "{about}");
    }

    #[test]
    fn macos_is_told_which_links_open_the_app() {
        assert_eq!(link_types("com.example.notes", [].into_iter()), "");
        let said = link_types("com.example.notes", ["notes", "notes-dev"].into_iter());
        assert!(said.contains("<key>CFBundleURLSchemes</key><array><string>notes</string><string>notes-dev</string></array>"), "{said}");
    }

    #[test]
    fn an_app_may_what_it_gives_a_reason_for() {
        let of = |ours: Value| (reasons(&ours).flat_map(|r| r.1.iter().map(move |k| (*k, r.0))).count(), rights(&ours));
        assert_eq!(of(serde_json::json!({ "microphone": " " })), (0, String::new()));
        let (words, may) = of(serde_json::json!({ "location": "To show your weather." }));
        assert!(words == 2 && may.contains("personal-information.location") && !may.contains("audio-input"), "{may}");
        let (words, may) = of(serde_json::json!({ "location": "a", "microphone": "b" }));
        assert!(words == 3 && may.contains("audio-input</key><true/>"), "{may}");
    }

    #[test]
    fn an_archive_has_each_file_at_an_even_place() {
        let bytes = archive(&[("odd", b"abc".to_vec()), ("even", b"de".to_vec())]);
        assert_eq!(bytes.len(), 8 + 60 + 4 + 60 + 2);
        let head = std::str::from_utf8(&bytes[8..68]).unwrap();
        assert_eq!((head[..16].trim(), head[40..48].trim(), head[48..58].trim(), &head[58..]), ("odd", "100644", "3", "`\n"));
        assert!(bytes[72..].starts_with(b"even "));
    }
}

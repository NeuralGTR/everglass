# Packaging

```bash
everglass bundle
```

This makes a release build in `target/bundle`:

| on | makes |
|---|---|
| macOS | an app, and a disk image with it |
| Linux | a folder with the program, icon and desktop entry, an archive of it, and a `.deb` for Debian, Ubuntu and their relatives |
| Windows | the program |

Each system makes its own package, so build on all three, for example in CI. There is no installer for Windows yet, no `.rpm`, and an app can't fetch a new version of itself.

An app from `everglass new` is told to come out small, which makes this build slower. In an older one, add it to `Cargo.toml`:

```toml
[profile.release]
lto = true
codegen-units = 1
strip = true
```

## What it is called

In the app's `Cargo.toml`:

```toml
[package.metadata.everglass]
name = "My App"
id = "com.example.my-app"
icon = "icon.png"
links = ["my-app"]
maker = "Your Name <you@example.com>"
microphone = "To write down what you say."
location = "To show the weather where you are."
```

`maker` is who the `.deb` says to write to. That package asks for the C library of the system it was built on or a newer one, so build it on the oldest system you want to reach.

`links` is for addresses such as `my-app://open/7`. On macOS and Linux the package says that the app opens them. Any web page can hold such a link, so check what it asks for.

`microphone` is why the app listens. macOS shows it when it asks the user. Leave it out when the app doesn't [listen](sound.md). `location` is the same for an app that asks [where the user is](desktop.md#where-the-user-is).

## Signing on macOS

Without a certificate the app is signed for no one in particular. It runs on your Mac, and others have to allow it by hand. To ship it, you need a Developer ID certificate from Apple in your keychain, and a profile that you made once with `xcrun notarytool store-credentials`:

```bash
EVERGLASS_SIGN="the name of your certificate" EVERGLASS_NOTARY="the name of your profile" everglass bundle
```

This signs the app, sends the disk image to Apple, waits for the answer, and attaches it to the image.

## One running copy

With `App::one_copy`, starting the app again brings the window that is open to the front. `App::opened` gets the files or links it was started with:

```rust
use everglass::prelude::*;

#[derive(Default)]
struct Viewer(Vec<String>);

impl App for Viewer {
    type Msg = Vec<String>;
    fn update(&mut self, files: Vec<String>, _: &mut Cx<Vec<String>>) {
        self.0.extend(files);
    }
    fn one_copy(&self) -> Option<String> {
        Some("com.example.viewer".into())
    }
    fn opened(&self, words: &[String]) -> Option<Vec<String>> {
        Some(words.to_vec())
    }
    fn view(&self, _: &Env) -> El<Vec<String>> {
        col().children(self.0.iter().map(text))
    }
}

let mut s = everglass::test(Viewer::default());
s.step("open notes.txt").unwrap();
assert!(s.find("label \"notes.txt\"").is_ok());
```

The first copy finds its own files and links in `std::env::args`. On macOS a link always comes through `App::opened`, also the one that started the app, and also without `one_copy`. Files that macOS opens with the app don't reach it yet.

//! The guide's examples, run as tests, so that what it says works.

macro_rules! chapters {
    ($($name:ident $file:literal)*) => {$(
        #[doc = include_str!(concat!("../../../", $file))]
        mod $name {}
    )*};
}

chapters! {
    readme "README.md"
    start "docs/guide/start.md"
    layout "docs/guide/layout.md"
    words "docs/guide/text.md"
    input "docs/guide/input.md"
    state "docs/guide/state.md"
    theming "docs/guide/theming.md"
    accessibility "docs/guide/accessibility.md"
    testing "docs/guide/testing.md"
    agents "docs/guide/agents.md"
    desktop "docs/guide/desktop.md"
    web "docs/guide/web.md"
    sound "docs/guide/sound.md"
    video "docs/guide/video.md"
    live "docs/guide/live.md"
    windows "docs/guide/windows.md"
    packaging "docs/guide/packaging.md"
}

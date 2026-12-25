//! The browser, with the test playing the pages.

use browser::Browser;
use everglass::WebAt;
use everglass::prelude::*;

fn at(url: &str, back: bool) -> WebEvent {
    WebEvent::At(WebAt { url: url.into(), loading: false, back, forward: false })
}

#[test]
fn the_address_follows_the_page_and_the_page_the_address() {
    let mut s = everglass::test(Browser::default());
    assert!(s.click("button \"Back\"").is_err(), "there is nothing to go back to");
    s.page("#page", at("https://www.rust-lang.org/learn", true)).unwrap();
    assert_eq!(s.find("#address").unwrap().value.as_deref(), Some("https://www.rust-lang.org/learn"));
    assert_eq!(s.find("#page").unwrap().value.as_deref(), Some("https://www.rust-lang.org/learn"), "agents see where it is");
    s.click("button \"Back\"").unwrap();
    s.fill("#address", "example.com").unwrap();
    s.key("enter").unwrap();
    assert_eq!(s.pages(), [WebDo::Back, WebDo::Go("https://example.com".into())]);
    assert!(s.find("#page").unwrap().focused);
}

#[test]
fn a_page_gets_nothing_that_was_not_allowed() {
    let mut s = everglass::test(Browser::default());
    assert!(s.page_asks("#page", WebAsk::Go("http://example.com/".into())).unwrap());
    assert!(s.page_asks("#page", WebAsk::Frame("https://example.com/".into())).unwrap());
    for no in [
        WebAsk::Go("file:///etc/passwd".into()),
        WebAsk::Frame("file:///etc/passwd".into()),
        WebAsk::Go("mailto:a@example.com".into()),
        WebAsk::Download("https://example.com/a".into()),
        WebAsk::Camera,
        WebAsk::Microphone,
    ] {
        assert!(!s.page_asks("#page", no.clone()).unwrap(), "{no:?}");
        assert!(s.look().contains("Refused"), "the user is told");
    }
    assert!(!Web::url("https://example.com").allows(&WebAsk::Go("https://example.com/a".into())), "nothing is allowed by itself");
}

/// A page behind a menu, in a box that scrolls.
struct Behind {
    menu: bool,
    secret: bool,
}

impl App for Behind {
    type Msg = ();
    fn update(&mut self, (): (), _: &mut Cx<()>) {}
    fn view(&self, env: &Env) -> El<()> {
        let page = web(Web::url("https://example.com/?token=abc")).key("page").label("Page").h(400.0).fixed();
        let page = if self.secret { page.secret() } else { page };
        let menu = self.menu.then(|| text("Menu").absolute(Some(10.0), None, None, Some(10.0)).p(8.0).fill(env.theme.raised));
        let box_ = col().key("box").scroll().h(300.0).child(page).child(row().h(300.0).fixed());
        stack().child(box_).maybe(menu)
    }
}

#[test]
fn a_page_is_cut_off_where_it_scrolls_away_and_goes_for_what_is_in_front() {
    let mut s = everglass::test(Behind { menu: false, secret: false });
    let w = s.app().web_views().remove(0);
    assert_eq!((w.place.height(), w.seen.height(), w.covered), (400.0, 300.0, false));
    s.scroll("#box", 150.0).unwrap();
    let w = s.app().web_views().remove(0);
    assert_eq!((w.place.y0, w.seen.y0, w.seen.height()), (-150.0, 0.0, 250.0));
    let mut s = everglass::test(Behind { menu: true, secret: false });
    assert!(s.app().web_views()[0].covered);
}

#[test]
fn the_address_of_a_secret_page_is_in_nothing_that_is_shared() {
    for secret in [false, true] {
        let mut s = everglass::test(Behind { menu: false, secret });
        let before = s.png();
        s.page("#page", at("https://example.com/?token=later", false)).unwrap();
        assert_eq!(s.look().contains("token"), !secret);
        assert_eq!(s.png() == before, secret, "a picture shows another address only when it is no secret");
    }
}

#[test]
fn keys_that_copy_go_to_the_page() {
    let mut s = everglass::test(Browser::default());
    let id = s.find("#page").unwrap().id;
    s.app().focus(id);
    s.key("cmd+c").unwrap();
    s.key("cmd+shift+z").unwrap();
    assert_eq!(s.pages(), [WebDo::Edit(Does::Copy), WebDo::Edit(Does::Redo)]);
    s.click("#address").unwrap();
    s.key("cmd+c").unwrap();
    assert_eq!(s.pages().len(), 2, "the field has them again");
}

#[test]
fn the_browser_passes_the_audit_everywhere() {
    let mut s = everglass::test(Browser::default());
    s.page("#page", WebEvent::Failed("The page could not be shown.".into())).unwrap();
    let found = s.audit_everywhere();
    assert!(found.is_empty(), "{found:#?}");
}

/// Asks its user before a page gets something or a file is loaded.
#[derive(Default)]
struct Asking {
    wants: Option<(u64, String)>,
    file: Option<(u64, String)>,
    far: String,
}

#[derive(Clone)]
enum Say {
    Page(WebEvent),
    Answer(bool),
    Keep(bool),
}

impl App for Asking {
    type Msg = Say;
    fn update(&mut self, m: Say, cx: &mut Cx<Say>) {
        match m {
            Say::Page(WebEvent::Asks { id, what, from }) => self.wants = Some((id, format!("{from} wants {what:?}"))),
            Say::Page(WebEvent::Download { id, name, .. }) => self.file = Some((id, name)),
            Say::Page(WebEvent::Downloading { got, of, .. }) => self.far = format!("{got} of {of:?}"),
            Say::Page(WebEvent::Downloaded { worked, .. }) => self.far = format!("ended: {worked}"),
            Say::Page(_) => {}
            Say::Answer(yes) => {
                if let Some((id, _)) = self.wants.take() {
                    cx.web("page", WebDo::Answer { id, yes });
                }
            }
            Say::Keep(yes) => {
                if let Some((id, name)) = self.file.take() {
                    cx.web("page", if yes { WebDo::Save { id, to: std::path::Path::new("/files").join(name) } } else { WebDo::Drop(id) });
                }
            }
        }
    }
    fn view(&self, env: &Env) -> El<Say> {
        let button = |label: &str, m| everglass::ui::button(&env.theme, label, m);
        let page = Web::url("https://example.com/").allow(|ask| matches!(ask, WebAsk::Go(_))).later(|ask| *ask != WebAsk::Camera);
        col()
            .fill(env.theme.background)
            .child(text(&self.far))
            .maybe(
                self.wants.as_ref().map(|(_, what)| {
                    row().child(text(what)).child(button("Yes", Say::Answer(true))).child(button("No", Say::Answer(false)))
                }),
            )
            .maybe(
                self.file.as_ref().map(|(_, name)| {
                    row().child(text(name)).child(button("Keep", Say::Keep(true))).child(button("Leave", Say::Keep(false)))
                }),
            )
            .child(web(page).key("page").label("Page").grow().on_web(Say::Page))
    }
}

#[test]
fn the_user_answers_what_a_page_asks_for() {
    let mut s = everglass::test(Asking::default());
    s.page("#page", WebEvent::Asks { id: 3, what: vec![WebAsk::Location], from: "https://example.com".into() }).unwrap();
    assert!(s.look().contains("https://example.com wants [Location]"));
    s.click("button \"Yes\"").unwrap();
    assert_eq!(s.pages(), [WebDo::Answer { id: 3, yes: true }]);
    s.page("#page", WebEvent::Download { id: 4, url: "https://example.com/a".into(), name: "a.pdf".into(), size: Some(9) }).unwrap();
    s.click("button \"Keep\"").unwrap();
    assert_eq!(s.pages().last(), Some(&WebDo::Save { id: 4, to: "/files/a.pdf".into() }));
    s.page("#page", WebEvent::Downloading { id: 4, got: 5, of: Some(9) }).unwrap();
    assert!(s.look().contains("5 of Some(9)"));
}

#[test]
fn only_what_the_app_says_waits_for_an_answer() {
    let page = Web::url("https://example.com").allow(|a| matches!(a, WebAsk::Go(_))).later(|ask| *ask != WebAsk::Camera);
    assert!(page.waits(&WebAsk::Microphone) && page.waits(&WebAsk::Download("https://example.com/a".into())));
    assert!(!page.waits(&WebAsk::Camera));
    let all = Web::url("https://example.com").later(|_| true);
    for ask in
        [WebAsk::Go("https://a.example/".into()), WebAsk::Frame("https://a.example/".into()), WebAsk::Window("https://a.example/".into())]
    {
        assert!(!all.waits(&ask), "a page that goes somewhere can't wait: {ask:?}");
    }
    assert!(!Web::url("https://example.com").waits(&WebAsk::Camera), "nothing waits by itself");
}

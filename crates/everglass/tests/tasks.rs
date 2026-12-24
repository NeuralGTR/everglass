//! Work on other threads, as a test sees it.

use everglass::prelude::*;

struct Counts(usize);

impl App for Counts {
    type Msg = usize;
    fn start(&mut self, cx: &mut Cx<usize>) {
        let micros = self.0 as u64;
        self.0 = 0;
        cx.spawn(move || {
            std::thread::sleep(std::time::Duration::from_micros(micros));
            1
        });
    }
    fn update(&mut self, n: usize, _: &mut Cx<usize>) {
        self.0 = n;
    }
    fn view(&self, _: &Env) -> El<usize> {
        text(self.0.to_string()).key("n")
    }
}

#[test]
fn what_a_task_brings_is_there_once_the_screen_is_still() {
    let missed = (0..300).filter(|n| everglass::test(Counts(n * 5)).app().nodes().iter().all(|n| n.name != "1")).count();
    assert_eq!(missed, 0, "of 300");
}

#[test]
fn where_the_user_is_is_asked_once_and_answered_by_the_test() {
    #[derive(Default)]
    struct Weather(Vec<Located>);
    #[derive(Clone)]
    enum Msg {
        Ask,
        Never,
        There(Located),
    }
    impl App for Weather {
        type Msg = Msg;
        fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
            match m {
                Msg::Ask => cx.locate("here", Msg::There),
                Msg::Never => cx.stop("here"),
                Msg::There(p) => self.0.push(p),
            }
        }
        fn view(&self, env: &Env) -> El<Msg> {
            let t = &env.theme;
            let told = text(format!("{:?}", self.0)).key("told");
            col().child(ui::button(t, "Ask", Msg::Ask)).child(ui::button(t, "Never mind", Msg::Never)).child(told)
        }
    }
    let mut s = everglass::test(Weather::default());
    let said = |s: &mut everglass::agent::Session| s.find("#told").unwrap().name;
    assert!(s.locate(Located::Refused).unwrap_err().contains("isn't asking"));
    // Asked twice, answered once.
    s.click("\"Ask\"").unwrap();
    s.click("\"Ask\"").unwrap();
    s.wait(60.0);
    assert_eq!(said(&mut s), "[]", "no one is asked without a window");
    assert!(s.look().contains("asks where the user is: here"), "{}", s.look());
    s.step("locate 52.52 -13.4").unwrap();
    assert_eq!(said(&mut s), "[Found { latitude: 52.52, longitude: -13.4 }]");
    assert!(!s.look().contains("where the user is") && s.step("locate 1 2").is_err());
    s.click("\"Ask\"").unwrap();
    s.locate(Located::Refused).unwrap();
    assert!(said(&mut s).ends_with(", Refused]"));
    s.click("\"Ask\"").unwrap();
    s.click("\"Never mind\"").unwrap();
    assert!(s.locate(Located::Refused).is_err(), "it was stopped");
    for wrong in ["locate 91 0", "locate 0 181", "locate here"] {
        assert!(s.step(wrong).unwrap_err().contains("locate 52.52 13.4"), "{wrong}");
    }
}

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

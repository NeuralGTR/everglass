//! Fields for more than text, and work that goes on.

use everglass::prelude::*;
use everglass::ui::{Date, DateField, DateMsg, combo, number};

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Seats(f64),
    Weight(f64),
    City(String),
    Found(usize),
    Day(DateMsg),
    Second,
    Clock(bool),
    Answer(bool),
    Words(String),
    Said,
}

pub struct Forms {
    pub seats: f64,
    pub weight: f64,
    pub city: String,
    pub day: DateField,
    pub seconds: u32,
    clock: bool,
    pub answer: String,
    answering: bool,
}

impl Default for Forms {
    fn default() -> Self {
        Self {
            seats: 2.0,
            weight: 1.5,
            city: String::new(),
            day: DateField::new(Date::new(2026, 12, 22).expect("a day")),
            seconds: 0,
            clock: false,
            answer: String::new(),
            answering: false,
        }
    }
}

const CITIES: [&str; 16] = [
    "Amsterdam",
    "Athens",
    "Berlin",
    "Cairo",
    "Istanbul",
    "Jakarta",
    "Lagos",
    "Lima",
    "London",
    "Madrid",
    "Nairobi",
    "Oslo",
    "Paris",
    "Rotterdam",
    "Seoul",
    "Tokyo",
];

fn found(typed: &str) -> Vec<&'static str> {
    let typed = typed.to_lowercase();
    CITIES.into_iter().filter(|c| c.to_lowercase().contains(&typed)).collect()
}

impl Forms {
    pub fn update(&mut self, m: Msg, cx: &mut Cx<crate::Msg>) {
        match m {
            Msg::Seats(n) => self.seats = n,
            Msg::Weight(n) => self.weight = n,
            Msg::City(s) => self.city = s,
            Msg::Found(i) => self.city = found(&self.city)[i].into(),
            Msg::Day(m) => self.day.update(m),
            Msg::Second => self.seconds += 1,
            Msg::Clock(on) => {
                self.clock = on;
                if on { cx.every("clock", 1.0, crate::Msg::Forms(Msg::Second)) } else { cx.stop("clock") }
            }
            Msg::Answer(true) => {
                (self.answering, self.answer) = (true, String::new());
                cx.work("answer", |work| {
                    for word in "An answer can come word by word, and be stopped half way.".split_inclusive(' ') {
                        std::thread::sleep(std::time::Duration::from_millis(60));
                        if !work.send(crate::Msg::Forms(Msg::Words(word.into()))) {
                            return;
                        }
                    }
                    work.send(crate::Msg::Forms(Msg::Said));
                });
            }
            Msg::Answer(false) => {
                self.answering = false;
                cx.stop("answer");
            }
            Msg::Words(w) => self.answer += &w,
            Msg::Said => self.answering = false,
        }
    }

    pub fn view(&self, env: &Env) -> El<Msg> {
        let t = &env.theme;
        let line = |name: &str, el: El<Msg>| col().fixed().align(Align::Stretch).gap(6.0).child(text(name).bold()).child(el);
        let cities = found(&self.city).into_iter().map(Into::into).collect();
        let fields = [
            line("Seats", number(env, "Seats", self.seats, (1.0, 12.0), 1.0, Msg::Seats)),
            line("Weight", number(env, "Weight", self.weight, (0.0, 80.0), 0.25, Msg::Weight)),
            line(
                "City",
                combo(env, "City", self.city.clone(), cities, Msg::City, Msg::Found).placeholder("Type a few letters").key("city"),
            ),
            line("Day", self.day.view(env, "Day", Msg::Day)),
        ];
        let (go, stop) = (Msg::Answer(true), Msg::Answer(false));
        col().key("page").grow().scroll().align(Align::Stretch).p(20.0).gap(20.0).child(
            col()
                .fixed()
                .max_w(420.0)
                .align(Align::Stretch)
                .gap(18.0)
                .children(fields)
                .child(ui::divider(t))
                .child(
                    row()
                        .gap(12.0)
                        .child(ui::switch(t, self.clock, "Count seconds", Msg::Clock(!self.clock)))
                        .child(text(self.seconds.to_string()).key("seconds")),
                )
                .child(row().child(if self.answering { ui::button(t, "Stop", stop) } else { ui::button(t, "Answer me", go) }))
                .maybe((!self.answer.is_empty()).then(|| text(self.answer.clone()).key("answer"))),
        )
    }
}

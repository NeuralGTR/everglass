//! Numbers, dates and times written the way the user's language writes them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use icu_calendar::week::WeekInformation;
use icu_calendar::{Date as Day, Gregorian};
use icu_datetime::input::Time;
use icu_datetime::{FixedCalendarDateTimeFormatter, NoCalendarFormatter, fieldsets as sets};
use icu_decimal::DecimalFormatter;
use icu_decimal::input::Decimal;
use icu_locale_core::Locale;

use crate::app::Env;
use crate::ui::{Date, DateWords};

type Dates<F> = FixedCalendarDateTimeFormatter<Gregorian, F>;

struct Formats {
    number: Option<DecimalFormatter>,
    long: Option<Dates<sets::YMD>>,
    short: Option<Dates<sets::YMD>>,
    month: Option<Dates<sets::YM>>,
    time: Option<NoCalendarFormatter<sets::T>>,
}

fn locale(language: &str) -> Locale {
    language.parse().unwrap_or(Locale::UNKNOWN)
}

/// Made once for each language, as that reads its tables.
fn formats(language: &str) -> Rc<Formats> {
    thread_local!(static MADE: RefCell<HashMap<String, Rc<Formats>>> = RefCell::default());
    MADE.with_borrow_mut(|made| {
        if let Some(f) = made.get(language) {
            return f.clone();
        }
        let l = locale(language);
        let f = Rc::new(Formats {
            number: DecimalFormatter::try_new((&l).into(), Default::default()).ok(),
            long: Dates::try_new((&l).into(), sets::YMD::long()).ok(),
            short: Dates::try_new((&l).into(), sets::YMD::short()).ok(),
            month: Dates::try_new((&l).into(), sets::YM::long()).ok(),
            time: NoCalendarFormatter::try_new((&l).into(), sets::T::hm()).ok(),
        });
        made.insert(language.into(), f.clone());
        f
    })
}

fn day(d: Date) -> Option<Day<Gregorian>> {
    Day::try_new_gregorian(d.year, d.month, d.day).ok()
}

/// A number with as many digits as it has: `1,234.5` in English and `1.234,5` in German.
pub fn number(env: &Env, n: f64) -> String {
    digits(&env.language, &n.to_string())
}

/// A number with always so many digits after the point.
pub fn fixed(env: &Env, n: f64, after: usize) -> String {
    digits(&env.language, &format!("{n:.after$}"))
}

pub(crate) fn digits(language: &str, plain: &str) -> String {
    match (&formats(language).number, plain.parse::<Decimal>()) {
        (Some(f), Ok(d)) => f.format(&d).to_string(),
        _ => plain.to_owned(),
    }
}

/// A date with the name of its month: `December 22, 2026`.
pub fn date(env: &Env, d: Date) -> String {
    match (&formats(&env.language).long, day(d)) {
        (Some(f), Some(day)) => f.format(&day).to_string(),
        _ => d.to_string(),
    }
}

/// A date in numbers: `12/22/26`.
pub fn short_date(env: &Env, d: Date) -> String {
    match (&formats(&env.language).short, day(d)) {
        (Some(f), Some(day)) => f.format(&day).to_string(),
        _ => d.to_string(),
    }
}

/// The month a date is in: `December 2026`.
pub fn month(env: &Env, d: Date) -> String {
    match (&formats(&env.language).month, day(d)) {
        (Some(f), Some(day)) => f.format(&day).to_string(),
        _ => format!("{}-{:02}", d.year, d.month),
    }
}

/// A time of day, on a clock of 12 or 24 hours as the language has it.
pub fn time(env: &Env, hour: u8, minute: u8) -> String {
    match (&formats(&env.language).time, Time::try_new(hour, minute, 0, 0)) {
        (Some(f), Ok(t)) => f.format(&t).to_string(),
        _ => format!("{hour:02}:{minute:02}"),
    }
}

/// The names of a calendar, and the day its weeks begin on. The words for the month before and after stay English.
pub fn date_words(language: &str) -> DateWords {
    let l = locale(language);
    let plain = DateWords::default();
    let months = Dates::try_new((&l).into(), sets::M::long()).ok();
    let days = Dates::try_new((&l).into(), sets::E::short()).ok();
    // 1 January 2024 was a Monday.
    let name = |m: u8, d: u8| Day::try_new_gregorian(2024, m, d).ok();
    DateWords {
        months: std::array::from_fn(|i| match (&months, name(i as u8 + 1, 1)) {
            (Some(f), Some(d)) => f.format(&d).to_string(),
            _ => plain.months[i].clone(),
        }),
        days: std::array::from_fn(|i| match (&days, name(1, i as u8 + 1)) {
            (Some(f), Some(d)) => f.format(&d).to_string(),
            _ => plain.days[i].clone(),
        }),
        first: WeekInformation::try_new((&l).into()).map_or(0, |w| w.first_weekday as u8 - 1),
        ..plain
    }
}

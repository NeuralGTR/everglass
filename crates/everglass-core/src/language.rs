//! Which language an app speaks, and which way it is read.

/// The best of the languages an app has for a user who wants these, most wanted first. Keeps the user's own region: for
/// `de-AT` an app with `de` speaks `de-AT`, so that dates are written the way they are there. The first of the app's
/// when it has none of them, and `en` when the app doesn't say.
pub fn choose_language(wanted: &[String], has: &[String]) -> String {
    let Some(first) = has.first() else { return "en".into() };
    for w in wanted {
        let w = w.replace('_', "-");
        if let Some(h) = has.iter().find(|h| h.eq_ignore_ascii_case(&w)) {
            return h.clone();
        }
        if has.iter().any(|h| !h.contains('-') && h.eq_ignore_ascii_case(main_part(&w)) && same_script(h, &w)) {
            return w;
        }
        if let Some(h) = has.iter().find(|h| main_part(h).eq_ignore_ascii_case(main_part(&w)) && same_script(h, &w)) {
            return h.clone();
        }
    }
    first.clone()
}

/// `de` of `de-AT`.
pub(crate) fn main_part(language: &str) -> &str {
    language.split(['-', '_']).next().unwrap_or(language)
}

fn script(language: &str) -> Option<&str> {
    language.split(['-', '_']).skip(1).find(|p| p.len() == 4 && p.bytes().all(|b| b.is_ascii_alphabetic()))
}

/// Someone who reads Chinese in one script may not read the other.
fn same_script(a: &str, b: &str) -> bool {
    match (script(a), script(b)) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        _ => true,
    }
}

/// Whether a language is read from right to left.
pub fn reads_right_to_left(language: &str) -> bool {
    match script(language) {
        Some(s) => ["arab", "hebr", "syrc", "thaa", "nkoo", "adlm", "rohg"].contains(&s.to_ascii_lowercase().as_str()),
        None => ["ar", "arc", "ckb", "dv", "fa", "he", "iw", "ks", "nqo", "ps", "sd", "syr", "ug", "ur", "yi"]
            .contains(&main_part(language).to_ascii_lowercase().as_str()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_a_user_wants_most_is_chosen() {
        let choose = |w: &[&str], h: &[&str]| {
            let all = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
            choose_language(&all(w), &all(h))
        };
        assert_eq!(choose(&["fr", "de-AT"], &["en", "de"]), "de-AT");
        assert_eq!(choose(&["pt_PT"], &["en", "pt-BR"]), "pt-BR");
        assert_eq!(choose(&["fr"], &["tr", "en"]), "tr");
        assert_eq!(choose(&["zh-Hant-TW"], &["en", "zh-Hans"]), "en");
        assert_eq!(choose(&["fr"], &[]), "en");
        assert!(reads_right_to_left("ar-AE") && reads_right_to_left("pa-Arab") && !reads_right_to_left("az-Latn-IR"));
    }
}

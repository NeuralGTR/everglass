/// One thing done to an app. Written as a line of text, so a session can be kept and played again.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Click(String),
    Fill(String, String),
    Type(String),
    Key(String),
    Scroll(String, f64),
    Wait(f64),
    Set(String),
}

impl Step {
    /// Reads `click button "Save"`, `fill #name = Ada`, `type hello`, `key primary+k`, `scroll #list 300`, `wait 0.5`
    /// or `set size 375x812, dark`.
    pub fn parse(line: &str) -> Result<Step, String> {
        let line = line.trim();
        let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        let bad = |why: &str| Err(format!("Can't read the step {line:?}: {why}."));
        if rest.is_empty() {
            return bad("it is a verb and what to do it to, like click #save");
        }
        Ok(match verb {
            "click" => Step::Click(rest.into()),
            "fill" => match rest.split_once('=') {
                Some((s, t)) => Step::Fill(s.trim().into(), t.trim().replace("\\n", "\n")),
                None => return bad("write fill #field = text"),
            },
            "type" => Step::Type(rest.replace("\\n", "\n")),
            "key" => Step::Key(rest.into()),
            "scroll" => match rest.rsplit_once(' ').and_then(|(s, by)| Some((s, by.parse().ok()?))) {
                Some((s, by)) => Step::Scroll(s.into(), by),
                None => return bad("write scroll #list 300"),
            },
            "wait" => match rest.parse::<f64>() {
                Ok(s) if (0.0..=3600.0).contains(&s) => Step::Wait(s),
                _ => return bad("write wait 0.5, in seconds"),
            },
            "set" => Step::Set(rest.into()),
            _ => return bad("the verbs are click, fill, type, key, scroll, wait and set"),
        })
    }

    pub(crate) fn as_rust(&self) -> String {
        match self {
            Step::Click(s) => format!("s.click({s:?}).unwrap()"),
            Step::Fill(s, t) => format!("s.fill({s:?}, {t:?}).unwrap()"),
            Step::Type(t) => format!("s.type_text({t:?}).unwrap()"),
            Step::Key(k) => format!("s.key({k:?}).unwrap()"),
            Step::Scroll(s, by) => format!("s.scroll({s:?}, {by:?}).unwrap()"),
            Step::Wait(t) => format!("s.wait({t:?})"),
            Step::Set(w) => format!("s.set({w:?}).unwrap()"),
        }
    }
}

impl std::fmt::Display for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Step::Click(s) => write!(f, "click {s}"),
            Step::Fill(s, t) => write!(f, "fill {s} = {}", t.replace('\n', "\\n")),
            Step::Type(t) => write!(f, "type {}", t.replace('\n', "\\n")),
            Step::Key(k) => write!(f, "key {k}"),
            Step::Scroll(s, by) => write!(f, "scroll {s} {by}"),
            Step::Wait(t) => write!(f, "wait {t}"),
            Step::Set(w) => write!(f, "set {w}"),
        }
    }
}

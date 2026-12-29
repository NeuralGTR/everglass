/// What an address for a new mail may fill in. Some mail programs know more, such as a file to attach.
const FILLS_IN: [&str; 5] = ["to", "cc", "bcc", "subject", "body"];

/// Whether [`Cx::open`](crate::Cx::open) and links give this address to the system: `https://`, `http://` and `mailto:`.
/// Anything else is refused: a link must not be able to open a file or start a program. A `mailto:` may fill in who gets the
/// mail, the subject and the text, and nothing else.
pub fn opens_outside(url: &str) -> bool {
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    let Some(mail) = url.strip_prefix("mailto:") else {
        return url.starts_with("https://") || url.starts_with("http://");
    };
    // None of these stands in an address as it is, and a mail program could take one for the end of it.
    if mail.contains(['"', '<', '>', '\\', '^', '`', '{', '|', '}']) {
        return false;
    }
    let (to, rest) = mail.split_once('?').unwrap_or((mail, ""));
    let known = |part: &str| part.split_once('=').is_none_or(|(name, _)| FILLS_IN.iter().any(|f| name.eq_ignore_ascii_case(f)));
    // Programs don't agree on what stands between two parts.
    !mail.is_empty() && !to.contains(['&', '=', '/']) && rest.split(['&', '?', ';']).all(known)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_web_and_mail_are_opened() {
        for url in [
            "https://example.com/a?b=c",
            "http://example.com",
            "mailto:someone@example.com",
            "mailto:a@example.com,b@example.com?Subject=Hello%20there&body=One%0D%0ATwo&cc=c@example.com",
            "mailto:?to=a@example.com&subject=Why?",
        ] {
            assert!(opens_outside(url), "{url}");
        }
    }

    #[test]
    fn nothing_else_is() {
        for url in [
            "",
            "example.com",
            "/etc/hosts",
            "file:///etc/hosts",
            "FILE:///etc/hosts",
            "javascript:alert(1)",
            "data:text/html,a",
            "tel:123",
            "ssh://example.com",
            "vscode://file/a",
            "ms-settings:privacy",
            "x-apple.systempreferences:",
            "mailto",
            "mailto:",
            " mailto:a@example.com",
            "mailto:a@example.com -x",
            "mailto:a@example.com\n",
            "mailto:a@example.com\" --attach \"b",
            "mailto:\\\\example.com\\a",
            "mailto:///etc/hosts",
            "mailto:a@example.com?attach=/etc/hosts",
            "mailto:a@example.com?subject=a&Attachment=/etc/hosts",
            "mailto:a@example.com?subject=a&%61ttach=/etc/hosts",
            "mailto:a@example.com?subject=a?attach=/etc/hosts",
            "mailto:a@example.com?subject=a;attach=/etc/hosts",
            "mailto:a@example.com?subject=a&amp;attach=/etc/hosts",
            "mailto:a@example.com&attach=/etc/hosts",
            "https://example.com/a b",
            "https:example.com",
        ] {
            assert!(!opens_outside(url), "{url}");
        }
    }
}

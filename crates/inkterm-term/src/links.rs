//! Link policy (SEC-4), URL detection pattern (FR-LNK-1) and display-text sanitising (SEC-8).
//!
//! Detection runs the core's regex search over the grid (it follows soft wraps, so a URL
//! wrapped over several rows is one match), the same approach as Alacritty's URL hints
//! (Apache-2.0); the character class below is Alacritty's default hint regex.

use std::path::PathBuf;

use crate::types::{LinkPolicy, LinkTarget};

/// Characters that end a detected URL (Alacritty's default hint class: C0/C1 controls,
/// whitespace, `<>"{}^`, angle brackets, backtick and backslash).
const URL_BODY: &str = "[^\\u{0000}-\\u{001F}\\u{007F}-\\u{009F}<>\"\\s{}\\^⟨⟩`\\\\]+";

/// Schemes written with `//` after the colon; every other scheme is matched as `scheme:`.
const AUTHORITY_SCHEMES: &[&str] = &[
    "http", "https", "ftp", "ftps", "sftp", "git", "ssh", "gemini", "gopher",
];

/// Longest scheme name accepted in a policy.
const SCHEME_MAX: usize = 32;

/// Longest detected URL kept (same as the OSC 8 URI limit, SEC-6).
pub(crate) const DETECTED_URL_MAX: usize = crate::preparse::HYPERLINK_URI_MAX;

fn valid_scheme(scheme: &str) -> bool {
    !scheme.is_empty()
        && scheme.len() <= SCHEME_MAX
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// Normalised, valid schemes of a policy (lower case, deduplicated, sorted).
pub(crate) fn policy_schemes(policy: &LinkPolicy) -> Vec<String> {
    let mut schemes: Vec<String> = policy
        .schemes
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| valid_scheme(s))
        .collect();
    schemes.sort();
    schemes.dedup();
    schemes
}

/// Regex for URLs of the given (valid, lower-case) schemes; `None` when there are none.
/// The pattern is all lower case, so the core's smart case makes it case-insensitive.
pub(crate) fn url_pattern(schemes: &[String]) -> Option<String> {
    if schemes.is_empty() {
        return None;
    }
    let prefixes: Vec<String> = schemes
        .iter()
        .map(|s| {
            let escaped = escape_regex(s);
            if AUTHORITY_SCHEMES.contains(&s.as_str()) {
                format!("{escaped}://")
            } else {
                format!("{escaped}:")
            }
        })
        .collect();
    Some(format!("(?:{}){URL_BODY}", prefixes.join("|")))
}

/// Escapes regex metacharacters so `text` matches literally.
pub(crate) fn escape_regex(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for c in text.chars() {
        if matches!(
            c,
            '\\' | '.'
                | '+'
                | '*'
                | '?'
                | '('
                | ')'
                | '|'
                | '['
                | ']'
                | '{'
                | '}'
                | '^'
                | '$'
                | '#'
                | '&'
                | '-'
                | '~'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Number of trailing characters to drop from a detected URL: sentence punctuation and
/// closing brackets without an opening partner inside the URL (`(see http://x/a)` keeps
/// `http://x/a`, `http://x/wiki/A_(b)` stays whole).
/// Linear: bracket counts are taken once and decremented as closers are dropped.
pub(crate) fn trailing_trim(url: &str) -> usize {
    let chars: Vec<char> = url.chars().collect();
    let count = |c: char| chars.iter().filter(|&&x| x == c).count();
    let (opens_paren, opens_square) = (count('('), count('['));
    let (mut closes_paren, mut closes_square) = (count(')'), count(']'));
    let mut end = chars.len();
    while end > 0 {
        let drop = match chars[end - 1] {
            '.' | ',' | ':' | ';' | '!' | '?' | '\'' => true,
            ')' if closes_paren > opens_paren => {
                closes_paren -= 1;
                true
            }
            ']' if closes_square > opens_square => {
                closes_square -= 1;
                true
            }
            _ => false,
        };
        if !drop {
            break;
        }
        end -= 1;
    }
    chars.len() - end
}

/// Checks a link against the policy (SEC-4): the scheme must be allowed, the URI must be
/// within the SEC-6 limit and free of whitespace and control characters, and `file:` links
/// must name the local host (empty, `localhost` or one of `policy.local_hosts`). Returns
/// what opening it means, or `None` when it must not be clickable.
#[must_use]
pub fn check_link(uri: &str, policy: &LinkPolicy) -> Option<LinkTarget> {
    if uri.is_empty()
        || uri.len() > crate::preparse::HYPERLINK_URI_MAX
        || uri.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let colon = uri.find(':')?;
    let scheme = uri[..colon].to_ascii_lowercase();
    if !valid_scheme(&scheme) || !policy_schemes(policy).contains(&scheme) {
        return None;
    }
    let rest = &uri[colon + 1..];
    if scheme == "file" {
        return file_target(rest, policy).map(LinkTarget::File);
    }
    if rest.is_empty() || (AUTHORITY_SCHEMES.contains(&scheme.as_str()) && !has_host(rest)) {
        return None;
    }
    Some(LinkTarget::Url(uri.to_owned()))
}

/// `//host...` with a non-empty host.
fn has_host(rest: &str) -> bool {
    rest.strip_prefix("//").is_some_and(|r| {
        r.split(['/', '?', '#'])
            .next()
            .is_some_and(|h| !h.is_empty())
    })
}

/// Local path of `file:` + `rest` (`//host/path` or `/path`).
fn file_target(rest: &str, policy: &LinkPolicy) -> Option<PathBuf> {
    let url = if rest.starts_with("//") {
        format!("file:{rest}")
    } else if rest.starts_with('/') {
        format!("file://{rest}")
    } else {
        return None;
    };
    let (host, path) = crate::reports::parse_file_url(url.as_bytes())?;
    // Query and fragment are not part of a local path.
    let path = path.split(['?', '#']).next().unwrap_or_default();
    if path.is_empty() {
        return None;
    }
    let local = match host.as_deref() {
        None => true,
        Some(h) => {
            h.eq_ignore_ascii_case("localhost")
                || policy
                    .local_hosts
                    .iter()
                    .any(|l| !l.is_empty() && h.eq_ignore_ascii_case(l))
        }
    };
    local.then(|| PathBuf::from(path))
}

/// Plain display text for titles and notifications (SEC-8): control characters and the
/// bidirectional override / isolate characters (which can make text read differently from
/// what it is) are removed, and the result is capped at `max_bytes` bytes of UTF-8, cut on
/// a character boundary (the same unit as the SEC-6 title limit).
#[must_use]
pub fn sanitize_text(text: &str, max_bytes: usize) -> String {
    let mut out = String::with_capacity(text.len().min(max_bytes));
    for c in text.chars().filter(|&c| {
        !c.is_control() && !matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
    }) {
        if out.len() + c.len_utf8() > max_bytes {
            break;
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_punctuation_and_unbalanced_brackets() {
        assert_eq!(trailing_trim("http://x/a."), 1);
        assert_eq!(trailing_trim("http://x/a)."), 2);
        assert_eq!(trailing_trim("http://x/wiki/A_(b)"), 0);
        assert_eq!(trailing_trim("http://x/a"), 0);
        assert_eq!(trailing_trim("http://x/[a]]]"), 2);
    }

    #[test]
    fn sanitize_caps_bytes_on_a_char_boundary() {
        assert_eq!(sanitize_text("aé界", 3), "aé");
        assert_eq!(sanitize_text("aé界", 6), "aé界");
    }

    #[test]
    fn pattern_uses_authority_form_where_needed() {
        let p = url_pattern(&["http".to_owned(), "mailto".to_owned()]).unwrap_or_default();
        assert!(p.starts_with("(?:http://|mailto:)"));
        assert_eq!(url_pattern(&[]), None);
        assert_eq!(escape_regex("a.b(c)"), "a\\.b\\(c\\)");
    }
}

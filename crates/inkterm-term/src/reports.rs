//! Replies built from fixed data (XTGETTCAP) and payload parsers for consumed OSCs.

/// XTGETTCAP fixed table (SEC-1: answers come only from here). Values are the terminfo
/// strings with escapes already resolved; `None` marks a boolean capability.
const TCAP: &[(&str, Option<&str>)] = &[
    ("TN", Some("xterm-256color")),
    ("name", Some("xterm-256color")),
    ("Co", Some("256")),
    ("colors", Some("256")),
    ("RGB", Some("8/8/8")),
    ("Tc", None),
    ("Ms", Some("\x1b]52;%p1%s;%p2%s\x07")),
    ("Ss", Some("\x1b[%p1%d q")),
    ("Se", Some("\x1b[2 q")),
    ("Smulx", Some("\x1b[4:%p1%dm")),
    (
        "Setulc",
        Some("\x1b[58:2::%p1%{65536}%/%d:%p1%{256}%/%{255}%&%d:%p1%{255}%&%d%;m"),
    ),
    ("Sync", Some("\x1b[?2026%?%p1%{1}%-%tl%eh%;")),
    ("kbs", Some("\x7f")),
];

/// Most names answered per request.
const TCAP_MAX_NAMES: usize = 16;

fn hex_encode(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02X}");
    }
    out
}

fn hex_decode(hex: &[u8]) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    hex.chunks(2)
        .map(|pair| {
            let s = std::str::from_utf8(pair).ok()?;
            u8::from_str_radix(s, 16).ok()
        })
        .collect()
}

/// XTGETTCAP replies (`DCS 1 + r name=value ST` per known name, `DCS 0 + r ST` otherwise).
/// The requested name is never echoed; known names are re-encoded from the table.
pub(crate) fn xtgettcap(request: Option<&[u8]>) -> Vec<Vec<u8>> {
    const INVALID: &[u8] = b"\x1bP0+r\x1b\\";
    let Some(request) = request else {
        return vec![INVALID.to_vec()];
    };
    request
        .split(|&b| b == b';')
        .take(TCAP_MAX_NAMES)
        .map(|hex| {
            let entry = hex_decode(hex).and_then(|name| {
                TCAP.iter()
                    .find(|(key, _)| key.as_bytes() == name.as_slice())
            });
            match entry {
                Some((key, Some(value))) => format!(
                    "\x1bP1+r{}={}\x1b\\",
                    hex_encode(key.as_bytes()),
                    hex_encode(value.as_bytes())
                )
                .into_bytes(),
                Some((key, None)) => {
                    format!("\x1bP1+r{}\x1b\\", hex_encode(key.as_bytes())).into_bytes()
                }
                None => INVALID.to_vec(),
            }
        })
        .collect()
}

fn percent_decode(s: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            let v = u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?;
            out.push(v);
            i += 3;
        } else {
            out.push(s[i]);
            i += 1;
        }
    }
    Some(out)
}

/// Parses an OSC 7 `file://host/path` URL into (host, path). Rejects other schemes, invalid
/// UTF-8, NUL and control characters. The host is returned unchecked (`links.rs` applies its
/// own policy); the working directory uses [`parse_cwd_url`].
pub(crate) fn parse_file_url(url: &[u8]) -> Option<(Option<String>, String)> {
    let rest = url.strip_prefix(b"file://")?;
    let slash = rest.iter().position(|&b| b == b'/')?;
    let (host, path) = rest.split_at(slash);
    let host = std::str::from_utf8(host).ok()?;
    let path = String::from_utf8(percent_decode(path)?).ok()?;
    if path.chars().any(char::is_control) {
        return None;
    }
    let host = (!host.is_empty()).then(|| host.to_owned());
    Some((host, path))
}

/// An OSC 7 URL for the pane's working directory: like [`parse_file_url`], but only a host
/// that names this machine is accepted (FR-SH-3).
pub(crate) fn parse_cwd_url(url: &[u8]) -> Option<(Option<String>, String)> {
    let (host, path) = parse_file_url(url)?;
    host_is_local(host.as_deref().unwrap_or("")).then_some((host, path))
}

/// The host of an OSC 7 URL names this machine: empty, `localhost`, or the local hostname
/// (case-insensitive; a dot-less name also matches the first label of a dotted local name,
/// as `$HOST` and the `.local` name differ on macOS).
fn host_is_local(host: &str) -> bool {
    if host.is_empty() || host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    local_hostname().is_some_and(|local| host_matches(host, local))
}

fn host_matches(host: &str, local: &str) -> bool {
    host.eq_ignore_ascii_case(local)
        || (!host.contains('.')
            && local
                .split('.')
                .next()
                .is_some_and(|label| host.eq_ignore_ascii_case(label)))
}

fn local_hostname() -> Option<&'static str> {
    static NAME: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let name = rustix::system::uname().nodename().to_str().ok()?.to_owned();
        (!name.is_empty()).then_some(name)
    })
    .as_deref()
}

/// DECRQCRA (rectangle checksum) for the T-ESC harness only: discloses screen content, so it
/// is never compiled into the app (SPEC 10).
#[cfg(feature = "esctest-harness")]
pub(crate) fn decrqcra(
    term: &alacritty_terminal::Term<crate::listener::Listener>,
    region: (usize, usize),
    params: &[u16],
) -> Vec<u8> {
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::{Column, Line};
    use alacritty_terminal::term::TermMode;
    let get = |i: usize, default: usize| -> usize {
        params
            .get(i)
            .map_or(default, |&v| if v == 0 { default } else { usize::from(v) })
    };
    let id = params.first().copied().unwrap_or(0);
    let cols = term.columns();
    // With DECOM the rows are relative to the scroll region (as in xterm).
    let (origin, lines) = if term.mode().contains(TermMode::ORIGIN) {
        (region.0, region.1 - region.0)
    } else {
        (0, term.screen_lines())
    };
    let top = get(2, 1).min(lines);
    let left = get(3, 1).min(cols);
    let bottom = get(4, lines).min(lines);
    let right = get(5, cols).min(cols);
    // xterm since patch 279: the plain 16-bit sum of the characters, blanks and erased cells
    // counting as spaces (esctest2 `--xterm-checksum=334`).
    let mut sum: u32 = 0;
    for line in top..=bottom {
        for col in left..=right {
            let row = Line(crate::handler::to_i32(origin + line - 1));
            let c = term.grid()[row][Column(col - 1)].c;
            let c = if c == '\t' || c == '\0' { ' ' } else { c };
            sum = sum.wrapping_add(u32::from(c));
        }
    }
    let checksum = sum & 0xFFFF;
    format!("\x1bP{id}!~{checksum:04X}\x1b\\").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xtgettcap_known_unknown_and_never_echo() {
        let replies = xtgettcap(Some(b"544e;636f6c6f7273;5463;6576696c"));
        assert_eq!(
            replies[0],
            b"\x1bP1+r544E=787465726D2D323536636F6C6F72\x1b\\".to_vec()
        );
        assert_eq!(replies[1], b"\x1bP1+r636F6C6F7273=323536\x1b\\".to_vec());
        assert_eq!(replies[2], b"\x1bP1+r5463\x1b\\".to_vec());
        // "evil" is unknown: no echo of the request.
        assert_eq!(replies[3], b"\x1bP0+r\x1b\\".to_vec());
        assert_eq!(xtgettcap(Some(b"zz")), vec![b"\x1bP0+r\x1b\\".to_vec()]);
    }

    #[test]
    fn file_urls() {
        assert_eq!(
            parse_file_url(b"file://mac.local/Users/a%20b"),
            Some((Some("mac.local".to_owned()), "/Users/a b".to_owned()))
        );
        assert_eq!(parse_cwd_url(b"file://mac.example.com/Users/a"), None);
        assert_eq!(
            parse_file_url(b"file:///tmp"),
            Some((None, "/tmp".to_owned()))
        );
        assert_eq!(parse_file_url(b"http://x/y"), None);
        assert_eq!(parse_file_url(b"file:///a%0Ab"), None);
    }
}

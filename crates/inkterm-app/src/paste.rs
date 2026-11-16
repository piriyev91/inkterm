//! Paste and drag-and-drop (FR-IN-4, FR-IN-6, SEC-3; docs/PARITY.md SEL-12, SEL-15).
//!
//! Bracketed paste (mode 2004): `CSI 200 ~` + text + `CSI 201 ~`, with C0 and C1 controls
//! other than TAB, LF and CR removed so the text cannot end the bracket or inject sequences
//! (the xterm list Ghostty's `input/paste.zig` uses; Alacritty strips only ESC and ETX).
//! Unbracketed: LF and CRLF become CR, as typed Return. An unbracketed paste with more than
//! one line is refused until the M3 confirmation sheet exists (SEC-3 (a)): the shell would run
//! every line.

/// Why a paste was not sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// Unbracketed text with a line break (would run commands on paste).
    MultiLine,
    /// Nothing left to send.
    Empty,
}

/// Bytes to write to the PTY for pasted `text`.
///
/// # Errors
/// [`Refused`] when the paste must not be sent.
pub fn paste_bytes(text: &str, bracketed: bool) -> Result<Vec<u8>, Refused> {
    if bracketed {
        let clean: String = text
            .chars()
            .filter(|&c| matches!(c, '\t' | '\n' | '\r') || !is_control(c))
            .collect();
        if clean.is_empty() {
            return Err(Refused::Empty);
        }
        let mut out = Vec::with_capacity(clean.len() + 12);
        out.extend_from_slice(b"\x1b[200~");
        out.extend_from_slice(clean.as_bytes());
        out.extend_from_slice(b"\x1b[201~");
        return Ok(out);
    }
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    // A single trailing line break is still a command run on paste.
    if text.contains('\r') {
        return Err(Refused::MultiLine);
    }
    let clean: String = text
        .chars()
        .filter(|&c| c == '\t' || !is_control(c))
        .collect();
    if clean.is_empty() {
        return Err(Refused::Empty);
    }
    Ok(clean.into_bytes())
}

/// C0 (including DEL) and C1 controls.
fn is_control(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}')
}

/// A dropped file path, backslash-escaped for POSIX shells (Ghostty, Terminal.app), with a
/// trailing space so several drops line up.
#[must_use]
pub fn shell_escape_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len() + 8);
    for c in path.chars() {
        if is_control(c) {
            // A path with control characters cannot be typed safely; drop them.
            continue;
        }
        if c.is_ascii_alphanumeric()
            || matches!(c, '/' | '.' | '_' | '-' | '+' | ',' | '@' | '%' | ':')
            || !c.is_ascii()
        {
            out.push(c);
        } else {
            out.push('\\');
            out.push(c);
        }
    }
    out.push(' ');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bracketed_wraps_and_strips_controls() {
        assert_eq!(
            paste_bytes("ls\n-la\r\n", true).unwrap(),
            b"\x1b[200~ls\n-la\r\n\x1b[201~"
        );
        // ESC, the end marker, BEL, NUL, DEL and C1 CSI are removed; TAB stays.
        assert_eq!(
            paste_bytes("a\x1b[201~b\x07\0\x7f\u{9b}c\td", true).unwrap(),
            b"\x1b[200~a[201~bc\td\x1b[201~"
        );
        assert_eq!(paste_bytes("\x1b\x07", true), Err(Refused::Empty));
        // Non-ASCII text is kept byte for byte.
        assert_eq!(
            paste_bytes("caf\u{e9} \u{4e2d}", true).unwrap(),
            "\x1b[200~caf\u{e9} \u{4e2d}\x1b[201~".as_bytes()
        );
    }

    #[test]
    fn unbracketed_single_line_and_multi_line_refused() {
        assert_eq!(paste_bytes("echo hi", false).unwrap(), b"echo hi");
        assert_eq!(paste_bytes("a\tb\x1b[31m", false).unwrap(), b"a\tb[31m");
        assert_eq!(paste_bytes("rm -rf x\n", false), Err(Refused::MultiLine));
        assert_eq!(paste_bytes("a\r\nb", false), Err(Refused::MultiLine));
        assert_eq!(paste_bytes("a\rb", false), Err(Refused::MultiLine));
        assert_eq!(paste_bytes("", false), Err(Refused::Empty));
    }

    #[test]
    fn dropped_paths_are_shell_escaped() {
        assert_eq!(shell_escape_path("/tmp/a.txt"), "/tmp/a.txt ");
        assert_eq!(
            shell_escape_path("/Users/me/My File (1)'s $x;rm.txt"),
            "/Users/me/My\\ File\\ \\(1\\)\\'s\\ \\$x\\;rm.txt "
        );
        assert_eq!(shell_escape_path("/a\nb"), "/ab ");
        assert_eq!(shell_escape_path("/caf\u{e9}"), "/caf\u{e9} ");
    }
}

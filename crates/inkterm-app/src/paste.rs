//! Paste and drag-and-drop (FR-IN-4, FR-IN-6, SEC-3; docs/PARITY.md SEL-12, SEL-15).
//!
//! Bracketed paste (mode 2004): `CSI 200 ~` + text + `CSI 201 ~`, with C0 and C1 controls
//! other than TAB, LF and CR removed so the text cannot end the bracket or inject sequences
//! (the xterm list Ghostty's `input/paste.zig` uses; Alacritty strips only ESC and ETX).
//! Unbracketed: LF and CRLF become CR, as typed Return.
//!
//! SEC-3 confirmation: a paste with more than one line while bracketed paste is off, or with
//! control characters (other than TAB, LF, CR), is shown first with the control characters
//! made visible ([`visible`]) and sent only after the user confirms.

/// Where pasted text goes: into the search field while the overlay is open (nothing reaches
/// the PTY then; the field takes one line, controls removed), else the PTY path of [`plan`].
#[must_use]
pub fn into_search(text: &str, search_open: bool) -> Option<String> {
    search_open.then(|| {
        text.lines()
            .next()
            .unwrap_or_default()
            .chars()
            .filter(|c| !is_control(*c))
            .collect()
    })
}

/// What to do with a paste.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// Nothing to send.
    Empty,
    /// Send these bytes now.
    Send(Vec<u8>),
    /// Ask first (SEC-3): show `preview`, send `bytes` on confirmation.
    Confirm {
        /// The text with control characters made visible.
        preview: String,
        /// What is sent when the user confirms.
        bytes: Vec<u8>,
        /// Why (for the sheet's message).
        reason: Reason,
    },
}

/// Why a paste needs confirmation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// More than one line and the application did not enable bracketed paste.
    MultiLine,
    /// Control characters (other than TAB, LF, CR).
    Controls,
}

/// Which pastes ask first (`paste.confirm_multiline`, `paste.confirm_control_chars`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Confirm {
    /// An unbracketed multi-line paste.
    pub multiline: bool,
    /// A paste with control characters.
    pub control_chars: bool,
}

impl Default for Confirm {
    fn default() -> Self {
        Self {
            multiline: true,
            control_chars: true,
        }
    }
}

/// Decides how `text` is pasted, asking for everything SEC-3 names.
#[cfg(test)]
#[must_use]
pub fn plan(text: &str, bracketed: bool) -> Plan {
    plan_with(text, bracketed, Confirm::default())
}

/// Decides how `text` is pasted; `confirm` says which pastes ask first.
#[must_use]
pub fn plan_with(text: &str, bracketed: bool, confirm: Confirm) -> Plan {
    if text.is_empty() {
        return Plan::Empty;
    }
    let controls = text
        .chars()
        .any(|c| is_control(c) && !matches!(c, '\t' | '\n' | '\r'));
    // Any line break counts: a single trailing newline already runs the command.
    let multi_line = !bracketed && text.contains(['\n', '\r']);
    let bytes = if bracketed {
        let clean: String = text
            .chars()
            .filter(|&c| matches!(c, '\t' | '\n' | '\r') || !is_control(c))
            .collect();
        if clean.is_empty() {
            return Plan::Empty;
        }
        let mut out = Vec::with_capacity(clean.len() + 12);
        out.extend_from_slice(b"\x1b[200~");
        out.extend_from_slice(clean.as_bytes());
        out.extend_from_slice(b"\x1b[201~");
        out
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    };
    let reason = if controls && confirm.control_chars {
        Some(Reason::Controls)
    } else if multi_line && confirm.multiline {
        Some(Reason::MultiLine)
    } else {
        None
    };
    match reason {
        Some(reason) => Plan::Confirm {
            preview: visible(text),
            bytes,
            reason,
        },
        None => Plan::Send(bytes),
    }
}

/// The text with control characters made visible: C0 as the Unicode control pictures
/// (`ESC` -> `␛`), DEL as `␡`, C1 as `<U+009B>`; TAB as `␉` followed by the tab; line breaks
/// kept as line breaks, with `⏎` marking each (so a trailing newline that would run a command
/// is visible).
#[must_use]
pub fn visible(text: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(text.len() + 16);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' if chars.peek() == Some(&'\n') => {
                chars.next();
                out.push_str("⏎\n");
            }
            '\n' | '\r' => out.push_str("⏎\n"),
            '\t' => out.push_str("␉\t"),
            '\u{0}'..='\u{1f}' => {
                out.push(char::from_u32(0x2400 + c as u32).unwrap_or('?'));
            }
            '\u{7f}' => out.push('␡'),
            '\u{80}'..='\u{9f}' => {
                let _ = write!(out, "<U+{:04X}>", c as u32);
            }
            _ => out.push(c),
        }
    }
    out
}

/// The banner for a paste whose PTY write was refused (B-022: more than 16 MiB were waiting);
/// `None` when the bytes were queued.
#[must_use]
pub fn refused_notice(queued: Result<(), inkterm_term::QueueFull>) -> Option<&'static str> {
    queued.err().map(|_| "Paste not sent: larger than 16 MiB")
}

/// C0 (including DEL) and C1 controls.
fn is_control(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}')
}

/// The text a dropped file contributes (SEL-15, SEC-3): the escaped path, which then goes
/// through the same [`plan_with`] as a paste.
#[must_use]
pub fn dropped_text(path: &std::path::Path) -> String {
    shell_escape_path(&path.to_string_lossy())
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
    #[test]
    fn confirmations_can_be_switched_off_one_by_one() {
        use super::*;
        let off = Confirm {
            multiline: false,
            control_chars: false,
        };
        assert!(matches!(
            plan_with("a\nb", false, Confirm::default()),
            Plan::Confirm { .. }
        ));
        assert!(matches!(plan_with("a\nb", false, off), Plan::Send(_)));
        let multiline_only = Confirm {
            control_chars: false,
            ..Confirm::default()
        };
        assert!(matches!(
            plan_with("a\x1bb", false, multiline_only),
            Plan::Send(_)
        ));
        let controls_only = Confirm {
            multiline: false,
            ..Confirm::default()
        };
        assert!(matches!(
            plan_with("a\x1bb", false, controls_only),
            Plan::Confirm { .. }
        ));
        assert!(matches!(
            plan_with("a\nb", false, controls_only),
            Plan::Send(_)
        ));
    }

    use super::*;

    fn bytes(p: &Plan) -> &[u8] {
        match p {
            Plan::Send(b) | Plan::Confirm { bytes: b, .. } => b,
            Plan::Empty => &[],
        }
    }

    #[test]
    fn bracketed_wraps_and_strips_controls() {
        // Multi-line bracketed text goes straight through (the application gets the bracket).
        assert_eq!(
            plan("ls\n-la\r\n", true),
            Plan::Send(b"\x1b[200~ls\n-la\r\n\x1b[201~".to_vec())
        );
        // ESC, the end marker, BEL, NUL, DEL and C1 CSI are removed; TAB stays; but the paste
        // had control characters, so it is confirmed first (SEC-3 b).
        let p = plan("a\x1b[201~b\x07\0\x7f\u{9b}c\td", true);
        assert!(matches!(
            p,
            Plan::Confirm {
                reason: Reason::Controls,
                ..
            }
        ));
        assert_eq!(bytes(&p), b"\x1b[200~a[201~bc\td\x1b[201~");
        assert_eq!(plan("\x1b\x07", true), Plan::Empty);
        // Non-ASCII text is kept byte for byte.
        assert_eq!(
            bytes(&plan("caf\u{e9} \u{4e2d}", true)),
            "\x1b[200~caf\u{e9} \u{4e2d}\x1b[201~".as_bytes()
        );
    }

    #[test]
    fn unbracketed_single_line_is_sent_multi_line_is_confirmed() {
        assert_eq!(plan("echo hi", false), Plan::Send(b"echo hi".to_vec()));
        assert_eq!(plan("a\tb", false), Plan::Send(b"a\tb".to_vec()));
        for (text, sent) in [
            ("rm -rf x\n", &b"rm -rf x\r"[..]),
            ("a\r\nb", b"a\rb"),
            ("a\rb", b"a\rb"),
        ] {
            let p = plan(text, false);
            assert!(
                matches!(
                    p,
                    Plan::Confirm {
                        reason: Reason::MultiLine,
                        ..
                    }
                ),
                "{text:?}"
            );
            assert_eq!(bytes(&p), sent, "LF / CRLF -> CR after confirmation");
        }
        // Control characters without bracketed paste: confirmed, and shown.
        let p = plan("printf '\x1b]52;c;x\x07'", false);
        let Plan::Confirm {
            preview, reason, ..
        } = p
        else {
            panic!("not confirmed");
        };
        assert_eq!(reason, Reason::Controls);
        assert_eq!(preview, "printf '␛]52;c;x␇'");
        assert_eq!(plan("", false), Plan::Empty);
    }

    #[test]
    fn controls_are_made_visible() {
        assert_eq!(visible("a\tb"), "a␉\tb");
        assert_eq!(visible("one\r\ntwo\n"), "one⏎\ntwo⏎\n");
        assert_eq!(visible("\0\x1b\x7f\u{9b}"), "␀␛␡<U+009B>");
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

    #[test]
    fn paste_goes_to_the_search_field_while_it_is_open() {
        assert_eq!(into_search("ls\nrm -rf /", false), None, "closed: PTY path");
        assert_eq!(
            into_search("foo\x1b[31mbar\nsecond line", true).as_deref(),
            Some("foo[31mbar"),
            "open: first line, controls removed, never the PTY"
        );
    }

    #[test]
    fn oversized_paste_yields_a_notice() {
        assert_eq!(
            refused_notice(Err(inkterm_term::QueueFull)),
            Some("Paste not sent: larger than 16 MiB")
        );
        assert_eq!(refused_notice(Ok(())), None);
    }
}

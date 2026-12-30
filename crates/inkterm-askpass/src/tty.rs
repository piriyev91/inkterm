//! Asking the person on the pane's terminal.

use std::ffi::{CString, c_char, c_int};

use crate::secret::{Secret, wipe};

const ECHO_ON: c_int = 0x01;
const REQUIRE_TTY: c_int = 0x02;

unsafe extern "C" {
    /// `readpassphrase(3)`: turns echo off before it prints the prompt and puts the terminal back
    /// on every way out, signals included.
    fn readpassphrase(
        prompt: *const c_char,
        buf: *mut c_char,
        size: usize,
        flags: c_int,
    ) -> *mut c_char;
}

/// The question without control characters: a part of it comes from the server.
#[must_use]
pub fn printable(question: &str) -> String {
    question
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .take(4096)
        .collect()
}

/// Shows `question` on the controlling terminal and reads one line, which may be empty; `None`
/// without a terminal or after an interrupt.
#[must_use]
pub fn ask(question: &str, echo: bool) -> Option<Secret> {
    let q = CString::new(printable(question)).ok()?;
    let mut buf = vec![0_u8; 1025];
    let flags = REQUIRE_TTY | if echo { ECHO_ON } else { 0 };
    // SAFETY: a C string, and a buffer with its true size that outlives the call.
    let p = unsafe { readpassphrase(q.as_ptr(), buf.as_mut_ptr().cast(), buf.len(), flags) };
    let n = buf.iter().position(|b| *b == 0).unwrap_or(0);
    let got = (!p.is_null()).then(|| Secret::new(buf[..n].to_vec()));
    wipe(&mut buf);
    got
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_server_cannot_send_escape_sequences() {
        assert_eq!(
            super::printable("a\x1b[2Jb\r\x07\u{9b}1mc\nd"),
            "a[2Jb1mc\nd"
        );
    }
}

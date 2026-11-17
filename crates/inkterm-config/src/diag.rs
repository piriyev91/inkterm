//! Diagnostics of a config load: file, line, column and message for the in-window banner
//! (FR-CFG-1).

use std::fmt;
use std::path::{Path, PathBuf};

/// How bad a diagnostic is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// The value was used after a correction (clamped) or ignored (unknown key).
    Warning,
    /// The file was rejected; the last good configuration stays active.
    Error,
}

/// One warning or error, located in the config file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// Warning or error.
    pub severity: Severity,
    /// The config file, when the text came from one.
    pub file: Option<PathBuf>,
    /// 1-based line; 0 when the diagnostic has no position (I/O errors).
    pub line: usize,
    /// 1-based column in characters; 0 when the diagnostic has no position.
    pub column: usize,
    /// What is wrong, naming the key.
    pub message: String,
}

impl Diagnostic {
    /// A diagnostic at byte offset `offset` of `text`.
    #[must_use]
    pub fn at(
        severity: Severity,
        file: Option<&Path>,
        text: &str,
        offset: usize,
        message: String,
    ) -> Self {
        let (line, column) = line_column(text, offset);
        Self {
            severity,
            file: file.map(Path::to_path_buf),
            line,
            column,
            message,
        }
    }

    /// An error without a position (the file could not be read).
    #[must_use]
    pub fn unplaced(file: Option<&Path>, message: String) -> Self {
        Self {
            severity: Severity::Error,
            file: file.map(Path::to_path_buf),
            line: 0,
            column: 0,
            message,
        }
    }

    /// A warning without a position that summarises suppressed warnings.
    #[must_use]
    pub fn summary(file: Option<&Path>, message: String) -> Self {
        Self {
            severity: Severity::Warning,
            file: file.map(Path::to_path_buf),
            line: 0,
            column: 0,
            message,
        }
    }

    /// Whether this is an error.
    #[must_use]
    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

impl fmt::Display for Diagnostic {
    /// `file:line:column: warning: message` (the banner text).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(file) = &self.file {
            write!(f, "{}:", file.display())?;
        }
        if self.line > 0 {
            write!(f, "{}:{}:", self.line, self.column)?;
        }
        let kind = match self.severity {
            Severity::Warning => "warning",
            Severity::Error => "error",
        };
        if self.file.is_some() || self.line > 0 {
            f.write_str(" ")?;
        }
        write!(f, "{kind}: {}", self.message)
    }
}

/// Byte offsets of the start of every line of a text, so that a position costs a binary
/// search instead of a scan from the start (a file with many warnings stays linear).
#[derive(Debug, Clone)]
pub(crate) struct LineIndex {
    starts: Vec<usize>,
}

impl LineIndex {
    pub(crate) fn new(text: &str) -> Self {
        let mut starts = vec![0];
        starts.extend(
            text.bytes()
                .enumerate()
                .filter(|&(_, b)| b == b'\n')
                .map(|(i, _)| i + 1),
        );
        Self { starts }
    }

    /// As [`line_column`], for the `text` this index was built from.
    pub(crate) fn line_column(&self, text: &str, offset: usize) -> (usize, usize) {
        let mut offset = offset.min(text.len());
        while !text.is_char_boundary(offset) {
            offset -= 1;
        }
        // The line is the last start <= offset.
        let line = self.starts.partition_point(|&s| s <= offset);
        let line_start = self.starts[line - 1];
        let column = text[line_start..offset].chars().count() + 1;
        (line, column)
    }
}

/// 1-based line and character column of byte `offset` in `text` (clamped to the text and to
/// a character boundary).
#[must_use]
pub fn line_column(text: &str, offset: usize) -> (usize, usize) {
    LineIndex::new(text).line_column(text, offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_column_counts_characters() {
        let text = "a = 1\n# é\nkey = 2\n";
        assert_eq!(line_column(text, 0), (1, 1));
        assert_eq!(line_column(text, 4), (1, 5));
        let key = text.find("key").unwrap();
        assert_eq!(line_column(text, key), (3, 1));
        // Past the end and inside a multi-byte character are clamped.
        assert_eq!(line_column(text, 10_000).0, 4);
        let e = text.find('é').unwrap();
        assert_eq!(line_column(text, e + 1), (2, 3));
    }

    /// The pre-index implementation, kept as the reference.
    fn line_column_scan(text: &str, offset: usize) -> (usize, usize) {
        let mut offset = offset.min(text.len());
        while !text.is_char_boundary(offset) {
            offset -= 1;
        }
        let before = &text[..offset];
        let line = before.bytes().filter(|&b| b == b'\n').count() + 1;
        let line_start = before.rfind('\n').map_or(0, |i| i + 1);
        (line, before[line_start..].chars().count() + 1)
    }

    #[test]
    fn line_index_matches_the_scan_on_crlf_and_multibyte() {
        for text in [
            "",
            "\n",
            "a = 1\r\nb = \"\u{e9}\u{4e2d}\u{1f600}\"\r\n\r\nkey = 2",
            "# \u{e9}\n\n\n\u{1f600}x\n",
        ] {
            let index = LineIndex::new(text);
            for offset in 0..=text.len() + 2 {
                assert_eq!(
                    index.line_column(text, offset),
                    line_column_scan(text, offset),
                    "{text:?} at {offset}"
                );
            }
        }
        let text = "a\r\nb";
        assert_eq!(line_column(text, 3), (2, 1));
        assert_eq!(line_column(text, 1), (1, 2));
    }

    #[test]
    fn display_has_file_line_column() {
        let d = Diagnostic::at(
            Severity::Warning,
            Some(Path::new("/c/inkterm.toml")),
            "x\ny = 1",
            2,
            "unknown key `y`".into(),
        );
        assert_eq!(
            d.to_string(),
            "/c/inkterm.toml:2:1: warning: unknown key `y`"
        );
        let d = Diagnostic::unplaced(None, "boom".into());
        assert_eq!(d.to_string(), "error: boom");
    }
}

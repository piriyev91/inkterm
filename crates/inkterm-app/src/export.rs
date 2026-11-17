//! Export Text (FR-MENU-4): plain UTF-8 text of the scrollback + screen, or of the selection.
//!
//! The text assembly is pure and headless ([`render_text`], [`clean_selection`]);
//! the save panel and the atomic file write sit at the bottom.

use inkterm_term::Terminal;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponseOK, NSSavePanel};
use objc2_foundation::NSString;
use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Default file name offered by the save panel.
pub(crate) const DEFAULT_NAME: &str = "Terminal Output.txt";

/// One grid row of the buffer: its text and whether it soft-wraps into the next row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ExportRow {
    pub(crate) text: String,
    pub(crate) wraps: bool,
}

/// Joins soft-wrapped rows, trims trailing spaces of every line, drops blank lines at the end
/// and ends with one newline. An empty buffer gives an empty string.
pub(crate) fn render_text(rows: &[ExportRow]) -> String {
    let mut out = String::new();
    let mut line = String::new();
    for row in rows {
        line.push_str(&row.text);
        if !row.wraps {
            out.push_str(line.trim_end_matches(' '));
            out.push('\n');
            line.clear();
        }
    }
    if !line.is_empty() {
        out.push_str(line.trim_end_matches(' '));
        out.push('\n');
    }
    finish(out)
}

/// Selection text from the terminal core (wrapped lines already joined): per-line trailing
/// spaces trimmed, control characters dropped, one final newline. Empty stays empty.
pub(crate) fn clean_selection(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 1);
    for line in text.replace("\r\n", "\n").split('\n') {
        let kept: String = line
            .chars()
            .filter(|c| !c.is_control() || *c == '\t')
            .collect();
        out.push_str(kept.trim_end_matches(' '));
        out.push('\n');
    }
    finish(out)
}

/// Drops trailing blank lines; the result is empty or ends in exactly one `\n`.
fn finish(mut text: String) -> String {
    let keep = text.trim_end_matches('\n').len();
    text.truncate(keep);
    if !text.is_empty() {
        text.push('\n');
    }
    text
}

/// Every row of the buffer (scrollback then screen), oldest first, read by the core under
/// one lock without moving the viewport.
pub(crate) fn buffer_rows(term: &Terminal) -> Vec<ExportRow> {
    term.buffer_rows()
        .into_iter()
        .map(|(text, wraps)| ExportRow { text, wraps })
        .collect()
}

/// Shows the save panel and returns the chosen path. `None` when the user cancels.
pub(crate) fn ask_path(mtm: MainThreadMarker, default_name: &str) -> Option<PathBuf> {
    let panel = NSSavePanel::savePanel(mtm);
    panel.setNameFieldStringValue(&NSString::from_str(default_name));
    panel.setCanCreateDirectories(true);
    panel.setAllowsOtherFileTypes(true);
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    let path = panel.URL()?.path()?;
    Some(PathBuf::from(path.to_string()))
}

/// Writes `text` to `path` atomically: a temp file in the same directory, flushed to disk and
/// renamed over the target, so a failure never leaves a half-written file. Mode 0600: the
/// scrollback may hold secrets, so the file is private to the user.
///
/// # Errors
/// The target has no file name, or creating, writing, syncing or renaming failed.
pub(crate) fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let invalid = || std::io::Error::new(std::io::ErrorKind::InvalidInput, "no file name");
    let name = path.file_name().ok_or_else(invalid)?;
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty());
    let mut file = None;
    let mut tmp = PathBuf::new();
    for _ in 0..16 {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_name = format!(
            ".{}.inkterm-{}-{seq}-{:x}.tmp",
            name.to_string_lossy(),
            std::process::id(),
            nanos()
        );
        tmp = dir.map_or_else(|| PathBuf::from(&tmp_name), |d| d.join(&tmp_name));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)
        {
            Ok(f) => {
                file = Some(f);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    let mut file = file.ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::AlreadyExists, "no free temp file name")
    })?;
    let result = (|| {
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)?;
        // Persist the rename itself; a directory that cannot be opened is not an error.
        if let Ok(d) = File::open(dir.unwrap_or_else(|| Path::new("."))) {
            let _ = d.sync_all();
        }
        Ok(())
    })();
    if result.is_err() {
        // Best effort: the temp file may not exist.
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Sub-second clock part for temp names (uniqueness only, not security).
fn nanos() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos())
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkterm_term::{Scroll, TermSize, TerminalConfig};

    fn term(rows: u16, cols: u16) -> Terminal {
        Terminal::headless(TermSize::new(rows, cols), TerminalConfig::default())
    }

    fn export(t: &Terminal) -> String {
        render_text(&buffer_rows(t))
    }

    #[test]
    fn t_export_joins_wrapped_trims_trailing_no_escapes() {
        let t = term(4, 10);
        // A 25-column line wraps over three rows; colours must not leak; trailing spaces go.
        t.feed(b"\x1b[31m0123456789ABCDEFGHIJ12345\x1b[0m\r\nshort   \r\n\x1b[1mbold\x1b[0m\r\n");
        let text = export(&t);
        assert_eq!(text, "0123456789ABCDEFGHIJ12345\nshort\nbold\n");
        assert!(!text.contains('\x1b'));
        assert!(text.lines().all(|l| l == l.trim_end()));
    }

    #[test]
    fn wrap_boundary_space_is_kept() {
        let t = term(3, 5);
        t.feed(b"abcd efgh");
        assert_eq!(export(&t), "abcd efgh\n");
    }

    #[test]
    fn scrollback_comes_first_and_view_is_restored() {
        let t = term(3, 8);
        for i in 0..20 {
            t.feed(format!("line{i}\r\n").as_bytes());
        }
        t.scroll(Scroll::Lines(2));
        let before = t.snapshot().display_offset;
        let text = export(&t);
        assert!(text.starts_with("line0\nline1\n"));
        assert!(text.ends_with("line18\nline19\n"));
        assert_eq!(text.lines().count(), 20);
        assert_eq!(t.snapshot().display_offset, before);
    }

    #[test]
    fn t_export_selection_only() {
        use inkterm_term::{Side, ViewportPoint};
        let t = term(4, 20);
        t.feed(b"alpha  \r\nbeta\r\ngamma\r\n");
        let all = export(&t);
        assert_eq!(all, "alpha\nbeta\ngamma\n");
        t.start_selection(
            inkterm_term::SelectionKind::Lines,
            ViewportPoint { row: 1, col: 0 },
            Side::Left,
        );
        let sel = t.selection_text().map(|s| clean_selection(&s));
        assert_eq!(sel.as_deref(), Some("beta\n"));
    }

    #[test]
    fn selection_keeps_tabs() {
        use inkterm_term::{SelectionKind, Side, ViewportPoint};
        let t = term(3, 20);
        t.feed(b"a\tb\r\n");
        t.start_selection(
            SelectionKind::Lines,
            ViewportPoint { row: 0, col: 0 },
            Side::Left,
        );
        let sel = t.selection_text().map(|s| clean_selection(&s));
        assert!(sel.as_deref().is_some_and(|s| s.contains('\t')), "{sel:?}");
    }

    #[test]
    fn clean_selection_trims_and_strips() {
        assert_eq!(clean_selection("a  \r\nb\x1b[0m \n\n"), "a\nb[0m\n");
        assert_eq!(clean_selection(""), "");
        assert_eq!(clean_selection("a\tb"), "a\tb\n");
        assert_eq!(clean_selection("\n \n"), "");
    }

    #[test]
    fn wide_chars_once_and_combining_kept() {
        let t = term(3, 10);
        // Two wide ideographs, then "e" + combining acute, then a flag-free emoji.
        t.feed("\u{4e2d}\u{6587} e\u{301}\r\n".as_bytes());
        assert_eq!(export(&t), "\u{4e2d}\u{6587} e\u{301}\n");
    }

    #[test]
    fn wide_char_wrapped_at_edge() {
        let t = term(3, 5);
        t.feed("abcd\u{4e2d}z".as_bytes());
        // The ideograph moves to the next row; the leading spacer must not show.
        assert_eq!(export(&t), "abcd\u{4e2d}z\n");
    }

    #[test]
    fn empty_buffer_is_empty() {
        let t = term(5, 10);
        assert_eq!(export(&t), "");
        assert_eq!(render_text(&[]), "");
    }

    #[test]
    fn blank_lines_inside_kept_at_end_dropped() {
        let t = term(6, 10);
        t.feed(b"a\r\n\r\nb\r\n\r\n\r\n");
        assert_eq!(export(&t), "a\n\nb\n");
    }

    #[test]
    fn write_atomic_writes_and_replaces() {
        let dir = std::env::temp_dir().join(format!("inkterm-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("out.txt");
        write_atomic(&path, "one\n").expect("first write");
        write_atomic(&path, "two\n").expect("overwrite");
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "two\n");
        let leftovers = std::fs::read_dir(&dir).expect("list").count();
        assert_eq!(leftovers, 1, "no temp file left behind");
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path).expect("stat").permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "exported scrollback is private");
        }
        assert!(write_atomic(Path::new("/"), "x").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

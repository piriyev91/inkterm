//! T-SEC (SPEC 10), core items available at M3: one test per SEC item the terminal core
//! enforces, through the public API. App-side items (paste sanitising SEC-3, file modes
//! SEC-10, no network SEC-7) are tested in their crates.

use inkterm_term::{
    LinkPolicy, LinkTarget, TermEvent, TermSize, Terminal, TerminalConfig, check_link,
    sanitize_text,
};

fn term() -> Terminal {
    Terminal::headless(TermSize::new(4, 40), TerminalConfig::default())
}

fn replies(t: &Terminal, input: &[u8]) -> Vec<u8> {
    let _ = t.take_pty_output();
    t.feed(input);
    t.take_pty_output()
}

/// SEC-1: title / icon label reports, ENQ answerback and DA3 are never answered; DECRQSS
/// and XTGETTCAP never echo the request.
#[test]
fn sec1_title_report_is_unanswered() {
    let t = term();
    t.feed(b"\x1b]2;rm -rf ~\x07\x1b]1;icon\x07");
    assert_eq!(replies(&t, b"\x1b[21t\x1b[20t\x05\x1b[=c"), b"");
    assert_eq!(replies(&t, b"\x1bP$qevil\x1b\\"), b"\x1bP0$r\x1b\\");
    assert_eq!(replies(&t, b"\x1bP+q6576696c\x1b\\"), b"\x1bP0+r\x1b\\");
}

/// SEC-2: OSC 52 read is denied by default (no event, no reply, nothing to answer).
#[test]
fn sec2_osc52_read_denied_by_default() {
    let t = term();
    assert_eq!(replies(&t, b"\x1b]52;c;?\x07\x1b]52;p;?\x1b\\"), b"");
    assert!(
        !t.take_events()
            .iter()
            .any(|e| matches!(e, TermEvent::ClipboardLoadRequest(_)))
    );
    assert_eq!(t.pending_clipboard_loads(), 0);
    t.answer_clipboard_load("secret");
    assert_eq!(t.take_pty_output(), b"");
}

/// SEC-2: OSC 52 writes over `osc52_max_bytes` and invalid base64 are ignored.
#[test]
fn sec2_osc52_write_limit_and_invalid_base64() {
    let t = Terminal::headless(
        TermSize::new(4, 40),
        TerminalConfig {
            osc52_max_bytes: 2,
            ..TerminalConfig::default()
        },
    );
    t.feed(b"\x1b]52;c;aGVsbG8=\x07\x1b]52;c;%%%\x07");
    assert!(
        !t.take_events()
            .iter()
            .any(|e| matches!(e, TermEvent::ClipboardStore(..)))
    );
}

/// SEC-4: only allowed schemes are clickable; `file:` only on the local host.
#[test]
fn sec4_link_scheme_filter() {
    let policy = LinkPolicy::default();
    assert_eq!(
        check_link("https://example.com/x", &policy),
        Some(LinkTarget::Url("https://example.com/x".to_owned()))
    );
    assert_eq!(
        check_link("HTTP://example.com", &policy),
        Some(LinkTarget::Url("HTTP://example.com".to_owned()))
    );
    assert!(check_link("mailto:me@example.com", &policy).is_some());
    for bad in [
        "javascript:alert(1)",
        "ftp://example.com",
        "x-man-page://ls",
        "vscode://file/etc/passwd",
        "http://",
        "http:example.com",
        "https://exa mple.com",
        "https://example.com/\x1b[31m",
        "file://evil.example/etc/passwd",
        "file:relative/path",
        "",
    ] {
        assert_eq!(check_link(bad, &policy), None, "{bad:?}");
    }
    assert_eq!(
        check_link("file:///etc/hosts", &policy),
        Some(LinkTarget::File("/etc/hosts".into()))
    );
    assert_eq!(
        check_link("file://localhost/tmp/x", &policy),
        Some(LinkTarget::File("/tmp/x".into()))
    );
    let long = format!("https://example.com/{}", "a".repeat(2100));
    assert_eq!(check_link(&long, &policy), None, "SEC-6 URI limit");
    let no_file = LinkPolicy {
        schemes: vec!["https".to_owned()],
        local_hosts: Vec::new(),
    };
    assert_eq!(check_link("file:///etc/hosts", &no_file), None);
}

/// SEC-6: oversize OSC (title, OSC 52, generic) and DCS strings are dropped in bounded
/// memory without a panic; the text after them still prints.
#[test]
fn sec6_oversize_osc_and_dcs_are_dropped() {
    let t = term();
    let mut title = b"\x1b]2;".to_vec();
    title.extend(std::iter::repeat_n(b't', 4097));
    title.extend_from_slice(b"\x07A");
    t.feed(&title);
    let mut osc52 = b"\x1b]52;c;".to_vec();
    osc52.extend(std::iter::repeat_n(b'Q', (1 << 20) + 64));
    osc52.extend_from_slice(b"\x07B");
    t.feed(&osc52);
    let mut generic = b"\x1b]777;".to_vec();
    generic.extend(std::iter::repeat_n(b'x', (1 << 20) + 1));
    generic.extend_from_slice(b"\x1b\\C");
    t.feed(&generic);
    let mut dcs = b"\x1bP$q".to_vec();
    dcs.extend(std::iter::repeat_n(b'm', 1 << 20));
    dcs.extend_from_slice(b"\x1b\\D");
    let out = replies(&t, &dcs);
    assert!(out.len() < 64, "no echo of an oversize DECRQSS");
    let mut other_dcs = b"\x1bPq".to_vec();
    other_dcs.extend(std::iter::repeat_n(b'#', 2 << 20));
    other_dcs.extend_from_slice(b"\x1b\\E");
    t.feed(&other_dcs);
    let events = t.take_events();
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, TermEvent::Title(_) | TermEvent::ClipboardStore(..)))
    );
    assert_eq!(t.snapshot().row_text(0), "ABCDE");
}

/// SEC-6: OSC 8 URI at most 2083 bytes, id at most 250 bytes.
#[test]
fn sec6_hyperlink_limits() {
    let t = term();
    let mut link = b"\x1b]8;;https://e.x/".to_vec();
    link.extend(std::iter::repeat_n(b'u', 2083));
    link.extend_from_slice(b"\x1b\\L\x1b]8;;\x1b\\");
    t.feed(&link);
    let mut id = b"\x1b]8;id=".to_vec();
    id.extend(std::iter::repeat_n(b'i', 251));
    id.extend_from_slice(b";https://e.x\x1b\\M\x1b]8;;\x1b\\");
    t.feed(&id);
    let s = t.snapshot();
    assert_eq!(s.row_text(0), "LM");
    assert!(s.hyperlinks.is_empty());
    assert!(t.detect_links(&LinkPolicy::default()).is_empty());
}

/// SEC-8: titles leave the core as plain text; the sanitising helper removes control and
/// bidi override characters and caps the length.
#[test]
fn sec8_title_and_notification_text_is_sanitised() {
    let t = term();
    t.feed("\x1b]2;safe\u{202E}txt.exe\x07".as_bytes());
    let titles: Vec<String> = t
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            TermEvent::Title(s) => Some(s),
            _ => None,
        })
        .collect();
    assert_eq!(titles, vec!["safetxt.exe".to_owned()]);
    assert_eq!(sanitize_text("a\u{7}b\u{9b}c\u{2066}d\ne", 100), "abcde");
    assert_eq!(sanitize_text("abcdef", 3), "abc");
}

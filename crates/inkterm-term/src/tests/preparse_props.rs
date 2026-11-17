//! T-PRE property tests: split invariance, byte identity of non-consumed input, UTF-8.

use proptest::prelude::*;

use crate::preparse::{ItermEv, PreEvent, PreParser, Sink, SixelEv};

#[derive(Debug, Default, PartialEq, Eq)]
struct Collect {
    out: Vec<Out>,
}

#[derive(Debug, PartialEq, Eq)]
enum Out {
    Bytes(Vec<u8>),
    Event(PreEvent),
}

impl Sink for Collect {
    fn forward(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        if let Some(Out::Bytes(b)) = self.out.last_mut() {
            b.extend_from_slice(bytes);
        } else {
            self.out.push(Out::Bytes(bytes.to_vec()));
        }
    }

    fn event(&mut self, event: PreEvent) {
        self.out.push(Out::Event(event));
    }
}

fn run_split(input: &[u8], cuts: &[usize]) -> Vec<Out> {
    let mut parser = PreParser::new();
    let mut sink = Collect::default();
    let mut points: Vec<usize> = cuts.iter().map(|c| c % (input.len() + 1)).collect();
    points.sort_unstable();
    let mut last = 0;
    for p in points {
        parser.feed(&input[last..p], &mut sink);
        last = p;
    }
    parser.feed(&input[last..], &mut sink);
    sink.out
}

/// Fragments that exercise every state, consumed and forwarded.
const MIXED: &[&[u8]] = &[
    b"plain text",
    b"\r\n",
    "\u{DB}\u{15D}\u{9F90}\u{20AC}\u{1F600}".as_bytes(),
    b"\x9b\x9c\x90\x9d\x9f",
    b"\xC3",
    b"\xE4\xB8",
    b"\x1b[1;31m",
    b"\x1b[?2026h",
    b"\x1b[?2026l",
    b"\x1b[?1049;2026;25h",
    b"\x1b[?2026$p",
    b"\x1b[>q",
    b"\x1b[16t",
    b"\x1b[14t",
    b"\x1b[?20\n26h",
    b"\x1b[",
    b"\x1b]0;title\x07",
    b"\x1b]7;file:///tmp\x1b\\",
    b"\x1b]133;A\x07",
    b"\x1b]8;id=x;http://x\x1b\\",
    b"\x1b]1337;File=inline=1:AAAA\x07",
    b"\x1b]1337;CurrentDir=/x\x07",
    b"\x1b]52;c;aGk=\x07",
    b"\x1b]",
    b"\x1bP$qm\x1b\\",
    b"\x1bP+q544e;5463\x1b\\",
    b"\x1bPq#0;2;0;0;0#0~~\x1b\\",
    b"\x1bP=1s\x1b\\",
    b"\x1bP=2s\x1b\\",
    b"\x1bP",
    b"\x1b_Gf=100;AAAA\x1b\\",
    b"\x1b_other\x1b\\",
    b"\x1bXsos\x1b\\",
    b"\x18",
    b"\x1a",
    b"\x1b",
    b"\x1b\\",
    b"\x1b(0",
    b"\x1bM",
    b"\x07",
];

/// Fragments that are never consumed (forwarded byte-identical).
const FORWARDED: &[&[u8]] = &[
    b"plain text",
    b"\r\n\t\x08",
    "\u{DB}\u{15D}\u{9F90}\u{20AC}\u{1F600}".as_bytes(),
    b"\x9b\x9c\x90\x9d\x9f",
    b"\xC3",
    b"\xE4\xB8",
    b"\x1b[1;31m",
    b"\x1b[?1049h",
    b"\x1b[?25;1000l",
    b"\x1b[?1049$p",
    b"\x1b[14t",
    b"\x1b[18t",
    b"\x1b[>c",
    b"\x1b[38:2::1:2:3m",
    b"\x1b]0;title\x07",
    b"\x1b]2;t\x1b\\",
    b"\x1b]8;;http://x\x1b\\",
    b"\x1b]52;c;aGk=\x07",
    b"\x1b]104\x07",
    b"\x1b]11;?\x07",
    b"\x1b(0",
    b"\x1bM",
    b"\x1b7\x1b8",
    b"\x1b[1;2\x18",
    b"\x07",
];

fn stream(fragments: &'static [&'static [u8]]) -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(
        prop_oneof![
            4 => prop::sample::select(fragments).prop_map(<[u8]>::to_vec),
            1 => prop::collection::vec(any::<u8>(), 0..8),
        ],
        0..40,
    )
    .prop_map(|parts| parts.concat())
}

fn forwarded_stream() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(
        prop::sample::select(FORWARDED).prop_map(<[u8]>::to_vec),
        0..40,
    )
    .prop_map(|parts| parts.concat())
}

proptest! {

    /// Any split of a stream yields identical events and identical forwarded bytes.
    #[test]
    fn split_invariance(input in stream(MIXED), cuts in prop::collection::vec(any::<usize>(), 0..12)) {
        let whole = run_split(&input, &[]);
        let split = run_split(&input, &cuts);
        prop_assert_eq!(whole, split);
    }

    /// Byte-at-a-time feeding is the extreme split.
    #[test]
    fn byte_at_a_time(input in stream(MIXED)) {
        let whole = run_split(&input, &[]);
        let cuts: Vec<usize> = (0..=input.len()).collect();
        prop_assert_eq!(whole, run_split(&input, &cuts));
    }

    /// Non-consumed input is forwarded byte-identical (and split-independent).
    #[test]
    fn non_consumed_is_byte_identical(input in forwarded_stream(), cuts in prop::collection::vec(any::<usize>(), 0..12)) {
        // An incomplete UTF-8 character at the very end waits for more input.
        let held = crate::preparse::incomplete_tail(&input);
        let sent = &input[..input.len() - held];
        let expected = if sent.is_empty() { vec![] } else { vec![Out::Bytes(sent.to_vec())] };
        prop_assert_eq!(run_split(&input, &cuts), expected);
    }

    /// UTF-8 text (any scalar values, including those whose encodings contain 0x80..0x9F)
    /// is never interpreted as C1 controls.
    #[test]
    fn utf8_text_is_never_c1(text in "\\PC*", cuts in prop::collection::vec(any::<usize>(), 0..6)) {
        let bytes = text.as_bytes().to_vec();
        let expected = if bytes.is_empty() { vec![] } else { vec![Out::Bytes(bytes.clone())] };
        prop_assert_eq!(run_split(&bytes, &cuts), expected);
    }

    /// The same text inside a consumed OSC is payload, not a terminator.
    #[test]
    fn utf8_inside_consumed_osc(text in "[^\\x00-\\x1f\\x7f]{0,40}") {
        let input = [b"\x1b]7;file://".as_slice(), text.as_bytes(), b"\x07"].concat();
        let out = run_split(&input, &[]);
        let mut payload = b"file://".to_vec();
        payload.extend_from_slice(text.as_bytes());
        prop_assert_eq!(out, vec![Out::Event(PreEvent::Osc7(payload))]);
    }
}

// ---------- image streams (images on) ----------

fn run_images(input: &[u8], cuts: &[usize]) -> Vec<Out> {
    let mut parser = PreParser::new();
    parser.set_image_streams(true, true, true, 1 << 20);
    let mut sink = Collect::default();
    let mut points: Vec<usize> = cuts.iter().map(|c| c % (input.len() + 1)).collect();
    points.sort_unstable();
    let mut last = 0;
    for p in points {
        parser.feed(&input[last..p], &mut sink);
        last = p;
    }
    parser.feed(&input[last..], &mut sink);
    // Data events are chunked by the feed boundaries: coalesce them.
    let mut merged: Vec<Out> = Vec::new();
    for out in sink.out {
        match (&out, merged.last_mut()) {
            (
                Out::Event(PreEvent::Iterm(ItermEv::Data(d))),
                Some(Out::Event(PreEvent::Iterm(ItermEv::Data(prev)))),
            )
            | (
                Out::Event(PreEvent::Sixel(SixelEv::Data(d))),
                Some(Out::Event(PreEvent::Sixel(SixelEv::Data(prev)))),
            ) => prev.extend_from_slice(d),
            _ => merged.push(out),
        }
    }
    merged
}

/// Whole text fragments (complete UTF-8 characters, encodings with bytes 0x80..0x9F).
const TEXT_FRAGS: &[&[u8]] = &[
    b"plain",
    b"\r\n",
    "\u{DB}\u{15D}\u{9F90}\u{20AC}\u{1F600}".as_bytes(),
    b"\x1b[1;31m",
];

/// Complete image sequences whose payloads carry UTF-8 continuation bytes (0x80..0x9F,
/// including the 8-bit C1 values 0x9B, 0x9C, 0x9D, 0x90, 0x9F).
const IMAGE_FRAGS: &[&[u8]] = &[
    b"\x1b_Ga=T,f=100;QUJD\x9b\x9c\x90\x9d\x9fQUJD\x1b\\",
    b"\x1b_Gi=1,m=1;\xC3\x9C\xE4\xB8\x9C\x1b\\",
    b"\x1bPq#0;2;0;0;0\x9f\x9c\x9b~~-~\x1b\\",
    b"\x1bP7;1q\"1;1;4;6\xC3\x9C~\x1b\\",
    b"\x1b]1337;File=inline=1:QUJD\x9d\x9c\x07",
    b"\x1b]1337;MultipartFile=inline=1\x1b\\",
    b"\x1b]1337;FilePart=QUJD\xE4\xB8\x9C\x07",
    b"\x1b]1337;FileEnd\x07",
];

fn image_stream() -> impl Strategy<Value = (Vec<u8>, Vec<u8>)> {
    prop::collection::vec(
        prop_oneof![
            3 => prop::sample::select(TEXT_FRAGS).prop_map(|f| (f.to_vec(), f.to_vec())),
            2 => prop::sample::select(IMAGE_FRAGS).prop_map(|f| (f.to_vec(), Vec::new())),
        ],
        0..30,
    )
    .prop_map(|parts| {
        let full: Vec<u8> = parts.iter().flat_map(|p| p.0.clone()).collect();
        let text: Vec<u8> = parts.iter().flat_map(|p| p.1.clone()).collect();
        (full, text)
    })
}

fn forwarded(out: &[Out]) -> Vec<u8> {
    out.iter()
        .filter_map(|o| match o {
            Out::Bytes(b) => Some(b.clone()),
            Out::Event(_) => None,
        })
        .flatten()
        .collect()
}

proptest! {
    /// Image payload bytes (UTF-8 continuation bytes, C1 look-alikes) never leak into the
    /// forwarded text and never change it: it equals the forwarded text of the stream
    /// without the image sequences, at any split.
    #[test]
    fn image_payloads_do_not_touch_text((full, text) in image_stream(), cuts in prop::collection::vec(any::<usize>(), 0..12)) {
        let out = run_images(&full, &cuts);
        let expected = run_images(&text, &[]);
        prop_assert_eq!(forwarded(&out), forwarded(&expected));
    }

    /// Streamed image events are split-independent (after merging data chunks).
    #[test]
    fn image_streams_split_invariance((full, _text) in image_stream(), cuts in prop::collection::vec(any::<usize>(), 0..12)) {
        prop_assert_eq!(run_images(&full, &[]), run_images(&full, &cuts));
    }
}

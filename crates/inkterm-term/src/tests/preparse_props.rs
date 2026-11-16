//! T-PRE property tests: split invariance, byte identity of non-consumed input, UTF-8.

use proptest::prelude::*;

use crate::preparse::{PreEvent, PreParser, Sink};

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

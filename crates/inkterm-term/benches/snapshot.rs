//! Snapshot copy cost (SPEC 5.5: under 0.3 ms for a 200x60 grid), T-BENCH.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use inkterm_term::{Snapshot, TermSize, Terminal, TerminalConfig};

/// A full 200x60 screen of mixed content: SGR colours, wide characters, combining marks.
fn filled() -> Terminal {
    let t = Terminal::headless(TermSize::new(60, 200), TerminalConfig::default());
    let mut data = Vec::new();
    for row in 0..60 {
        data.extend_from_slice(format!("\x1b[{};1H", row + 1).as_bytes());
        for col in 0..20 {
            let sgr = (row + col) % 8;
            data.extend_from_slice(format!("\x1b[3{sgr}m").as_bytes());
            data.extend_from_slice("ab中e\u{301}fghi".as_bytes());
            if col % 5 == 0 {
                data.extend_from_slice(b"\x1b[38;2;10;200;30m");
            }
        }
    }
    t.feed(&data);
    t
}

fn bench(c: &mut Criterion) {
    let t = filled();
    let mut snapshot = Snapshot::default();
    // Warm the vectors to their final size (the renderer reuses one snapshot per pane).
    t.snapshot_into(&mut snapshot);
    c.bench_function("snapshot_into 200x60", |b| {
        b.iter(|| {
            black_box(t.snapshot_into(&mut snapshot));
        });
    });
}

/// Parse throughput of plain output (SPEC 9: `cat` >= 40 MB/s end to end).
fn throughput(c: &mut Criterion) {
    let mut data = Vec::new();
    let mut i = 0_u32;
    while data.len() < 4 << 20 {
        data.extend_from_slice(
            format!(
                "{i:08} the quick brown fox jumps over the lazy dog: äöü 中文 \x1b[32mok\x1b[0m\r\n"
            )
            .as_bytes(),
        );
        i += 1;
    }
    let mut group = c.benchmark_group("parse");
    group.throughput(criterion::Throughput::Bytes(data.len() as u64));
    group.sample_size(10);
    group.bench_function("4 MiB mixed lines, 200x60, 10k scrollback", |b| {
        let t = Terminal::headless(TermSize::new(60, 200), TerminalConfig::default());
        b.iter(|| t.feed(black_box(&data)));
    });
    group.finish();
}

criterion_group!(benches, bench, throughput);
criterion_main!(benches);

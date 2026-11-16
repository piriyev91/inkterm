//! T-REF, upstream part: the alacritty ref fixtures (Apache-2.0, `tests/ref/upstream`, see
//! `assets/ASSETS.md`) replayed through the full Inkterm path (pre-parser -> processor ->
//! handler wrapper -> core). The final grid must equal the recorded one exactly.

use std::fs;
use std::path::Path;
use std::time::Instant;

use alacritty_terminal::Grid;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Hyperlink};

use crate::engine::Engine;
use crate::{TermSize, TerminalConfig};

fn replay(dir: &Path) -> Result<(), String> {
    let read = |name: &str| fs::read(dir.join(name)).map_err(|e| format!("{name}: {e}"));
    let recording = read("alacritty.recording")?;
    let size: serde_json::Value =
        serde_json::from_slice(&read("size.json")?).map_err(|e| e.to_string())?;
    let config: serde_json::Value =
        serde_json::from_slice(&read("config.json")?).map_err(|e| e.to_string())?;
    let expected: Grid<Cell> =
        serde_json::from_slice(&read("grid.json")?).map_err(|e| e.to_string())?;
    let field =
        |v: &serde_json::Value, k: &str| v.get(k).and_then(serde_json::Value::as_u64).unwrap_or(0);
    let cols = u16::try_from(field(&size, "columns")).map_err(|e| e.to_string())?;
    let rows = u16::try_from(field(&size, "screen_lines")).map_err(|e| e.to_string())?;
    let history = usize::try_from(field(&config, "history_size")).map_err(|e| e.to_string())?;

    let config = TerminalConfig {
        scrollback: history,
        ..TerminalConfig::default()
    };
    let mut engine = Engine::new(TermSize::new(rows, cols), config);
    let mut out = Vec::new();
    engine.advance(&recording, Instant::now(), &mut out);

    let mut grid = engine.term().grid().clone();
    normalize_anonymous_links(&mut grid);
    // Our history limit carries a headroom (handler.rs); compare at the recorded limit.
    grid.update_history(history);
    grid.initialize_all();
    grid.truncate();
    if grid == expected {
        return Ok(());
    }
    // Indexing a deserialised grid can panic inside the core (its storage is only valid for
    // comparison), so the diff listing is best effort.
    let diffs = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut diffs = Vec::new();
        let hist = i32::try_from(expected.history_size().min(grid.history_size())).unwrap_or(0);
        let lines = i32::try_from(expected.screen_lines().min(grid.screen_lines())).unwrap_or(0);
        for i in -hist..lines {
            for j in 0..expected.columns().min(grid.columns()) {
                let line = Line(i);
                let (a, b) = (&expected[line][Column(j)], &grid[line][Column(j)]);
                if a != b && diffs.len() < 10 {
                    diffs.push(format!("[{i}][{j}] {a:?} => {b:?}"));
                }
            }
        }
        diffs
    }))
    .unwrap_or_default();
    Err(format!(
        "grid differs (lines {} vs {}): {}",
        expected.total_lines(),
        grid.total_lines(),
        diffs.join("; ")
    ))
}

/// Anonymous OSC 8 links get ids from a process-global counter in the core
/// (`<n>_alacritty`), so they depend on what ran before (or in parallel) in this process.
/// Renumbers them 0, 1, ... in counter order, as in a fresh process.
fn normalize_anonymous_links(grid: &mut Grid<Cell>) {
    let hist = i32::try_from(grid.history_size()).unwrap_or(0);
    let lines = i32::try_from(grid.screen_lines()).unwrap_or(0);
    let cols = grid.columns();
    let mut seen = std::collections::BTreeSet::new();
    for line in -hist..lines {
        for j in 0..cols {
            if let Some(link) = grid[Line(line)][Column(j)].hyperlink()
                && let Some(n) = link
                    .id()
                    .strip_suffix("_alacritty")
                    .and_then(|n| n.parse::<u32>().ok())
            {
                seen.insert(n);
            }
        }
    }
    let order: Vec<u32> = seen.into_iter().collect();
    for line in -hist..lines {
        for j in 0..cols {
            let cell = &mut grid[Line(line)][Column(j)];
            let Some(link) = cell.hyperlink() else {
                continue;
            };
            let Some(n) = link
                .id()
                .strip_suffix("_alacritty")
                .and_then(|n| n.parse::<u32>().ok())
            else {
                continue;
            };
            if let Ok(rank) = order.binary_search(&n) {
                let id = format!("{rank}_alacritty");
                cell.set_hyperlink(Some(Hyperlink::new(Some(id), link.uri().to_owned())));
            }
        }
    }
}

#[test]
fn upstream_ref_fixtures() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ref/upstream");
    let mut names: Vec<String> = fs::read_dir(&root)
        .map(|d| {
            d.filter_map(Result::ok)
                .filter(|e| e.path().is_dir())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    assert!(names.len() >= 35, "fixtures missing in {}", root.display());
    let failures: Vec<String> = names
        .iter()
        .filter_map(|name| {
            replay(&root.join(name))
                .err()
                .map(|e| format!("{name}: {e}"))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} of {} failed:\n{}",
        failures.len(),
        names.len(),
        failures.join("\n")
    );
}

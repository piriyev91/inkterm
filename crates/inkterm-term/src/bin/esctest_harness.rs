//! T-ESC harness (SPEC 10): runs esctest2 as the child of a PTY pane at 80x24 through exactly
//! the production path (pre-parser -> processor -> wrapper -> core -> reply write-back), with
//! DECRQCRA answered from the grid (feature `esctest-harness`, never enabled in the app).
//!
//! Usage: `esctest-harness <esctest2 dir> <lists dir> [--write-lists] [--include REGEX]`.
//! Compares the results with `<lists dir>/known-good.txt` (every entry must pass) and
//! `<lists dir>/known-fail.txt` (`name | category | note`); exits 1 on any known-good
//! regression and reports known-fail entries that started passing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use inkterm_term::{PtyOptions, TermEvent, TermSize, Terminal, TerminalConfig};

/// Reason categories of `known-fail.txt` (SPEC 10).
const CATEGORIES: [&str; 4] = [
    "unsupported-report",
    "xterm-specific",
    "core-limitation",
    "not-in-scope",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Pass,
    Fail,
    /// esctest's own known-bug list for xterm, or skipped for VT level.
    NotRun,
}

fn parse_log(log: &str) -> BTreeMap<String, Outcome> {
    let mut out = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in log.lines() {
        if let Some(name) = line.strip_prefix("Run test: ") {
            current = Some(name.trim().to_owned());
            continue;
        }
        let Some(name) = current.as_ref() else {
            continue;
        };
        let outcome = if line == "Passed." {
            Outcome::Pass
        } else if line.starts_with("*** TEST ") && line.ends_with("FAILED:") {
            Outcome::Fail
        } else if line.starts_with("Fails as expected") || line.starts_with("Skipped because") {
            Outcome::NotRun
        } else {
            continue;
        };
        out.insert(name.clone(), outcome);
        current = None;
    }
    out
}

fn read_list(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

fn run_esctest(esctest: &Path, include: &str) -> Result<String, String> {
    let log = std::env::temp_dir().join(format!("inkterm-esctest-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log);
    let script = esctest.join("esctest").join("esctest.py");
    let command = vec![
        "python3".to_owned(),
        script.to_string_lossy().into_owned(),
        "--expected-terminal=xterm".to_owned(),
        "--xterm-checksum=334".to_owned(),
        "--max-vt-level=5".to_owned(),
        "--timeout=0.3".to_owned(),
        "--no-print-logs".to_owned(),
        "--v=2".to_owned(),
        format!("--include={include}"),
        format!("--logfile={}", log.display()),
    ];
    let options = PtyOptions {
        command: Some(command),
        cwd: Some(esctest.join("esctest")),
        ..PtyOptions::default()
    };
    let size = TermSize {
        rows: 24,
        cols: 80,
        cell_width: 8,
        cell_height: 16,
    };
    let pane = Terminal::spawn(size, TerminalConfig::default(), &options, || {})
        .map_err(|e| format!("cannot start esctest2: {e}"))?;
    let start = Instant::now();
    loop {
        for event in pane.take_events() {
            match event {
                TermEvent::ChildExit(_) => {
                    let text = std::fs::read_to_string(&log);
                    let _ = std::fs::remove_file(&log);
                    return text.map_err(|e| {
                        let s = pane.snapshot();
                        let screen: Vec<String> = (0..s.rows).map(|r| s.row_text(r)).collect();
                        format!(
                            "no esctest log {}: {e}\n{}",
                            log.display(),
                            screen.join("\n")
                        )
                    });
                }
                TermEvent::Fault(message) => {
                    let _ = std::fs::remove_file(&log);
                    return Err(format!("pane fault: {message}"));
                }
                _ => {}
            }
        }
        if start.elapsed() > Duration::from_secs(30 * 60) {
            let _ = std::fs::remove_file(&log);
            return Err("esctest2 did not finish within 30 minutes".to_owned());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Compares results with the checked-in lists; prints every problem. Returns `true` if clean.
fn compare(results: &BTreeMap<String, Outcome>, lists: &Path) -> bool {
    let passed: BTreeSet<&String> = results
        .iter()
        .filter(|(_, o)| **o == Outcome::Pass)
        .map(|(n, _)| n)
        .collect();
    let failed: BTreeSet<&String> = results
        .iter()
        .filter(|(_, o)| **o == Outcome::Fail)
        .map(|(n, _)| n)
        .collect();
    let known_good = read_list(&lists.join("known-good.txt"));
    let known_fail: Vec<(String, String)> = read_list(&lists.join("known-fail.txt"))
        .iter()
        .map(|l| {
            let mut parts = l.split('|').map(str::trim);
            (
                parts.next().unwrap_or("").to_owned(),
                parts.next().unwrap_or("").to_owned(),
            )
        })
        .collect();
    let mut ok = true;
    for (name, category) in &known_fail {
        if !CATEGORIES.contains(&category.as_str()) {
            eprintln!("T-ESC: known-fail entry {name} has no valid category ({category})");
            ok = false;
        }
    }
    let in_scope = |name: &str| results.contains_key(name);
    for name in &known_good {
        if !in_scope(name) {
            continue;
        }
        if results.get(name) != Some(&Outcome::Pass) {
            eprintln!("T-ESC REGRESSION: {name} is in known-good.txt but did not pass");
            ok = false;
        }
    }
    for (name, _) in &known_fail {
        if results.get(name) == Some(&Outcome::Pass) {
            println!("T-ESC: {name} now passes - promote it to known-good.txt");
        }
    }
    let listed: BTreeSet<&String> = known_good
        .iter()
        .chain(known_fail.iter().map(|(n, _)| n))
        .collect();
    for name in passed.iter().chain(failed.iter()) {
        if !listed.contains(name) {
            eprintln!("T-ESC: {name} is in neither list");
            ok = false;
        }
    }
    ok
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let positional: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let (Some(esctest), Some(lists)) = (positional.first(), positional.get(1)) else {
        eprintln!(
            "usage: esctest-harness <esctest2 dir> <lists dir> [--write-lists] [--include=REGEX]"
        );
        return ExitCode::from(2);
    };
    let write = args.iter().any(|a| a == "--write-lists");
    let include = args
        .iter()
        .find_map(|a| a.strip_prefix("--include="))
        .unwrap_or(".*")
        .to_owned();
    let esctest = std::fs::canonicalize(esctest).unwrap_or_else(|_| PathBuf::from(esctest));
    let lists = PathBuf::from(lists);
    if !esctest.join("esctest").join("esctest.py").is_file() {
        eprintln!("T-ESC: {} is missing - run 'just setup'", esctest.display());
        return ExitCode::from(1);
    }

    let log = match run_esctest(&esctest, &include) {
        Ok(log) => log,
        Err(e) => {
            eprintln!("T-ESC: {e}");
            return ExitCode::from(1);
        }
    };
    let results = parse_log(&log);
    let passed: BTreeSet<&String> = results
        .iter()
        .filter(|(_, o)| **o == Outcome::Pass)
        .map(|(n, _)| n)
        .collect();
    let failed: BTreeSet<&String> = results
        .iter()
        .filter(|(_, o)| **o == Outcome::Fail)
        .map(|(n, _)| n)
        .collect();
    let not_run = results.values().filter(|o| **o == Outcome::NotRun).count();
    println!(
        "T-ESC: {} tests: {} passed, {} failed, {not_run} not run (esctest known bug or VT level)",
        results.len(),
        passed.len(),
        failed.len()
    );

    if write {
        let good: Vec<&str> = passed.iter().map(|s| s.as_str()).collect();
        let _ = std::fs::write(lists.join("known-good.txt.new"), good.join("\n") + "\n");
        let bad: Vec<String> = failed
            .iter()
            .map(|s| format!("{s} | uncategorized | "))
            .collect();
        let _ = std::fs::write(lists.join("known-fail.txt.new"), bad.join("\n") + "\n");
        println!(
            "T-ESC: wrote known-good.txt.new / known-fail.txt.new in {}",
            lists.display()
        );
        return ExitCode::SUCCESS;
    }

    let ok = compare(&results, &lists);
    if ok {
        println!("T-ESC: ok");
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

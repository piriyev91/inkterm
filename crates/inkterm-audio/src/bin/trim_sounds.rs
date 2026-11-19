//! Cuts the recorded mechanical-pack samples out of the converted source recording
//! (SPEC sound-pack 4, D173). Driven by `tools/sounds/import-mechanical.sh`.
//!
//! * `trim-sounds --demo <dir>` renders the owner listening demo offline (real bank, chooser
//!   and mixer; no device, no speakers).
//! * `trim-sounds --demo <dir>` renders the owner listening demo offline (real bank, chooser
//!   and mixer; no device, no speakers).
//! * `trim-sounds --propose --source <s1.wav> [--out <proposal.toml>]` detects strokes, pairs
//!   ups, assigns classes by measured features and writes a proposed cut list (stdout when
//!   `--out` is missing). Nothing is written to `assets/`.
//! * `trim-sounds --source <s1.wav> --cuts <cuts.toml> --out <dir>` cuts, trims, normalises
//!   and writes `mech_<class>_<down|up>_<n>.wav` into `<dir>`; a cut outside the source or a
//!   file over the length cap fails the run before anything is written.
//!
//! `<s1.wav>` is the mono 16-bit 48 kHz WAV `afconvert` made from the source recording.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use inkterm_audio::{trim, wav};

struct Args {
    propose: bool,
    demo: Option<PathBuf>,
    source: Option<PathBuf>,
    cuts: Option<PathBuf>,
    out: Option<PathBuf>,
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let (mut propose, mut demo, mut source, mut cuts, mut out) = (false, None, None, None, None);
    while let Some(a) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .map(PathBuf::from)
                .ok_or(format!("{name} needs a value"))
        };
        match a.as_str() {
            "--propose" => propose = true,
            "--demo" => demo = Some(value("--demo")?),
            "--source" => source = Some(value("--source")?),
            "--cuts" => cuts = Some(value("--cuts")?),
            "--out" => out = Some(value("--out")?),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(Args {
        propose,
        demo,
        source,
        cuts,
        out,
    })
}

fn load(path: &Path) -> Result<Vec<i16>, String> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{}: not a regular file", path.display()));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let w = wav::decode(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    if w.sample_rate != trim::RATE {
        return Err(format!(
            "{}: {} Hz, expected {} Hz (convert with import-mechanical.sh)",
            path.display(),
            w.sample_rate,
            trim::RATE
        ));
    }
    Ok(w.samples)
}

/// Write through a temp file and rename; an existing target must be a regular file.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let err = |e: std::io::Error| format!("{}: {e}", path.display());
    match std::fs::symlink_metadata(path) {
        Ok(m) if !m.is_file() => {
            return Err(format!(
                "{}: exists and is not a regular file",
                path.display()
            ));
        }
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(err(e)),
    }
    let tmp = path.with_extension("wav.tmp");
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .and_then(|mut f| std::io::Write::write_all(&mut f, bytes))
        .and_then(|()| std::fs::rename(&tmp, path));
    if let Err(e) = written {
        // Leave nothing behind (a stale temp file also makes the next run fail on create_new).
        let _ = std::fs::remove_file(&tmp);
        return Err(err(e));
    }
    Ok(())
}

/// Render the listening demo (no device) into `dir`.
fn write_demo(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for f in inkterm_audio::demo::files() {
        write_atomic(&dir.join(f.name), &f.bytes)?;
        println!("{}\tpeak {:.1} dBFS\t{:.2} s", f.name, f.peak_db, f.seconds);
    }
    Ok(())
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    if let Some(dir) = &args.demo {
        return write_demo(dir);
    }
    let source = args
        .source
        .as_ref()
        .ok_or("--source <converted wav> is required")?;
    let samples = load(source)?;
    if args.propose {
        let p = trim::propose(&samples);
        eprint!("{}", p.summary);
        let name = source
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("source");
        let text = trim::proposal_toml(name, &p);
        match &args.out {
            Some(path) => {
                std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))?;
            }
            None => print!("{text}"),
        }
        return Ok(());
    }
    let cuts_path = args
        .cuts
        .ok_or("--cuts <mechanical-cuts.toml> is required")?;
    let out_dir = args.out.ok_or("--out <dir> is required")?;
    let text =
        std::fs::read_to_string(&cuts_path).map_err(|e| format!("{}: {e}", cuts_path.display()))?;
    let cut_file = trim::parse_cuts(&text)?;
    let rendered = trim::render_cuts(&samples, &cut_file.cuts)?;
    eprintln!(
        "noise floor {:.1} dBFS, expander threshold {:.1} dBFS",
        rendered.floor_db, rendered.threshold_db
    );
    for class in &rendered.missing {
        eprintln!(
            "warning: class {} has no cuts, nothing written for it",
            class.stem()
        );
    }
    for f in &rendered.files {
        let path = out_dir.join(&f.name);
        write_atomic(&path, &f.bytes)?;
        println!(
            "{}\t{}\t{}\t{}\t{:.2}\t{:.1}",
            f.name,
            f.start,
            f.end,
            f.bytes.len(),
            f.pitch,
            f.gain_db
        );
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("trim-sounds: {e}");
            ExitCode::FAILURE
        }
    }
}

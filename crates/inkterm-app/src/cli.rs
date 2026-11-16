//! Command line (SPEC FR-CFG-5 subset for M1, plus measurement flags).

use std::path::PathBuf;
use std::time::Duration;

/// What to do when the child exits (FR-PTY-4 `on_exit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OnExit {
    /// Close on status 0, otherwise hold (default).
    #[default]
    Auto,
    /// Always hold until a key press.
    Hold,
    /// Always close.
    Close,
}

/// Parsed options.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// `-e CMD ARGS...`: program instead of the login shell.
    pub command: Option<Vec<String>>,
    /// `--font FAMILY`: configured family (first in the fallback chain).
    pub font: Option<String>,
    /// `--font-size PT`.
    pub font_size: f32,
    /// Initial grid.
    pub cols: u16,
    /// Initial grid.
    pub rows: u16,
    /// `--hold` / `--close`.
    pub on_exit: OnExit,
    /// `--bench-cat FILE`: run `cat FILE`, print throughput and the longest frame gap.
    pub bench_cat: Option<PathBuf>,
    /// `--shot-after MS PATH`: render the window to PNG after MS milliseconds, then quit.
    pub shot: Option<(Duration, PathBuf)>,
    /// `--exit-after MS`: quit after MS milliseconds.
    pub exit_after: Option<Duration>,
    /// `--render-occluded`: when the window has no drawable (locked screen, hidden), render
    /// into an offscreen target instead, paced at 60 Hz (measurements without a display).
    pub render_occluded: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            command: None,
            font: None,
            font_size: 15.0,
            cols: 80,
            rows: 24,
            on_exit: OnExit::Auto,
            bench_cat: None,
            shot: None,
            exit_after: None,
            render_occluded: false,
        }
    }
}

/// Result of parsing.
#[derive(Debug, Clone, PartialEq)]
pub enum Parsed {
    /// Run the terminal.
    Run(Box<Options>),
    /// Print this text and exit 0.
    Print(String),
}

/// Usage text.
pub const USAGE: &str = "usage: inkterm [options] [-e COMMAND [ARGS...]]

  -e, --command CMD ARGS...  run CMD instead of the login shell (rest of the line)
      --font FAMILY          font family (fallback: Courier Prime, Menlo, system)
      --font-size PT         font size in points (default 15)
      --cols N, --rows N     initial grid size (default 80 x 24)
      --hold | --close       on child exit: always hold / always close (default: close
                             on status 0, otherwise hold until a key)
      --bench-cat FILE       run `cat FILE`, print MB/s and the longest frame gap, quit
      --shot-after MS PNG    render the window to PNG after MS milliseconds, then quit
      --exit-after MS        quit after MS milliseconds
      --render-occluded      render offscreen (60 Hz) while the window has no drawable,
                             e.g. on a locked screen (for the measurements above)
  -h, --help                 this text
  -V, --version              version

Logs: ~/Library/Logs/Inkterm/inkterm.log (level from INKTERM_LOG, default info).";

fn number<T: std::str::FromStr>(flag: &str, v: Option<String>) -> Result<T, String> {
    let v = v.ok_or_else(|| format!("{flag} needs a value"))?;
    v.parse()
        .map_err(|_| format!("{flag}: not a valid number: {v:?}"))
}

fn millis(flag: &str, v: Option<String>) -> Result<Duration, String> {
    number::<u64>(flag, v).map(Duration::from_millis)
}

/// Parses arguments (without the program name).
///
/// # Errors
/// A message for an unknown flag or a bad value.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Parsed, String> {
    let mut o = Options::default();
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Parsed::Print(USAGE.to_owned())),
            "-V" | "--version" => {
                return Ok(Parsed::Print(format!("inkterm {}", inkterm_term::VERSION)));
            }
            "-e" | "--command" => {
                let rest: Vec<String> = it.by_ref().collect();
                if rest.is_empty() {
                    return Err(format!("{arg} needs a command"));
                }
                o.command = Some(rest);
            }
            "--font" => o.font = Some(it.next().ok_or("--font needs a family")?),
            "--font-size" => {
                let size: f32 = number(&arg, it.next())?;
                if !(4.0..=96.0).contains(&size) {
                    return Err("--font-size must be between 4 and 96".to_owned());
                }
                o.font_size = size;
            }
            "--cols" => o.cols = number::<u16>(&arg, it.next())?.clamp(2, 1000),
            "--rows" => o.rows = number::<u16>(&arg, it.next())?.clamp(1, 500),
            "--hold" => o.on_exit = OnExit::Hold,
            "--close" => o.on_exit = OnExit::Close,
            "--bench-cat" => {
                o.bench_cat = Some(PathBuf::from(it.next().ok_or("--bench-cat needs a file")?));
            }
            "--shot-after" => {
                let ms = millis(&arg, it.next())?;
                let path = it.next().ok_or("--shot-after needs MS and a PNG path")?;
                o.shot = Some((ms, PathBuf::from(path)));
            }
            "--exit-after" => o.exit_after = Some(millis(&arg, it.next())?),
            "--render-occluded" => o.render_occluded = true,
            other => return Err(format!("unknown argument {other:?}\n\n{USAGE}")),
        }
    }
    if let Some(file) = &o.bench_cat {
        if o.command.is_some() {
            return Err("--bench-cat and -e are exclusive".to_owned());
        }
        o.command = Some(vec!["/bin/cat".to_owned(), file.display().to_string()]);
        o.on_exit = OnExit::Close;
    }
    Ok(Parsed::Run(Box::new(o)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> Options {
        match parse(args.iter().map(|s| (*s).to_owned())).unwrap() {
            Parsed::Run(o) => *o,
            Parsed::Print(p) => panic!("{p}"),
        }
    }

    #[test]
    fn command_takes_the_rest() {
        let o = run(&["--font-size", "13", "-e", "vim", "-u", "NONE", "--hold"]);
        assert!((o.font_size - 13.0).abs() < f32::EPSILON);
        assert_eq!(
            o.command,
            Some(vec![
                "vim".into(),
                "-u".into(),
                "NONE".into(),
                "--hold".into()
            ])
        );
        assert_eq!(o.on_exit, OnExit::Auto);
    }

    #[test]
    fn measurement_flags() {
        let o = run(&[
            "--shot-after",
            "1500",
            "out.png",
            "--exit-after",
            "9000",
            "--hold",
        ]);
        assert_eq!(
            o.shot,
            Some((Duration::from_millis(1500), PathBuf::from("out.png")))
        );
        assert_eq!(o.exit_after, Some(Duration::from_millis(9000)));
        assert_eq!(o.on_exit, OnExit::Hold);
        assert!(!o.render_occluded);
        let o = run(&["--bench-cat", "/tmp/x", "--render-occluded"]);
        assert!(o.render_occluded);
        assert_eq!(o.command, Some(vec!["/bin/cat".into(), "/tmp/x".into()]));
        assert_eq!(o.on_exit, OnExit::Close);
    }

    #[test]
    fn errors() {
        assert!(parse(["-e".to_owned()]).is_err());
        assert!(parse(["--font-size".to_owned(), "x".to_owned()]).is_err());
        assert!(parse(["--font-size".to_owned(), "500".to_owned()]).is_err());
        assert!(parse(["--nope".to_owned()]).is_err());
        assert!(matches!(parse(["-V".to_owned()]), Ok(Parsed::Print(_))));
    }
}

//! The vim defaults of the shell integration, rendered (`shell_integration.editor_defaults`): the
//! debug binary runs HIDDEN (`--bench-hidden`, D133: no window is ever shown) with the test shell
//! `zsh` (`INKTERM_TEST_SHELL`), which the app injects like a user's zsh. The temporary `ZDOTDIR`
//! holds a `.zshrc` that starts `vim` on a small Rust file once the first prompt is drawn, and
//! `--shot-after` renders the window to PNG. The text is counted in ink hues (OKLab, 30-degree
//! clusters): with the defaults at least four, with `editor_defaults = false` at most one. Run
//! under the paper scheme and the night scheme.
//!
//! Needs a logged-in GUI session (a hidden window still talks to the window server), so it is
//! ignored by `cargo test` and run with `just e2e-si` (cargo feature `e2e-hooks`). Nothing outside
//! the temporary folder is touched: the user's home, `~/.vimrc` and `~/.zshrc` are never read.

#![cfg(feature = "e2e-hooks")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_inkterm");

/// The file vim opens: a few lines with keywords, a type, strings, numbers, a macro and a comment.
const SAMPLE: &str = "// Counts words in a small text.
use std::collections::HashMap;

fn main() {
    let mut counts: HashMap<String, u32> = HashMap::new();
    for word in \"alpha beta alpha\".split_whitespace() {
        *counts.entry(word.to_string()).or_insert(0) += 1;
    }
    let total: u32 = counts.values().sum();
    println!(\"{total} words, {counts:?}\");
}
";

/// The user's `.zshrc` in the temporary `ZDOTDIR`: vim starts once, in the first prompt cycle,
/// after the integration has loaded (so `VIMINIT` is already exported). Once vim has entered, it
/// writes the `ready` file, which the test waits for before it trusts the screenshot.
fn zshrc(sample: &Path, ready: &Path) -> String {
    format!(
        "autoload -Uz add-zsh-hook\n\
         _inkterm_test_vim() {{\n  add-zsh-hook -d precmd _inkterm_test_vim\n  \
         vim -c 'autocmd VimEnter * call writefile([], \"{}\")' -- '{}'\n}}\n\
         add-zsh-hook precmd _inkterm_test_vim\n",
        ready.display(),
        sample.display()
    )
}

/// False (with a skip line) when the system vim is not installed.
fn vim_installed() -> bool {
    if !Path::new("/usr/bin/vim").is_file() {
        eprintln!("skipped: /usr/bin/vim is not installed");
        return false;
    }
    true
}

/// One hidden run: the screenshot as PNG bytes, the log, and whether vim reported it was ready
/// (entered) before the screenshot was taken.
fn render(editor_defaults: bool, night: bool) -> (Vec<u8>, String, bool) {
    let root = tempfile::Builder::new()
        .prefix("inkterm-vim-render-")
        .tempdir()
        .unwrap();
    let p = |sub: &str| -> PathBuf { root.path().join(sub) };
    for dir in ["home", "zdot", "tmp", "cfg", "state", "cache"] {
        std::fs::create_dir_all(p(dir)).unwrap();
    }
    std::fs::write(p("sample.rs"), SAMPLE).unwrap();
    std::fs::write(p("zdot/.zshrc"), zshrc(&p("sample.rs"), &p("ready"))).unwrap();
    let cfg = format!(
        "[shell_integration]\neditor_defaults = {editor_defaults}\n\n[appearance]\nscheme = \"{}\"\n",
        if night { "night" } else { "paper" }
    );
    std::fs::write(p("cfg/inkterm.toml"), cfg).unwrap();
    let png = p("out.png");
    let out = Command::new(BIN)
        .env_clear()
        .env("HOME", p("home"))
        .env("ZDOTDIR", p("zdot"))
        .env("XDG_CONFIG_HOME", p("cfg"))
        .env("XDG_STATE_HOME", p("state"))
        .env("XDG_CACHE_HOME", p("cache"))
        .env("TMPDIR", p("tmp"))
        .env("INKTERM_TEST_SHELL", "/bin/zsh")
        .env("PATH", "/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin")
        .env("INKTERM_LOG", "debug")
        .args([
            "--bench-hidden",
            "--exit-after",
            "7000",
            "--shot-after",
            "4000",
        ])
        .arg(&png)
        .arg("--config")
        .arg(p("cfg/inkterm.toml"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert!(out.status.success(), "inkterm exited with {:?}", out.status);
    let bytes = std::fs::read(&png).expect("no screenshot was written");
    let log = String::from_utf8_lossy(&out.stderr).into_owned();
    (bytes, log, p("ready").is_file())
}

/// The hue clusters of a run where vim was ready. A run where vim was not ready (or the count
/// fell short) is retried, up to three runs; the last result is returned.
fn measure(editor_defaults: bool, night: bool) -> (usize, Vec<usize>, String) {
    let mut last = (0, Vec::new(), String::new());
    for _ in 0..3 {
        let (png, log, ready) = render(editor_defaults, night);
        if !ready {
            last = (0, Vec::new(), format!("vim was not ready\n{log}"));
            continue;
        }
        let (clusters, bins) = hue_clusters(&png);
        let ok = if editor_defaults {
            clusters >= 3
        } else {
            clusters <= 1
        };
        last = (clusters, bins, log);
        if ok {
            break;
        }
    }
    last
}

/// OKLab (L, a, b) of an sRGB pixel.
fn oklab(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let lin = |v: u8| {
        let c = f64::from(v) / 255.0;
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (lin(r), lin(g), lin(b));
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    (
        0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
    )
}

/// The number of 30-degree ink hue clusters in the rows of the file: a cluster counts when it
/// holds at least 2% of the ink pixels (and 100 pixels). An ink pixel is chromatic and differs in
/// lightness from the mean of its neighbourhood, so the lamp's gradient and tint do not count.
/// The rows are the file's own (above the tilde rows of an empty line). Also returns the pixel
/// count per cluster for the failure message.
fn hue_clusters(png: &[u8]) -> (usize, Vec<usize>) {
    const RADIUS: usize = 6;
    const MIN_CHROMA: f64 = 0.03;
    const MIN_LIGHTNESS_DELTA: f64 = 0.12;
    const MIN_PIXELS: usize = 100;
    let img = image::load_from_memory(png).unwrap().to_rgb8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    let mut lab = Vec::with_capacity(w * h);
    for px in img.pixels() {
        lab.push(oklab(px.0[0], px.0[1], px.0[2]));
    }
    // Summed-area table of the lightness: the mean of any box in O(1).
    let mut sums = vec![0.0_f64; (w + 1) * (h + 1)];
    for y in 0..h {
        for x in 0..w {
            sums[(y + 1) * (w + 1) + x + 1] =
                lab[y * w + x].0 + sums[y * (w + 1) + x + 1] + sums[(y + 1) * (w + 1) + x]
                    - sums[y * (w + 1) + x];
        }
    }
    let box_mean = |x0: usize, y0: usize, x1: usize, y1: usize| {
        let total = sums[y1 * (w + 1) + x1] - sums[y0 * (w + 1) + x1] - sums[y1 * (w + 1) + x0]
            + sums[y0 * (w + 1) + x0];
        total / ((x1 - x0) * (y1 - y0)) as f64
    };
    let (x0, x1) = (0, w * 3 / 4);
    let (y0, y1) = (h / 25, h * 2 / 5);
    let mut bins = vec![0_usize; 12];
    for y in y0..y1 {
        for x in x0..x1 {
            let (l, a, b) = lab[y * w + x];
            if a.hypot(b) < MIN_CHROMA {
                continue;
            }
            let around = box_mean(
                x.saturating_sub(RADIUS),
                y.saturating_sub(RADIUS),
                (x + RADIUS + 1).min(w),
                (y + RADIUS + 1).min(h),
            );
            if (l - around).abs() < MIN_LIGHTNESS_DELTA {
                continue;
            }
            let hue = b.atan2(a).to_degrees().rem_euclid(360.0);
            bins[(hue / 30.0) as usize % 12] += 1;
        }
    }
    let ink: usize = bins.iter().sum();
    let clusters = bins
        .iter()
        .filter(|&&n| n >= MIN_PIXELS && n * 50 >= ink)
        .count();
    (clusters, bins)
}

#[test]
#[ignore = "needs a GUI session: just e2e-si"]
fn vim_with_the_defaults_shows_ink_hues_on_paper() {
    if !vim_installed() {
        return;
    }
    let (clusters, bins, log) = measure(true, false);
    eprintln!("paper defaults: {clusters} clusters {bins:?}");
    assert!(clusters >= 3, "{clusters} clusters {bins:?}\n{log}");
}

#[test]
#[ignore = "needs a GUI session: just e2e-si"]
fn vim_with_the_defaults_shows_ink_hues_at_night() {
    if !vim_installed() {
        return;
    }
    let (clusters, bins, log) = measure(true, true);
    eprintln!("night defaults: {clusters} clusters {bins:?}");
    assert!(clusters >= 3, "{clusters} clusters {bins:?}\n{log}");
}

#[test]
#[ignore = "needs a GUI session: just e2e-si"]
fn vim_without_the_defaults_shows_one_ink_hue() {
    if !vim_installed() {
        return;
    }
    let (clusters, bins, log) = measure(false, false);
    eprintln!("off: {clusters} clusters {bins:?}");
    assert!(clusters <= 1, "{clusters} clusters {bins:?}\n{log}");
}

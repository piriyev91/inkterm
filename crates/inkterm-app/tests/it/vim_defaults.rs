//! The vim defaults of the shell integration (`shell_integration.editor_defaults`): the bundled
//! `assets/shell-integration/vim/vimrc` and its colour scheme, run by the system vim in an
//! isolated environment (`env -i`, a temporary `HOME`, `XDG_CONFIG_HOME` and `TMPDIR`). The
//! user's own `~/.vimrc` and `~/.vim` are never read or written. Without `/usr/bin/vim` every
//! test skips with a visible `skipped:` line (run with `--nocapture`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const VIM: &str = "/usr/bin/vim";

/// The bundled vimrc, in the shipped folder of the integration.
fn bundled_vimrc() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/shell-integration/vim/vimrc")
}

/// False (with a skip line) when the system vim is not installed.
fn vim_installed() -> bool {
    if !Path::new(VIM).is_file() {
        eprintln!("skipped: {VIM} is not installed");
        return false;
    }
    true
}

/// A temporary home with no vimrc, used as `HOME`, `XDG_CONFIG_HOME` and `TMPDIR`.
fn isolated_home() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("inkterm-vim-")
        .tempdir()
        .unwrap()
}

/// vim with an empty environment apart from the isolated folders and an optional scheme.
fn isolated_vim(home: &Path, scheme: Option<&str>) -> Command {
    let mut cmd = Command::new(VIM);
    cmd.env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("TMPDIR", home)
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::null());
    if let Some(scheme) = scheme {
        cmd.env("INKTERM_SCHEME", scheme);
    }
    cmd
}

/// Runs `vim -Nu NONE -es` that sources `source_line` and prints `echo` into `out`, and returns
/// what it wrote.
fn echo_after(home: &Path, scheme: Option<&str>, source_line: &str, echo: &str) -> String {
    let out = home.join("out.txt");
    let status = isolated_vim(home, scheme)
        .args(["-Nu", "NONE", "-es"])
        .args(["-c", source_line])
        .args(["-c", &format!("redir! > {}", out.display())])
        .args(["-c", echo])
        .args(["-c", "redir END", "-c", "qa!"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "vim exited with {status}");
    std::fs::read_to_string(&out).unwrap().trim().to_owned()
}

fn source_bundled() -> String {
    format!("source {}", bundled_vimrc().display())
}

/// The bundled vimrc turns on syntax and uses the light background and the Inkterm scheme for the
/// paper scheme, the dark background for the night scheme.
#[test]
fn bundled_vimrc_sets_syntax_background_and_the_inkterm_scheme() {
    if !vim_installed() {
        return;
    }
    let home = isolated_home();
    let echo = "echo exists(\"g:syntax_on\") g:colors_name &background";
    assert_eq!(
        echo_after(home.path(), None, &source_bundled(), echo),
        "1 inkterm light"
    );
    assert_eq!(
        echo_after(home.path(), Some("paper"), &source_bundled(), echo),
        "1 inkterm light"
    );
    assert_eq!(
        echo_after(home.path(), Some("night"), &source_bundled(), echo),
        "1 inkterm dark"
    );
}

/// The `VIMINIT` the shell integration exports for `vimrc`: the path in a vim string literal (each
/// `'` doubled), read by `fnameescape()` so that any character is a safe file name.
fn viminit_for(vimrc: &Path) -> String {
    format!(
        "execute 'source ' . fnameescape('{}')",
        vimrc.display().to_string().replace('\'', "''")
    )
}

/// vim started with `viminit` as `VIMINIT`, non-silent (`-es` skips it), stdin from /dev/null,
/// and the scheme state it printed.
fn viminit_run(home: &Path, viminit: &str, scheme: Option<&str>) -> String {
    let out = home.join("viminit-out.txt");
    let status = isolated_vim(home, scheme)
        .env("VIMINIT", viminit)
        .env("TERM", "xterm-256color")
        .args(["-c", &format!("redir! > {}", out.display())])
        .args([
            "-c",
            "echo exists(\"g:syntax_on\") g:colors_name &background",
        ])
        .args(["-c", "redir END", "-c", "qa!"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "vim exited with {status}");
    std::fs::read_to_string(&out).unwrap().trim().to_owned()
}

/// The same through `VIMINIT`, as the shell exports it.
#[test]
fn viminit_loads_the_bundled_vimrc() {
    if !vim_installed() {
        return;
    }
    let home = isolated_home();
    assert_eq!(
        viminit_run(home.path(), &viminit_for(&bundled_vimrc()), Some("night")),
        "1 inkterm dark"
    );
}

/// A folder with every character that is special to vim's command line and file names (a pipe, a
/// hash, a percent sign, a double quote, a dollar sign, a backtick, a single quote and a space)
/// loads the bundled vimrc and its colour scheme.
#[test]
fn viminit_loads_the_bundled_vimrc_from_a_special_folder() {
    if !vim_installed() {
        return;
    }
    let home = isolated_home();
    let dir = home.path().join("a b|c#d%e\"f$g`h'i").join("vim");
    std::fs::create_dir_all(dir.join("colors")).unwrap();
    std::fs::copy(bundled_vimrc(), dir.join("vimrc")).unwrap();
    std::fs::copy(
        bundled_vimrc().with_file_name("colors").join("inkterm.vim"),
        dir.join("colors/inkterm.vim"),
    )
    .unwrap();
    assert_eq!(
        viminit_run(home.path(), &viminit_for(&dir.join("vimrc")), None),
        "1 inkterm light"
    );
}

/// A user vimrc created after the shell started wins: it is sourced, the bundled defaults stop
/// (no colour scheme is set).
#[test]
fn a_user_vimrc_created_later_wins_over_the_bundled_defaults() {
    if !vim_installed() {
        return;
    }
    let home = isolated_home();
    std::fs::write(home.path().join(".vimrc"), "let g:user_rc = 1\n").unwrap();
    let echo = "echo g:user_rc exists(\"g:colors_name\")";
    assert_eq!(
        echo_after(home.path(), None, &source_bundled(), echo),
        "1 0"
    );
}

/// Body-text groups of `colors/inkterm.vim`: each must reach 4.5:1 with its background.
const BODY_GROUPS: &[&str] = &[
    "Normal",
    "Comment",
    "Constant",
    "String",
    "Character",
    "Number",
    "Boolean",
    "Float",
    "Identifier",
    "Function",
    "Statement",
    "Conditional",
    "Repeat",
    "Operator",
    "Keyword",
    "Exception",
    "PreProc",
    "Include",
    "Define",
    "Macro",
    "Type",
    "StorageClass",
    "Structure",
    "Typedef",
    "Special",
    "SpecialChar",
    "Delimiter",
    "Tag",
];

/// The `ctermfg` of each group of the colour file in one background branch: `grey` is the value of
/// `s:grey` there (the file's `execute 'hi X ctermfg=' . s:grey` lines). `None` = `NONE`.
fn ctermfg_by_group(grey: u8) -> std::collections::HashMap<String, Option<u8>> {
    let text =
        std::fs::read_to_string(bundled_vimrc().with_file_name("colors").join("inkterm.vim"))
            .unwrap();
    let mut map = std::collections::HashMap::new();
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.first() == Some(&"hi") && words.len() > 1 {
            let fg = words.iter().find_map(|w| w.strip_prefix("ctermfg="));
            if let Some(fg) = fg {
                let value = if fg == "NONE" {
                    None
                } else {
                    Some(fg.parse::<u8>().expect("ctermfg index"))
                };
                map.insert(words[1].to_owned(), value);
            }
        } else if words.first() == Some(&"execute") && words.get(1) == Some(&"'hi") {
            // execute 'hi NAME ctermfg=' . s:grey
            assert_eq!(words.get(4), Some(&"."), "unexpected execute line: {line}");
            map.insert(words[2].to_owned(), Some(grey));
        }
    }
    map
}

/// WCAG relative luminance of an sRGB `0xRRGGBB`.
fn luminance(hex: u32) -> f64 {
    let lin = |v: u32| {
        let c = f64::from(v) / 255.0;
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin((hex >> 16) & 255) + 0.7152 * lin((hex >> 8) & 255) + 0.0722 * lin(hex & 255)
}

/// WCAG contrast ratio of two relative luminances.
fn contrast(a: f64, b: f64) -> f64 {
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}

/// Checks every body group of one branch against each background, with the ink luminance scaled by
/// `lamp` (the lamp lights the night ink linearly, `ink.rgb * lit`; 1.0 on paper). Returns the
/// failures as text, and prints the contrast of each group.
fn body_contrast_failures(
    groups: &std::collections::HashMap<String, Option<u8>>,
    ink: &dyn Fn(Option<u8>) -> u32,
    backgrounds: &[(&str, u32, f64)],
) -> Vec<String> {
    let mut failures = Vec::new();
    for name in BODY_GROUPS {
        let index = *groups
            .get(*name)
            .unwrap_or_else(|| panic!("{name} is not in the colour file"));
        for (label, background, lamp) in backgrounds {
            let ratio = contrast(luminance(ink(index)) * lamp, luminance(*background));
            eprintln!("{name:<14} {label:<22} {ratio:.2}:1");
            if ratio < 4.5 {
                failures.push(format!("{name} on {label}: {ratio:.2}:1"));
            }
        }
    }
    failures
}

/// The night scheme (dark branch, `s:grey` = 7): body text reaches 4.5:1 at the lamp centre and at
/// the mid falloff of the default night paper (`docs/specs/night-scheme.md`, 1.2). The ink is the
/// night ink palette, lit by the lamp.
#[test]
fn body_groups_reach_4_5_on_the_night_paper() {
    use inkterm_render::model::look::NIGHT_INK;
    use inkterm_render::model::palette::NIGHT_INK_PALETTE;
    let groups = ctermfg_by_group(7);
    let ink = |i: Option<u8>| match i {
        None => NIGHT_INK,
        Some(n) => NIGHT_INK_PALETTE[usize::from(n)],
    };
    let failures = body_contrast_failures(
        &groups,
        &ink,
        &[
            ("night centre #423B39 (L 1.044)", 0x42_3B_39, 1.044),
            ("night mid #2C2725 (L 0.704)", 0x2C_27_25, 0.704),
        ],
    );
    assert!(failures.is_empty(), "below 4.5:1: {failures:?}");
}

/// The paper scheme (light branch, `s:grey` = 8): body text reaches 4.5:1 on the paper colour and
/// at the lamp centre of the paper (`docs/specs/night-scheme.md`, 1.2 table, paper column).
#[test]
fn body_groups_reach_4_5_on_the_paper() {
    use inkterm_render::model::palette::INK_PALETTE;
    let groups = ctermfg_by_group(8);
    let ink = |i: Option<u8>| match i {
        None => INK_PALETTE[0],
        Some(n) => INK_PALETTE[usize::from(n)],
    };
    let failures = body_contrast_failures(
        &groups,
        &ink,
        &[
            ("paper #EADBD0", 0xEA_DB_D0, 1.0),
            ("paper lamp centre #E9C7B7", 0xE9_C7_B7, 1.0),
        ],
    );
    assert!(failures.is_empty(), "below 4.5:1: {failures:?}");
}

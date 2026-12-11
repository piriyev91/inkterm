//! The sidebar gallery (T-SB-E2E, the render approval of WP-SB5): the real binary runs HIDDEN
//! (`--bench-hidden`, D133) with the test shell `zsh`, creates five tabs through the setup actions,
//! and the gallery hook (`INKTERM_SIDEBAR_E2E`, `src/win/sidebar_e2e.rs`) scripts two workspaces
//! with synthetic names and the states of FR-SB-7. `--shot-after` renders the window to PNG.
//!
//! Needs a logged-in GUI session (a hidden window still talks to the window server), so it is
//! ignored by `cargo test`. Run it with `INKTERM_GALLERY_DIR` set to an existing folder:
//!
//! ```text
//! INKTERM_GALLERY_DIR=/path/to/out cargo test -p inkterm-app --features e2e-hooks \
//!     --test sidebar_gallery_e2e -- --ignored --nocapture
//! ```
//!
//! Every run uses a temporary HOME, XDG folders and TMPDIR; the user's files are never read.

#![cfg(feature = "e2e-hooks")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_inkterm");

/// One gallery picture: the file name, the scheme, the pointer state and the window's columns
/// (`None` keeps the default width).
struct Shot {
    name: &'static str,
    scheme: &'static str,
    pointer: &'static str,
    cols: Option<&'static str>,
    /// Tabs created beyond the five of the scripted set; the last one is shown.
    extra_tabs: usize,
}

const SHOTS: &[Shot] = &[
    Shot {
        name: "paper-rows",
        scheme: "paper",
        pointer: "rows",
        cols: None,
        extra_tabs: 0,
    },
    Shot {
        name: "paper-hover",
        scheme: "paper",
        pointer: "hover",
        cols: None,
        extra_tabs: 0,
    },
    Shot {
        name: "paper-narrow",
        scheme: "paper",
        pointer: "rows",
        cols: Some("50"),
        extra_tabs: 0,
    },
    Shot {
        name: "night-rows",
        scheme: "night",
        pointer: "rows",
        cols: None,
        extra_tabs: 0,
    },
    Shot {
        name: "night-hover",
        scheme: "night",
        pointer: "hover",
        cols: None,
        extra_tabs: 0,
    },
    Shot {
        name: "night-narrow",
        scheme: "night",
        pointer: "rows",
        cols: Some("50"),
        extra_tabs: 0,
    },
    Shot {
        name: "paper-chips",
        scheme: "paper",
        pointer: "chips",
        cols: None,
        extra_tabs: 0,
    },
    Shot {
        name: "night-chips",
        scheme: "night",
        pointer: "chips",
        cols: None,
        extra_tabs: 0,
    },
    Shot {
        name: "night-many-narrow",
        scheme: "night",
        pointer: "rows",
        cols: Some("50"),
        extra_tabs: 15,
    },
];

/// The setup actions: five tabs with one split, then `extra` more tabs.
fn setup_actions(extra: usize) -> String {
    let mut list = String::from("new_tab,split_right,new_tab,new_tab,new_tab");
    for _ in 0..extra {
        list.push_str(",new_tab");
    }
    list
}

/// Renders one shot into `out` and returns the PNG's bytes.
fn render(shot: &Shot, out: &Path) -> Vec<u8> {
    let root = tempfile::Builder::new()
        .prefix("inkterm-gallery")
        .tempdir()
        .unwrap();
    let p = |name: &str| root.path().join(name);
    for dir in ["home", "zdot", "cfg", "state", "cache", "tmp", "gallery"] {
        std::fs::create_dir_all(p(dir)).unwrap();
    }
    // The shell starts with no user configuration and a neutral prompt, so no real user name,
    // host or path reaches the picture.
    std::fs::write(p("zdot/.zshrc"), "PROMPT='$ '\n").unwrap();
    std::fs::write(
        p("cfg/inkterm.toml"),
        format!("[appearance]\nscheme = \"{}\"\n", shot.scheme),
    )
    .unwrap();
    let png = out.join(format!("{}.png", shot.name));
    let mut cmd = Command::new(BIN);
    let work = p("gallery");
    cmd.current_dir(&work)
        .env_clear()
        .env("HOME", p("home"))
        .env("ZDOTDIR", p("zdot"))
        .env("XDG_CONFIG_HOME", p("cfg"))
        .env("XDG_STATE_HOME", p("state"))
        .env("XDG_CACHE_HOME", p("cache"))
        .env("TMPDIR", p("tmp"))
        .env("INKTERM_TEST_SHELL", "/bin/zsh")
        .env("PATH", "/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin")
        .env("INKTERM_SETUP_ACTIONS", setup_actions(shot.extra_tabs))
        .env("INKTERM_SIDEBAR_E2E", shot.pointer)
        .args([
            "--bench-hidden",
            "--exit-after",
            "7000",
            "--shot-after",
            "4000",
        ])
        .arg(&png)
        .arg("--config")
        .arg(p("cfg/inkterm.toml"));
    if let Some(cols) = shot.cols {
        cmd.args(["--cols", cols]);
    }
    let output = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}: inkterm exited with {:?}",
        shot.name,
        output.status
    );
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(
        !log.contains("sidebar e2e:"),
        "{}: the gallery hook refused:\n{log}",
        shot.name
    );
    std::fs::read(&png).expect("no screenshot was written")
}

#[test]
#[ignore = "needs a logged-in GUI session and INKTERM_GALLERY_DIR; run by hand (see module docs)"]
fn sidebar_render_gallery() {
    let dir =
        PathBuf::from(std::env::var_os("INKTERM_GALLERY_DIR").expect("set INKTERM_GALLERY_DIR"));
    std::fs::create_dir_all(&dir).unwrap();
    for shot in SHOTS {
        let bytes = render(shot, &dir);
        assert!(
            bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            "{}: not a PNG",
            shot.name
        );
        println!("wrote {}", dir.join(format!("{}.png", shot.name)).display());
    }
}

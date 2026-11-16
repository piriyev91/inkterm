//! Static sample shell session for the look prototype: prompt, `ls -la`, `git log` colours,
//! ANSI colours, 256-colour and truecolor, washes, box drawing and block elements.

use inkterm_render::model::palette::TermColor;
use inkterm_render::scene::{Cell, Screen, attr};

#[derive(Clone, Copy)]
struct Sty {
    fg: TermColor,
    bg: TermColor,
    attrs: u16,
}

const PLAIN: Sty = Sty {
    fg: TermColor::Default,
    bg: TermColor::Default,
    attrs: 0,
};

const fn fg(i: u8) -> Sty {
    Sty {
        fg: TermColor::Indexed(i),
        bg: TermColor::Default,
        attrs: 0,
    }
}

const fn bold(i: u8) -> Sty {
    Sty {
        fg: TermColor::Indexed(i),
        bg: TermColor::Default,
        attrs: attr::BOLD,
    }
}

type Line = Vec<(String, Sty)>;

fn prompt(cmd: &str) -> Line {
    vec![
        ("ink@inkwell".to_owned(), bold(2)),
        (" ".to_owned(), PLAIN),
        ("~/src/inkterm".to_owned(), bold(4)),
        (" (".to_owned(), PLAIN),
        ("main".to_owned(), fg(5)),
        (") $ ".to_owned(), PLAIN),
        (cmd.to_owned(), PLAIN),
    ]
}

fn text(s: &str) -> Line {
    vec![(s.to_owned(), PLAIN)]
}

fn ls_row(perm: &str, size: &str, date: &str, name: &str, dir: bool) -> Line {
    vec![
        (format!("{perm}  1 ink  staff  {size:>6} {date} "), PLAIN),
        (name.to_owned(), if dir { bold(4) } else { PLAIN }),
    ]
}

#[allow(
    clippy::too_many_lines,
    reason = "one flat list of sample lines reads best"
)]
fn lines() -> Vec<Line> {
    let mut v: Vec<Line> = vec![
        text("Last login: Mon Nov 16 09:12:44 on ttys002"),
        prompt("ls -la"),
        text("total 96"),
    ];
    v.push(ls_row("drwxr-xr-x", "384", "Nov 16 09:10", ".", true));
    v.push(ls_row("drwxr-xr-x", "256", "Nov 12 18:02", "..", true));
    v.push(ls_row(
        "-rw-r--r--",
        "24",
        "Nov 16 08:41",
        ".gitignore",
        false,
    ));
    v.push(ls_row(
        "-rw-r--r--",
        "2210",
        "Nov 16 09:02",
        "Cargo.toml",
        false,
    ));
    v.push(ls_row("drwxr-xr-x", "192", "Nov 16 09:05", "crates", true));
    v.push(ls_row("drwxr-xr-x", "160", "Nov 16 09:06", "docs", true));
    v.push(ls_row(
        "-rw-r--r--",
        "1043",
        "Nov 16 09:07",
        "justfile",
        false,
    ));
    v.push(vec![
        (
            "-rwxr-xr-x  1 ink  staff    4096 Nov 16 09:08 ".to_owned(),
            PLAIN,
        ),
        ("render.sh".to_owned(), bold(2)),
    ]);
    v.push(prompt("git log --oneline --graph -5"));
    let commits = [
        (
            "3f2a91c",
            Some("(HEAD -> main, origin/main)"),
            "feat(render): lamp field and ink-state map",
        ),
        (
            "9b0e7d4",
            None,
            "feat(render): glyph atlas with ink perturbation",
        ),
        (
            "51cc0a2",
            Some("(tag: m0-start)"),
            "chore: workspace scaffold and deny config",
        ),
        ("e8d4f19", None, "docs: stack verification and core audit"),
        ("07ab3e5", None, "Initial commit"),
    ];
    for (hash, refs, msg) in commits {
        let mut l = vec![("* ".to_owned(), fg(1)), (hash.to_owned(), fg(3))];
        if let Some(r) = refs {
            l.push((" ".to_owned(), PLAIN));
            l.push((r.to_owned(), bold(6)));
        }
        l.push((format!(" {msg}"), PLAIN));
        v.push(l);
    }
    v.push(prompt("cargo test -p inkterm-render"));
    v.push(vec![
        ("   Compiling".to_owned(), bold(2)),
        (
            " inkterm-render v0.1.0 (crates/inkterm-render)".to_owned(),
            PLAIN,
        ),
    ]);
    v.push(vec![
        ("warning".to_owned(), bold(3)),
        (
            ": unused variable: `scale`".to_owned(),
            Sty {
                attrs: attr::BOLD,
                ..PLAIN
            },
        ),
    ]);
    v.push(vec![
        (
            "test model::lamp::origin_is_brightest_point ... ".to_owned(),
            PLAIN,
        ),
        ("ok".to_owned(), fg(2)),
        ("   test seed::stable ... ".to_owned(), PLAIN),
        (
            "FAILED".to_owned(),
            Sty {
                fg: TermColor::Indexed(15),
                bg: TermColor::Indexed(1),
                attrs: attr::BOLD,
            },
        ),
    ]);
    v.push(vec![
        ("test result: ".to_owned(), PLAIN),
        ("ok".to_owned(), fg(2)),
        (". 24 passed; 0 failed; ".to_owned(), PLAIN),
        (
            "1 ignored".to_owned(),
            Sty {
                attrs: attr::FAINT,
                ..PLAIN
            },
        ),
        ("; finished in 0.27s  ".to_owned(), PLAIN),
        (
            "see docs/TESTING.md".to_owned(),
            Sty {
                fg: TermColor::Indexed(4),
                bg: TermColor::Default,
                attrs: attr::UNDERLINE,
            },
        ),
    ]);
    v.push(text("\u{250C}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{252C}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{252C}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2510}  palette  0-7  8-15"));
    let mut pal_a = text("\u{2502} style    \u{2502} density \u{2502} bleed  \u{2502}  ");
    let mut pal_b = text(
        "\u{251C}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{253C}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{253C}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2524}  ",
    );
    for i in 0..8u8 {
        pal_a.push(("\u{2588}\u{2588}".to_owned(), fg(i)));
        pal_b.push(("\u{2588}\u{2588}".to_owned(), fg(i + 8)));
    }
    v.push(pal_a);
    v.push(pal_b);
    let mut row_c = text("\u{2502} seasoned \u{2502} 0.90    \u{2502} 0.50   \u{2502}  ");
    for i in 0..16u8 {
        row_c.push(("\u{2580}".to_owned(), fg(196 + i * 2)));
    }
    row_c.push(("  ".to_owned(), PLAIN));
    for i in 0..12u8 {
        let t = i * 20;
        row_c.push((
            "\u{2588}".to_owned(),
            Sty {
                fg: TermColor::Rgb(255 - t, 80 + t / 2, t),
                bg: TermColor::Default,
                attrs: 0,
            },
        ));
    }
    v.push(row_c);
    let mut row_d = text(
        "\u{2514}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2534}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2534}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2518}  ",
    );
    row_d.push(("\u{2581}\u{2582}\u{2583}\u{2584}\u{2585}\u{2586}\u{2587}\u{2588} \u{2591}\u{2592}\u{2593} ".to_owned(), fg(4)));
    row_d.push((
        " highlight ".to_owned(),
        Sty {
            fg: TermColor::Default,
            bg: TermColor::Indexed(3),
            attrs: 0,
        },
    ));
    row_d.push((" ".to_owned(), PLAIN));
    row_d.push((
        " reverse ".to_owned(),
        Sty {
            attrs: attr::REVERSE,
            ..PLAIN
        },
    ));
    v.push(row_d);
    v.push(vec![
        ("error[E0308]".to_owned(), bold(1)),
        (
            ": mismatched types ".to_owned(),
            Sty {
                attrs: attr::BOLD,
                ..PLAIN
            },
        ),
        ("--> ".to_owned(), bold(4)),
        ("src/gpu.rs:419:32 ".to_owned(), PLAIN),
        (
            "(italic note: wrap the expression in Some)".to_owned(),
            Sty {
                attrs: attr::ITALIC,
                ..fg(8)
            },
        ),
    ]);
    v.push(prompt(""));
    v
}

/// Builds the screen: the session is bottom-anchored like a terminal; the cursor defaults to
/// the end of the last prompt.
pub fn build(cols: u32, rows: u32, title: Option<&str>) -> Screen {
    let mut screen = Screen::new(cols, rows);
    let all = lines();
    let skip = all.len().saturating_sub(rows as usize);
    let mut shown = all[skip..].to_vec();
    if let (Some(t), Some(first)) = (title, shown.first_mut()) {
        *first = vec![(t.to_owned(), bold(0))];
    }
    let top = rows as usize - shown.len();
    let mut cursor = (0, 0);
    for (i, line) in shown.iter().enumerate() {
        let row = (top + i) as u32;
        let mut col = 0u32;
        for (s, st) in line {
            for ch in s.chars() {
                if let Some(c) = screen.get_mut(col, row) {
                    *c = Cell {
                        ch,
                        fg: st.fg,
                        bg: st.bg,
                        attrs: st.attrs,
                    };
                }
                col += 1;
            }
        }
        cursor = (col.min(cols - 1), row);
    }
    screen.first_line_id = 1000 + skip as u64;
    screen.cursor.col = cursor.0;
    screen.cursor.row = cursor.1;
    screen
}

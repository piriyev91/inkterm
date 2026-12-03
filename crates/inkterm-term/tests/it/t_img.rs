//! T-IMG (WP7): the image protocols wired into the terminal engine: placement at the stream
//! position, cursor rules, replies, delete, erase, scroll, alternate screen, reflow, memory
//! eviction, the disabled path and the "placements never outlive their cells" property.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use std::io::Cursor;
use std::time::Duration;

use inkterm_term::images::ImageLimits;
use inkterm_term::{
    ImageConfig, ImagePlacement, Scroll, Snapshot, TermEvent, TermSize, Terminal, TerminalConfig,
};
use proptest::prelude::*;

const CELL_W: u32 = 8;
const CELL_H: u32 = 16;

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(w, h, image::Rgba([200, 100, 50, 255]));
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// Kitty APC with a PNG of `w` x `h` pixels (16 x 32 = 2 x 2 cells).
fn kitty(ctl: &str, w: u32, h: u32) -> Vec<u8> {
    format!("\x1b_G{ctl},f=100;{}\x1b\\", b64(&png(w, h))).into_bytes()
}

fn kitty_cmd(ctl: &str) -> Vec<u8> {
    format!("\x1b_G{ctl}\x1b\\").into_bytes()
}

fn iterm(args: &str, w: u32, h: u32) -> Vec<u8> {
    format!("\x1b]1337;File={args}:{}\x07", b64(&png(w, h))).into_bytes()
}

/// A sixel of 16 x 30 pixels (2 x 2 cells at 8 x 16), square pixels.
fn sixel() -> Vec<u8> {
    sixel_wide(16)
}

/// A sixel of `w` x 30 pixels.
fn sixel_wide(w: u32) -> Vec<u8> {
    let mut s = b"\x1bP7;1q#0;2;100;0;0#0".to_vec();
    for band in 0..5 {
        s.extend_from_slice(format!("!{w}~").as_bytes());
        if band < 4 {
            s.push(b'-');
        }
    }
    s.extend_from_slice(b"\x1b\\");
    s
}

fn term_cfg(rows: u16, cols: u16, config: TerminalConfig) -> Terminal {
    Terminal::headless(TermSize::new(rows, cols), config)
}

fn term(rows: u16, cols: u16) -> Terminal {
    term_cfg(rows, cols, TerminalConfig::default())
}

fn feed(t: &Terminal, bytes: &[u8]) {
    t.feed(bytes);
    assert!(t.wait_images(Duration::from_secs(10)), "decode timed out");
}

fn feed_str(t: &Terminal, s: &str) {
    feed(t, s.as_bytes());
}

fn pty(t: &Terminal) -> String {
    String::from_utf8_lossy(&t.take_pty_output()).into_owned()
}

/// Viewport row of a placement's anchor line (`None` above the viewport).
fn row_of(s: &Snapshot, p: &ImagePlacement) -> Option<usize> {
    s.lines.iter().position(|l| l.id == p.line)
}

/// `(row, col, cols, rows)` of every placement, in viewport coordinates.
fn placed(t: &Terminal) -> Vec<(usize, usize, u16, u16)> {
    let s = t.snapshot();
    s.images
        .iter()
        .map(|p| (row_of(&s, p).unwrap_or(usize::MAX), p.col, p.cols, p.rows))
        .collect()
}

fn cursor(t: &Terminal) -> (usize, usize) {
    let s = t.snapshot();
    (s.cursor.row.unwrap(), s.cursor.col)
}

// ---------- kitty ----------

#[test]
fn kitty_transmit_display_places_at_cursor_and_replies() {
    let t = term(10, 40);
    feed_str(&t, "\x1b[3;5H");
    feed(&t, &kitty("a=T,i=7", 16, 32));
    assert_eq!(pty(&t), "\x1b_Gi=7;OK\x1b\\");
    assert_eq!(placed(&t), vec![(2, 4, 2, 2)]);
    let s = t.snapshot();
    let p = &s.images[0];
    assert_eq!((p.width, p.height, p.dest_w, p.dest_h), (16, 32, 16, 32));
    assert_eq!(p.pixels.len(), 16 * 32 * 4);
    // Cursor: last image row, first column after the image.
    assert_eq!(cursor(&t), (3, 6));
}

#[test]
fn kitty_without_id_is_silent_and_c1_keeps_the_cursor() {
    let t = term(10, 40);
    feed(&t, &kitty("a=T,C=1", 16, 32));
    assert_eq!(pty(&t), "");
    assert_eq!(placed(&t), vec![(0, 0, 2, 2)]);
    assert_eq!(cursor(&t), (0, 0));
}

#[test]
fn kitty_cell_span_crop_and_z() {
    let t = term(10, 40);
    feed(
        &t,
        &kitty("a=T,c=4,r=3,x=2,y=4,w=8,h=8,z=-1,X=3,Y=5", 16, 32),
    );
    let s = t.snapshot();
    let p = &s.images[0];
    assert_eq!((p.cols, p.rows), (4, 3));
    assert_eq!((p.crop.x, p.crop.y, p.crop.w, p.crop.h), (2, 4, 8, 8));
    assert_eq!((p.dest_w, p.dest_h), (4 * CELL_W, 3 * CELL_H));
    assert_eq!((p.offset_x, p.offset_y, p.z), (3, 5, -1));
}

#[test]
fn kitty_quiet_modes() {
    let t = term(10, 40);
    feed(&t, &kitty("a=T,i=1,q=1", 16, 32));
    assert_eq!(pty(&t), "", "q=1 silences OK");
    feed(&t, &kitty_cmd("a=p,i=99,q=1"));
    assert!(pty(&t).starts_with("\x1b_Gi=99;ENOENT"), "q=1 keeps errors");
    feed(&t, &kitty_cmd("a=p,i=98,q=2"));
    assert_eq!(pty(&t), "", "q=2 silences errors");
}

#[test]
fn kitty_transmit_then_put_and_queries() {
    let t = term(10, 40);
    feed(&t, &kitty("a=t,i=5", 16, 32));
    assert_eq!(pty(&t), "\x1b_Gi=5;OK\x1b\\");
    assert!(placed(&t).is_empty(), "a=t only stores");
    feed_str(&t, "\x1b[2;2H");
    feed(&t, &kitty_cmd("a=p,i=5,p=3"));
    assert_eq!(pty(&t), "\x1b_Gi=5,p=3;OK\x1b\\");
    assert_eq!(placed(&t), vec![(1, 1, 2, 2)]);
    // Re-placing with the same placement id replaces.
    feed_str(&t, "\x1b[6;1H");
    feed(&t, &kitty_cmd("a=p,i=5,p=3"));
    assert_eq!(placed(&t), vec![(5, 0, 2, 2)]);
    assert_eq!(pty(&t), "\x1b_Gi=5,p=3;OK\x1b\\");
    // Unknown image.
    feed(&t, &kitty_cmd("a=p,i=77"));
    assert!(pty(&t).starts_with("\x1b_Gi=77;ENOENT"));
    // Query: OK for a decodable image, error for garbage; nothing is stored.
    let before = t.image_bytes();
    feed(&t, &kitty("a=q,i=31", 4, 4));
    assert_eq!(pty(&t), "\x1b_Gi=31;OK\x1b\\");
    feed(&t, b"\x1b_Ga=q,i=32,f=100;AAAA\x1b\\");
    assert!(pty(&t).starts_with("\x1b_Gi=32;E"));
    assert_eq!(t.image_bytes(), before);
}

#[test]
fn kitty_put_right_behind_transmit_waits_for_the_decode() {
    let t = term(10, 40);
    let mut bytes = kitty("a=t,i=5,q=1", 16, 32);
    bytes.extend(kitty_cmd("a=p,i=5,q=1"));
    feed(&t, &bytes);
    assert_eq!(placed(&t).len(), 1);
}

#[test]
fn kitty_chunked_transmission() {
    let t = term(10, 40);
    let data = b64(&png(16, 32));
    let mid = data.len() / 8 * 4;
    feed_str(
        &t,
        &format!(
            "\x1b_Ga=T,f=100,i=2,m=1;{}\x1b\\\x1b_Gm=0;{}\x1b\\",
            &data[..mid],
            &data[mid..]
        ),
    );
    assert_eq!(pty(&t), "\x1b_Gi=2;OK\x1b\\");
    assert_eq!(placed(&t).len(), 1);
}

#[test]
fn kitty_raw_rgb_and_rgba() {
    let t = term(10, 40);
    let rgb = vec![255u8; 4 * 2 * 3];
    feed_str(
        &t,
        &format!("\x1b_Ga=T,f=24,s=4,v=2,i=1;{}\x1b\\", b64(&rgb)),
    );
    assert_eq!(pty(&t), "\x1b_Gi=1;OK\x1b\\");
    assert_eq!(placed(&t)[0].2, 1);
}

fn three_images(t: &Terminal) {
    // Rows 1, 4, 7; ids 1, 2, 3; numbers 10, 20, 30; z 0, 1, 2.
    for (n, row) in [(1u32, 1), (2, 4), (3, 7)] {
        feed_str(t, &format!("\x1b[{row};1H"));
        feed(
            t,
            &kitty(
                &format!("a=T,i={n},I={},p={n},z={},C=1,q=1", n * 10, n - 1),
                16,
                32,
            ),
        );
    }
    assert_eq!(placed(t).len(), 3);
}

#[test]
fn kitty_delete_variants() {
    let cases: &[(&str, usize)] = &[
        ("d=i,i=2", 2),
        ("d=i,i=2,p=9", 3),
        ("d=n,I=30", 2),
        ("d=a", 0),
        ("d=A", 0),
        ("d=r,x=2,y=3", 1),
        ("d=p,x=1,y=4", 2),
        ("d=c", 2),
        ("d=x,x=1", 0),
        ("d=y,y=8", 2),
        ("d=z,z=1", 2),
    ];
    for (ctl, left) in cases {
        let t = term(12, 40);
        three_images(&t);
        // Cursor on the second image for `d=c`.
        feed_str(&t, "\x1b[4;1H");
        feed(&t, &kitty_cmd(&format!("a=d,{ctl}")));
        assert_eq!(placed(&t).len(), *left, "{ctl}");
    }
}

#[test]
fn kitty_delete_with_free_drops_pixels_and_lowercase_keeps_them() {
    let t = term(12, 40);
    feed(&t, &kitty("a=T,i=1,q=1", 16, 32));
    let bytes = t.image_bytes();
    assert!(bytes > 0);
    feed(&t, &kitty_cmd("a=d,d=a"));
    assert_eq!(t.image_bytes(), bytes, "lower case keeps the data");
    feed(&t, &kitty_cmd("a=p,i=1,q=1"));
    assert_eq!(placed(&t).len(), 1, "the image is still there to put");
    feed(&t, &kitty_cmd("a=d,d=A"));
    assert_eq!(t.image_bytes(), 0);
}

#[test]
fn kitty_animation_and_placeholders_are_refused() {
    let t = term(10, 40);
    feed(&t, &kitty("a=T,i=1,U=1", 16, 32));
    assert!(pty(&t).starts_with("\x1b_Gi=1;ENOTSUP"));
    assert!(placed(&t).is_empty());
}

// ---------- iTerm2 ----------

#[test]
fn iterm_inline_places_and_moves_the_cursor_after_the_image() {
    let t = term(10, 40);
    feed_str(&t, "\x1b[2;3H");
    feed(&t, &iterm("inline=1", 16, 32));
    assert_eq!(placed(&t), vec![(1, 2, 2, 2)]);
    assert_eq!(cursor(&t), (2, 4));
    assert_eq!(pty(&t), "", "iTerm2 images are not answered");
}

#[test]
fn iterm_sizes_download_and_keep_cursor() {
    let t = term(10, 40);
    feed(&t, &iterm("inline=1;width=6;height=auto", 16, 32));
    let s = t.snapshot();
    assert_eq!((s.images[0].cols, s.images[0].rows), (6, 6));
    let t = term(10, 40);
    feed(&t, &iterm("inline=0", 16, 32));
    assert!(placed(&t).is_empty(), "inline=0 is a download: ignored");
    let t = term(10, 40);
    feed(&t, &iterm("inline=1;doNotMoveCursor=1", 16, 32));
    assert_eq!(cursor(&t), (0, 0));
}

#[test]
fn iterm_multipart() {
    let t = term(10, 40);
    let data = b64(&png(16, 32));
    let mid = data.len() / 8 * 4;
    feed_str(
        &t,
        &format!(
            "\x1b]1337;MultipartFile=inline=1\x07\x1b]1337;FilePart={}\x07\x1b]1337;FilePart={}\x07\x1b]1337;FileEnd\x07",
            &data[..mid],
            &data[mid..]
        ),
    );
    assert_eq!(placed(&t).len(), 1);
}

// ---------- sixel and DECSDM ----------

#[test]
fn sixel_scrolling_mode_places_at_cursor_and_ends_below() {
    let t = term(10, 40);
    feed_str(&t, "\x1b[3;5H");
    feed(&t, &sixel());
    assert_eq!(placed(&t), vec![(2, 4, 2, 2)]);
    // xterm: the cursor ends on the line below the image, column unchanged.
    assert_eq!(cursor(&t), (4, 4));
}

#[test]
fn sixel_display_mode_draws_at_the_origin_and_keeps_the_cursor() {
    let t = term(10, 40);
    feed_str(&t, "\x1b[?80h");
    feed_str(&t, "\x1b[?80$p");
    assert_eq!(pty(&t), "\x1b[?80;1$y");
    feed_str(&t, "\x1b[5;9H");
    feed(&t, &sixel());
    assert_eq!(placed(&t), vec![(0, 0, 2, 2)]);
    assert_eq!(cursor(&t), (4, 8));
    feed_str(&t, "\x1b[?80l\x1b[?80$p");
    assert_eq!(pty(&t), "\x1b[?80;2$y");
}

#[test]
fn sixel_display_mode_clips_at_the_screen() {
    // The 2 x 1 minimum grid (D123); the 32 x 30 px image is cut to 2 columns and 1 row.
    let t = term(1, 2);
    feed_str(&t, "\x1b[?80h");
    feed(&t, &sixel_wide(32));
    let s = t.snapshot();
    assert_eq!((s.images[0].cols, s.images[0].rows), (2, 1));
    assert_eq!((s.images[0].crop.w, s.images[0].crop.h), (16, 16));
}

#[test]
fn tab_with_pending_wrap_keeps_an_image_over_the_last_cell() {
    // TAB with a pending wrap writes no cell (it wraps with DECAWM on, does nothing with it
    // off): the image under the last cell stays.
    for (decawm, cursor_after) in [("\x1b[?7h", (1, 0)), ("\x1b[?7l", (0, 1))] {
        let t = term(3, 2);
        feed_str(&t, decawm);
        feed_str(&t, "ab");
        feed_str(&t, "\x1b[?80h");
        feed(&t, &sixel());
        feed_str(&t, "\x1b[?80l");
        assert_eq!(placed(&t), vec![(0, 0, 2, 2)], "{decawm}");
        feed_str(&t, "\t");
        assert_eq!(cursor(&t), cursor_after, "{decawm}");
        assert_eq!(placed(&t), vec![(0, 0, 2, 2)], "{decawm}");
    }
}

#[test]
fn sixel_at_the_bottom_scrolls() {
    let t = term(4, 40);
    feed_str(&t, "\x1b[4;1H");
    feed(&t, &sixel());
    // 2 rows tall at the bottom: the screen scrolled, the anchor is a history row.
    let s = t.snapshot();
    assert_eq!(s.images.len(), 1);
    assert_eq!(cursor(&t), (3, 0));
}

// ---------- DA1 ----------

#[test]
fn da1_advertises_sixel_only_while_images_are_on() {
    let t = term(5, 20);
    feed_str(&t, "\x1b[c");
    assert_eq!(pty(&t), "\x1b[?62;4;22c");
    let off = TerminalConfig {
        images: ImageConfig {
            enabled: false,
            ..ImageConfig::default()
        },
        ..TerminalConfig::default()
    };
    let t = term_cfg(5, 20, off);
    feed_str(&t, "\x1b[c");
    assert_eq!(pty(&t), "\x1b[?6c");
}

// ---------- scrolling ----------

#[test]
fn placements_scroll_into_scrollback_and_back() {
    let t = term(6, 20);
    feed(&t, &kitty("a=T,C=1", 16, 32));
    assert_eq!(placed(&t), vec![(0, 0, 2, 2)]);
    feed_str(&t, &"\r\n".repeat(7));
    // The two image rows are in history now; the anchor is above the viewport.
    let s = t.snapshot();
    assert_eq!(s.images.len(), 0, "fully above the viewport");
    t.scroll(Scroll::Lines(3));
    let s = t.snapshot();
    assert_eq!(s.images.len(), 1);
    assert!(s.display_offset > 0);
    t.scroll(Scroll::Bottom);
    assert!(t.snapshot().images.is_empty());
}

#[test]
fn a_partly_visible_image_stays() {
    let t = term(4, 20);
    feed_str(&t, "\x1b[4;1H");
    feed(&t, &kitty("a=T,C=1", 16, 32));
    feed_str(&t, "\r\n");
    // One image row scrolled off the top of the viewport.
    let s = t.snapshot();
    assert_eq!(s.images.len(), 1);
}

#[test]
fn placements_in_evicted_history_are_dropped() {
    let config = TerminalConfig {
        scrollback: 3,
        ..TerminalConfig::default()
    };
    let t = term_cfg(4, 20, config);
    feed(&t, &kitty("a=T,C=1", 16, 32));
    feed_str(&t, &"\r\n".repeat(30));
    t.scroll(Scroll::Top);
    assert!(t.snapshot().images.is_empty());
}

// ---------- erase ----------

fn with_image(rows: u16, cols: u16) -> Terminal {
    let t = term(rows, cols);
    feed_str(&t, "\x1b[3;3H");
    feed(&t, &kitty("a=T,C=1", 16, 32));
    assert_eq!(placed(&t), vec![(2, 2, 2, 2)]);
    t
}

#[test]
fn erase_operations_drop_the_covered_placement() {
    // (name, sequence that erases a covered cell)
    let hits: &[(&str, &str)] = &[
        ("ED0 on the image row", "\x1b[3;3H\x1b[J"),
        ("ED0 above the image", "\x1b[2;1H\x1b[J"),
        ("ED1 below the image", "\x1b[4;40H\x1b[1J"),
        ("ED2", "\x1b[2J"),
        ("EL0", "\x1b[3;2H\x1b[K"),
        ("EL1", "\x1b[4;4H\x1b[1K"),
        ("EL2", "\x1b[4;1H\x1b[2K"),
        ("ECH", "\x1b[3;1H\x1b[4X"),
        ("DCH", "\x1b[4;2H\x1b[P"),
        ("ICH", "\x1b[3;1H\x1b[@"),
        ("overwrite", "\x1b[4;4Hx"),
        ("IL", "\x1b[3;1H\x1b[L"),
        ("DL", "\x1b[4;1H\x1b[M"),
        ("DECALN", "\x1b#8"),
        ("RIS", "\x1bc"),
    ];
    for (name, seq) in hits {
        let t = with_image(10, 40);
        feed_str(&t, seq);
        assert!(placed(&t).is_empty(), "{name} must drop the placement");
    }
}

#[test]
fn erasing_next_to_the_image_keeps_it() {
    let keeps: &[(&str, &str)] = &[
        ("text to the right", "\x1b[3;5Hhello"),
        ("text on rows below", "\x1b[5;1Hhello"),
        ("EL0 right of the image", "\x1b[3;5H\x1b[K"),
        ("EL1 left of the image", "\x1b[3;2H\x1b[1K"),
        ("ECH left of the image", "\x1b[3;1H\x1b[2X"),
        ("ED0 below the image", "\x1b[5;1H\x1b[J"),
        ("ED1 above the image", "\x1b[2;40H\x1b[1J"),
        ("cursor moves", "\x1b[9;9H\x1b[A\x1b[B\x1b[C\x1b[D"),
    ];
    for (name, seq) in keeps {
        let t = with_image(10, 40);
        feed_str(&t, seq);
        assert_eq!(placed(&t).len(), 1, "{name} must keep the placement");
    }
}

#[test]
fn scroll_region_operations_move_content_and_drop() {
    let t = with_image(10, 40);
    feed_str(&t, "\x1b[2;8r\x1b[8;1H\n");
    assert!(
        placed(&t).is_empty(),
        "a region scroll under the image moves its cells"
    );
    let t = with_image(10, 40);
    feed_str(&t, "\x1b[9;1H\x1b[2S");
    // Full-region scroll up pushes rows into history with their ids: the image follows.
    assert_eq!(placed(&t).len(), 1);
    let t = with_image(10, 40);
    feed_str(&t, "\x1b[T");
    assert!(placed(&t).is_empty(), "scroll down loses the row identity");
}

// ---------- scroll caused by the image itself ----------

#[test]
fn images_at_the_bottom_of_the_alternate_screen_stay_anchored() {
    for (name, bytes, cursor_col) in [
        ("kitty", kitty("a=T", 16, 32), 2),
        ("iterm", iterm("inline=1", 16, 32), 2),
    ] {
        let t = term(10, 40);
        feed_str(&t, "\x1b[?1049h\x1b[10;1H");
        feed(&t, &bytes);
        assert_eq!(placed(&t), vec![(8, 0, 2, 2)], "{name}");
        assert_eq!(cursor(&t), (9, cursor_col), "{name}");
    }
    let t = term(10, 40);
    feed_str(&t, "\x1b[?1049h\x1b[10;1H");
    feed(&t, &sixel());
    assert_eq!(placed(&t), vec![(7, 0, 2, 2)], "sixel");
    assert_eq!(cursor(&t), (9, 0));
}

#[test]
fn images_at_the_bottom_of_a_scroll_region_stay_anchored() {
    for (name, bytes) in [
        ("kitty", kitty("a=T", 16, 32)),
        ("iterm", iterm("inline=1", 16, 32)),
    ] {
        let t = term(10, 40);
        feed_str(&t, "\x1b[2;8r\x1b[8;1H");
        feed(&t, &bytes);
        assert_eq!(placed(&t), vec![(6, 0, 2, 2)], "{name}");
        assert_eq!(cursor(&t), (7, 2), "{name}");
    }
    let t = term(10, 40);
    feed_str(&t, "\x1b[2;8r\x1b[8;1H");
    feed(&t, &sixel());
    assert_eq!(placed(&t), vec![(5, 0, 2, 2)], "sixel");
}

#[test]
fn an_older_image_is_damaged_by_the_scroll_a_newer_one_causes() {
    let t = term(10, 40);
    feed_str(&t, "\x1b[2;8r\x1b[7;1H");
    feed(&t, &kitty("a=T,C=1", 16, 32));
    feed_str(&t, "\x1b[8;1H");
    feed(&t, &kitty("a=T,C=1,c=1,r=1", 16, 32));
    feed_str(&t, "\n");
    // The region scrolled once: both images moved up a row, their row ids did not follow.
    assert!(placed(&t).is_empty());
}

// ---------- insert mode, wide characters, clear scrollback ----------

#[test]
fn insert_mode_shifts_the_row_and_drops_the_placement() {
    let t = with_image(10, 40);
    feed_str(&t, "\x1b[3;1Hx");
    assert_eq!(
        placed(&t).len(),
        1,
        "overwriting left of the image keeps it"
    );
    feed_str(&t, "\x1b[4h\x1b[3;1Hy");
    assert!(placed(&t).is_empty(), "IRM moved the cells under the image");
}

#[test]
fn a_wide_character_wrapping_at_the_last_column_damages_the_spacer() {
    let t = term(10, 40);
    feed_str(&t, "\x1b[3;39H");
    feed(&t, &kitty("a=T,C=1", 16, 32));
    assert_eq!(placed(&t).len(), 1);
    feed_str(&t, "\x1b[3;40H\u{9F90}");
    assert!(placed(&t).is_empty());
}

#[test]
fn clear_scrollback_drops_history_placements_and_frees_inline_images() {
    let t = term(10, 40);
    feed(&t, &iterm("inline=1", 16, 32));
    feed_str(&t, &"\r\n".repeat(14));
    assert!(t.image_bytes() > 0);
    t.scroll(Scroll::Top);
    assert_eq!(t.snapshot().images.len(), 1);
    t.scroll(Scroll::Bottom);
    feed_str(&t, "\x1b[3J");
    t.scroll(Scroll::Top);
    assert!(t.snapshot().images.is_empty());
    assert_eq!(
        t.image_bytes(),
        0,
        "the inline image went with its last placement"
    );
    // ED 2 frees it too.
    let t = term(10, 40);
    feed(&t, &iterm("inline=1", 16, 32));
    feed_str(&t, "\x1b[2J");
    assert_eq!(t.image_bytes(), 0);
}

// ---------- alternate screen, reflow ----------

#[test]
fn alternate_screen_hides_and_discards() {
    let t = term(10, 40);
    feed(&t, &kitty("a=T,C=1", 16, 32));
    feed_str(&t, "\x1b[?1049h");
    assert!(
        placed(&t).is_empty(),
        "the primary placement is hidden on the alternate screen"
    );
    feed(&t, &kitty("a=T,C=1", 16, 32));
    assert_eq!(placed(&t).len(), 1, "alternate placement");
    feed_str(&t, "\x1b[?1049l");
    // Back on the primary screen: its placement returns, the alternate one is gone.
    assert_eq!(placed(&t), vec![(0, 0, 2, 2)]);
    feed_str(&t, "\x1b[?1049h");
    assert!(placed(&t).is_empty(), "a new alternate screen starts empty");
}

#[test]
fn reflow_drops_placements() {
    let t = term(10, 40);
    feed(&t, &kitty("a=T,C=1", 16, 32));
    t.resize(TermSize::new(10, 40));
    assert_eq!(placed(&t).len(), 1);
    t.resize(TermSize::new(14, 40));
    assert_eq!(placed(&t).len(), 1, "a row-only resize keeps the placement");
    t.resize(TermSize::new(14, 30));
    assert!(placed(&t).is_empty(), "a width change reflows and drops it");
}

// ---------- memory ----------

#[test]
fn memory_limit_evicts_the_least_recently_used_image() {
    let config = TerminalConfig {
        images: ImageConfig {
            limits: ImageLimits::from_config(64 * 1024 * 1024, 16384, 1, 256, false),
            ..ImageConfig::default()
        },
        ..TerminalConfig::default()
    };
    let t = term_cfg(40, 80, config);
    // 256 x 256 RGBA = 256 KiB each; the fifth does not fit into 1 MiB with the other four.
    for n in 1..=5 {
        feed_str(&t, &format!("\x1b[{};1H", n * 2));
        feed(&t, &kitty(&format!("a=T,i={n},C=1,q=1"), 256, 256));
    }
    assert!(t.image_bytes() <= 1024 * 1024);
    let rows: Vec<usize> = placed(&t).iter().map(|p| p.0).collect();
    assert!(rows.len() < 5, "{rows:?}");
    assert!(rows.contains(&9), "the newest image stays: {rows:?}");
    assert!(!rows.contains(&1), "the oldest was evicted: {rows:?}");
}

#[test]
fn zero_memory_limit_refuses_images() {
    let config = TerminalConfig {
        images: ImageConfig {
            limits: ImageLimits::from_config(64 * 1024 * 1024, 16384, 0, 256, false),
            ..ImageConfig::default()
        },
        ..TerminalConfig::default()
    };
    let t = term_cfg(10, 40, config);
    feed(&t, &kitty("a=T,i=1", 16, 32));
    assert!(pty(&t).starts_with("\x1b_Gi=1;EFBIG"));
    assert!(placed(&t).is_empty());
}

// ---------- disabled ----------

#[test]
fn disabled_images_are_discarded_without_replies() {
    let config = TerminalConfig {
        images: ImageConfig {
            enabled: false,
            ..ImageConfig::default()
        },
        ..TerminalConfig::default()
    };
    let t = term_cfg(10, 40, config);
    let mut bytes = Vec::new();
    bytes.extend(kitty("a=T,i=1", 16, 32));
    bytes.extend(kitty_cmd("a=p,i=1"));
    bytes.extend(iterm("inline=1", 16, 32));
    bytes.extend(sixel());
    bytes.extend(b"visible");
    t.feed(&bytes);
    assert!(t.wait_images(Duration::from_secs(1)));
    assert_eq!(pty(&t), "");
    let s = t.snapshot();
    assert!(s.images.is_empty());
    assert_eq!(s.row_text(0), "visible");
    let events = t.take_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, TermEvent::ImageDiscarded(_)))
    );
    // Switching it on at run time takes effect for the next image.
    t.set_config(TerminalConfig::default());
    feed(&t, &kitty("a=T,i=2,C=1", 16, 32));
    assert_eq!(pty(&t), "\x1b_Gi=2;OK\x1b\\");
    assert_eq!(placed(&t).len(), 1);
}

#[test]
fn per_protocol_switches() {
    let config = TerminalConfig {
        images: ImageConfig {
            kitty: false,
            ..ImageConfig::default()
        },
        ..TerminalConfig::default()
    };
    let t = term_cfg(10, 40, config);
    feed(&t, &kitty("a=T,i=1", 16, 32));
    assert_eq!(pty(&t), "");
    assert!(placed(&t).is_empty());
    feed(&t, &sixel());
    assert_eq!(placed(&t).len(), 1);
}

#[test]
fn text_state_survives_image_payloads_with_high_bytes() {
    let t = term(5, 40);
    let mut s = Vec::new();
    s.extend("\u{DB}\u{15D}\u{9F90}".as_bytes());
    s.extend(b"\x1b_Ga=T;\x9b\x9c\x90\x9d\x9f\x1b\\");
    s.extend(b"\x1bPq\x9c\x9b~\x1b\\");
    s.extend("\u{20AC}x".as_bytes());
    feed(&t, &s);
    // The sixel ended with the cursor on the next line (xterm).
    let snap = t.snapshot();
    assert_eq!(snap.row_text(0), "\u{DB}\u{15D}\u{9F90}");
    assert_eq!(snap.row_text(1).trim_start(), "\u{20AC}x");
}

// ---------- property: placements never outlive their cells ----------

#[derive(Debug, Clone)]
enum Op {
    Place(u16, u16),
    Ech(u16, u16, u16),
    El(u16, u16, u8),
    Ed(u16, u16, u8),
    Text(u16, u16),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => (0u16..8, 0u16..30).prop_map(|(r, c)| Op::Place(r, c)),
        2 => (0u16..10, 0u16..32, 1u16..6).prop_map(|(r, c, n)| Op::Ech(r, c, n)),
        1 => (0u16..10, 0u16..32, 0u8..3).prop_map(|(r, c, m)| Op::El(r, c, m)),
        1 => (0u16..10, 0u16..32, 0u8..3).prop_map(|(r, c, m)| Op::Ed(r, c, m)),
        3 => (0u16..10, 0u16..32).prop_map(|(r, c)| Op::Text(r, c)),
    ]
}

/// Oracle: rectangles `(row, col)` of 2 x 2 cells; an operation removes the rectangles that
/// share a cell with the cells it erases or overwrites.
fn erased(o: &Op) -> Vec<(u16, u16, u16, u16)> {
    // (row0, row1, col0, col1) half-open boxes of erased cells.
    const W: u16 = 40;
    const H: u16 = 10;
    match *o {
        Op::Place(..) => vec![],
        Op::Ech(r, c, n) => vec![(r, r + 1, c, (c + n).min(W))],
        Op::El(r, c, 0) => vec![(r, r + 1, c, W)],
        Op::El(r, c, 1) => vec![(r, r + 1, 0, c + 1)],
        Op::El(r, _, _) => vec![(r, r + 1, 0, W)],
        Op::Ed(r, c, 0) => vec![(r, r + 1, c, W), (r + 1, H, 0, W)],
        Op::Ed(r, c, 1) => vec![(0, r, 0, W), (r, r + 1, 0, c + 1)],
        Op::Ed(..) => vec![(0, H, 0, W)],
        Op::Text(r, c) => vec![(r, r + 1, c, c + 1)],
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 40, .. ProptestConfig::default() })]

    #[test]
    fn placements_never_outlive_their_cells(ops in prop::collection::vec(op(), 1..14)) {
        let t = term(10, 40);
        let mut model: Vec<(u16, u16)> = Vec::new();
        for o in &ops {
            match *o {
                Op::Place(r, c) => {
                    feed_str(&t, &format!("\x1b[{};{}H", r + 1, c + 1));
                    feed(&t, &kitty("a=T,C=1,q=1", 16, 32));
                    model.push((r, c));
                }
                Op::Ech(r, c, n) => feed_str(&t, &format!("\x1b[{};{}H\x1b[{}X", r + 1, c + 1, n)),
                Op::El(r, c, m) => feed_str(&t, &format!("\x1b[{};{}H\x1b[{}K", r + 1, c + 1, m)),
                Op::Ed(r, c, m) => feed_str(&t, &format!("\x1b[{};{}H\x1b[{}J", r + 1, c + 1, m)),
                Op::Text(r, c) => feed_str(&t, &format!("\x1b[{};{}Hx", r + 1, c + 1)),
            }
            for (r0, r1, c0, c1) in erased(o) {
                model.retain(|&(r, c)| {
                    let overlap_rows = r < r1 && r + 2 > r0;
                    let overlap_cols = c < c1 && c + 2 > c0;
                    !(overlap_rows && overlap_cols)
                });
            }
            let mut got: Vec<(u16, u16)> = placed(&t)
                .iter()
                .map(|p| (u16::try_from(p.0).unwrap(), u16::try_from(p.1).unwrap()))
                .collect();
            let mut want = model.clone();
            got.sort_unstable();
            want.sort_unstable();
            prop_assert_eq!(got, want, "after {:?}", o);
        }
    }
}

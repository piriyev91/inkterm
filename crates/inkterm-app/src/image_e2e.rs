//! WP9 end to end: kitty and sixel images written by a real child on a real PTY reach the
//! render model (`Content::images`) through the engine, the snapshot and `convert::images_into`,
//! the same path `Win::refresh_images` takes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::convert;
use inkterm_render::content::Content;
use inkterm_render::images::RenderImage;
use inkterm_term::{
    ImageConfig, PtyOptions, Scroll, TermEvent, TermSize, Terminal, TerminalConfig, images,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(20);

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

/// Kitty transmit+display of a raw RGBA image (`f=32`), `w` x `h` pixels, in 4 KiB chunks.
fn kitty(w: u32, h: u32, rgba: [u8; 4], ctl: &str) -> Vec<u8> {
    let data: Vec<u8> = rgba
        .iter()
        .copied()
        .cycle()
        .take((w * h * 4) as usize)
        .collect();
    let b = b64(&data);
    let chunks: Vec<&str> = b
        .as_bytes()
        .chunks(4096)
        .map(|c| std::str::from_utf8(c).unwrap())
        .collect();
    let mut out = Vec::new();
    for (i, c) in chunks.iter().enumerate() {
        let more = u8::from(i + 1 < chunks.len());
        let head = if i == 0 {
            format!("a=T,f=32,s={w},v={h},{ctl},m={more}")
        } else {
            format!("m={more}")
        };
        out.extend_from_slice(format!("\x1b_G{head};{c}\x1b\\").as_bytes());
    }
    out
}

/// A sixel of 16 x 30 pixels, one red colour register, square pixels.
fn sixel() -> Vec<u8> {
    let mut s = b"\x1bP7;1q#0;2;100;0;0#0".to_vec();
    for band in 0..5 {
        s.extend_from_slice(b"!16~");
        if band < 4 {
            s.push(b'-');
        }
    }
    s.extend_from_slice(b"\x1b\\");
    s
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ik-img-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs `cat` of every part, one after the other with a pause in between (so a decode has
/// finished before the next image arrives), in a real child on a real PTY, and waits until it
/// exited and the image decodes finished.
fn cat(dir: &Scratch, parts: &[&[u8]], size: TermSize, config: TerminalConfig) -> Terminal {
    let mut command = vec![
        "/bin/sh".to_owned(),
        "-c".to_owned(),
        r#"for f in "$@"; do cat "$f"; sleep 0.4; done"#.to_owned(),
        "sh".to_owned(),
    ];
    for (i, bytes) in parts.iter().enumerate() {
        let file = dir.0.join(format!("part{i}.bin"));
        std::fs::write(&file, bytes).unwrap();
        command.push(file.to_string_lossy().into_owned());
    }
    let options = PtyOptions {
        command: Some(command),
        pane_id: 9,
        ..PtyOptions::default()
    };
    let t = Terminal::spawn(size, config, &options, || {}).expect("spawn");
    let start = Instant::now();
    loop {
        if t.take_events()
            .iter()
            .any(|e| matches!(e, TermEvent::ChildExit(_)))
        {
            break;
        }
        assert!(start.elapsed() < WAIT, "child did not exit");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(t.wait_images(WAIT), "decode timed out");
    t
}

/// The render model of the pane after one frame: snapshot, convert, `set_images`.
fn frame(t: &Terminal) -> (Content, Vec<RenderImage>) {
    let snap = t.snapshot();
    let mut list = Vec::new();
    convert::images_into(&snap, (8, 16), &mut list);
    let mut content = Content::new();
    content.set_images(&list);
    (content, list)
}

#[test]
fn kitty_through_a_pty_reaches_the_render_model() {
    let dir = Scratch::new("kitty");
    // 16 x 32 pixels at an 8 x 16 cell = 2 x 2 cells.
    let t = cat(
        &dir,
        &[&kitty(16, 32, [200, 100, 50, 255], "i=5")],
        TermSize::new(10, 40),
        TerminalConfig::default(),
    );
    let (content, list) = frame(&t);
    assert_eq!(content.images(), &list[..]);
    assert_eq!(list.len(), 1, "{list:?}");
    let im = &list[0];
    assert_eq!((im.row, im.col), (0, 0));
    assert_eq!((im.width, im.height), (16, 32));
    assert_eq!((im.dest_w, im.dest_h), (16, 32));
    assert_eq!(im.crop, [0, 0, 16, 32]);
    assert!(im.is_valid());
    // Premultiplied RGBA of an opaque pixel is unchanged.
    assert_eq!(&im.pixels[..4], &[200, 100, 50, 255]);
}

#[test]
fn sixel_through_a_pty_reaches_the_render_model() {
    let dir = Scratch::new("sixel");
    let mut bytes = b"hi\r\n".to_vec();
    bytes.extend_from_slice(&sixel());
    let t = cat(
        &dir,
        &[&bytes],
        TermSize::new(10, 40),
        TerminalConfig::default(),
    );
    let (content, list) = frame(&t);
    assert_eq!(content.images().len(), 1, "{list:?}");
    let im = &list[0];
    assert_eq!((im.row, im.col), (1, 0), "below the text line");
    assert_eq!((im.width, im.height), (16, 30));
    assert!(im.is_valid());
    // Colour register 0 is 100% red.
    assert_eq!(&im.pixels[..4], &[255, 0, 0, 255]);
}

#[test]
fn scrolled_image_keeps_negative_row_and_leaves_when_fully_above() {
    let dir = Scratch::new("scroll");
    // 4 rows: the image fills rows 0..2, three line feeds scroll the screen by one.
    let mut bytes = kitty(16, 32, [10, 20, 30, 255], "i=1");
    bytes.extend_from_slice(b"\n\n\n");
    let t = cat(
        &dir,
        &[&bytes],
        TermSize::new(4, 20),
        TerminalConfig::default(),
    );
    let (_, list) = frame(&t);
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!(list[0].row, -1, "one image row scrolled above the top");
    // Scrolling back into history shows it whole again.
    t.scroll(Scroll::Lines(1));
    assert_eq!(frame(&t).1[0].row, 0);
    // Four more line feeds move it fully above the viewport: not in the render list.
    let mut bytes = kitty(16, 32, [10, 20, 30, 255], "i=1");
    bytes.extend_from_slice(b"\n\n\n\n\n\n\n");
    let t = cat(
        &dir,
        &[&bytes],
        TermSize::new(4, 20),
        TerminalConfig::default(),
    );
    assert!(frame(&t).1.is_empty());
}

#[test]
fn disabled_images_leave_the_render_model_empty() {
    let dir = Scratch::new("off");
    let config = TerminalConfig {
        images: ImageConfig {
            enabled: false,
            ..ImageConfig::default()
        },
        ..TerminalConfig::default()
    };
    let mut bytes = kitty(16, 32, [1, 2, 3, 255], "i=1");
    bytes.extend_from_slice(&sixel());
    let t = cat(&dir, &[&bytes], TermSize::new(10, 40), config);
    assert!(frame(&t).1.is_empty());
    assert_eq!(t.image_bytes(), 0);
}

#[test]
fn memory_limit_evicts_least_recently_used_and_applies_live() {
    let dir = Scratch::new("mem");
    // Replies are off (`q=2`): the tty would echo them over the cells of an image placed with
    // `C=1`, which erases it (FR-IMG-4). Two 300 x 300 RGBA images (360 000 bytes each) against a 512 KiB limit.
    let limits = images::ImageLimits::from_config(67_108_864, 16_384, 0, 256, false);
    let limit_one = images::ImageLimits {
        memory_limit: 512 << 10,
        ..limits
    };
    let config = TerminalConfig {
        images: ImageConfig {
            limits: limit_one,
            ..ImageConfig::default()
        },
        ..TerminalConfig::default()
    };
    let first = kitty(300, 300, [1, 1, 1, 255], "i=1,q=2");
    let mut second = b"\x1b[30;1H".to_vec();
    second.extend_from_slice(&kitty(300, 300, [2, 2, 2, 255], "i=2,C=1,q=2"));
    let t = cat(&dir, &[&first, &second], TermSize::new(60, 100), config);
    assert!(t.image_bytes() <= 512 << 10, "{}", t.image_bytes());
    let (_, list) = frame(&t);
    assert_eq!(list.len(), 1, "the older image was evicted");
    assert_eq!(list[0].image_id, 2);
    // Live reload with the limit at 0 frees everything.
    t.set_config(TerminalConfig {
        images: ImageConfig {
            limits: images::ImageLimits {
                memory_limit: 0,
                ..limit_one
            },
            ..ImageConfig::default()
        },
        ..TerminalConfig::default()
    });
    assert_eq!(t.image_bytes(), 0);
    assert!(frame(&t).1.is_empty());
}

#[test]
fn kitty_cell_span_is_re_measured_after_a_cell_size_change() {
    let dir = Scratch::new("span");
    // c=4,r=2 on a 16 x 32 image: 4 x 2 cells of 8 x 16 = 32 x 32 px.
    let t = cat(
        &dir,
        &[&kitty(16, 32, [9, 9, 9, 255], "i=3,c=4,r=2,q=2")],
        TermSize::new(10, 40),
        TerminalConfig::default(),
    );
    let snap = t.snapshot();
    assert_eq!(snap.images.len(), 1);
    assert_eq!(snap.images[0].span, Some((4, 2)));
    let mut list = Vec::new();
    convert::images_into(&snap, (8, 16), &mut list);
    assert_eq!((list[0].dest_w, list[0].dest_h), (32, 32));
    // The cell size changes (scale factor 2): the same placement is re-measured.
    t.resize(TermSize {
        cell_width: 16,
        cell_height: 32,
        ..TermSize::new(10, 40)
    });
    let snap = t.snapshot();
    assert_eq!(
        snap.images.len(),
        1,
        "the placement survives a cell-size change"
    );
    convert::images_into(&snap, (16, 32), &mut list);
    assert_eq!((list[0].dest_w, list[0].dest_h), (64, 64));
    assert_eq!(list[0].row, 0);
}

#[test]
fn iterm2_cell_width_with_preserve_aspect_follows_the_cell_size() {
    let dir = Scratch::new("iterm");
    // OSC 1337 carries encoded files only: a 2 x 2 PNG (1:1) built by hand.
    let png = tiny_png();
    let mut bytes = format!(
        "\x1b]1337;File=inline=1;width=4;height=2;preserveAspectRatio=1:{}\x07",
        b64(&png)
    )
    .into_bytes();
    bytes.extend_from_slice(b"\n");
    let t = cat(
        &dir,
        &[&bytes],
        TermSize::new(10, 40),
        TerminalConfig::default(),
    );
    let snap = t.snapshot();
    assert_eq!(snap.images.len(), 1);
    assert_eq!(snap.images[0].span, Some((4, 2)));
    assert!(snap.images[0].preserve_aspect);
    let mut list = Vec::new();
    // Box 4 x 2 cells of 8 x 16 = 32 x 32: the square image fits exactly.
    convert::images_into(&snap, (8, 16), &mut list);
    assert_eq!((list[0].dest_w, list[0].dest_h), (32, 32));
    // Cells become 16 x 16: the box is 64 x 32, the image is fitted (32 x 32), not stretched.
    t.resize(TermSize {
        cell_width: 16,
        cell_height: 16,
        ..TermSize::new(10, 40)
    });
    let snap = t.snapshot();
    assert_eq!(snap.images.len(), 1);
    convert::images_into(&snap, (16, 16), &mut list);
    assert_eq!(
        (list[0].dest_w, list[0].dest_h),
        (32, 32),
        "fitted, not stretched"
    );
}

/// A valid 2 x 2 RGBA PNG (stored deflate blocks, CRCs computed here).
fn tiny_png() -> Vec<u8> {
    fn crc(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for b in data {
            c ^= u32::from(*b);
            for _ in 0..8 {
                c = if c & 1 == 1 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc(&body).to_be_bytes());
    }
    let mut raw = Vec::new();
    for _ in 0..2 {
        raw.push(0);
        raw.extend_from_slice(&[200, 50, 50, 255, 200, 50, 50, 255]);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for v in &raw {
        a = (a + u32::from(*v)) % 65521;
        b = (b + a) % 65521;
    }
    let mut z = vec![0x78, 0x01, 0x01];
    z.extend_from_slice(&(raw.len() as u16).to_le_bytes());
    z.extend_from_slice(&(!(raw.len() as u16)).to_le_bytes());
    z.extend_from_slice(&raw);
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&2u32.to_be_bytes());
    ihdr.extend_from_slice(&2u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, *b"IHDR", &ihdr);
    chunk(&mut out, *b"IDAT", &z);
    chunk(&mut out, *b"IEND", &[]);
    out
}

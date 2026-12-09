//! WP3: the pure image core (kitty, iTerm2, sixel parsers, decoding under limits, the
//! per-pane store). Covers SEC-5 limits and SEC-6 sequence handling at the parser level.

// Test helpers (outside `#[test]` fns) unwrap freely; the long tests are table-style.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use std::io::{Cursor, Write};
use std::time::Duration;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use inkterm_term::images::kitty::{self, Command, DeleteTarget, Outcome, RawImage};
use inkterm_term::images::sixel::SixelDecoder;
use inkterm_term::images::{
    DecodeOutcome, DecodePool, DecodedImage, DeleteSpec, ImageError, ImageLimits, ImageStore,
    Placement, decode, iterm, resolve_crop, resolve_span, sixel,
};
use inkterm_term::{ImageCrop, LineId, Screen};
use proptest::prelude::*;

// ---------- helpers ----------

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

fn png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(w, h, image::Rgba(rgba));
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn zlib(data: &[u8]) -> Vec<u8> {
    let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// A PNG that is only signature + IHDR + a stub IDAT claiming `w` x `h`: enough for the header check.
fn png_header_only(w: u32, h: u32) -> Vec<u8> {
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(b"IHDR");
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend_from_slice(&13u32.to_be_bytes());
    out.extend_from_slice(&ihdr);
    out.extend_from_slice(&crc32(&ihdr).to_be_bytes());
    // The decoder reads the header up to the first IDAT chunk; its data is never usable.
    let mut idat = b"IDAT".to_vec();
    idat.extend_from_slice(&[0x78, 0x9c]);
    out.extend_from_slice(&2u32.to_be_bytes());
    out.extend_from_slice(&idat);
    out.extend_from_slice(&crc32(&idat).to_be_bytes());
    out
}

fn kitty_asm() -> kitty::Assembler {
    kitty::Assembler::new(ImageLimits::default())
}

fn cmd(o: Outcome) -> Command {
    match o {
        Outcome::Command(c) => c,
        other => panic!("expected a command, got {other:?}"),
    }
}

fn reply_bytes(o: &Outcome) -> Vec<u8> {
    match o {
        Outcome::Reply(r) => r.encode(),
        other => panic!("expected a reply, got {other:?}"),
    }
}

fn line(n: u64) -> LineId {
    LineId {
        screen: Screen::Primary,
        value: n,
    }
}

fn dec_img(w: u32, h: u32) -> DecodedImage {
    DecodedImage {
        width: w,
        height: h,
        rgba: vec![255; (w * h * 4) as usize],
    }
}

fn place(image_id: u32, ln: u64, col: usize) -> Placement {
    Placement {
        image_id,
        placement_id: None,
        line: line(ln),
        col,
        cols: 2,
        rows: 1,
        offset_x: 0,
        offset_y: 0,
        crop: ImageCrop {
            x: 0,
            y: 0,
            w: 1,
            h: 1,
        },
        dest_w: 1,
        dest_h: 1,
        span: None,
        preserve_aspect: false,
        z: 0,
    }
}

// ---------- kitty ----------

#[test]
fn kitty_query_example_replies_ok() {
    // Public protocol example: query support with a 10x2 24-bit image, id 31.
    let data = "A".repeat(80);
    let apc = format!("i=31,s=10,v=2,a=q,t=d,f=24;{data}");
    let Command::Query { ctl, data } = cmd(kitty_asm().feed(apc.as_bytes())) else {
        panic!("not a query");
    };
    assert_eq!(
        (ctl.image_id, ctl.format, ctl.width, ctl.height),
        (31, 24, 10, 2)
    );
    assert!(data.decode(&ImageLimits::default()).is_ok());
    assert_eq!(ctl.reply_ok().unwrap().encode(), b"\x1b_Gi=31;OK\x1b\\");
}

#[test]
fn kitty_transmit_and_display_png() {
    let file = png(3, 2, [255, 0, 0, 255]);
    let apc = format!("a=T,f=100,i=7,c=4,r=2,z=-1;{}", b64(&file));
    let Command::Transmit { ctl, data, display } = cmd(kitty_asm().feed(apc.as_bytes())) else {
        panic!("not a transmit");
    };
    assert!(display);
    assert_eq!((ctl.cols, ctl.rows, ctl.z), (4, 2, -1));
    let img = data.decode(&ImageLimits::default()).unwrap();
    assert_eq!((img.width, img.height), (3, 2));
    assert_eq!(&img.rgba[..4], &[255, 0, 0, 255]);
}

#[test]
fn kitty_put_keys_parse() {
    let apc = "a=p,i=1,p=2,x=1,y=2,w=3,h=4,c=5,r=6,X=7,Y=8,z=-3,C=1,q=1";
    let Command::Put { ctl } = cmd(kitty_asm().feed(apc.as_bytes())) else {
        panic!("not a put");
    };
    assert_eq!(
        (
            ctl.image_id,
            ctl.placement_id,
            ctl.src_x,
            ctl.src_y,
            ctl.src_w,
            ctl.src_h
        ),
        (1, 2, 1, 2, 3, 4)
    );
    assert_eq!(
        (ctl.cols, ctl.rows, ctl.offset_x, ctl.offset_y),
        (5, 6, 7, 8)
    );
    assert_eq!((ctl.z, ctl.keep_cursor, ctl.quiet), (-3, true, 1));
}

#[test]
fn kitty_chunked_transfer() {
    let raw: Vec<u8> = (0..60u8).collect();
    let enc = b64(&raw);
    assert_eq!(enc.len(), 80);
    let mut a = kitty_asm();
    let first = format!("f=24,s=10,v=2,i=9,m=1;{}", &enc[..40]);
    assert_eq!(a.feed(first.as_bytes()), Outcome::Pending);
    assert!(a.is_pending());
    let mid = format!("m=1;{}", &enc[40..60]);
    assert_eq!(a.feed(mid.as_bytes()), Outcome::Pending);
    let last = format!("m=0;{}", &enc[60..]);
    let Command::Transmit { ctl, data, display } = cmd(a.feed(last.as_bytes())) else {
        panic!("not a transmit");
    };
    assert!(!display && !a.is_pending());
    assert_eq!(ctl.image_id, 9);
    assert_eq!(
        data,
        RawImage::Pixels {
            data: raw,
            width: 10,
            height: 2,
            alpha: false
        }
    );
}

#[test]
fn kitty_delete_targets() {
    let mut a = kitty_asm();
    let Command::Delete { target, free, .. } = cmd(a.feed(b"a=d")) else {
        panic!()
    };
    assert_eq!((target, free), (DeleteTarget::All, false));
    let Command::Delete { target, free, .. } = cmd(a.feed(b"a=d,d=I,i=5,p=3")) else {
        panic!()
    };
    assert_eq!(
        (target, free),
        (
            DeleteTarget::Id {
                id: 5,
                placement: 3
            },
            true
        )
    );
    let Command::Delete { target, .. } = cmd(a.feed(b"a=d,d=n,I=8")) else {
        panic!()
    };
    assert_eq!(
        target,
        DeleteTarget::Number {
            number: 8,
            placement: 0
        }
    );
    let Command::Delete { target, .. } = cmd(a.feed(b"a=d,d=c")) else {
        panic!()
    };
    assert_eq!(target, DeleteTarget::AtCursor);
    let Command::Delete { target, .. } = cmd(a.feed(b"a=d,d=q,x=2,y=3,z=4")) else {
        panic!()
    };
    assert_eq!(
        target,
        DeleteTarget::Cell {
            x: 2,
            y: 3,
            z: Some(4)
        }
    );
    let Command::Delete { target, .. } = cmd(a.feed(b"a=d,d=x,x=6")) else {
        panic!()
    };
    assert_eq!(target, DeleteTarget::Column { x: 6 });
    // Animation frames: not implemented.
    assert_eq!(
        reply_bytes(&a.feed(b"a=d,d=f,i=1")),
        b"\x1b_Gi=1;ENOTSUP:Not supported\x1b\\"
    );
}

#[test]
fn kitty_replies_and_quiet() {
    let mut a = kitty_asm();
    // Animation and Unicode placeholders: ENOTSUP.
    for apc in [
        "a=f,i=7",
        "a=a,i=7",
        "a=c,i=7",
        "a=p,i=7,U=1",
        "a=T,f=100,i=7,U=1;AAAA",
    ] {
        assert_eq!(
            reply_bytes(&a.feed(apc.as_bytes())),
            b"\x1b_Gi=7;ENOTSUP:Not supported\x1b\\",
            "{apc}"
        );
    }
    // Invalid key value and unknown action: EINVAL.
    assert_eq!(
        reply_bytes(&a.feed(b"a=p,i=7,x=abc")),
        b"\x1b_Gi=7;EINVAL:Invalid graphics command\x1b\\"
    );
    assert_eq!(
        reply_bytes(&a.feed(b"a=Z,i=7,I=2,p=3")),
        b"\x1b_Gi=7,I=2,p=3;EINVAL:Invalid graphics command\x1b\\"
    );
    // q=2 silences errors; no id or number: no reply at all.
    assert_eq!(a.feed(b"a=f,i=7,q=2"), Outcome::Ignored);
    assert_eq!(a.feed(b"a=f"), Outcome::Ignored);
    // q=1 silences OK but not errors.
    let Command::Put { ctl } = cmd(a.feed(b"a=p,i=7,q=1")) else {
        panic!()
    };
    assert!(ctl.reply_ok().is_none());
    assert!(ctl.reply_err(ImageError::NotFound).is_some());
}

#[test]
fn kitty_put_of_missing_image_is_enoent() {
    let mut store = ImageStore::new(ImageLimits::default());
    let Command::Put { ctl } = cmd(kitty_asm().feed(b"a=p,i=44")) else {
        panic!()
    };
    let res = store.place(place(ctl.image_id, 1, 0));
    assert_eq!(res, Err(ImageError::NotFound));
    assert_eq!(
        ctl.reply_for(res).unwrap().encode(),
        b"\x1b_Gi=44;ENOENT:Image not found\x1b\\"
    );
}

#[test]
fn kitty_zlib_roundtrip_and_bomb() {
    let raw = vec![7u8; 16];
    let apc = format!("f=32,s=2,v=2,o=z,i=1;{}", b64(&zlib(&raw)));
    let Command::Transmit { data, .. } = cmd(kitty_asm().feed(apc.as_bytes())) else {
        panic!()
    };
    assert_eq!(
        data,
        RawImage::Pixels {
            data: raw,
            width: 2,
            height: 2,
            alpha: true
        }
    );

    // 8 MiB of zeros compress to a few KiB; the declared 2x2 image allows 16 bytes.
    let bomb = zlib(&vec![0u8; 8 << 20]);
    assert!(bomb.len() < 64 * 1024);
    let apc = format!("f=32,s=2,v=2,o=z,i=1;{}", b64(&bomb));
    assert_eq!(
        reply_bytes(&kitty_asm().feed(apc.as_bytes())),
        b"\x1b_Gi=1;EFBIG:Image too large\x1b\\"
    );
    // PNG format: the cap is pixel limit x 4 bytes (4096 for 1024 pixels).
    let small = ImageLimits {
        max_pixels: 1024,
        ..ImageLimits::default()
    };
    let apc = format!("f=100,o=z,i=1;{}", b64(&bomb));
    assert_eq!(
        reply_bytes(&kitty::Assembler::new(small).feed(apc.as_bytes())),
        b"\x1b_Gi=1;EFBIG:Image too large\x1b\\"
    );
    assert_eq!(kitty::inflate(&bomb, 4096), Err(ImageError::TooLarge));
}

#[test]
fn kitty_oversize_header_refused_before_data() {
    let mut a = kitty_asm();
    let out = a.feed(b"f=32,s=100000,v=100000,i=3,m=1;AAAA");
    assert_eq!(reply_bytes(&out), b"\x1b_Gi=3;EFBIG:Image too large\x1b\\");
    assert!(!a.is_pending());
    // Within dimension limits but over the pixel limit.
    let small = ImageLimits {
        max_pixels: 100,
        ..ImageLimits::default()
    };
    let out = kitty::Assembler::new(small).feed(b"f=24,s=20,v=20,i=3;AAAA");
    assert_eq!(reply_bytes(&out), b"\x1b_Gi=3;EFBIG:Image too large\x1b\\");
}

#[test]
fn png_header_over_limit_refused_before_allocation() {
    let limits = ImageLimits::default();
    // 60000 x 60000 passes no limit; the file has no pixel data at all, so refusal can only
    // come from the header.
    let bytes = png_header_only(60000, 60000);
    assert_eq!(decode::encoded_dimensions(&bytes), Ok((60000, 60000)));
    assert_eq!(
        decode::decode_encoded(&bytes, &limits),
        Err(ImageError::TooLarge)
    );
    // Under the dimension limit but over max_pixels.
    let tight = ImageLimits {
        max_pixels: 1000,
        ..limits
    };
    let bytes = png_header_only(100, 100);
    assert_eq!(
        decode::decode_encoded(&bytes, &tight),
        Err(ImageError::TooLarge)
    );
}

// ---------- kitty file media (SEC-5) ----------

/// A directory removed on drop (also on panic); kitty `t=t` files live in it.
fn img_dir(tag: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(&format!("inkterm-t-img-{tag}-"))
        .tempdir()
        .unwrap()
}

fn temp_file(dir: &std::path::Path, tag: &str, content: &[u8]) -> std::path::PathBuf {
    let path = dir.join(format!("{tag}-tty-graphics-protocol.bin"));
    std::fs::write(&path, content).unwrap();
    path
}

fn file_apc(medium: char, path: &std::path::Path, extra: &str) -> String {
    format!(
        "a=T,f=100,t={medium},i=2{extra};{}",
        b64(path.to_str().unwrap().as_bytes())
    )
}

#[test]
fn kitty_file_transfer_refused_by_default() {
    let tmp = img_dir("default");
    let path = temp_file(tmp.path(), "default", &png(2, 2, [0, 255, 0, 255]));
    let mut a = kitty_asm();
    for m in ['f', 't', 's'] {
        assert_eq!(
            reply_bytes(&a.feed(file_apc(m, &path, "").as_bytes())),
            b"\x1b_Gi=2;ENOTSUP:Not supported\x1b\\",
            "t={m}"
        );
    }
    assert!(path.exists(), "a refused t=t must not delete the file");
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn kitty_file_transfer_rules_when_enabled() {
    let limits = ImageLimits {
        kitty_file_transfer: true,
        ..ImageLimits::default()
    };
    let tmp = img_dir("rules");
    let mut a = kitty::Assembler::with_temp_dir(limits, tmp.path().to_path_buf());
    let file = png(2, 2, [0, 255, 0, 255]);

    // t=f: a regular file works and is kept.
    let path = temp_file(tmp.path(), "f", &file);
    let Command::Transmit { data, .. } = cmd(a.feed(file_apc('f', &path, "").as_bytes())) else {
        panic!("t=f should work when enabled");
    };
    assert_eq!(data, RawImage::Encoded(file.clone()));
    assert!(path.exists());
    std::fs::remove_file(&path).unwrap();

    // t=t: inside the temp dir with the marker in the name; deleted afterwards.
    let path = temp_file(tmp.path(), "t", &file);
    assert!(matches!(
        a.feed(file_apc('t', &path, "").as_bytes()),
        Outcome::Command(Command::Transmit { .. })
    ));
    assert!(!path.exists(), "t=t files are deleted after reading");

    // t=t outside the allowed temp dir, or without the marker: refused, file kept.
    let other = img_dir("other");
    let mut strict = kitty::Assembler::with_temp_dir(limits, other.path().to_path_buf());
    let path = temp_file(tmp.path(), "outside", &file);
    assert!(matches!(
        strict.feed(file_apc('t', &path, "").as_bytes()),
        Outcome::Reply(_)
    ));
    assert!(path.exists());
    std::fs::remove_file(&path).unwrap();
    let plain = tmp.path().join("plain.png");
    std::fs::write(&plain, &file).unwrap();
    assert!(matches!(
        a.feed(file_apc('t', &plain, "").as_bytes()),
        Outcome::Reply(_)
    ));
    assert!(plain.exists());
    std::fs::remove_file(&plain).unwrap();

    // Symlink for t=t is refused.
    let target = temp_file(tmp.path(), "link-target", &file);
    let link = tmp.path().join("link-tty-graphics-protocol.bin");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(matches!(
        a.feed(file_apc('t', &link, "").as_bytes()),
        Outcome::Reply(_)
    ));
    assert!(target.exists());
    std::fs::remove_file(&link).unwrap();
    std::fs::remove_file(&target).unwrap();

    // Devices, kernel interfaces, relative paths, missing files, directories.
    for p in [
        "/dev/null",
        "/dev/zero",
        "/proc/self/status",
        "/sys/kernel",
        "/etc",
    ] {
        let out = a.feed(file_apc('f', std::path::Path::new(p), "").as_bytes());
        assert_eq!(
            reply_bytes(&out)[..9],
            b"\x1b_Gi=2;EN"[..9],
            "{p} must be refused"
        );
    }
    let out = a.feed(format!("a=T,f=100,t=f,i=2;{}", b64(b"relative.png")).as_bytes());
    assert_eq!(
        reply_bytes(&out),
        b"\x1b_Gi=2;EINVAL:Invalid graphics command\x1b\\"
    );
    let out = a.feed(file_apc('f', std::path::Path::new("/nonexistent/x.png"), "").as_bytes());
    assert_eq!(reply_bytes(&out), b"\x1b_Gi=2;ENOENT:Image not found\x1b\\");

    // Size limit applied; shared memory is never served.
    let tiny = ImageLimits {
        max_pixels: 4,
        kitty_file_transfer: true,
        ..ImageLimits::default()
    };
    let path = temp_file(tmp.path(), "big", &[0u8; 64]);
    let out = kitty::Assembler::with_temp_dir(tiny, tmp.path().to_path_buf())
        .feed(file_apc('f', &path, "").as_bytes());
    assert_eq!(reply_bytes(&out), b"\x1b_Gi=2;EFBIG:Image too large\x1b\\");
    std::fs::remove_file(&path).unwrap();
    let out = a.feed(file_apc('s', std::path::Path::new("/shm"), "").as_bytes());
    assert_eq!(reply_bytes(&out), b"\x1b_Gi=2;ENOTSUP:Not supported\x1b\\");
}

/// SEC-5 (Ghostty GHSA-mhff-mv4q-fp63): the `t=t` temp-dir check is component-wise, so a
/// sibling directory sharing the temp dir's name as a prefix is outside it. The file is kept.
#[test]
fn sec5_kitty_temp_sibling_dir_is_refused() {
    let limits = ImageLimits {
        kitty_file_transfer: true,
        ..ImageLimits::default()
    };
    let root_tmp = img_dir("sib");
    let root = root_tmp.path().to_path_buf();
    let temp = root.join("t");
    let sibling = root.join("tX");
    std::fs::create_dir_all(&temp).unwrap();
    std::fs::create_dir_all(&sibling).unwrap();
    let file = png(2, 2, [0, 255, 0, 255]);
    let name = "x-tty-graphics-protocol.png";
    let outside = sibling.join(name);
    let inside = temp.join(name);
    std::fs::write(&outside, &file).unwrap();
    std::fs::write(&inside, &file).unwrap();
    let mut a = kitty::Assembler::with_temp_dir(limits, temp.clone());
    assert_eq!(
        reply_bytes(&a.feed(file_apc('t', &outside, "").as_bytes())),
        b"\x1b_Gi=2;ENOTSUP:Not supported\x1b\\"
    );
    assert!(outside.exists(), "a refused t=t must not delete the file");
    // The same file name inside the real temp dir works (and is deleted).
    assert!(matches!(
        a.feed(file_apc('t', &inside, "").as_bytes()),
        Outcome::Command(Command::Transmit { .. })
    ));
    assert!(!inside.exists());
    // A `..` hop out of the temp dir into the sibling is refused after canonicalisation.
    let hop = temp.join("..").join("tX").join(name);
    assert_eq!(
        reply_bytes(&a.feed(file_apc('t', &hop, "").as_bytes())),
        b"\x1b_Gi=2;ENOTSUP:Not supported\x1b\\"
    );
    assert!(outside.exists());
}

/// SEC-5: a FIFO is refused (regular files only) and opening it never blocks, for `t=f` and
/// `t=t` (a named pipe in the temp dir with the protocol marker).
#[test]
fn sec5_kitty_file_fifo_is_refused_without_blocking() {
    let limits = ImageLimits {
        kitty_file_transfer: true,
        ..ImageLimits::default()
    };
    let tmp = img_dir("fifo");
    let dir = tmp.path().to_path_buf();
    let mut fifos = Vec::new();
    for medium in ['f', 't'] {
        let path = dir.join(format!("p{medium}-tty-graphics-protocol.fifo"));
        let c = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
        // SAFETY: `c` is a valid NUL-terminated path for the duration of the call.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        fifos.push((medium, path));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let dir2 = dir.clone();
    let fifos2 = fifos.clone();
    std::thread::spawn(move || {
        let mut a = kitty::Assembler::with_temp_dir(limits, dir2);
        let replies: Vec<Vec<u8>> = fifos2
            .iter()
            .map(|(m, p)| reply_bytes(&a.feed(file_apc(*m, p, "").as_bytes())))
            .collect();
        let _ = tx.send(replies);
    });
    let replies = rx
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("reading a FIFO must not block");
    for r in replies {
        assert_eq!(r, b"\x1b_Gi=2;ENOTSUP:Not supported\x1b\\");
    }
}

/// SEC-5 / FR-IMG-1: `t=s` (POSIX shared memory) is always refused with `ENOTSUP`, with the
/// file transfer switched on or off, whatever the name, and nothing is opened or unlinked.
#[test]
fn sec5_kitty_shm_medium_is_refused() {
    let tmp = img_dir("shm");
    let shm_like = tmp.path().join("shm");
    std::fs::write(&shm_like, png(2, 2, [1, 2, 3, 255])).unwrap();
    for transfer in [false, true] {
        let limits = ImageLimits {
            kitty_file_transfer: transfer,
            ..ImageLimits::default()
        };
        let mut a = kitty::Assembler::new(limits);
        for name in [
            &b"/shm"[..],
            b"shm",
            b"",
            shm_like.to_str().unwrap().as_bytes(),
        ] {
            let apc = format!("a=T,f=100,t=s,i=2;{}", b64(name));
            assert_eq!(
                reply_bytes(&a.feed(apc.as_bytes())),
                b"\x1b_Gi=2;ENOTSUP:Not supported\x1b\\",
                "transfer={transfer} name={name:?}"
            );
        }
        // Also with an explicit size / offset (the kitty `S=` / `O=` keys).
        let apc = format!("a=T,f=100,t=s,i=2,S=10,O=1;{}", b64(b"/shm"));
        assert_eq!(
            reply_bytes(&a.feed(apc.as_bytes())),
            b"\x1b_Gi=2;ENOTSUP:Not supported\x1b\\"
        );
    }
    assert!(shm_like.exists());
    std::fs::remove_file(&shm_like).unwrap();
}

// ---------- iTerm2 ----------

#[test]
fn iterm_file_args() {
    let file = png(4, 2, [1, 2, 3, 255]);
    let payload = format!(
        "File=name={};size={};width=10;height=50%;preserveAspectRatio=0;inline=1:{}",
        b64(b"foo.png"),
        file.len(),
        b64(&file)
    );
    let mut a = iterm::Assembler::new(ImageLimits::default());
    let img = a.feed(payload.as_bytes()).unwrap().unwrap();
    assert_eq!(img.data, file);
    assert_eq!(img.args.name.as_deref(), Some("foo.png"));
    assert_eq!(img.args.size, Some(file.len() as u64));
    assert_eq!(img.args.width, iterm::Dim::Cells(10));
    assert_eq!(img.args.height, iterm::Dim::Percent(50));
    assert!(!img.args.preserve_aspect && img.args.inline);

    let args = iterm::FileArgs::parse(b"width=80px;height=auto;inline=1").unwrap();
    assert_eq!(
        (args.width, args.height),
        (iterm::Dim::Pixels(80), iterm::Dim::Auto)
    );
    assert!(args.preserve_aspect);
    assert_eq!(
        iterm::FileArgs::parse(b"width=wide"),
        Err(ImageError::Invalid)
    );
}

#[test]
fn iterm_inline_zero_is_ignored_and_not_buffered() {
    let file = png(4, 2, [1, 2, 3, 255]);
    let payload = format!("File=name={};inline=0:{}", b64(b"x.png"), b64(&file));
    let mut a = iterm::Assembler::new(ImageLimits::default());
    assert_eq!(a.feed(payload.as_bytes()), Ok(None));
    // Without `inline` at all the default is a download too.
    let payload = format!("File=size=3:{}", b64(b"abc"));
    assert_eq!(a.feed(payload.as_bytes()), Ok(None));
    // Other 1337 sub-commands are not ours.
    assert_eq!(a.feed(b"SetMark"), Ok(None));
}

#[test]
fn iterm_cell_span_units() {
    let img = |w: &str, h: &str, keep: bool| {
        let mut a = iterm::FileArgs::parse(format!("width={w};height={h}").as_bytes()).unwrap();
        a.preserve_aspect = keep;
        a.cell_span(200, 100, 10, 20, 80, 24)
    };
    assert_eq!(img("auto", "auto", true), (20, 5));
    assert_eq!(img("10", "auto", true), (10, 3));
    assert_eq!(img("auto", "4", true), (16, 4));
    assert_eq!(img("100px", "auto", true), (10, 3));
    assert_eq!(img("50%", "auto", true), (40, 10));
    assert_eq!(img("10", "10", false), (10, 10));
    // Both given with aspect kept: fit inside the box.
    assert_eq!(img("10", "10", true), (10, 3));
}

#[test]
fn iterm_multipart() {
    let file = png(3, 3, [9, 9, 9, 255]);
    let enc = b64(&file);
    let (p1, p2) = enc.split_at(enc.len() / 2 / 4 * 4);
    let mut a = iterm::Assembler::new(ImageLimits::default());
    assert_eq!(a.feed(b"MultipartFile=inline=1;size=999"), Ok(None));
    assert!(a.is_pending());
    assert_eq!(a.feed(format!("FilePart={p1}").as_bytes()), Ok(None));
    assert_eq!(a.feed(format!("FilePart={p2}").as_bytes()), Ok(None));
    let img = a.feed(b"FileEnd").unwrap().unwrap();
    assert_eq!(img.data, file);
    assert!(!a.is_pending());
    // Parts without a start and a bare end are harmless.
    assert_eq!(a.feed(b"FilePart=AAAA"), Ok(None));
    assert_eq!(a.feed(b"FileEnd"), Ok(None));
}

#[test]
fn iterm_streamed_size_cap() {
    let small = ImageLimits {
        max_pixels: 64,
        ..ImageLimits::default()
    };
    // Declared size over the cap: refused at the header.
    let mut s = iterm::FileStream::new(&small);
    assert_eq!(s.push(b"size=100000;inline=1:"), Err(ImageError::TooLarge));
    // Undeclared data streams in until the cap (256 bytes) is hit.
    let mut s = iterm::FileStream::new(&small);
    s.push(b"inline=1:").unwrap();
    let chunk = b64(&[0u8; 120]);
    s.push(chunk.as_bytes()).unwrap();
    assert_eq!(
        s.push(chunk.as_bytes())
            .and_then(|()| s.push(chunk.as_bytes())),
        Err(ImageError::TooLarge)
    );
}

// ---------- sixel ----------

fn px(img: &DecodedImage, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * img.width + x) * 4) as usize;
    [
        img.rgba[i],
        img.rgba[i + 1],
        img.rgba[i + 2],
        img.rgba[i + 3],
    ]
}

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const CLEAR: [u8; 4] = [0; 4];

fn sx(data: &str) -> Result<DecodedImage, ImageError> {
    // P1 = 7: square pixels, so sizes equal the sixel grid.
    sixel::decode(data.as_bytes(), ImageLimits::default(), 7, 0)
}

#[test]
fn sixel_single_column_rgb() {
    let img = sx("#1;2;100;0;0#1~").unwrap();
    assert_eq!((img.width, img.height), (1, 6));
    for y in 0..6 {
        assert_eq!(px(&img, 0, y), RED);
    }
}

#[test]
fn sixel_repeat_bits_and_bands() {
    // Band 1: "!3A" = 3 columns with only the top bit; band 2: "@" = second pixel row.
    let img = sx("#1;2;100;0;0#2;2;0;100;0#1!3@$#2!2A-#2!2~").unwrap();
    assert_eq!((img.width, img.height), (3, 12));
    // '@' (value 1): row 0 of the band; '$' returns to column 0; 'A' (value 2): row 1.
    for x in 0..3 {
        assert_eq!(px(&img, x, 0), RED);
    }
    assert_eq!(px(&img, 0, 1), GREEN);
    assert_eq!(px(&img, 1, 1), GREEN);
    assert_eq!(px(&img, 2, 1), CLEAR);
    assert_eq!(px(&img, 0, 2), CLEAR);
    for y in 6..12 {
        assert_eq!(px(&img, 0, y), GREEN);
        assert_eq!(px(&img, 1, y), GREEN);
        assert_eq!(px(&img, 2, y), CLEAR);
    }
}

#[test]
fn sixel_hls_colours() {
    // DEC hue: 0 = blue, 120 = red, 240 = green.
    let img = sx("#1;1;120;50;100#1~#2;1;240;50;100#2~").unwrap();
    assert_eq!(img.width, 2);
    assert_eq!(px(&img, 0, 0), RED);
    // The second `~` continues in the next column: x = 1.
    assert_eq!(px(&img, 1, 0), GREEN);
    let img = sx("#3;1;0;50;100#3~").unwrap();
    assert_eq!(px(&img, 0, 0), [0, 0, 255, 255]);
}

#[test]
fn sixel_default_registers_and_wrap() {
    // Register 15 is the default white-ish (80 %); register 271 wraps to 15 with 256 colours.
    let a = sx("#15~").unwrap();
    assert_eq!(px(&a, 0, 0), [204, 204, 204, 255]);
    assert_eq!(px(&sx("#271~").unwrap(), 0, 0), px(&a, 0, 0));
    // With 1024 registers 271 is its own (black by default) register.
    let big = ImageLimits {
        sixel_color_registers: 1024,
        ..ImageLimits::default()
    };
    let img = sixel::decode(b"#271~", big, 7, 0).unwrap();
    assert_eq!(px(&img, 0, 0), [0, 0, 0, 255]);
}

#[test]
fn sixel_raster_attributes_and_aspect() {
    // Declared 4x6 even though only 2 columns are drawn; unset pixels stay transparent.
    let img = sx("\"1;1;4;6#1;2;100;0;0#1!2~").unwrap();
    assert_eq!((img.width, img.height), (4, 6));
    assert_eq!(px(&img, 1, 5), RED);
    assert_eq!(px(&img, 2, 5), CLEAR);
    // Raster aspect 2:1 (Pan=2, Pad=1): every row is doubled.
    let img = sx("\"2;1#1;2;100;0;0#1~").unwrap();
    assert_eq!((img.width, img.height), (1, 12));
    // 1:2 (Pan=1, Pad=2): every column is doubled.
    let img = sx("\"1;2#1;2;100;0;0#1~").unwrap();
    assert_eq!((img.width, img.height), (2, 6));
    // DCS P1 aspect (0 = 2:1) applies without raster attributes; raster attributes win.
    let img = sixel::decode(b"#1;2;100;0;0#1~", ImageLimits::default(), 0, 0).unwrap();
    assert_eq!((img.width, img.height), (1, 12));
    let img = sixel::decode(b"\"1;1#1;2;100;0;0#1~", ImageLimits::default(), 0, 0).unwrap();
    assert_eq!((img.width, img.height), (1, 6));
}

#[test]
fn sixel_streaming_split_anywhere() {
    let data = b"\"1;1;5;12#1;2;100;0;0#2;1;240;50;100#1!3~$#2!2@-#1!5~";
    let whole = sixel::decode(data, ImageLimits::default(), 7, 0).unwrap();
    for cut in 0..data.len() {
        let mut d = SixelDecoder::new(ImageLimits::default(), 7, 0);
        d.feed(&data[..cut]).unwrap();
        d.feed(&data[cut..]).unwrap();
        assert_eq!(d.finish().unwrap(), whole, "cut at {cut}");
    }
}

#[test]
fn sixel_limits() {
    // Oversize raster declaration is refused before any pixel exists.
    let mut d = SixelDecoder::new(ImageLimits::default(), 7, 0);
    assert_eq!(d.feed(b"\"1;1;100000;100000#1~"), Err(ImageError::TooLarge));
    assert_eq!(d.finish().err(), Some(ImageError::TooLarge));
    // Pixel limit without a declaration: a huge repeat stops at the pixel limit.
    let tight = ImageLimits {
        max_pixels: 600,
        ..ImageLimits::default()
    };
    let mut d = SixelDecoder::new(tight, 7, 0);
    d.feed(b"#1~").unwrap();
    assert_eq!(d.feed(b"!999999~"), Err(ImageError::TooLarge));
    // Many bands also hit the limit.
    let mut d = SixelDecoder::new(tight, 7, 0);
    let mut res = Ok(());
    for _ in 0..200 {
        res = d.feed(b"!20~-");
        if res.is_err() {
            break;
        }
    }
    assert_eq!(res, Err(ImageError::TooLarge));
    // Aspect scaling is checked against the limits too.
    let tight = ImageLimits {
        max_pixels: 8,
        ..ImageLimits::default()
    };
    assert_eq!(
        sixel::decode(b"\"5;1#1~", tight, 7, 0).err(),
        Some(ImageError::TooLarge)
    );
    // Empty image.
    assert_eq!(sx("").err(), Some(ImageError::Invalid));
}

// ---------- decode ----------

#[test]
fn decode_png_premultiplies() {
    let img =
        decode::decode_encoded(&png(2, 1, [200, 100, 50, 128]), &ImageLimits::default()).unwrap();
    assert_eq!((img.width, img.height), (2, 1));
    assert_eq!(px(&img, 0, 0), [100, 50, 25, 128]);
}

#[test]
fn decode_other_formats() {
    let rgb = image::RgbImage::from_pixel(4, 3, image::Rgb([10, 20, 30]));
    for fmt in [
        image::ImageFormat::Bmp,
        image::ImageFormat::Gif,
        image::ImageFormat::Jpeg,
    ] {
        let mut out = Cursor::new(Vec::new());
        rgb.write_to(&mut out, fmt).unwrap();
        let img = decode::decode_encoded(&out.into_inner(), &ImageLimits::default())
            .unwrap_or_else(|e| panic!("{fmt:?}: {e}"));
        assert_eq!((img.width, img.height), (4, 3), "{fmt:?}");
    }
    // Formats outside the list and garbage are refused.
    assert_eq!(
        decode::decode_encoded(b"II*\0\x08\0\0\0\0\0\0\0", &ImageLimits::default()).err(),
        Some(ImageError::Unsupported)
    );
    assert!(decode::decode_encoded(b"not an image", &ImageLimits::default()).is_err());
}

#[test]
fn decode_raw_checks_length() {
    let l = ImageLimits::default();
    assert!(decode::decode_raw(&[0; 12], 2, 2, false, &l).is_ok());
    assert_eq!(
        decode::decode_raw(&[0; 11], 2, 2, false, &l).err(),
        Some(ImageError::Invalid)
    );
    assert_eq!(
        decode::decode_raw(&[], 0, 2, true, &l).err(),
        Some(ImageError::Invalid)
    );
    let img = decode::decode_raw(&[255, 0, 0, 255, 0, 0, 0, 0], 2, 1, true, &l).unwrap();
    assert_eq!(px(&img, 0, 0), RED);
}

#[test]
fn pool_decodes_and_times_out() {
    let mut pool = DecodePool::with_timeout(Duration::from_millis(150));
    pool.submit_encoded(1, png(2, 2, [1, 2, 3, 255]), ImageLimits::default())
        .unwrap();
    pool.submit_encoded(2, b"garbage".to_vec(), ImageLimits::default())
        .unwrap();
    // Two slow jobs occupy both workers past the deadline; their results arrive late.
    let slow = |n: u64| {
        Box::new(move || {
            std::thread::sleep(Duration::from_millis(500));
            Ok(DecodedImage {
                width: 1,
                height: 1,
                rgba: vec![n as u8; 4],
            })
        })
    };
    pool.submit(3, slow(3)).unwrap();
    pool.submit(4, slow(4)).unwrap();
    let mut got = std::collections::HashMap::new();
    let start = std::time::Instant::now();
    while got.len() < 4 && start.elapsed() < Duration::from_secs(3) {
        got.extend(pool.poll());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(matches!(got[&1], DecodeOutcome::Done(ref i) if i.width == 2));
    assert!(matches!(got[&2], DecodeOutcome::Failed(_)));
    assert_eq!(got[&3], DecodeOutcome::Failed(ImageError::Timeout));
    assert_eq!(got[&4], DecodeOutcome::Failed(ImageError::Timeout));
    // The late results are dropped, never delivered.
    std::thread::sleep(Duration::from_millis(700));
    assert!(pool.poll().is_empty());
    assert_eq!(pool.pending(), 0);
}

#[test]
fn pool_survives_panicking_job() {
    let mut pool = DecodePool::new();
    pool.submit(1, Box::new(|| panic!("decoder bug"))).unwrap();
    let mut out = Vec::new();
    let start = std::time::Instant::now();
    while out.is_empty() && start.elapsed() < Duration::from_secs(2) {
        out = pool.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(matches!(out[0].1, DecodeOutcome::Failed(_)));
}

// ---------- store ----------

#[test]
fn store_lru_eviction() {
    // 10x10 RGBA = 400 bytes; room for three.
    let limits = ImageLimits {
        memory_limit: 1300,
        ..ImageLimits::default()
    };
    let mut s = ImageStore::new(limits);
    let a = s.insert(Some(1), None, dec_img(10, 10)).unwrap();
    let b = s.insert(Some(2), None, dec_img(10, 10)).unwrap();
    let c = s.insert(Some(3), None, dec_img(10, 10)).unwrap();
    for id in [a, b, c] {
        s.place(Placement {
            crop: ImageCrop {
                x: 0,
                y: 0,
                w: 10,
                h: 10,
            },
            ..place(id, 1, id as usize)
        })
        .unwrap();
    }
    s.touch(a); // 2 is now the least recently used.
    let d = s.insert(Some(4), None, dec_img(10, 10)).unwrap();
    assert!(s.has_image(a) && !s.has_image(b) && s.has_image(c) && s.has_image(d));
    assert_eq!(s.image_count(), 3);
    assert_eq!(s.used_bytes(), 1200);
    // Placements of the evicted image went with it.
    assert_eq!(s.placement_count(), 2);
    assert!(s.views(|_| true).iter().all(|v| v.image_id != b));
    // A single image over the limit is refused outright and evicts nothing.
    assert_eq!(
        s.insert(Some(5), None, dec_img(20, 20)),
        Err(ImageError::TooLarge)
    );
    assert_eq!(s.image_count(), 3);
    // Shrinking the limit evicts at once; a zero limit stores nothing.
    s.set_limits(ImageLimits {
        memory_limit: 400,
        ..limits
    });
    assert_eq!(s.image_count(), 1);
    s.set_limits(ImageLimits {
        memory_limit: 0,
        ..limits
    });
    assert_eq!(s.image_count(), 0);
    assert_eq!(
        s.insert(Some(6), None, dec_img(1, 1)),
        Err(ImageError::TooLarge)
    );
}

#[test]
fn store_replace_bumps_generation_and_drops_placements() {
    let mut s = ImageStore::new(ImageLimits::default());
    s.insert(Some(1), Some(77), dec_img(4, 4)).unwrap();
    s.place(Placement {
        crop: ImageCrop {
            x: 0,
            y: 0,
            w: 4,
            h: 4,
        },
        ..place(1, 3, 2)
    })
    .unwrap();
    let g1 = s.views(|_| true)[0].generation;
    s.insert(Some(1), Some(77), dec_img(4, 4)).unwrap();
    // Re-transmitting an id removes its placements (kitty behaviour).
    assert_eq!(s.placement_count(), 0);
    s.place(Placement {
        crop: ImageCrop {
            x: 0,
            y: 0,
            w: 4,
            h: 4,
        },
        ..place(1, 3, 2)
    })
    .unwrap();
    let v = s.views(|_| true);
    assert_eq!(v.len(), 1);
    assert!(v[0].generation > g1);
    assert_eq!(s.used_bytes(), 64);
    assert_eq!(s.id_for_number(77), Some(1));
    // Auto ids never collide with client ids.
    let auto = s.insert(None, None, dec_img(1, 1)).unwrap();
    assert!(auto >= 1 << 31);
    // Placement id replaces the same placement.
    let p = Placement {
        placement_id: Some(5),
        crop: ImageCrop {
            x: 0,
            y: 0,
            w: 4,
            h: 4,
        },
        ..place(1, 9, 0)
    };
    s.place(p).unwrap();
    s.place(Placement { col: 7, ..p }).unwrap();
    assert_eq!(s.placement_count(), 2);
    // Invalid crop is refused.
    assert_eq!(
        s.place(Placement {
            crop: ImageCrop {
                x: 2,
                y: 0,
                w: 4,
                h: 4
            },
            ..place(1, 1, 0)
        }),
        Err(ImageError::Invalid)
    );
}

#[test]
fn store_delete_variants() {
    let limits = ImageLimits::default();
    let crop = ImageCrop {
        x: 0,
        y: 0,
        w: 2,
        h: 2,
    };
    let mk = || {
        let mut s = ImageStore::new(limits);
        s.insert(Some(1), Some(10), dec_img(2, 2)).unwrap();
        s.insert(Some(2), None, dec_img(2, 2)).unwrap();
        s.place(Placement {
            placement_id: Some(1),
            crop,
            rows: 2,
            ..place(1, 5, 3)
        })
        .unwrap();
        s.place(Placement {
            placement_id: Some(2),
            crop,
            z: -1,
            ..place(1, 9, 0)
        })
        .unwrap();
        s.place(Placement {
            crop,
            ..place(2, 5, 10)
        })
        .unwrap();
        s
    };
    // By id and placement id.
    let mut s = mk();
    assert_eq!(
        s.delete(&DeleteSpec::Id {
            id: 1,
            placement: Some(2),
            free: false
        }),
        1
    );
    assert_eq!(s.placement_count(), 2);
    // By id, freeing: the image goes too.
    let mut s = mk();
    assert_eq!(
        s.delete(&DeleteSpec::Id {
            id: 1,
            placement: None,
            free: true
        }),
        2
    );
    assert!(!s.has_image(1) && s.has_image(2));
    // By number.
    let mut s = mk();
    assert_eq!(
        s.delete(&DeleteSpec::Number {
            number: 10,
            placement: None,
            free: false
        }),
        2
    );
    assert!(s.has_image(1));
    // At a cell: line 6 is the second row of the first placement (rows = 2); cols 3..5.
    let mut s = mk();
    assert_eq!(
        s.delete(&DeleteSpec::Cell {
            line: line(6),
            col: 4,
            z: None,
            free: false
        }),
        1
    );
    assert_eq!(
        s.delete(&DeleteSpec::Cell {
            line: line(6),
            col: 4,
            z: None,
            free: false
        }),
        0
    );
    // Cell with z filter.
    let mut s = mk();
    assert_eq!(
        s.delete(&DeleteSpec::Cell {
            line: line(9),
            col: 0,
            z: Some(7),
            free: false
        }),
        0
    );
    assert_eq!(
        s.delete(&DeleteSpec::Cell {
            line: line(9),
            col: 1,
            z: Some(-1),
            free: false
        }),
        1
    );
    // Column, row, z.
    let mut s = mk();
    assert_eq!(
        s.delete(&DeleteSpec::Column {
            col: 10,
            free: false
        }),
        1
    );
    assert_eq!(
        s.delete(&DeleteSpec::Row {
            line: line(5),
            free: false
        }),
        1
    );
    assert_eq!(s.delete(&DeleteSpec::Z { z: -1, free: false }), 1);
    assert_eq!(s.placement_count(), 0);
    assert_eq!(s.image_count(), 2);
    // All, freeing everything.
    let mut s = mk();
    assert_eq!(s.delete(&DeleteSpec::All { free: true }), 3);
    assert_eq!((s.image_count(), s.used_bytes()), (0, 0));
    // Alternate-screen lines are a different id space.
    let mut s = mk();
    let alt = LineId {
        screen: Screen::Alternate,
        value: 5,
    };
    assert_eq!(
        s.delete(&DeleteSpec::Row {
            line: alt,
            free: false
        }),
        0
    );
    // Erased cells drop the anchored placements.
    assert_eq!(s.remove_anchored(line(5), 0, 5), 1);
    assert_eq!(s.retain_placements(|p| p.z >= 0), 1);
}

#[test]
fn delete_target_resolves_to_spec() {
    let cursor = (line(40), 6);
    let rows = |y: u32| Some(line(30 + u64::from(y)));
    assert_eq!(
        DeleteTarget::AtCursor.to_spec(true, cursor, rows),
        Some(DeleteSpec::Cell {
            line: line(40),
            col: 6,
            z: None,
            free: true
        })
    );
    assert_eq!(
        DeleteTarget::Cell {
            x: 3,
            y: 2,
            z: Some(1)
        }
        .to_spec(false, cursor, rows),
        Some(DeleteSpec::Cell {
            line: line(32),
            col: 2,
            z: Some(1),
            free: false
        })
    );
    assert_eq!(
        DeleteTarget::Row { y: 1 }.to_spec(false, cursor, |_| None),
        None
    );
}

#[test]
fn helpers_resolve_crop_and_span() {
    assert_eq!(
        resolve_crop(10, 10, 2, 3, 0, 0),
        Some(ImageCrop {
            x: 2,
            y: 3,
            w: 8,
            h: 7
        })
    );
    assert_eq!(
        resolve_crop(10, 10, 2, 3, 100, 4),
        Some(ImageCrop {
            x: 2,
            y: 3,
            w: 8,
            h: 4
        })
    );
    assert_eq!(resolve_crop(10, 10, 10, 0, 1, 1), None);
    assert_eq!(resolve_span(100, 50, None, None, 10, 20), (10, 3));
    assert_eq!(resolve_span(100, 50, Some(5), None, 10, 20), (5, 2));
    assert_eq!(resolve_span(100, 50, None, Some(4), 10, 20), (16, 4));
    assert_eq!(resolve_span(100, 50, Some(3), Some(9), 10, 20), (3, 9));
    assert_eq!(resolve_span(1, 1, None, None, 0, 0), (1, 1));
}

#[test]
fn limits_from_config_clamp() {
    let l = ImageLimits::from_config(0, 0, 9999, 1, true);
    assert_eq!(
        (l.max_pixels, l.max_dimension, l.sixel_color_registers),
        (1, 1, 2)
    );
    assert_eq!(l.memory_limit, 4096 * 1024 * 1024);
    assert!(l.kitty_file_transfer);
    assert_eq!(
        ImageLimits::default().check_dims(16385, 1),
        Err(ImageError::TooLarge)
    );
    assert_eq!(
        ImageLimits::default().check_dims(16384, 4097),
        Err(ImageError::TooLarge)
    );
    assert_eq!(ImageLimits::default().check_dims(16384, 4096), Ok(()));
}

// ---------- robustness: no input panics ----------

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn kitty_never_panics(chunks in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..300), 1..6)) {
        let mut a = kitty::Assembler::new(ImageLimits { max_pixels: 4096, ..ImageLimits::default() });
        for c in &chunks {
            let _ = a.feed(c);
        }
    }

    #[test]
    fn kitty_structured_never_panics(
        keys in proptest::collection::vec(("[a-zA-Z]", "[0-9a-z=-]{0,6}"), 0..12),
        payload in "[A-Za-z0-9+/=]{0,200}",
    ) {
        let ctl: Vec<String> = keys.iter().map(|(k, v)| format!("{k}={v}")).collect();
        let apc = format!("{};{payload}", ctl.join(","));
        let mut a = kitty::Assembler::new(ImageLimits { max_pixels: 4096, ..ImageLimits::default() });
        let _ = a.feed(apc.as_bytes());
        let _ = a.feed(b"m=0;AAAA");
    }

    #[test]
    fn iterm_never_panics(parts in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..300), 1..6)) {
        let mut a = iterm::Assembler::new(ImageLimits { max_pixels: 4096, ..ImageLimits::default() });
        for p in &parts {
            let _ = a.feed(p);
            let mut with_prefix = b"File=inline=1:".to_vec();
            with_prefix.extend_from_slice(p);
            let _ = a.feed(&with_prefix);
            let mut multi = b"FilePart=".to_vec();
            multi.extend_from_slice(p);
            let _ = a.feed(b"MultipartFile=inline=1");
            let _ = a.feed(&multi);
            let _ = a.feed(b"FileEnd");
        }
        let _ = iterm::FileArgs::parse(&parts[0]);
    }

    #[test]
    fn sixel_never_panics(data in proptest::collection::vec(any::<u8>(), 0..600), p1 in 0u32..12, p2 in 0u32..4) {
        let limits = ImageLimits { max_pixels: 10_000, max_dimension: 200, ..ImageLimits::default() };
        let mut d = SixelDecoder::new(limits, p1, p2);
        let _ = d.feed(&data);
        let _ = d.finish();
    }

    #[test]
    fn sixel_alphabet_never_panics(data in "[#!\"$;0-9?-~ -]{0,400}") {
        let limits = ImageLimits { max_pixels: 10_000, max_dimension: 200, ..ImageLimits::default() };
        let mut d = SixelDecoder::new(limits, 0, 0);
        let _ = d.feed(data.as_bytes());
        if let Ok(img) = d.finish() {
            prop_assert_eq!(img.rgba.len(), (img.width * img.height * 4) as usize);
            prop_assert!(u64::from(img.width) * u64::from(img.height) <= 10_000);
        }
    }

    #[test]
    fn decoders_never_panic(data in proptest::collection::vec(any::<u8>(), 0..400)) {
        let limits = ImageLimits { max_pixels: 4096, ..ImageLimits::default() };
        let _ = decode::decode_encoded(&data, &limits);
        let _ = decode::decode_raw(&data, 4, 4, true, &limits);
        let _ = decode::base64_decode(&data, 100);
        let _ = kitty::inflate(&data, 1000);
        // A valid PNG signature in front reaches the format decoders.
        let mut with_sig = b"\x89PNG\r\n\x1a\n".to_vec();
        with_sig.extend_from_slice(&data);
        let _ = decode::decode_encoded(&with_sig, &limits);
        let mut with_bm = b"BM".to_vec();
        with_bm.extend_from_slice(&data);
        let _ = decode::decode_encoded(&with_bm, &limits);
    }
}

// ---------- review fixes ----------

fn drain(
    pool: &mut DecodePool,
    want: usize,
    secs: u64,
) -> std::collections::HashMap<u64, DecodeOutcome> {
    let mut got = std::collections::HashMap::new();
    let start = std::time::Instant::now();
    while got.len() < want && start.elapsed() < Duration::from_secs(secs) {
        got.extend(pool.poll());
        std::thread::sleep(Duration::from_millis(5));
    }
    got
}

#[test]
fn pool_deadline_starts_at_dequeue() {
    // Four jobs on two workers with a timeout of 1.5 job lengths: the second pair waits one
    // job length in the queue (2.5 job lengths after submit when it finishes) but only runs
    // one, so the result proves the deadline starts at dequeue. A shared CI runner is slow, so
    // the whole scale is enlarged there; the ratio, which is what the test proves, is kept.
    let scale = if std::env::var_os("CI").is_some() {
        5
    } else {
        1
    };
    let job = 200 * scale;
    let mut pool = DecodePool::with_timeout(Duration::from_millis(3 * job / 2));
    for n in 0..4u64 {
        pool.submit(
            n,
            Box::new(move || {
                std::thread::sleep(Duration::from_millis(job));
                Ok(dec_img(1, 1))
            }),
        )
        .unwrap();
    }
    let got = drain(&mut pool, 4, 3 * scale);
    assert_eq!(got.len(), 4);
    assert!(
        got.values().all(|o| matches!(o, DecodeOutcome::Done(_))),
        "{got:?}"
    );
}

#[test]
fn pool_cancelled_jobs_are_skipped_and_queue_is_bounded() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let mut pool = DecodePool::with_timeout(Duration::from_secs(5));
    let slow = || -> Box<dyn FnOnce() -> Result<DecodedImage, ImageError> + Send> {
        Box::new(|| {
            std::thread::sleep(Duration::from_millis(300));
            Ok(dec_img(1, 1))
        })
    };
    pool.submit(1, slow()).unwrap();
    pool.submit(2, slow()).unwrap();
    std::thread::sleep(Duration::from_millis(50)); // both workers are busy now
    let ran = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&ran);
    pool.submit(
        3,
        Box::new(move || {
            flag.store(true, Ordering::SeqCst);
            Ok(dec_img(1, 1))
        }),
    )
    .unwrap();
    pool.cancel(3);
    let got = drain(&mut pool, 3, 2);
    assert!(got.contains_key(&1) && got.contains_key(&2));
    assert!(!got.contains_key(&3));
    std::thread::sleep(Duration::from_millis(100));
    assert!(!ran.load(Ordering::SeqCst), "a cancelled job must not run");
    assert!(pool.poll().is_empty());

    // Bounded queue: with both workers busy, submissions are refused past the depth.
    let mut pool = DecodePool::with_timeout(Duration::from_secs(5));
    pool.submit(100, slow()).unwrap();
    pool.submit(101, slow()).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    let mut busy = false;
    for n in 0..64u64 {
        if pool.submit(n, slow()).is_err() {
            busy = true;
            assert!(n >= 16, "queue depth is 16, refused at {n}");
            break;
        }
    }
    assert!(busy, "a full queue must refuse");
}

#[test]
fn store_id_range_delete_and_kitty_r() {
    let crop = ImageCrop {
        x: 0,
        y: 0,
        w: 2,
        h: 2,
    };
    let mut s = ImageStore::new(ImageLimits::default());
    for id in 1..=4 {
        s.insert(Some(id), None, dec_img(2, 2)).unwrap();
        s.place(Placement {
            crop,
            ..place(id, 1, id as usize)
        })
        .unwrap();
    }
    assert_eq!(
        s.delete(&DeleteSpec::IdRange {
            lo: 2,
            hi: 3,
            free: true
        }),
        2
    );
    assert!(s.has_image(1) && !s.has_image(2) && !s.has_image(3) && s.has_image(4));
    let Command::Delete { target, free, .. } = cmd(kitty_asm().feed(b"a=d,d=R,x=2,y=3")) else {
        panic!()
    };
    assert_eq!(
        (target, free),
        (DeleteTarget::IdRange { lo: 2, hi: 3 }, true)
    );
    assert_eq!(
        reply_bytes(&kitty_asm().feed(b"a=d,d=r,x=5,y=3,i=1")),
        b"\x1b_Gi=1;EINVAL:Invalid graphics command\x1b\\"
    );
}

#[test]
fn kitty_zlib_input_cap_and_memory_limit() {
    // 100x100 RGBA = 40000 bytes; the compressed input may be raw + raw/1000 + 1024 at most.
    let over = format!("f=32,s=100,v=100,o=z,i=1;{}", b64(&vec![1u8; 41_100]));
    assert_eq!(
        reply_bytes(&kitty_asm().feed(over.as_bytes())),
        b"\x1b_Gi=1;EFBIG:Image too large\x1b\\"
    );
    // The decoded image must fit the memory limit; a limit of 0 refuses all raw images.
    for limit in [0usize, 39_999] {
        let l = ImageLimits {
            memory_limit: limit,
            ..ImageLimits::default()
        };
        assert_eq!(
            reply_bytes(&kitty::Assembler::new(l).feed(b"f=32,s=100,v=100,i=1;AAAA")),
            b"\x1b_Gi=1;EFBIG:Image too large\x1b\\"
        );
    }
}

#[test]
fn base64_padding_at_chunk_boundary_does_not_end_the_stream() {
    let mut s = decode::Base64Stream::default();
    let mut out = Vec::new();
    s.push(b"QQ==", &mut out, 100).unwrap();
    s.push(b"QkM=", &mut out, 100).unwrap();
    assert_eq!(out, b"ABC");
    assert_eq!(decode::base64_decode(b"QQ==QkM=", 100).unwrap(), b"ABC");
}

#[test]
fn dest_size_resolution_and_register_cap() {
    let crop = ImageCrop {
        x: 0,
        y: 0,
        w: 30,
        h: 20,
    };
    assert_eq!(
        inkterm_term::images::resolve_dest(crop, false, (3, 1), 10, 20),
        (30, 20)
    );
    assert_eq!(
        inkterm_term::images::resolve_dest(crop, true, (5, 2), 10, 20),
        (50, 40)
    );
    assert_eq!(
        resolve_span(u32::MAX, 1, Some(u32::MAX), None, u32::MAX, 1).0,
        u16::MAX
    );
    assert_eq!(
        ImageLimits::from_config(1, 1, 1, 4096, false).sixel_color_registers,
        1024
    );
    let mut s = ImageStore::new(ImageLimits::default());
    s.insert(Some(1), None, dec_img(2, 2)).unwrap();
    let bad = Placement {
        dest_w: 0,
        ..place(1, 1, 0)
    };
    assert_eq!(
        s.place(Placement {
            crop: ImageCrop {
                x: 0,
                y: 0,
                w: 2,
                h: 2
            },
            ..bad
        }),
        Err(ImageError::Invalid)
    );
}

#[test]
fn big_16bit_png_refused_by_peak_memory() {
    // 16-bit RGBA: 8 bytes decoded + 4 for the RGBA copy = 12 per pixel > 8 per pixel of limit.
    let img = image::ImageBuffer::<image::Rgba<u16>, Vec<u16>>::from_pixel(
        10,
        10,
        image::Rgba([1u16, 2, 3, 4]),
    );
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    let bytes = out.into_inner();
    let tight = ImageLimits {
        max_pixels: 100,
        ..ImageLimits::default()
    };
    assert_eq!(
        decode::decode_encoded(&bytes, &tight),
        Err(ImageError::TooLarge)
    );
    let roomy = ImageLimits {
        max_pixels: 1000,
        ..ImageLimits::default()
    };
    assert!(decode::decode_encoded(&bytes, &roomy).is_ok());
}

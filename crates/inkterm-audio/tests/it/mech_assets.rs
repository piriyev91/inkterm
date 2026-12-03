//! The recorded mechanical-pack files (sound-pack.md section 4 and 5): format, size budget,
//! onset, embedding and provenance (ASSETS.md rows and hashes, licences, NOTICE).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use inkterm_audio::bank::{Bank, Slot};
use inkterm_audio::trim::{self, BUDGET_BYTES, ONSET_LEVEL, ONSET_WITHIN};
use inkterm_audio::{MechClass, wav};

/// Classes without samples (none: D176 derived the missing ones from S1).
const PENDING: [MechClass; 0] = [];

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `(file name, bytes)` of every `assets/sounds/mech_*.wav`, sorted by name.
fn mech_files() -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    for e in std::fs::read_dir(repo().join("assets/sounds")).unwrap() {
        let e = e.unwrap();
        let name = e.file_name().into_string().unwrap();
        if name.starts_with("mech_") && name.rsplit_once('.').is_some_and(|(_, e)| e == "wav") {
            out.insert(name, std::fs::read(e.path()).unwrap());
        }
    }
    out
}

/// More variants than any class may have; bounds the numbering scan.
const MAX_ON_DISK: usize = 64;

fn variants_on_disk(files: &BTreeMap<String, Vec<u8>>, class: MechClass, up: bool) -> usize {
    (0..MAX_ON_DISK)
        .take_while(|&n| files.contains_key(&class.file_name(up, n)))
        .count()
}

#[test]
fn mech_assets_format() {
    let files = mech_files();
    let mut total = 0;
    for (name, bytes) in &files {
        let w = wav::decode(bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(w.sample_rate, 48_000, "{name}");
        // 44-byte canonical header: the codec cannot add anything else.
        assert_eq!(bytes.len(), 44 + 2 * w.samples.len(), "{name}");
        total += bytes.len();
        // Length caps, by class and direction (parsed back from the file name).
        let stem = name
            .strip_prefix("mech_")
            .unwrap()
            .strip_suffix(".wav")
            .unwrap();
        let mut parts = stem.split('_');
        let class = MechClass::from_stem(parts.next().unwrap()).unwrap_or_else(|| panic!("{name}"));
        let up = match parts.next() {
            Some("down") => false,
            Some("up") => true,
            _ => panic!("bad file name {name}"),
        };
        let cap = (w.sample_rate / 1000 * class.max_ms(up)) as usize;
        assert!(
            w.samples.len() <= cap,
            "{name}: {} samples over the {cap} cap",
            w.samples.len()
        );
        // First sample above -40 dBFS within 2 ms (96 samples) of the file start.
        let onset = w
            .samples
            .iter()
            .position(|&s| f32::from(s).abs() / 32768.0 >= ONSET_LEVEL)
            .unwrap_or_else(|| panic!("{name}: never reaches -40 dBFS"));
        assert!(onset <= ONSET_WITHIN, "{name}: onset at sample {onset}");
        assert_eq!(
            w.samples.last().copied(),
            Some(0),
            "{name} ends faded to zero"
        );
    }
    assert!(
        total <= BUDGET_BYTES,
        "{total} bytes over the {BUDGET_BYTES} budget"
    );
    // Variants per class and direction: 3 to 5, numbered from 0 without gaps; the classes
    // that still lack samples have none.
    for class in MechClass::ALL {
        for up in [false, true] {
            let n = variants_on_disk(&files, class, up);
            let listed = files
                .keys()
                .filter(|k| {
                    k.starts_with(&format!(
                        "mech_{}_{}_",
                        class.stem(),
                        if up { "up" } else { "down" }
                    ))
                })
                .count();
            assert_eq!(n, listed, "{} up={up}: numbering has gaps", class.stem());
            if PENDING.contains(&class) {
                assert_eq!(n, 0, "{} is pending, remove it from PENDING", class.stem());
            } else {
                assert!(
                    (3..=5).contains(&n),
                    "{} up={up}: {n} variants",
                    class.stem()
                );
            }
        }
    }
}

#[test]
fn mech_pack_is_complete() {
    let files = mech_files();
    for class in MechClass::ALL {
        for up in [false, true] {
            let n = variants_on_disk(&files, class, up);
            assert!(
                (3..=5).contains(&n),
                "{} up={up}: {n} variants",
                class.stem()
            );
        }
    }
}

#[test]
fn mech_assets_are_embedded_exactly_as_committed() {
    let files = mech_files();
    let bank = Bank::load();
    for class in MechClass::ALL {
        for up in [false, true] {
            let slot = Slot::Mech { class, up };
            assert_eq!(bank.variants(slot), variants_on_disk(&files, class, up));
            for n in 0..bank.variants(slot) {
                let disk = wav::decode(&files[&class.file_name(up, n)])
                    .unwrap()
                    .to_f32();
                assert_eq!(&bank.samples(slot, n).unwrap()[..], &disk[..]);
            }
        }
    }
}

// ------------------------------------------------------------------ provenance

/// SHA-256 (FIPS 180-4), for the provenance check only.
#[allow(clippy::too_many_lines)] // the round constants alone take 30 lines
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 64];
        for (i, c) in block.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    }
    h.iter().fold(String::new(), |mut out, x| {
        let _ = write!(out, "{x:08x}");
        out
    })
}

#[test]
fn sha256_matches_known_vectors() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

/// One source block of ASSETS.md (`### Source S<n>`): its fields by name.
struct Source {
    id: String,
    fields: BTreeMap<String, String>,
}

/// File rows (file, source, cut range, SHA-256) and the source blocks of the recorded section.
type Rows = BTreeMap<String, (String, String, String)>;

fn parse_assets(md: &str) -> (Rows, Vec<Source>) {
    let start = md
        .find("## Sounds (recorded, mechanical pack")
        .expect("recorded sounds section in ASSETS.md");
    let section = &md[start..];
    let end = section[3..].find("\n## ").map_or(section.len(), |i| i + 3);
    let section = &section[..end];
    let mut rows = BTreeMap::new();
    let mut sources: Vec<Source> = Vec::new();
    for line in section.lines() {
        if let Some(id) = line.strip_prefix("### Source ") {
            sources.push(Source {
                id: id.trim().to_owned(),
                fields: BTreeMap::new(),
            });
            continue;
        }
        let cells: Vec<&str> = line
            .trim()
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        let tick = |s: &str| s.trim_matches('`').to_owned();
        if cells.len() == 6 && cells[0].starts_with("`mech_") {
            rows.insert(
                tick(cells[0]),
                (
                    cells[1].to_owned(),
                    format!("{} {} {}", cells[2], cells[3], cells[4]),
                    tick(cells[5]),
                ),
            );
        } else if cells.len() == 2
            && let Some(src) = sources.last_mut()
        {
            src.fields.insert(cells[0].to_owned(), cells[1].to_owned());
        }
    }
    (rows, sources)
}

#[test]
fn mech_assets_provenance() {
    let md = std::fs::read_to_string(repo().join("assets/ASSETS.md")).unwrap();
    let (rows, sources) = parse_assets(&md);
    let files = mech_files();

    // Every committed file has a row with the right hash; every row has a file.
    for (name, bytes) in &files {
        let row = rows
            .get(name)
            .unwrap_or_else(|| panic!("{name}: no row in ASSETS.md"));
        assert_eq!(
            row.2,
            sha256_hex(bytes),
            "{name}: SHA-256 differs from ASSETS.md"
        );
    }
    for name in rows.keys() {
        assert!(
            files.contains_key(name),
            "ASSETS.md lists {name} but the file is missing"
        );
    }

    // Row source and cut range agree with the checked-in cut list.
    let cuts = trim::parse_cuts(
        &std::fs::read_to_string(repo().join("tools/sounds/mechanical-cuts.toml")).unwrap(),
    )
    .unwrap();
    assert_eq!(cuts.cuts.len(), rows.len(), "one cut per row");
    for cut in &cuts.cuts {
        let row = &rows[&cut.file_name()];
        assert_eq!(
            row.1,
            format!(
                "{}..{} x{:.2} {:.1} dB",
                cut.start, cut.end, cut.pitch, cut.gain_db
            ),
            "{}",
            cut.file_name()
        );
        assert!(
            sources.iter().any(|s| s.id == row.0),
            "{}: unknown source {}",
            cut.file_name(),
            row.0
        );
    }

    // Every source: a licence of CC0-1.0 or public-domain, a URL, an author and a 64-hex hash;
    // the cut list names an existing source file and NOTICE names every source.
    assert!(!sources.is_empty(), "no source block");
    let notice = std::fs::read_to_string(repo().join("NOTICE")).unwrap();
    for s in &sources {
        let licence = s
            .fields
            .get("Licence")
            .unwrap_or_else(|| panic!("source {}: no Licence", s.id));
        assert!(
            licence.starts_with("CC0-1.0") || licence.starts_with("public-domain"),
            "source {}: licence {licence:?} is neither CC0-1.0 nor public-domain",
            s.id
        );
        let hash = s
            .fields
            .get("SHA-256 (original)")
            .unwrap()
            .trim_matches('`');
        assert!(
            hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
            "{}",
            s.id
        );
        let url = s
            .fields
            .get("URL")
            .unwrap_or_else(|| panic!("source {}: no URL", s.id));
        assert!(
            notice.contains(url.as_str()),
            "NOTICE does not name source {} ({url})",
            s.id
        );
        let author = s.fields.get("Author").unwrap();
        assert!(
            notice.contains(author.as_str()),
            "NOTICE does not name the author {author}"
        );
    }
    assert!(
        sources.iter().any(|s| s
            .fields
            .get("Original filename")
            .is_some_and(|f| f.trim_matches('`') == cuts.source)),
        "the cut list's source {} has no block in ASSETS.md",
        cuts.source
    );
}

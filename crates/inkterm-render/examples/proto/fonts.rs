//! Font candidates of SPEC 3.7, loaded from `assets/fonts/` (licences in `assets/ASSETS.md`).

use std::path::PathBuf;
use std::sync::Arc;

use inkterm_render::text::FontFamily;

/// A candidate: display name, family name inside the files, files relative to assets/fonts.
pub struct Candidate {
    pub name: &'static str,
    pub family: &'static str,
    pub files: &'static [&'static str],
}

pub const CANDIDATES: [Candidate; 4] = [
    Candidate {
        name: "Courier Prime",
        family: "Courier Prime",
        files: &[
            "courier-prime/CourierPrime-Regular.ttf",
            "courier-prime/CourierPrime-Bold.ttf",
            "courier-prime/CourierPrime-Italic.ttf",
            "courier-prime/CourierPrime-BoldItalic.ttf",
        ],
    },
    Candidate {
        name: "IBM Plex Mono",
        family: "IBM Plex Mono",
        files: &[
            "ibm-plex-mono/IBMPlexMono-Regular.ttf",
            "ibm-plex-mono/IBMPlexMono-Bold.ttf",
        ],
    },
    Candidate {
        name: "Monaspace Xenon",
        family: "Monaspace Xenon",
        files: &[
            "monaspace-xenon/MonaspaceXenon-Regular.otf",
            "monaspace-xenon/MonaspaceXenon-Bold.otf",
        ],
    },
    Candidate {
        name: "Cutive Mono",
        family: "Cutive Mono",
        files: &["cutive-mono/CutiveMono-Regular.ttf"],
    },
];

fn fonts_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts")
}

/// Index of a candidate by (case-insensitive) name.
pub fn find(name: &str) -> Option<usize> {
    let n = name.to_ascii_lowercase().replace(['-', '_'], " ");
    CANDIDATES.iter().position(|c| {
        c.name.to_ascii_lowercase() == n || c.name.to_ascii_lowercase().starts_with(&n)
    })
}

/// Loads a candidate's files.
pub fn load(idx: usize) -> Result<FontFamily, String> {
    let c = CANDIDATES
        .get(idx)
        .ok_or_else(|| format!("no font candidate {idx}"))?;
    let mut files = Vec::new();
    for f in c.files {
        let path = fonts_dir().join(f);
        let data = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        files.push(Arc::new(data));
    }
    Ok(FontFamily {
        family: c.family.to_owned(),
        files,
    })
}

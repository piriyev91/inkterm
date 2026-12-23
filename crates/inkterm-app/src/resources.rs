//! Folders of data files that ship next to the binary, in `Contents/Resources/` of the app bundle:
//! the guide's recordings, the AI status clips and the themes' pictures. A universal binary would hold them twice.

use inkterm_render::actor::{Clip, ClipFile};
use std::path::{Path, PathBuf};

/// The folder `name`: `Contents/Resources/<name>/` of the app bundle when `exe` is
/// `Contents/MacOS/<binary>`, else (a development build) the repository's `assets/<name>/`.
fn find(exe: Option<&Path>, repo_assets: Option<&Path>, name: &str) -> Option<PathBuf> {
    exe.and_then(Path::parent)
        .and_then(Path::parent)
        .map(|contents| contents.join("Resources").join(name))
        .filter(|dir| dir.is_dir())
        .or_else(|| {
            let dir = repo_assets?.join(name);
            dir.is_dir().then_some(dir)
        })
}

/// The folder `name` of the running app. The repository's path is compiled into debug and test
/// builds only (D124).
pub(crate) fn dir(name: &str) -> Option<PathBuf> {
    // Resolved, so a symlink to the binary still finds the bundle it lives in.
    let exe = std::env::current_exe()
        .ok()
        .map(|p| p.canonicalize().unwrap_or(p));
    #[cfg(any(debug_assertions, feature = "e2e-hooks"))]
    let repo = Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets"));
    #[cfg(not(any(debug_assertions, feature = "e2e-hooks")))]
    let repo: Option<PathBuf> = None;
    find(exe.as_deref(), repo.as_deref(), name)
}

/// The clip of `file` from the app's `motion` folder.
pub(crate) fn clip(file: &ClipFile) -> Result<Clip, String> {
    let path = dir("motion")
        .ok_or("no motion folder")?
        .join(file.file_name());
    let webp = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Clip::decode(&webp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundle_folder_wins_over_the_repository() {
        let root = std::env::temp_dir().join(format!("inkterm-resources-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let bundle = root.join("Inkterm.app/Contents");
        std::fs::create_dir_all(bundle.join("MacOS")).unwrap();
        std::fs::create_dir_all(bundle.join("Resources/guide")).unwrap();
        std::fs::create_dir_all(root.join("assets/guide")).unwrap();
        let exe = bundle.join("MacOS/inkterm");
        let repo = root.join("assets");
        assert_eq!(
            find(Some(&exe), Some(&repo), "guide"),
            Some(bundle.join("Resources/guide"))
        );
        let loose = root.join("bin/inkterm");
        assert_eq!(
            find(Some(&loose), Some(&repo), "guide"),
            Some(repo.join("guide"))
        );
        assert_eq!(find(Some(&exe), None, "motion"), None);
        let _ = std::fs::remove_dir_all(&root);
    }
}

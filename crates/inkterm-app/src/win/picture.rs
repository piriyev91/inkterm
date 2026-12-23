//! The background picture of a ready-made theme (docs/specs/ready-themes.md FR-RT-7): read from
//! the app's `themes` folder when the theme or `background.blur` changes.

use inkterm_render::gpu::Renderer;
use inkterm_render::model::look::EffectiveLook;
use inkterm_render::picture::Picture;

/// The picture the renderer has: the theme's name and the blur.
pub(super) type Loaded = Option<(&'static str, f32)>;

/// Gives `renderer` the picture of `eff` unless it has it (`loaded`). A file that is missing or
/// broken is logged once and the theme is drawn on its plain paper.
pub(super) fn sync(renderer: &mut Renderer, loaded: &mut Loaded, eff: &EffectiveLook) {
    let want = eff
        .ready
        .filter(|_| eff.picture)
        .map(|t| (t.name, eff.background.blur));
    if *loaded == want {
        return;
    }
    *loaded = want;
    let picture = want.and_then(|(name, blur)| match read(name) {
        Ok(p) => Some((p, blur)),
        Err(e) => {
            tracing::warn!(theme = name, "theme picture: {e}");
            None
        }
    });
    renderer.set_picture(picture.as_ref().map(|(p, blur)| (p, *blur)));
}

fn read(name: &str) -> Result<Picture, String> {
    let path = crate::resources::dir("themes")
        .ok_or("no themes folder")?
        .join(format!("{name}.webp"));
    let webp = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Picture::decode(&webp)
}

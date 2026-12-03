//! Image texture cache (FR-IMG-4): per-frame upload budget, keys by id and generation,
//! eviction of textures no pane references. Skips with a message without a Metal adapter.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test harness: setup failures must fail the test"
)]

use inkterm_render::gpu::{FrameParams, Gpu, Offscreen, Renderer};
use inkterm_render::images::RenderImage;
use inkterm_render::model::geometry::Geometry;
use inkterm_render::model::look::Look;
use inkterm_render::model::palette::ColorMode;
use inkterm_render::scene::Screen;
use inkterm_render::text::{TextSystem, bundled_family};
use inkterm_render::window::PaneId;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// A 1024 x 1024 image (4 MiB of pixels); `shade` tells the images apart.
fn big(id: u32, generation: u32, shade: u8) -> RenderImage {
    RenderImage {
        image_id: id,
        generation,
        pixels: vec![shade; 1024 * 1024 * 4].into(),
        width: 1024,
        height: 1024,
        row: 0,
        col: 0,
        offset_x: 0,
        offset_y: 0,
        dest_w: 64,
        dest_h: 64,
        crop: [0, 0, 1024, 1024],
        z: 0,
    }
}

#[test]
fn uploads_are_budgeted_keyed_and_evicted() {
    let Ok(gpu) = Gpu::new(Gpu::instance(), None) else {
        eprintln!("skipped: no Metal adapter");
        return;
    };
    let text = TextSystem::with_chain(&bundled_family(), None, 15.0, 1.0).expect("fonts");
    let mut r = Renderer::with_text(&gpu, FORMAT, text);
    let m = r.cell_metrics();
    let (w, h) = Geometry::window_for_grid(40, 12, 1.0, m.cell_w, m.cell_h);
    let geo = Geometry::fit(w, h, 1.0, m.cell_w, m.cell_h);
    let eff = Look::default().effective();
    let mut screen = Screen::new(geo.cols, geo.rows);
    screen.cursor.visible = false;
    r.set_content(&screen, &geo, &eff, ColorMode::Ink);
    let frame = FrameParams::clean(&geo, &eff);
    let off = Offscreen::new(r.device(), geo.window_w, geo.window_h, FORMAT);
    let draw = |r: &mut Renderer| {
        r.render(&off.view, &frame);
        r.image_cache_stats()
    };

    // Three 4 MiB images against an 8 MiB budget: two go up, the third waits one frame.
    let list = [big(1, 1, 10), big(2, 1, 20), big(3, 1, 30)];
    r.pane_mut(PaneId::PRIMARY).unwrap().set_images(&list);
    let (n, _) = draw(&mut r);
    assert_eq!(n, 2, "budget caps the first frame");
    assert!(r.needs_frame(), "the pane must be redrawn for the rest");
    let (n, bytes) = draw(&mut r);
    assert_eq!((n, bytes), (3, 3 * (4 << 20)));
    assert!(!r.needs_frame());

    // A new generation replaces the old one at once; an image that leaves the list stays in
    // the LRU (scrolled out), so bringing it back needs no upload.
    let up = r.image_uploads();
    let list = [big(1, 2, 11), big(2, 1, 20)];
    r.pane_mut(PaneId::PRIMARY).unwrap().set_images(&list);
    let (n, _) = draw(&mut r);
    assert_eq!(n, 3, "image 3 kept, generation 1 of image 1 dropped");
    assert_eq!(r.image_uploads(), up + 1, "only the new generation uploads");
    r.pane_mut(PaneId::PRIMARY).unwrap().set_images(&[]);
    draw(&mut r);
    let up = r.image_uploads();
    let list = [big(1, 2, 11), big(3, 1, 30)];
    r.pane_mut(PaneId::PRIMARY).unwrap().set_images(&list);
    let (n, _) = draw(&mut r);
    assert_eq!(n, 3);
    assert_eq!(r.image_uploads(), up, "scrolled back in: no re-upload");

    // Same list again: nothing to upload or redraw.
    r.pane_mut(PaneId::PRIMARY).unwrap().set_images(&list);
    assert!(!r.needs_frame());

    // Over the byte cap the least recently used unreferenced textures go first.
    r.set_image_cache_cap(5 << 20);
    r.pane_mut(PaneId::PRIMARY)
        .unwrap()
        .set_images(&[big(1, 2, 11)]);
    let (n, bytes) = draw(&mut r);
    assert_eq!((n, bytes), (1, 4 << 20));
}

/// A pane that is not drawn (another tab, hidden by zoom) keeps its dirty flags forever; it
/// must not make the app draw a frame on every idle flicker tick (30 fps instead of ~10).
#[test]
fn undrawn_pane_does_not_request_frames() {
    let Ok(gpu) = Gpu::new(Gpu::instance(), None) else {
        eprintln!("skipped: no Metal adapter");
        return;
    };
    let text = TextSystem::with_chain(&bundled_family(), None, 15.0, 1.0).expect("fonts");
    let mut r = Renderer::with_text(&gpu, FORMAT, text);
    let m = r.cell_metrics();
    let (w, h) = Geometry::window_for_grid(40, 12, 1.0, m.cell_w, m.cell_h);
    let geo = Geometry::fit(w, h, 1.0, m.cell_w, m.cell_h);
    let eff = Look::default().effective();
    let mut screen = Screen::new(geo.cols, geo.rows);
    screen.cursor.visible = false;
    r.set_content(&screen, &geo, &eff, ColorMode::Ink);
    let other = PaneId(7);
    r.add_pane(other);
    let frame = FrameParams::clean(&geo, &eff);
    let off = Offscreen::new(r.device(), geo.window_w, geo.window_h, FORMAT);
    r.render(&off.view, &frame);
    let drawn = [PaneId::PRIMARY];
    assert!(!r.needs_frame_in(Some(&drawn)), "the drawn pane is settled");
    assert!(r.needs_frame(), "the never-drawn pane stays dirty");
    assert!(
        r.needs_frame_in(Some(&[other])),
        "and counts once it is shown"
    );
}

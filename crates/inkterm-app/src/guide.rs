//! The guide window: a short visual introduction that opens on the very first launch and again
//! from Help > Inkterm Guide (Cmd+Shift+/). Four steps, each a looping clip recorded in Inkterm
//! with a title, one line of text and the keys. The clips ship in `Contents/Resources/guide/`.
//!
//! `unsafe` only for AppKit and `AVFoundation` calls that need it, each with its SAFETY note.

use std::cell::{Cell, OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::rc::{Rc, Weak};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization as _, NSAppearanceNameDarkAqua, NSBackingStoreType,
    NSButton, NSColor, NSFont, NSTextField, NSView, NSWindow, NSWindowStyleMask,
    NSWindowWillCloseNotification,
};
use objc2_av_foundation::{
    AVLayerVideoGravityResizeAspect, AVPlayerItem, AVPlayerLooper, AVQueuePlayer,
};
use objc2_av_kit::{AVPlayerView, AVPlayerViewControlsStyle};
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
    NSURL,
};

/// One step of the guide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Step {
    /// The clip's file name in the guide folder.
    pub clip: &'static str,
    pub title: &'static str,
    pub text: &'static str,
    /// The keys, shown as one line.
    pub keys: &'static str,
}

/// The steps, in order.
pub(crate) const STEPS: [Step; 4] = [
    Step {
        clip: "follow.mp4",
        title: "The lamp follows your cursor",
        text: "Type and the light moves with you. The rest of the page stays in the dark room.",
        keys: "",
    },
    Step {
        clip: "fall.mp4",
        title: "Ctrl+L clears the page",
        text: "The letters fall off the sheet. The clear command does the same.",
        keys: "Ctrl  L",
    },
    Step {
        clip: "carry.mp4",
        title: "Option + click picks the lamp up",
        text: "The lamp follows the mouse so you can read older output. Type or press Esc to put \
               it back.",
        keys: "Option  click",
    },
    Step {
        clip: "daylight.mp4",
        title: "Make it yours",
        text: "Cmd+L turns the lamp off, Cmd+Shift+L switches to daylight, Cmd+, opens the \
               settings.",
        keys: "Cmd  Shift  L",
    },
];

/// The step after `i` (`forward`) or before it, wrapping around.
#[must_use]
pub(crate) fn step_after(i: usize, forward: bool) -> usize {
    let n = STEPS.len();
    if forward {
        (i + 1) % n
    } else {
        (i + n - 1) % n
    }
}

/// The "n of m" line.
#[must_use]
pub(crate) fn counter(i: usize) -> String {
    format!("{} of {}", i + 1, STEPS.len())
}

/// The label of the forward button: "Next", and "Start typing" on the last step (it closes).
#[must_use]
pub(crate) fn next_label(i: usize) -> &'static str {
    if i + 1 == STEPS.len() {
        "Start typing"
    } else {
        "Next"
    }
}

/// Name of the marker file that records the guide was shown, next to `session.json`.
const SEEN_FILE: &str = "guide-seen";

/// Whether this launch is the very first: no guide marker and no saved session in `dir`
/// (`~/Library/Application Support/Inkterm`). Someone who used the app before the guide existed
/// has a session and does not get it unasked.
#[must_use]
pub(crate) fn first_launch(dir: &Path) -> bool {
    !dir.join(SEEN_FILE).exists() && !dir.join("session.json").exists()
}

/// Records that the guide was shown (best effort: a failure only means it shows again).
pub(crate) fn mark_seen(dir: &Path) {
    let res = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(dir.join(SEEN_FILE), b""));
    if let Err(e) = res {
        tracing::warn!("guide: cannot record it was shown: {e}");
    }
}

/// The folder of the clips: `Contents/Resources/guide/` of the app bundle when `exe` is
/// `Contents/MacOS/<binary>`, else (a development build) the repository's `assets/guide/`.
fn clips_dir(exe: Option<&Path>, repo_assets: Option<&Path>) -> Option<PathBuf> {
    exe.and_then(Path::parent)
        .and_then(Path::parent)
        .map(|contents| contents.join("Resources").join("guide"))
        .filter(|dir| dir.is_dir())
        .or_else(|| {
            let dir = repo_assets?.join("guide");
            dir.is_dir().then_some(dir)
        })
}

/// The clip folder of the running app.
fn running_clips_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe()
        .ok()
        .map(|p| p.canonicalize().unwrap_or(p));
    #[cfg(debug_assertions)]
    let repo = Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets"));
    #[cfg(not(debug_assertions))]
    let repo: Option<PathBuf> = None;
    clips_dir(exe.as_deref(), repo.as_deref())
}

/// Content size of the window, in points.
const WINDOW: (f64, f64) = (640.0, 560.0);
/// The clip's frame: the recordings are 3002 x 1724.
const CLIP: (f64, f64, f64, f64) = (20.0, 195.0, 600.0, 345.0);

fn srgb(hex: u32) -> Retained<NSColor> {
    let c = |s: u32| f64::from((hex >> s) & 0xFF) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(c(16), c(8), c(0), 1.0)
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

struct Ui {
    player_view: Retained<AVPlayerView>,
    counter: Retained<NSTextField>,
    title: Retained<NSTextField>,
    text: Retained<NSTextField>,
    keys: Retained<NSTextField>,
    next: Retained<NSButton>,
}

/// The playing clip: the player and the looper that repeats it.
struct Playing {
    player: Retained<AVQueuePlayer>,
    _looper: Retained<AVPlayerLooper>,
}

struct Inner {
    mtm: MainThreadMarker,
    window: Retained<NSWindow>,
    target: OnceCell<Retained<Target>>,
    ui: OnceCell<Ui>,
    step: Cell<usize>,
    clips: Option<PathBuf>,
    playing: RefCell<Option<Playing>>,
    close_token: RefCell<Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>>,
    placed: Cell<bool>,
}

/// The guide window; the app keeps one and re-shows it.
pub(crate) struct GuideWindow {
    inner: Rc<Inner>,
}

impl GuideWindow {
    pub(crate) fn new(mtm: MainThreadMarker) -> Self {
        let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable;
        // SAFETY: a plain window, created on the main thread with a valid rect and style.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                mtm.alloc(),
                rect(0.0, 0.0, WINDOW.0, WINDOW.1),
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: the app keeps the one instance and re-shows it.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str("Welcome to Inkterm"));
        // SAFETY: AppKit's appearance-name constant.
        let dark = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua });
        window.setAppearance(dark.as_deref());
        window.setBackgroundColor(Some(&srgb(0x1D_19_15)));

        let inner = Rc::new(Inner {
            mtm,
            window,
            target: OnceCell::new(),
            ui: OnceCell::new(),
            step: Cell::new(0),
            clips: running_clips_dir(),
            playing: RefCell::new(None),
            close_token: RefCell::new(None),
            placed: Cell::new(false),
        });
        let target = Target::new(mtm, Rc::downgrade(&inner));
        let (content, ui) = build(mtm, &target);
        inner.window.setContentView(Some(&content));
        let _ = inner.target.set(target);
        let _ = inner.ui.set(ui);
        inner.observe_close();
        Self { inner }
    }

    /// Shows the first step, brings the window to the front and makes it key.
    pub(crate) fn show(&self) {
        let i = &self.inner;
        if !i.placed.replace(true) {
            i.window.center();
        }
        i.go(0);
        i.window.makeKeyAndOrderFront(None);
    }
}

impl Inner {
    fn go(&self, step: usize) {
        self.step.set(step);
        let s = STEPS[step];
        let Some(ui) = self.ui.get() else { return };
        ui.counter
            .setStringValue(&NSString::from_str(&counter(step)));
        ui.title.setStringValue(&NSString::from_str(s.title));
        ui.text.setStringValue(&NSString::from_str(s.text));
        ui.keys.setStringValue(&NSString::from_str(s.keys));
        ui.keys.setHidden(s.keys.is_empty());
        ui.next.setTitle(&NSString::from_str(next_label(step)));
        self.play(s.clip);
    }

    fn play(&self, clip: &str) {
        self.stop();
        let Some(ui) = self.ui.get() else { return };
        let Some(path) = self
            .clips
            .as_ref()
            .map(|d| d.join(clip))
            .filter(|p| p.is_file())
        else {
            tracing::warn!("guide: clip {clip} not found");
            return;
        };
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        // SAFETY: AVFoundation objects created and used on the main thread; the looper keeps a
        // copy of the template item in the queue player, both retained in `playing`.
        let playing = unsafe {
            let item = AVPlayerItem::playerItemWithURL(&url, self.mtm);
            let player = AVQueuePlayer::new(self.mtm);
            player.setMuted(true);
            let looper = AVPlayerLooper::playerLooperWithPlayer_templateItem(&player, &item);
            ui.player_view.setPlayer(Some(&player));
            player.play();
            Playing {
                player,
                _looper: looper,
            }
        };
        *self.playing.borrow_mut() = Some(playing);
    }

    /// Stops the clip (step change or the window closes), so nothing plays off screen.
    fn stop(&self) {
        if let Some(p) = self.playing.borrow_mut().take() {
            // SAFETY: main-thread AVFoundation calls on objects this window owns.
            unsafe {
                p.player.pause();
                if let Some(ui) = self.ui.get() {
                    ui.player_view.setPlayer(None);
                }
            }
        }
    }

    fn next(&self) {
        let i = self.step.get();
        if i + 1 == STEPS.len() {
            self.window.performClose(None);
        } else {
            self.go(step_after(i, true));
        }
    }

    fn back(&self) {
        self.go(step_after(self.step.get(), false));
    }

    fn observe_close(self: &Rc<Self>) {
        let weak: Weak<Self> = Rc::downgrade(self);
        let block = RcBlock::new(move |_n: NonNull<NSNotification>| {
            if let Some(inner) = weak.upgrade() {
                inner.stop();
            }
        });
        // SAFETY: the name is an AppKit constant; the block runs synchronously on the main
        // thread and only touches state of this window.
        let token = unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(NSWindowWillCloseNotification),
                Some(&*self.window),
                None,
                &block,
            )
        };
        *self.close_token.borrow_mut() = Some(token);
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(t) = self.close_token.get_mut().take() {
            // SAFETY: the token `addObserverForName...` returned on this centre.
            unsafe {
                NSNotificationCenter::defaultCenter()
                    .removeObserver(AsRef::<AnyObject>::as_ref(&*t));
            }
        }
    }
}

fn label(
    mtm: MainThreadMarker,
    frame: NSRect,
    size: f64,
    colour: u32,
    wrap: bool,
) -> Retained<NSTextField> {
    let empty = NSString::from_str("");
    let f = if wrap {
        NSTextField::wrappingLabelWithString(&empty, mtm)
    } else {
        NSTextField::labelWithString(&empty, mtm)
    };
    f.setFrame(frame);
    f.setFont(Some(&NSFont::systemFontOfSize(size)));
    f.setTextColor(Some(&srgb(colour)));
    f
}

fn button(
    mtm: MainThreadMarker,
    target: &Target,
    title: &str,
    action: objc2::runtime::Sel,
    frame: NSRect,
) -> Retained<NSButton> {
    // SAFETY: the target outlives the button (the window state keeps both).
    let b = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(title),
            Some(target),
            Some(action),
            mtm,
        )
    };
    b.setFrame(frame);
    b
}

fn build(mtm: MainThreadMarker, target: &Target) -> (Retained<NSView>, Ui) {
    let content = NSView::initWithFrame(mtm.alloc(), rect(0.0, 0.0, WINDOW.0, WINDOW.1));
    let (x, y, w, h) = CLIP;
    // SAFETY: a plain AVKit view on the main thread; no controls, the clip fits inside.
    let player_view = unsafe {
        let v = AVPlayerView::initWithFrame(mtm.alloc(), rect(x, y, w, h));
        v.setControlsStyle(AVPlayerViewControlsStyle::None);
        if let Some(g) = AVLayerVideoGravityResizeAspect {
            v.setVideoGravity(g);
        }
        v
    };
    content.addSubview(&player_view);

    let counter = label(mtm, rect(20.0, 163.0, 600.0, 18.0), 12.0, 0xA9_9C_86, false);
    let title = label(mtm, rect(20.0, 133.0, 600.0, 28.0), 20.0, 0xF3_EA_D8, false);
    title.setFont(Some(&NSFont::boldSystemFontOfSize(20.0)));
    let text = label(mtm, rect(20.0, 82.0, 600.0, 48.0), 14.0, 0xCB_BF_A8, true);
    let keys = label(mtm, rect(20.0, 56.0, 600.0, 20.0), 13.0, 0xE8_C2_7A, false);
    keys.setFont(Some(
        &NSFont::userFixedPitchFontOfSize(13.0).unwrap_or_else(|| NSFont::systemFontOfSize(13.0)),
    ));
    let hint = label(mtm, rect(20.0, 20.0, 330.0, 18.0), 12.0, 0x8D_80_6A, false);
    hint.setStringValue(&NSString::from_str(
        "Open it again: Help > Inkterm Guide (Cmd+Shift+/)",
    ));
    let back = button(
        mtm,
        target,
        "Back",
        sel!(guideBack:),
        rect(400.0, 14.0, 90.0, 30.0),
    );
    let next = button(
        mtm,
        target,
        "Next",
        sel!(guideNext:),
        rect(496.0, 14.0, 124.0, 30.0),
    );
    next.setKeyEquivalent(&NSString::from_str("\r"));
    for v in [&*counter, &*title, &*text, &*keys, &*hint] {
        content.addSubview(v);
    }
    content.addSubview(&back);
    content.addSubview(&next);
    let ui = Ui {
        player_view,
        counter,
        title,
        text,
        keys,
        next,
    };
    (content, ui)
}

struct TargetIvars {
    owner: Weak<Inner>,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements; the methods are plain actions and
    // the ivars hold a `Weak` of the window state (main thread only).
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "InktermGuideTarget"]
    #[ivars = TargetIvars]
    struct Target;

    impl Target {
        #[unsafe(method(guideNext:))]
        fn guide_next(&self, _sender: Option<&AnyObject>) {
            if let Some(i) = self.ivars().owner.upgrade() {
                i.next();
            }
        }

        #[unsafe(method(guideBack:))]
        fn guide_back(&self, _sender: Option<&AnyObject>) {
            if let Some(i) = self.ivars().owner.upgrade() {
                i.back();
            }
        }
    }
);

impl Target {
    fn new(mtm: MainThreadMarker, owner: Weak<Inner>) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(TargetIvars { owner });
        // SAFETY: `init` of the superclass on a freshly allocated object.
        unsafe { msg_send![super(this), init] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_wrap_both_ways_and_the_last_one_starts_typing() {
        assert_eq!(step_after(0, true), 1);
        assert_eq!(step_after(STEPS.len() - 1, true), 0);
        assert_eq!(step_after(0, false), STEPS.len() - 1);
        assert_eq!(counter(0), "1 of 4");
        assert_eq!(next_label(0), "Next");
        assert_eq!(next_label(STEPS.len() - 1), "Start typing");
    }

    #[test]
    fn every_step_has_its_clip_in_the_repository() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/guide");
        for s in STEPS {
            assert!(assets.join(s.clip).is_file(), "missing clip {}", s.clip);
            assert!(!s.title.is_empty() && !s.text.is_empty());
        }
    }

    #[test]
    fn the_guide_shows_only_on_a_fresh_first_launch() {
        let dir = std::env::temp_dir().join(format!("inkterm-guide-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(first_launch(&dir), "nothing there yet");
        mark_seen(&dir);
        assert!(!first_launch(&dir), "seen once");
        std::fs::remove_file(dir.join(SEEN_FILE)).unwrap();
        std::fs::write(dir.join("session.json"), b"{}").unwrap();
        assert!(
            !first_launch(&dir),
            "a user from before the guide has a session"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_bundle_folder_wins_over_the_repository() {
        let root = std::env::temp_dir().join(format!("inkterm-guide-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let bundle = root.join("Inkterm.app/Contents");
        std::fs::create_dir_all(bundle.join("MacOS")).unwrap();
        std::fs::create_dir_all(bundle.join("Resources/guide")).unwrap();
        std::fs::create_dir_all(root.join("assets/guide")).unwrap();
        let exe = bundle.join("MacOS/inkterm");
        let repo = root.join("assets");
        assert_eq!(
            clips_dir(Some(&exe), Some(&repo)),
            Some(bundle.join("Resources/guide"))
        );
        let loose = root.join("bin/inkterm");
        assert_eq!(
            clips_dir(Some(&loose), Some(&repo)),
            Some(repo.join("guide"))
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

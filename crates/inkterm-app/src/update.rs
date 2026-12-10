//! Automatic updates through Sparkle 2 (`Contents/Frameworks/Sparkle.framework`).
//!
//! The framework is loaded at run time with `NSBundle`, not linked: a development build without
//! it (`cargo run`) runs as before, only without updates. The feed URL, the public `EdDSA` key and
//! the daily check are in `Info.plist` (`SUFeedURL`, `SUPublicEDKey`, `SUEnableAutomaticChecks`);
//! Sparkle checks once a day, shows "Update available" and installs only when the user agrees.
//! Every update archive is verified against that key before it is installed.
//!
//! `unsafe` only for the Objective-C messages to Sparkle's classes, each with its SAFETY note.

use std::path::{Path, PathBuf};

use objc2::msg_send;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::{NSBundle, NSString};

/// The framework's place in the app bundle, for the binary at `exe`
/// (`Contents/MacOS/<binary>`).
#[must_use]
pub(crate) fn framework_path(exe: &Path) -> Option<PathBuf> {
    let contents = exe.parent()?.parent()?;
    Some(contents.join("Frameworks").join("Sparkle.framework"))
}

/// The running updater: Sparkle's `SPUStandardUpdaterController`, which owns the updater, its
/// schedule and its windows.
pub(crate) struct Updater {
    controller: Retained<AnyObject>,
}

impl Updater {
    /// Loads Sparkle from the app bundle and starts the updater. `None` (and a log line) when
    /// the framework is not there (a development build) or does not load.
    pub(crate) fn start() -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        let exe = exe.canonicalize().unwrap_or(exe);
        let path = framework_path(&exe).filter(|p| p.is_dir());
        let Some(path) = path else {
            tracing::info!("update: no Sparkle.framework in the bundle; updates are off");
            return None;
        };
        let bundle = NSBundle::bundleWithPath(&NSString::from_str(&path.to_string_lossy()))?;
        // SAFETY: loads the signed framework shipped inside this app's own bundle (its
        // initialisers run, which is what Sparkle expects); main thread.
        if !unsafe { bundle.load() } {
            tracing::warn!(path = %path.display(), "update: Sparkle.framework did not load");
            return None;
        }
        let Some(class) = AnyClass::get(c"SPUStandardUpdaterController") else {
            tracing::warn!("update: SPUStandardUpdaterController not found");
            return None;
        };
        let none: Option<&AnyObject> = None;
        // SAFETY: Sparkle 2's documented initializer
        // `-initWithStartingUpdater:updaterDelegate:userDriverDelegate:` on a fresh instance of
        // its class, on the main thread (the caller runs in the event loop); both delegates are
        // nil, so nothing has to outlive the controller.
        let controller: Option<Retained<AnyObject>> = unsafe {
            let obj: Allocated<AnyObject> = msg_send![class, alloc];
            msg_send![obj, initWithStartingUpdater: true, updaterDelegate: none, userDriverDelegate: none]
        };
        let controller = controller?;
        tracing::info!("update: Sparkle updater started");
        Some(Self { controller })
    }

    /// Inkterm > Check for Updates: an explicit check with Sparkle's own progress and result
    /// windows.
    pub(crate) fn check(&self) {
        let none: Option<&AnyObject> = None;
        // SAFETY: `-checkForUpdates:` is the controller's documented action; main thread.
        unsafe {
            let () = msg_send![&*self.controller, checkForUpdates: none];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_framework_sits_in_contents_frameworks() {
        let exe = Path::new("/Applications/Inkterm.app/Contents/MacOS/inkterm");
        assert_eq!(
            framework_path(exe),
            Some(PathBuf::from(
                "/Applications/Inkterm.app/Contents/Frameworks/Sparkle.framework"
            ))
        );
        assert_eq!(framework_path(Path::new("inkterm")), None);
    }

    #[test]
    fn the_bundle_template_names_the_feed_and_the_key() {
        let plist = include_str!("../../../assets/macos/Info.plist");
        for key in [
            "<key>SUFeedURL</key>",
            "https://github.com/piriyev91/inkterm/releases/latest/download/appcast.xml",
            "<key>SUPublicEDKey</key>",
            "<key>SUEnableAutomaticChecks</key>",
        ] {
            assert!(plist.contains(key), "Info.plist lacks {key}");
        }
        assert!(
            !plist.contains("SUAutomaticallyUpdate"),
            "updates install only when asked"
        );
    }
}

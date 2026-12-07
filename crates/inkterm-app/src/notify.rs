//! "Command finished" notification (FR-SH-2, docs/DEVIATIONS.md D94).
//!
//! A command that ran at least `shell_integration.notify_after_s` and finished while its pane
//! is not attended posts a user notification through `UNUserNotificationCenter` (the system
//! asks for permission once, on first use). That centre only exists for a bundled app
//! (`NSBundle.mainBundle.bundleIdentifier` set), and a foreground app shows nothing without a
//! delegate, so the other cases fall back to a Dock bounce and, when the pane is on screen,
//! an in-app banner. [`decide`] is the whole policy, kept pure for the decision table tests.

use crate::win::Win;
use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::runtime::Bool;
use objc2_app_kit::NSApplication;
use objc2_foundation::{NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest,
    UNNotificationSound, UNUserNotificationCenter,
};
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::time::Duration;
use winit::window::UserAttentionType;

/// What the system said about notifications for this app (process wide).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Auth {
    /// Never asked in this process.
    Unknown,
    /// The permission request is out; the answer arrives on a system queue.
    Pending,
    /// Allowed.
    Granted,
    /// Refused (or the request failed): never ask again in this process.
    Denied,
}

impl Auth {
    const fn code(self) -> u8 {
        match self {
            Self::Unknown => 0,
            Self::Pending => 1,
            Self::Granted => 2,
            Self::Denied => 3,
        }
    }

    const fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Pending,
            2 => Self::Granted,
            3 => Self::Denied,
            _ => Self::Unknown,
        }
    }
}

static AUTH: AtomicU8 = AtomicU8::new(Auth::Unknown.code());
static SEQ: AtomicU64 = AtomicU64::new(0);

fn auth() -> Auth {
    Auth::from_code(AUTH.load(Ordering::Acquire))
}

fn set_auth(a: Auth) {
    AUTH.store(a.code(), Ordering::Release);
}

/// Everything the policy looks at.
#[allow(
    clippy::struct_excessive_bools,
    reason = "plain facts about the pane, window and app; the decision table tests name each"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Situation {
    /// How long the command ran.
    pub duration: Duration,
    /// `shell_integration.notify_after_s` (0 = every command).
    pub notify_after_s: u32,
    /// The pane has the keyboard focus (focused pane of its window).
    pub pane_focused: bool,
    /// The pane's window is the key window.
    pub window_key: bool,
    /// The application is the active one.
    pub app_active: bool,
    /// The pane is in the shown tab of a window that can be seen.
    pub pane_visible: bool,
    /// Running from an app bundle (a bundle identifier exists).
    pub bundled: bool,
    /// State of the notification permission.
    pub auth: Auth,
}

/// What to do about a finished command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Nothing: too short, or the user is looking at the pane.
    Skip,
    /// A system notification; `ask` first asks for the permission (first use), and then
    /// the Dock bounces as well since the answer is not known yet.
    System { ask: bool },
    /// No system notification: Dock bounce while the application is in the background, and a
    /// banner when the pane is visible.
    Fallback { bounce: bool, banner: bool },
}

/// The policy of FR-SH-2: a notification only for a command that ran long enough and finished
/// out of sight.
#[must_use]
pub fn decide(s: &Situation) -> Decision {
    if s.duration < Duration::from_secs(u64::from(s.notify_after_s)) {
        return Decision::Skip;
    }
    if s.pane_focused && s.window_key {
        return Decision::Skip;
    }
    // A foreground application shows no system notification without a delegate: stay in-app.
    if s.bundled && !s.app_active {
        match s.auth {
            Auth::Granted => return Decision::System { ask: false },
            Auth::Unknown => return Decision::System { ask: true },
            Auth::Pending | Auth::Denied => {}
        }
    }
    Decision::Fallback {
        bounce: !s.app_active,
        banner: s.pane_visible,
    }
}

/// `1m 05s` style duration for the notification text.
#[must_use]
pub fn duration_text(d: Duration) -> String {
    let s = d.as_secs();
    let (h, m, sec) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}h {m:02}m {sec:02}s")
    } else if m > 0 {
        format!("{m}m {sec:02}s")
    } else {
        format!("{sec}s")
    }
}

/// Body of the notification and the banner: the status and the duration.
#[must_use]
pub fn body_text(status: Option<i32>, duration: Duration) -> String {
    let t = duration_text(duration);
    match status {
        Some(0) => format!("Succeeded after {t}"),
        Some(n) => format!("Failed with status {n} after {t}"),
        None => format!("Finished after {t}"),
    }
}

/// Title of the notification and the banner.
pub const TITLE: &str = "Command finished";

fn bundled() -> bool {
    NSBundle::mainBundle().bundleIdentifier().is_some()
}

pub(crate) fn app_active() -> bool {
    MainThreadMarker::new().is_some_and(|mtm| NSApplication::sharedApplication(mtm).isActive())
}

/// Posts the notification (the permission is settled).
fn post(body: &str) {
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(TITLE));
    content.setBody(&NSString::from_str(body));
    content.setSound(Some(&UNNotificationSound::defaultSound()));
    let id = format!("inkterm.command.{}", SEQ.fetch_add(1, Ordering::Relaxed));
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&id),
        &content,
        None,
    );
    let done = RcBlock::new(|error: *mut NSError| {
        if !error.is_null() {
            tracing::warn!("command finished notification was not delivered");
        }
    });
    UNUserNotificationCenter::currentNotificationCenter()
        .addNotificationRequest_withCompletionHandler(&request, Some(&done));
}

/// Asks for the permission, then posts `body` when it was given. The answer comes on a system
/// queue; it only touches the process-wide state and the notification centre.
fn ask_then_post(body: String) {
    set_auth(Auth::Pending);
    let handler = RcBlock::new(move |granted: Bool, _error: *mut NSError| {
        if granted.as_bool() {
            set_auth(Auth::Granted);
            post(&body);
        } else {
            set_auth(Auth::Denied);
        }
    });
    UNUserNotificationCenter::currentNotificationCenter()
        .requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
            &handler,
        );
}

impl Win {
    /// OSC 133 `D` reached the pane (`TermEvent::CommandFinished`): notifies when the policy
    /// says so. `in_active_tab`: the pane is in the shown tab.
    pub(crate) fn command_finished(
        &mut self,
        pn: crate::layout::tree::PaneId,
        status: Option<i32>,
        duration: Duration,
        in_active_tab: bool,
    ) {
        let situation = Situation {
            duration,
            notify_after_s: self.opts_layout.notify_after_s,
            pane_focused: self.pane_focused(pn),
            window_key: self.focused,
            app_active: app_active(),
            pane_visible: in_active_tab && !self.occluded,
            bundled: bundled(),
            auth: auth(),
        };
        let decision = decide(&situation);
        tracing::debug!(
            ?decision,
            ?status,
            secs = duration.as_secs(),
            "command finished"
        );
        let body = body_text(status, duration);
        match decision {
            Decision::Skip => {}
            Decision::System { ask } => {
                if ask {
                    ask_then_post(body);
                    self.bounce();
                } else {
                    post(&body);
                }
            }
            Decision::Fallback { bounce, banner } => {
                if bounce {
                    self.bounce();
                }
                if banner {
                    self.show_notice(pn, &format!(" {TITLE}: {body} "));
                }
            }
        }
    }

    fn bounce(&self) {
        self.window
            .request_user_attention(Some(UserAttentionType::Informational));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Situation {
        Situation {
            duration: Duration::from_secs(40),
            notify_after_s: 30,
            pane_focused: false,
            window_key: false,
            app_active: false,
            pane_visible: true,
            bundled: true,
            auth: Auth::Granted,
        }
    }

    #[test]
    fn below_the_threshold_is_silent_and_equal_notifies() {
        let mut s = base();
        s.duration = Duration::from_secs(29);
        assert_eq!(decide(&s), Decision::Skip);
        s.duration = Duration::from_secs(30);
        assert_eq!(decide(&s), Decision::System { ask: false });
        s.notify_after_s = 0;
        s.duration = Duration::ZERO;
        assert_eq!(
            decide(&s),
            Decision::System { ask: false },
            "0 = every command"
        );
    }

    #[test]
    fn an_attended_pane_is_silent() {
        let mut s = base();
        s.pane_focused = true;
        s.window_key = true;
        s.app_active = true;
        assert_eq!(decide(&s), Decision::Skip);
        // Focused pane of a window that is not key (another app in front): not attended.
        s.window_key = false;
        s.app_active = false;
        assert_eq!(decide(&s), Decision::System { ask: false });
        // Key window, another pane focused: not attended, but the app is in front.
        s.pane_focused = false;
        s.window_key = true;
        s.app_active = true;
        assert_eq!(
            decide(&s),
            Decision::Fallback {
                bounce: false,
                banner: true
            }
        );
    }

    #[test]
    fn first_use_asks_for_the_permission() {
        let mut s = base();
        s.auth = Auth::Unknown;
        assert_eq!(decide(&s), Decision::System { ask: true });
        s.auth = Auth::Pending;
        assert_eq!(
            decide(&s),
            Decision::Fallback {
                bounce: true,
                banner: true
            }
        );
    }

    #[test]
    fn denied_permission_and_unbundled_runs_fall_back() {
        let mut s = base();
        s.auth = Auth::Denied;
        let fallback = Decision::Fallback {
            bounce: true,
            banner: true,
        };
        assert_eq!(decide(&s), fallback);
        s.auth = Auth::Granted;
        s.bundled = false;
        assert_eq!(decide(&s), fallback);
        s.auth = Auth::Unknown;
        assert_eq!(
            decide(&s),
            fallback,
            "no permission request without a bundle"
        );
    }

    #[test]
    fn the_banner_needs_a_visible_pane() {
        let mut s = base();
        s.bundled = false;
        s.pane_visible = false;
        assert_eq!(
            decide(&s),
            Decision::Fallback {
                bounce: true,
                banner: false
            }
        );
    }

    #[test]
    fn texts() {
        assert_eq!(duration_text(Duration::from_secs(7)), "7s");
        assert_eq!(duration_text(Duration::from_secs(65)), "1m 05s");
        assert_eq!(duration_text(Duration::from_secs(3725)), "1h 02m 05s");
        assert_eq!(
            body_text(Some(0), Duration::from_secs(31)),
            "Succeeded after 31s"
        );
        assert_eq!(
            body_text(Some(2), Duration::from_secs(90)),
            "Failed with status 2 after 1m 30s"
        );
        assert_eq!(
            body_text(None, Duration::from_secs(31)),
            "Finished after 31s"
        );
    }

    #[test]
    fn auth_codes_round_trip() {
        for a in [Auth::Unknown, Auth::Pending, Auth::Granted, Auth::Denied] {
            assert_eq!(Auth::from_code(a.code()), a);
        }
    }
}

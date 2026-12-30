//! Touch ID, or the Mac's password where there is no sensor to use (FR-HOST-8, D422).

use std::sync::mpsc;

use block2::{Block, RcBlock};
use objc2::msg_send;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2_foundation::{NSError, NSString};

/// `LAPolicyDeviceOwnerAuthentication`: Touch ID, a watch, or the account's password.
const OWNER: isize = 2;

#[link(name = "LocalAuthentication", kind = "framework")]
unsafe extern "C" {}

/// Asks the person in front of the Mac. macOS puts the program's name before `reason`:
/// "inkterm-askpass is trying to `reason`". Anything but a clear yes is a no.
#[must_use]
pub fn confirmed(reason: &str) -> bool {
    // Tests answer for the person; without the variable the question is real.
    #[cfg(feature = "test-keychain")]
    if let Ok(answer) = std::env::var("INKTERM_ASKPASS_TEST_TOUCH") {
        return answer == "yes";
    }
    let Some(class) = AnyClass::get(c"LAContext") else {
        return false;
    };
    // SAFETY: `+alloc` / `-init` of `LAContext`, which take no arguments.
    let context: Option<Retained<AnyObject>> = unsafe {
        let a: Allocated<AnyObject> = msg_send![class, alloc];
        msg_send![a, init]
    };
    let Some(context) = context else { return false };
    let (tx, rx) = mpsc::channel();
    let reply = RcBlock::new(move |ok: Bool, _error: *mut NSError| {
        let _ = tx.send(ok.as_bool());
    });
    let reply: &Block<dyn Fn(Bool, *mut NSError)> = &reply;
    let reason = NSString::from_str(reason);
    // SAFETY: `-evaluatePolicy:localizedReason:reply:` with an `NSInteger`, a non-empty string
    // and a block of the documented signature. It copies the block; the block owns only a channel
    // end, which may be used from the private queue that calls it.
    unsafe {
        let () =
            msg_send![&*context, evaluatePolicy: OWNER, localizedReason: &*reason, reply: reply];
    }
    // The context lives until the answer is here.
    let ok = rx.recv().unwrap_or(false);
    drop(context);
    ok
}

//! The `ssh` that asks.

/// The one program that gets answers.
const SSH: &[u8] = b"/usr/bin/ssh";

/// Whether the parent process is macOS's own `ssh`.
#[must_use]
pub fn is_ssh() -> bool {
    let mut path = [0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: `getppid` cannot fail; the buffer is passed with its true size.
    let n = unsafe {
        libc::proc_pidpath(
            libc::getppid(),
            path.as_mut_ptr().cast(),
            libc::PROC_PIDPATHINFO_MAXSIZE as u32,
        )
    };
    usize::try_from(n).is_ok_and(|n| path.get(..n) == Some(SSH))
}

/// Ends the `ssh` that asks. Without an answer it would send an empty password, which the server
/// counts as a failed login.
pub fn end_ssh() {
    if is_ssh() {
        // SAFETY: a signal to our parent, which was just seen to be `ssh`.
        unsafe { libc::kill(libc::getppid(), libc::SIGTERM) };
    }
}

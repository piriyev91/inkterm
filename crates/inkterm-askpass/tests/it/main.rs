//! T-HOST, the helper with the real `/usr/bin/ssh` and a private `sshd -i` over a pipe: no port, no
//! network, an account that does not exist, and a keychain file of its own.
//! `just askpass-test` (needs the feature `test-keychain`).
#![cfg(feature = "test-keychain")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod helper;

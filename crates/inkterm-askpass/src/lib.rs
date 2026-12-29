//! `inkterm-askpass`: the only program that reads and writes the saved passwords of gateways and
//! hosts (`docs/specs/hosts.md`, FR-HOST-6, FR-HOST-7).
//!
//! `ssh` starts it (`SSH_ASKPASS`) with its question as the one argument and reads the answer
//! from its output. The app starts it with two or more arguments to save, change or delete an
//! item. There is no command that shows a password.
//!
//! - [`item`]: what one Keychain item holds and whom its password is for.
//! - [`prompt`]: which question gets the saved password and which goes to the person.
//! - [`ticket`]: one answer for each hop of a connection, and none while an earlier one is open.
//! - [`keychain`], [`touch`], [`tty`], [`parent`]: the system calls.
//! - [`run`]: the program.

pub mod item;
pub mod keychain;
pub mod parent;
pub mod prompt;
pub mod run;
pub mod secret;
pub mod ticket;
pub mod touch;
pub mod tty;

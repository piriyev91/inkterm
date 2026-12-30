//! `inkterm-askpass`: the only program that reads and writes the saved passwords of the logins
//! (`docs/specs/hosts.md`, FR-HOST-8).
//!
//! `ssh` starts it (`SSH_ASKPASS`) with its question as the one argument and reads the answer
//! from its output. The app starts it with two or more arguments to save, change or delete an
//! item, and to get the password for a command that it typed in the pane (`give`).
//!
//! - [`item`]: what one Keychain item holds and whom its password is for.
//! - [`prompt`]: which question gets the saved password and which goes to the person.
//! - [`ticket`]: one answer for each question of a connection, and none while an earlier one is open.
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

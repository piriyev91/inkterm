//! Hosts and gateways (`docs/specs/hosts.md`): what one click starts and what the list shows, as
//! pure code.
//!
//! - [`ask`]: what a question of `ssh` wants from the person.
//! - [`auto`]: when a command is typed on a server on the way, and when its question is answered.
//! - [`connect`]: the hops of a connection, the generated `ssh` config, the tickets of the helper.
//! - [`list`]: the rows of the sidebar's sections and the search.
//! - [`panel`]: where the rows are, what a point hits, how the keys walk them.

pub mod ask;
pub mod auto;
pub mod connect;
pub mod list;
pub mod panel;

//! Event listener of the core `Term` and the single ordered output queue.
//!
//! The core's replies (`PtyWrite`, the `TextAreaSizeRequest` / `ColorRequest` callbacks), our
//! own replies and our events all go through one queue in stream order (audit impact 11).

use std::collections::VecDeque;
use std::sync::Arc;

use alacritty_terminal::event::{Event, EventListener};
use parking_lot::Mutex;

use crate::types::TermEvent;

/// An item produced while parsing, in stream order.
pub(crate) enum Pending {
    Core(Event),
    Reply(Vec<u8>),
    Event(TermEvent),
}

impl std::fmt::Debug for Pending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Core(event) => write!(f, "Core({event:?})"),
            Self::Reply(bytes) => write!(f, "Reply({} bytes)", bytes.len()),
            Self::Event(event) => write!(f, "Event({event:?})"),
        }
    }
}

/// Listener handed to `Term`; pushes into the shared queue.
#[derive(Clone, Default)]
pub(crate) struct Listener {
    queue: Arc<Mutex<VecDeque<Pending>>>,
}

impl Listener {
    pub(crate) fn queue(&self) -> Arc<Mutex<VecDeque<Pending>>> {
        Arc::clone(&self.queue)
    }
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        self.queue.lock().push_back(Pending::Core(event));
    }
}

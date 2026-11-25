//! Keyboard navigation as pure functions (FR-SB-11). Indices are positions in a list of `len`
//! items; each function returns the index to select, or `None` when there is nothing to select.

/// Direction of a cycling step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    /// Towards the end; wraps from the last item to the first.
    Next,
    /// Towards the start; wraps from the first item to the last.
    Prev,
}

/// Next or previous index with wraparound. `current` is clamped into the list first.
#[must_use]
pub fn cycle(len: usize, current: usize, dir: Dir) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let current = current.min(len - 1);
    Some(match dir {
        Dir::Next => (current + 1) % len,
        Dir::Prev => (current + len - 1) % len,
    })
}

/// Cmd+Ctrl+1..8 select items 1..8; 9 selects the last item. Other numbers select nothing.
#[must_use]
pub fn goto_number(len: usize, n: u8) -> Option<usize> {
    match n {
        1..=8 => {
            let index = usize::from(n - 1);
            (index < len).then_some(index)
        }
        9 => len.checked_sub(1),
        _ => None,
    }
}

/// The item that becomes active after the item at `removed` is closed (FR-SB-2): the one below,
/// else the one above. `len_after` is the number of items left.
#[must_use]
pub fn after_removal(len_after: usize, removed: usize) -> Option<usize> {
    len_after.checked_sub(1).map(|last| removed.min(last))
}

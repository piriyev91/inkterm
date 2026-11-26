//! Mode state the core does not keep (SPEC 5.4 consume list, audit impacts 3, 8, 9).

/// Maximum depth of each kitty keyboard flag stack; pushing beyond drops the oldest entry.
/// The core's own push path panics past 4096 entries, so it is never reached.
pub(crate) const KITTY_STACK_MAX: usize = 32;

/// Kitty keyboard `CSI = flags ; mode u` behaviour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KittySet {
    Replace,
    Union,
    Difference,
}

/// Our mode store.
// Independent DEC private modes, each a set/reset flag of its own.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct ModeStore {
    /// Mode 2026 (synchronized output).
    pub(crate) sync: bool,
    /// Mode 1016 (SGR-pixel mouse encoding).
    pub(crate) sgr_pixels: bool,
    /// Mode 5 (DECSCNM, reverse video).
    pub(crate) reverse_video: bool,
    /// Mode 80 (DECSDM): sixel display mode, set = scrolling disabled.
    pub(crate) sixel_display: bool,
    /// Mode 9 (X10 mouse).
    pub(crate) x10_mouse: bool,
    /// `modifyOtherKeys` level 0..=2.
    pub(crate) modify_other_keys: u8,
    kitty_primary: Vec<u8>,
    kitty_alternate: Vec<u8>,
}

impl ModeStore {
    fn stack(&mut self, alt: bool) -> &mut Vec<u8> {
        if alt {
            &mut self.kitty_alternate
        } else {
            &mut self.kitty_primary
        }
    }

    /// Current kitty flags of the given screen.
    pub(crate) fn kitty_flags(&self, alt: bool) -> u8 {
        let stack = if alt {
            &self.kitty_alternate
        } else {
            &self.kitty_primary
        };
        stack.last().copied().unwrap_or(0)
    }

    /// The kitty flag stack of the given screen, bottom first (for `replay`).
    pub(crate) fn kitty_stack(&self, alt: bool) -> &[u8] {
        if alt {
            &self.kitty_alternate
        } else {
            &self.kitty_primary
        }
    }

    pub(crate) fn kitty_push(&mut self, alt: bool, flags: u8) {
        let stack = self.stack(alt);
        if stack.len() >= KITTY_STACK_MAX {
            stack.remove(0);
        }
        stack.push(flags & 0x1F);
    }

    pub(crate) fn kitty_pop(&mut self, alt: bool, count: usize) {
        let stack = self.stack(alt);
        let keep = stack.len().saturating_sub(count);
        stack.truncate(keep);
    }

    /// `CSI = flags ; mode u`: modifies the current entry (an empty stack gets one).
    pub(crate) fn kitty_set(&mut self, alt: bool, flags: u8, how: KittySet) {
        let flags = flags & 0x1F;
        let stack = self.stack(alt);
        let current = stack.last().copied().unwrap_or(0);
        let value = match how {
            KittySet::Replace => flags,
            KittySet::Union => current | flags,
            KittySet::Difference => current & !flags,
        };
        match stack.last_mut() {
            Some(top) => *top = value,
            None => stack.push(value),
        }
    }

    /// Entering the alternate screen starts with an empty alternate stack.
    pub(crate) fn kitty_clear_alternate(&mut self) {
        self.kitty_alternate.clear();
    }

    /// RIS.
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    #[cfg(test)]
    pub(crate) fn kitty_depth(&self, alt: bool) -> usize {
        if alt {
            self.kitty_alternate.len()
        } else {
            self.kitty_primary.len()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kitty_stack_semantics() {
        let mut m = ModeStore::default();
        assert_eq!(m.kitty_flags(false), 0);
        m.kitty_push(false, 1);
        m.kitty_push(false, 5);
        assert_eq!(m.kitty_flags(false), 5);
        m.kitty_set(false, 8 | 2, KittySet::Replace);
        assert_eq!(
            m.kitty_flags(false),
            10,
            "set must update the stack top (core bug A)"
        );
        m.kitty_set(false, 1, KittySet::Union);
        assert_eq!(m.kitty_flags(false), 11);
        m.kitty_set(false, 2, KittySet::Difference);
        assert_eq!(m.kitty_flags(false), 9);
        assert_eq!(m.kitty_flags(true), 0, "screens have separate stacks");
        m.kitty_pop(false, 1);
        assert_eq!(m.kitty_flags(false), 1);
        m.kitty_pop(false, 10);
        assert_eq!(m.kitty_flags(false), 0);
    }

    #[test]
    fn kitty_stack_is_bounded() {
        let mut m = ModeStore::default();
        for i in 0..5000_u32 {
            m.kitty_push(false, u8::try_from(i % 32).unwrap_or(0));
        }
        assert_eq!(m.kitty_depth(false), KITTY_STACK_MAX);
    }
}

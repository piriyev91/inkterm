//! Opaque references. The app maps its own tab and pane ids to these; this crate never looks
//! behind them.

macro_rules! opaque_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(u64);

        impl $name {
            /// Wraps a raw id chosen by the caller.
            #[must_use]
            pub const fn new(raw: u64) -> Self {
                Self(raw)
            }

            /// The raw id.
            #[must_use]
            pub const fn get(self) -> u64 {
                self.0
            }
        }
    };
}

opaque_id!(
    /// A space (workspace) inside one window.
    SpaceId
);
opaque_id!(
    /// A tab, as the app knows it.
    TabRef
);
opaque_id!(
    /// A pane, as the app knows it.
    PaneRef
);

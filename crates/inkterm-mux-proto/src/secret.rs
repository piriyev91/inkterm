//! Secrets on the wire (D-SS-27): the pane token must never reach a log through `Debug`.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A value that serialises as itself but never prints. There is deliberately no `Display`,
/// and `Debug` shows a fixed marker, so `{:?}` of any message holding it is safe to log.
#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Redacted<T>(T);

impl<T> Redacted<T> {
    /// Wraps a secret.
    #[must_use]
    pub fn new(value: T) -> Self {
        Self(value)
    }

    /// The secret; the call site decides what to do with it.
    #[must_use]
    pub fn expose(&self) -> &T {
        &self.0
    }
}

impl<T> fmt::Debug for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Redacted(..)")
    }
}

impl Redacted<String> {
    /// Constant-time comparison with an expected token (see [`ct_eq`]).
    #[must_use]
    pub fn matches(&self, expected: &str) -> bool {
        ct_eq(self.0.as_bytes(), expected.as_bytes())
    }
}

/// Constant-time equality of two byte strings: the time depends on the lengths only, never on
/// where the first difference is. Different lengths compare unequal (the token length is not
/// secret).
#[must_use]
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let diff = a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y));
    std::hint::black_box(diff) == 0
}

/// Equality is constant time ([`ct_eq`]), so a derived `PartialEq` on a message never leaks
/// the token through timing.
impl<T: AsRef<[u8]>> PartialEq for Redacted<T> {
    fn eq(&self, other: &Self) -> bool {
        ct_eq(self.0.as_ref(), other.0.as_ref())
    }
}

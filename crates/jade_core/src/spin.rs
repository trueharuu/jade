//! Spin classification.

/// Spin type of a placed piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spin {
    /// No spin.
    None,
    /// Mini spin.
    Mini,
    /// Full spin.
    Full,
}

impl Spin {
    #[inline]
    #[must_use]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Mini,
            2 => Self::Full,
            _ => Self::None,
        }
    }
}

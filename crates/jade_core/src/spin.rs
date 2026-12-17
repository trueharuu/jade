/// The spin rule. See `docs/spins.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spins {
    /// No spins.
    None,
    /// T only: the 3-corner rule, with the TST kick upgrade from mini to full.
    T,
    /// `T`, plus immobility spins for every piece but O, as rue's `AllPlus`.
    All,
}

/// The spin kind of one placement. Ordered from worst to best.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Spin {
    None,
    Mini,
    Full,
}

//! Boolean Perfect-Clear solver.
//! Solver.

pub mod congruents;
pub mod evaluate;
pub mod fumen;
pub mod moves;
pub mod percent;
pub mod rules;
pub mod saves;
pub mod setup;
pub mod solve;

/// Parse fumen.
pub use fumen::parse_fumen;
/// Glue fumens.
pub use fumen::glue;
pub use fumen::glue_fumen;
pub use fumen::GlueOptions;
/// Saves.
pub use saves::Saves;

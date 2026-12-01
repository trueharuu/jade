#![feature(min_adt_const_params)]

//! Move generation.

pub mod buffer;
pub mod fast;
pub mod moves;
pub mod op;
pub mod queue;

pub use moves::moves;

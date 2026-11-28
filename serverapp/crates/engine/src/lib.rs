//! Pure, I/O-free analysis logic. Everything here is deterministic and unit-tested;
//! the server feeds it data and persists what comes out.

pub mod classify;
pub mod radar;
pub mod rules;
pub mod score;
pub mod tracker;

pub use rules::Rules;

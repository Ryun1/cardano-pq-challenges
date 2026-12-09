//! The UPLC kit's frozen judge: reads, verifies and scores a flat-encoded
//! Plutus V3 program by its mainnet execution cost.

/// The exact `uplc` crate version the judge evaluates with (pinned in Cargo.toml).
pub const UPLC_CRATE: &str = "1.1.24";

pub mod context;
pub mod costs;
pub mod data;
pub mod differential;
pub mod eval;
pub mod memory;
pub mod program;
pub mod text;
pub mod watchdog;

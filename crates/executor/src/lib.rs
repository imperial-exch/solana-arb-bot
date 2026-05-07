//! Translates strategy decisions into Imperial API calls.
//!
//! Filled in P3 (paper) → P4 (live).

pub mod close;
pub mod manage;
pub mod open;
pub mod paper;

#[derive(Debug, Clone, Copy)]
pub enum Mode {
    Paper,
    Live,
}

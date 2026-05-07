//! Pure (no I/O) opportunity detection and sizing.
//!
//! Inputs come in as Imperial API snapshots; outputs are decisions the
//! `executor` crate turns into trades.

pub mod cost;
pub mod funding;
pub mod phoenix;
pub mod policy;
pub mod sizing;

use imperial_client::types::{Side, Venue};

/// One delta-neutral pair candidate.
#[derive(Debug, Clone)]
pub struct PairCandidate {
    pub asset: String,
    /// Venue we receive funding on (signed-funding side, e.g. GMTrade).
    pub recv_venue: Venue,
    pub recv_side: Side,
    /// Venue we hedge on (cheapest-borrow LP-pool venue).
    pub hedge_venue: Venue,
    pub hedge_side: Side,
    /// Net edge per hour, in percent of notional (`0.005` = 0.5 bps/hr).
    pub edge_per_hour_pct: f64,
}

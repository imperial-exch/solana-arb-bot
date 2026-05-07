//! Pre-trade and runtime guardrails.

pub mod killswitch;
pub mod limits;
pub mod liquidation;

use serde::Deserialize;
use thiserror::Error;

#[derive(Debug, Clone, Deserialize)]
pub struct RiskLimits {
    pub max_total_notional_usd: f64,
    pub max_per_asset_notional_usd: f64,
    pub max_per_venue_notional_usd: f64,
    pub max_leverage: f64,
    pub liq_buffer_pct: f64,
    pub max_open_pairs: u32,
    pub daily_drawdown_halt_usd: f64,
}

#[derive(Debug, Error)]
pub enum RiskError {
    #[error("would exceed total notional cap")]
    TotalNotional,
    #[error("would exceed per-asset notional cap")]
    PerAsset,
    #[error("would exceed per-venue notional cap")]
    PerVenue,
    #[error("requested leverage exceeds cap")]
    Leverage,
    #[error("max open pairs reached")]
    MaxOpenPairs,
    #[error("daily drawdown halt active")]
    DrawdownHalt,
    #[error("imperial backend degraded")]
    BackendDegraded,
}

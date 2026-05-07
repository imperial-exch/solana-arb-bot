//! Wire types for the Imperial Trading API.
//!
//! Hand-rolled subset of `docs/imperial-openapi.json`. Keep narrow — only add
//! fields the bot actually consumes. Generated codegen is overkill for the
//! handful of endpoints we use.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Venue {
    Jupiter,
    FlashTrade,
    Phoenix,
    Gmtrade,
}

impl Venue {
    /// Wire integer used by the trading endpoints' `underwriter` field.
    pub fn underwriter_u8(self) -> u8 {
        match self {
            Venue::Jupiter => 0,
            Venue::FlashTrade => 1,
            Venue::Phoenix => 2,
            Venue::Gmtrade => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Long,
    Short,
}

impl Side {
    pub fn as_u8(self) -> u8 {
        match self {
            Side::Long => 0,
            Side::Short => 1,
        }
    }
    pub fn opposite(self) -> Side {
        match self {
            Side::Long => Side::Short,
            Side::Short => Side::Long,
        }
    }
}

// ---------- /funding-rates ----------

#[derive(Debug, Clone, Deserialize)]
pub struct UnifiedFundingRatesResponse {
    pub rows: Vec<UnifiedFundingRow>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UnifiedFundingRow {
    pub symbol: String,
    pub jupiter: Option<VenueFundingRate>,
    pub flash: Option<VenueFundingRate>,
    pub phoenix: Option<VenueFundingRate>,
    pub gmtrade: Option<VenueFundingRate>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VenueFundingRate {
    pub source: serde_json::Value,
    pub long_funding_rate_per_hour_percent: Option<f64>,
    pub short_funding_rate_per_hour_percent: Option<f64>,
    pub long_borrow_rate_per_hour_percent: Option<f64>,
    pub short_borrow_rate_per_hour_percent: Option<f64>,
}

// ---------- /mark-prices ----------

#[derive(Debug, Clone, Deserialize)]
pub struct UnifiedMarkPricesResponse {
    pub rows: Vec<UnifiedMarkPriceRow>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UnifiedMarkPriceRow {
    pub symbol: String,
    pub jupiter: Option<VenueMarkPrice>,
    pub flash: Option<VenueMarkPrice>,
    pub phoenix: Option<VenueMarkPrice>,
    pub gmtrade: Option<VenueMarkPrice>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VenueMarkPrice {
    pub source: serde_json::Value,
    pub price: f64,
    pub fetched_at_unix_ms: i64,
}

// ---------- /route ----------

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteResult {
    pub venue: Venue,
    pub reason: String,
    pub max_leverage: f64,
    pub expected_cost_usd: f64,
    pub cost_breakdown: CostBreakdown,
    pub clamped: bool,
    pub clamped_max_leverage: Option<f64>,
    pub candidates: Vec<RouteCandidate>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteCandidate {
    pub venue: Venue,
    pub expected_cost_usd: f64,
    pub cost_breakdown: CostBreakdown,
    pub max_leverage: f64,
    pub filtered_reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CostBreakdown {
    pub open_fee: f64,
    pub close_fee: f64,
    pub open_slip: f64,
    pub close_slip: f64,
    pub borrow: f64,
    pub expected_liq_cost: f64,
    pub p_liq: f64,
    pub total: f64,
}

// ---------- /phoenix/depth, /phoenix/markets ----------

#[derive(Debug, Clone, Deserialize)]
pub struct PhoenixDepthResponse {
    pub snapshots: std::collections::HashMap<String, PhoenixDepthSnapshot>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PhoenixDepthSnapshot {
    pub symbol: String,
    pub mid: f64,
    pub bids: Vec<PhoenixLevel>,
    pub asks: Vec<PhoenixLevel>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoenixLevel {
    pub price: f64,
    pub size_base: f64,
}

// ---------- /priority-fee, /status ----------

#[derive(Debug, Clone, Deserialize)]
pub struct PriorityFeeResponse {
    pub priority_fee: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusResponse {
    pub db: String,
    pub indexer: Option<ServiceHealth>,
    pub order_bot: Option<ServiceHealth>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ServiceHealth {
    #[serde(default)]
    pub healthy: bool,
    #[serde(default)]
    pub message: Option<String>,
}

// ---------- /mobile/connect, /mobile/exchange ----------

#[derive(Debug, Serialize)]
pub struct MobileConnectRequest {
    pub wallet: String,
    pub message: String,
    pub signature: String,
}

#[derive(Debug, Deserialize)]
pub struct MobileConnectResponse {
    pub code: String,
}

#[derive(Debug, Serialize)]
pub struct MobileExchangeRequest {
    pub code: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileExchangeResponse {
    pub jwt: String,
    pub expires_at: i64,
}

// ---------- /mobile/balances ----------

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileBalancesResponse {
    pub wallet: String,
    pub profiles: Vec<ProfileUsdcBalance>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileUsdcBalance {
    pub profile_index: u32,
    pub profile_pda: String,
    /// Native USDC units (1e6 = $1).
    pub usdc: u64,
}

// ---------- /mobile/orders ----------
//
// Trading-side request shapes are stubbed: filled in P3/P4.

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileCreateOrderRequest {
    pub wallet: String,
    /// Canonical Imperial symbol (e.g. `"SOL"`, `"XAU"`). Resolved server-side
    /// to the right `marketMint` for the requested `underwriter`. Required for
    /// Phoenix synthetics (XAU, SPY, EUR, …) that have no SPL mint of their
    /// own. Either this or `market_mint` must be set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    /// Base58 SPL mint of the market. Optional — `symbol` is the recommended
    /// addressing path. When both are set, `market_mint` wins.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub market_mint: Option<String>,
    /// 0 = long, 1 = short.
    pub side: u8,
    /// See OrderType table in PLAN.md §2.4.
    pub order_type: u8,
    /// 0 = increase, 1 = decrease.
    pub action: u8,
    pub trigger_condition: u8,
    /// 6-decimal fixed (1_000_000 = $1).
    pub size_usd: u64,
    /// Native units of the collateral mint (USDC = 1e6).
    pub collateral_amount: u64,
    pub slippage_bps: u32,
    /// 1e9 oracle scale.
    pub trigger_price: u64,
    pub profile_index: u32,
    pub priority: u32,
    /// 0 = funded immediately (recommended), 1 = pending.
    pub funding_status: u8,
    /// 0 Jupiter, 1 Flash, 2 Phoenix, 3 GMTrade.
    pub underwriter: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub market_price: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra_data: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileOrderResponse {
    pub success: bool,
    pub error: Option<String>,
    pub signature: Option<String>,
    /// Base58 Order PDA for **resting orders only** (limit, stop-limit,
    /// ratchet, DCA, Phoenix native). `None` for market orders.
    /// Use this directly on cancel/update — no indexer poll needed.
    pub order_pda: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MobileCreateOrderBatchRequest {
    pub entry: MobileCreateOrderRequest,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub close_orders: Vec<MobileCreateOrderRequest>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileCreateOrderBatchResponse {
    pub entry: MobileOrderResponse,
    pub close_orders: Vec<MobileOrderResponse>,
}

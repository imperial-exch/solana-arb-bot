use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct Config {
    pub imperial: Imperial,
    pub risk: risk::RiskLimits,
    pub strategy: Strategy,
    #[serde(rename = "loop")]
    pub loop_cfg: Loop,
    pub exec: Exec,
    pub paper: Paper,
}

#[derive(Debug, Deserialize)]
pub struct Paper {
    /// Default notional per opened pair (USD). Depth caps may shrink it.
    pub notional_usd: f64,
    /// Leverage to assume on each leg.
    pub leverage: f64,
    /// Hold-hours target — drives /route's borrow/liq term and the
    /// portfolio's hold-hours exit.
    pub hold_hours: f64,
    /// Top-K gross candidates per tick to score with /route.
    pub score_top_k: usize,
    /// Path to the JSONL ledger of closed trades.
    pub ledger_path: String,

    /// For Phoenix legs, depth band around mid (bps) we treat as
    /// fillable without unacceptable slippage.
    #[serde(default = "default_phoenix_depth_band")]
    pub phoenix_depth_band_bps: f64,
    /// Fraction of the in-band depth we're willing to consume on entry.
    /// Caps single-trade impact relative to current book.
    #[serde(default = "default_phoenix_consume_fraction")]
    pub phoenix_depth_consume_fraction: f64,
    /// If a depth-limited notional falls below this, skip the candidate
    /// — fees would dominate too much for the trade to clear.
    #[serde(default = "default_min_trade_notional")]
    pub min_trade_notional_usd: f64,
}

fn default_phoenix_depth_band() -> f64 { 25.0 }
fn default_phoenix_consume_fraction() -> f64 { 0.25 }
fn default_min_trade_notional() -> f64 { 200.0 }

#[derive(Debug, Deserialize)]
pub struct Imperial {
    pub base_url: String,
    pub keypair_path: String,
    pub jwt_cache_path: String,
}

#[derive(Debug, Deserialize)]
pub struct Strategy {
    pub min_edge_per_hour_bps: f64,
    pub target_hold_hours: f64,
    pub min_profit_after_costs_usd: f64,
    pub assets: Vec<String>,
    /// Reject any candidate whose source venue reports a per-side funding
    /// rate above this magnitude (in bps/hr). Defends against broken /
    /// thin-book venue feeds. 50 bps/hr ≈ 12%/day is already extreme.
    #[serde(default = "default_max_funding_bps")]
    pub max_funding_rate_per_hour_bps: f64,
}

fn default_max_funding_bps() -> f64 {
    50.0
}

impl Strategy {
    /// Configured threshold expressed as percent-of-notional per hour
    /// (matches `ScoredCandidate::net_edge_per_hour_pct` units).
    pub fn min_edge_per_hour_pct(&self) -> f64 {
        self.min_edge_per_hour_bps / 100.0
    }
}

#[derive(Debug, Deserialize)]
pub struct Loop {
    pub scan_interval_secs: u64,
    pub monitor_interval_secs: u64,
}

#[derive(Debug, Deserialize)]
pub struct Exec {
    pub slippage_bps: u32,
    pub priority_fee_override: u64,
    pub default_profile_index: u32,
}

impl Config {
    pub fn load(path: &str) -> anyhow::Result<Self> {
        let cfg = config::Config::builder()
            .add_source(config::File::with_name(path))
            .add_source(config::Environment::with_prefix("BOT").separator("__"))
            .build()?;
        Ok(cfg.try_deserialize()?)
    }
}

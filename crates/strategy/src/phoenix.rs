//! Phoenix-specific strategy helpers.
//!
//! Phoenix funding (per `docs/phoenix-trade/rust/math/src/funding.rs`):
//!     accumulator = ∑ (mark - index) * dt        // hourly interval
//!     rate = clamp(accumulator / interval, ±maxFundingRatePerIntervalPercentage)
//!
//! No OI-skew, utilization, or borrow term — the entire signal is the
//! premium of the CLOB mid against the index oracle. Two consequences:
//!
//! 1. **Cap on income.** Per-market `max_funding_rate_per_hour_pct` is the
//!    absolute ceiling on what a position can earn per hour. Anything
//!    above this in `/funding-rates` is a derivation bug, not real income.
//! 2. **Compression model is book-elasticity, not OI rebalancing.** A
//!    receive-side trade compresses funding only by moving the CLOB mid
//!    toward the index. Aggressive (taker) compression is 1:1 with fill
//!    price; passive (maker) compression caps drift but doesn't actively
//!    reduce premium. The right sizing model is "size needed to close
//!    (mark − index) on the receive side" — past that, you've eliminated
//!    the premium funding you yourself.
//!
//! Caps below are pulled from the Phoenix source. **Imperial does not
//! currently expose them via `/phoenix/markets` or any other endpoint** —
//! request to add them is open.

use imperial_client::types::{PhoenixDepthSnapshot, Side};

/// Per-market cap on Phoenix funding rate, in **percent per hour**.
/// Source: Phoenix on-chain `Exchange` per-market
/// `maxFundingRatePerIntervalPercentage` with `fundingIntervalSeconds=3600`.
///
/// Hard-coded for now; refresh when Phoenix rebalances or when Imperial
/// surfaces these via the API.
pub fn funding_cap_per_hour_pct(symbol: &str) -> Option<f64> {
    Some(match symbol {
        "BTC" => 0.20,
        "SOL" => 0.225,
        "ETH" => 0.217,
        "AAVE" => 0.274,
        "BNB" => 0.229,
        "GOLD" | "XAU" => 0.226,
        "CHIP" => 0.417,
        "DOGE" => 0.194,
        "ENA" => 0.218,
        // Reasonable default for thin markets we haven't pulled the cap
        // for; tighten once Phoenix exposes the full table.
        _ => return None,
    })
}

/// True iff the displayed rate is at or below the venue cap (with 10%
/// tolerance for floating-point + one-tick slop). Out-of-cap rates are
/// the formula bug — we ignore them rather than trade on them.
pub fn rate_is_at_or_below_cap(symbol: &str, displayed_rate_pct_per_hour: f64) -> bool {
    let Some(cap) = funding_cap_per_hour_pct(symbol) else {
        // Without a cap we can't sanity-check — fall back to a global
        // upper bound chosen so unsanitised garbage still gets dropped.
        return displayed_rate_pct_per_hour.abs() <= 0.50;
    };
    displayed_rate_pct_per_hour.abs() <= cap * 1.10
}

// ---------- Depth-elasticity probe ----------

#[derive(Debug, Clone)]
pub struct ElasticityReport {
    pub symbol: String,
    pub mid: f64,
    pub index: f64,
    pub premium_bps: f64,
    /// USD notional of taker volume on `probe_side` needed to push mid
    /// back to within `target_bps` of the index. `Some` only when there's
    /// a meaningful premium to close (we require `|premium_bps| >
    /// target_bps` so the probe is asking a real question). `None` when
    /// premium is small — in that case the answer "size to close" is
    /// trivially zero/undefined and shouldn't be used for sizing.
    pub size_to_close_usd: Option<f64>,
    /// USD notional of resting volume within `target_bps` of mid on each
    /// side. Useful for sizing decisions independent of premium.
    pub bid_depth_within_usd: f64,
    pub ask_depth_within_usd: f64,
    pub probe_side: Side,
}

/// For a Phoenix market with a known index price, walk the book on the
/// side that *closes* the premium (i.e. if mark > index, sweep asks; if
/// mark < index, sweep bids) and compute how much taker notional is
/// needed to bring the *post-fill mid* to within `target_bps` of the
/// index. That figure is the "full-compression size" — passing through
/// it eliminates the premium you'd be earning.
pub fn estimate_compression_size(
    snap: &PhoenixDepthSnapshot,
    index_price: f64,
    target_bps_of_index: f64,
) -> ElasticityReport {
    let mid = snap.mid;
    let premium_bps = (mid - index_price) / index_price * 10_000.0;

    // Always-useful: depth within ±target_bps of mid, both sides. This
    // is a sizing-friendly metric that doesn't depend on premium being
    // present.
    let bid_depth = depth_within_bps_of_mid(&snap.bids, mid, target_bps_of_index, true);
    let ask_depth = depth_within_bps_of_mid(&snap.asks, mid, target_bps_of_index, false);

    let (probe_side, levels) = if premium_bps > 0.0 {
        (Side::Short, &snap.bids)
    } else {
        (Side::Long, &snap.asks)
    };

    // Only compute "size to close" when there's actually a premium to
    // close (i.e. premium magnitude > target tolerance). Otherwise the
    // question is undefined.
    let size_to_close_usd = if premium_bps.abs() <= target_bps_of_index {
        None
    } else {
        let target = if premium_bps > 0.0 {
            index_price * (1.0 + target_bps_of_index / 10_000.0)
        } else {
            index_price * (1.0 - target_bps_of_index / 10_000.0)
        };
        let condition = |p: f64| -> bool {
            if premium_bps > 0.0 { p <= target } else { p >= target }
        };
        let mut total_base = 0.0_f64;
        let mut closed = false;
        for lvl in levels {
            total_base += lvl.size_base;
            if condition(lvl.price) {
                closed = true;
                break;
            }
        }
        closed.then(|| total_base * mid)
    };

    ElasticityReport {
        symbol: snap.symbol.clone(),
        mid,
        index: index_price,
        premium_bps,
        size_to_close_usd,
        bid_depth_within_usd: bid_depth,
        ask_depth_within_usd: ask_depth,
        probe_side,
    }
}

/// Maximum USD notional we can fill on `side` of a Phoenix book within
/// `max_slippage_bps` of mid, scaled by `consume_fraction` so a single
/// trade doesn't take the whole top-of-book band. `Side::Long` fills
/// into asks; `Side::Short` fills into bids.
///
/// Returns 0.0 if the band is empty (worst-case best-bid/ask is already
/// past the slippage tolerance) — caller should treat that as
/// "untradeable at any size."
pub fn max_notional_in_band(
    snap: &PhoenixDepthSnapshot,
    side: Side,
    max_slippage_bps: f64,
    consume_fraction: f64,
) -> f64 {
    let mid = snap.mid;
    let levels: &[imperial_client::types::PhoenixLevel] = match side {
        Side::Long => &snap.asks,
        Side::Short => &snap.bids,
    };
    let in_band = |price: f64| match side {
        Side::Long => price <= mid * (1.0 + max_slippage_bps / 10_000.0),
        Side::Short => price >= mid * (1.0 - max_slippage_bps / 10_000.0),
    };
    let mut total_base = 0.0_f64;
    for lvl in levels {
        if !in_band(lvl.price) {
            break;
        }
        total_base += lvl.size_base;
    }
    total_base * mid * consume_fraction.clamp(0.0, 1.0)
}

fn depth_within_bps_of_mid(
    levels: &[imperial_client::types::PhoenixLevel],
    mid: f64,
    bps: f64,
    is_bids: bool,
) -> f64 {
    let threshold = if is_bids {
        mid * (1.0 - bps / 10_000.0)
    } else {
        mid * (1.0 + bps / 10_000.0)
    };
    let mut total_base = 0.0;
    for lvl in levels {
        if is_bids && lvl.price < threshold { break; }
        if !is_bids && lvl.price > threshold { break; }
        total_base += lvl.size_base;
    }
    total_base * mid
}

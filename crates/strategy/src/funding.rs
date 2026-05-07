//! Funding/borrow snapshot → ranked `PairCandidate`s.
//!
//! Sign convention (uniform per Imperial spec): positive long funding rate ⇒
//! longs PAY shorts; negative ⇒ shorts pay longs. Borrow rates are always
//! ≥ 0 — the side holding the position pays them regardless of funding sign.
//!
//! For each asset we enumerate every (recv_venue, recv_side) × hedge_venue
//! combination with `hedge_side = opposite(recv_side)` and pick the pair
//! that maximises `edge_per_hour = -cost(recv) - cost(hedge)`, where
//! `cost(v, s) = pay_funding(v, s) + borrow(v, s)` and `pay_funding` is
//! signed (negative = we receive).
//!
//! Phoenix and GMTrade are receive-eligible (signed funding); Jupiter and
//! Flash are borrow-only and only ever appear on the hedge side with cost.

use imperial_client::types::{Side, UnifiedFundingRow, Venue, VenueFundingRate};

use crate::PairCandidate;

const VENUES: [Venue; 4] = [Venue::Jupiter, Venue::FlashTrade, Venue::Phoenix, Venue::Gmtrade];

/// Backward-compatible: rank with no sanity-cap. Prefer `rank_with_filter`.
pub fn rank(rows: &[UnifiedFundingRow]) -> Vec<PairCandidate> {
    rank_with_filter(rows, f64::INFINITY)
}

/// Rank candidates, treating any venue/asset whose `|funding|` exceeds
/// `max_funding_per_hour_pct` (in **percent**, i.e. 0.5 = 0.5%/hr =
/// 50 bps/hr) as untrusted for that asset and skipping it. Use this to
/// filter out venues like a thin Phoenix book that reports 1000+ bps/hr
/// from mark-vs-mid blow-out.
pub fn rank_with_filter(rows: &[UnifiedFundingRow], max_funding_per_hour_pct: f64) -> Vec<PairCandidate> {
    let mut out = Vec::new();
    for row in rows {
        if let Some(c) = best_pair(row, max_funding_per_hour_pct) {
            out.push(c);
        }
    }
    out.sort_by(|a, b| {
        b.edge_per_hour_pct
            .partial_cmp(&a.edge_per_hour_pct)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

fn best_pair(row: &UnifiedFundingRow, max_funding_per_hour_pct: f64) -> Option<PairCandidate> {
    let mut best: Option<PairCandidate> = None;
    for &recv_venue in &VENUES {
        let Some(recv_rate) = venue_rate(row, recv_venue) else { continue };
        if !rate_passes_filter(recv_venue, &row.symbol, recv_rate, max_funding_per_hour_pct) {
            continue;
        }
        for &recv_side in &[Side::Long, Side::Short] {
            // Receive side must actually receive (negative cost).
            let recv_cost = side_cost(recv_rate, recv_side);
            for &hedge_venue in &VENUES {
                if hedge_venue == recv_venue {
                    continue;
                }
                let Some(hedge_rate) = venue_rate(row, hedge_venue) else { continue };
                if !rate_passes_filter(hedge_venue, &row.symbol, hedge_rate, max_funding_per_hour_pct) {
                    continue;
                }
                let hedge_side = recv_side.opposite();
                let hedge_cost = side_cost(hedge_rate, hedge_side);
                let edge = -recv_cost - hedge_cost;
                // Label the income-producing leg as `recv` for readability.
                // The math is symmetric; this is purely cosmetic.
                let (rv, rs, hv, hs) = if recv_cost <= hedge_cost {
                    (recv_venue, recv_side, hedge_venue, hedge_side)
                } else {
                    (hedge_venue, hedge_side, recv_venue, recv_side)
                };
                let cand = PairCandidate {
                    asset: row.symbol.clone(),
                    recv_venue: rv,
                    recv_side: rs,
                    hedge_venue: hv,
                    hedge_side: hs,
                    edge_per_hour_pct: edge,
                };
                if best
                    .as_ref()
                    .map_or(true, |b| cand.edge_per_hour_pct > b.edge_per_hour_pct)
                {
                    best = Some(cand);
                }
            }
        }
    }
    best
}

/// Reject implausible per-side funding rates. For Phoenix specifically,
/// we use the per-market cap from `crate::phoenix::funding_cap_per_hour_pct`
/// — anything above it is the WS-derivation formula bug, not real income.
/// For other venues we fall back to the global `max_pct_per_hour` filter.
fn rate_passes_filter(
    venue: Venue,
    symbol: &str,
    r: &VenueFundingRate,
    max_pct_per_hour: f64,
) -> bool {
    let lf = r.long_funding_rate_per_hour_percent.unwrap_or(0.0).abs();
    let sf = r.short_funding_rate_per_hour_percent.unwrap_or(0.0).abs();
    if venue == Venue::Phoenix {
        return crate::phoenix::rate_is_at_or_below_cap(symbol, lf)
            && crate::phoenix::rate_is_at_or_below_cap(symbol, sf);
    }
    lf <= max_pct_per_hour && sf <= max_pct_per_hour
}

fn venue_rate(row: &UnifiedFundingRow, v: Venue) -> Option<&VenueFundingRate> {
    match v {
        Venue::Jupiter => row.jupiter.as_ref(),
        Venue::FlashTrade => row.flash.as_ref(),
        Venue::Phoenix => row.phoenix.as_ref(),
        Venue::Gmtrade => row.gmtrade.as_ref(),
    }
}

/// Hourly cost of holding `side` at this venue, in percent of notional.
/// Negative = net receive. Treats missing rates as zero.
///
/// We **do not** clamp borrow at zero. GMTrade is GMX-derived and the
/// unified endpoint surfaces its native dual-skew "borrow" component,
/// which can go negative when the LP pool subsidises the deficit side
/// (i.e. it's a rebate, not a fee, in those moments). The unified spec's
/// "borrow always non-negative" doc string holds for Jupiter/Flash but
/// not for GMTrade.
fn side_cost(r: &VenueFundingRate, side: Side) -> f64 {
    let funding = match side {
        Side::Long => r.long_funding_rate_per_hour_percent,
        Side::Short => r.short_funding_rate_per_hour_percent,
    }
    .unwrap_or(0.0);
    let borrow = match side {
        Side::Long => r.long_borrow_rate_per_hour_percent,
        Side::Short => r.short_borrow_rate_per_hour_percent,
    }
    .unwrap_or(0.0);
    funding + borrow
}

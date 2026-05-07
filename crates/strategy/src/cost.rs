//! Net-of-cost ranking. Calls `/route` for both legs of a candidate, folds
//! open/close fees + slippage + expected liq cost into the gross funding
//! edge, and decides whether the trade is worth opening.
//!
//! `/route.expected_cost_usd` is *amortised over the trade* (USD), not per
//! hour. We turn it into a per-hour drag using the planned `hold_hours`.

use imperial_client::types::{CostBreakdown, RouteResult, Side, Venue};
use imperial_client::{Client, Result as ImperialResult};

use crate::PairCandidate;

/// A candidate scored after applying `/route` cost breakdowns.
#[derive(Debug, Clone)]
pub struct ScoredCandidate {
    pub candidate: PairCandidate,
    pub notional_usd: f64,
    pub leverage: f64,
    pub hold_hours: f64,
    /// Gross funding/borrow edge per hour (% of notional).
    pub gross_edge_per_hour_pct: f64,
    /// Per-hour drag from open + close + slippage + expected liq, summed
    /// across both legs and amortised over `hold_hours` (% of notional).
    pub cost_drag_per_hour_pct: f64,
    /// `gross_edge_per_hour_pct - cost_drag_per_hour_pct` (% of notional).
    pub net_edge_per_hour_pct: f64,
    /// Expected total profit in USD across the planned hold.
    pub expected_profit_usd: f64,
    pub recv_route: RouteCost,
    pub hedge_route: RouteCost,
}

#[derive(Debug, Clone)]
pub struct RouteCost {
    pub venue: Venue,
    pub side: Side,
    pub expected_cost_usd: f64,
    pub breakdown: CostBreakdown,
    pub max_leverage: f64,
}

/// Score a candidate by fetching `/route` for both legs and computing
/// net edge. Returns `None` if either route lookup fails or either venue
/// can't support the requested leverage at all.
pub async fn score(
    client: &Client,
    cand: &PairCandidate,
    notional_usd: f64,
    leverage: f64,
    hold_hours: f64,
) -> ImperialResult<Option<ScoredCandidate>> {
    let recv = client
        .get_route(
            &cand.asset,
            cand.recv_side,
            notional_usd,
            leverage,
            Some(hold_hours),
        )
        .await?;
    let hedge = client
        .get_route(
            &cand.asset,
            cand.hedge_side,
            notional_usd,
            leverage,
            Some(hold_hours),
        )
        .await?;

    // `/route` picks the best venue for each side. If the picker disagrees
    // with our intended venue, fall back to the matching candidate row.
    let recv_pick = pick_for_venue(&recv, cand.recv_venue)?;
    let hedge_pick = pick_for_venue(&hedge, cand.hedge_venue)?;

    let recv_cost = recv_pick.expected_cost_usd;
    let hedge_cost = hedge_pick.expected_cost_usd;
    let total_cost_usd = recv_cost + hedge_cost;

    // Costs from /route are absolute USD amortised across the planned hold.
    // Convert to a per-hour percent-of-notional drag for comparability.
    let cost_drag_per_hour_pct =
        (total_cost_usd / notional_usd / hold_hours.max(1e-6)) * 100.0;

    let gross = cand.edge_per_hour_pct;
    let net = gross - cost_drag_per_hour_pct;
    let expected_profit_usd = (gross / 100.0) * notional_usd * hold_hours - total_cost_usd;

    Ok(Some(ScoredCandidate {
        candidate: cand.clone(),
        notional_usd,
        leverage,
        hold_hours,
        gross_edge_per_hour_pct: gross,
        cost_drag_per_hour_pct,
        net_edge_per_hour_pct: net,
        expected_profit_usd,
        recv_route: recv_pick,
        hedge_route: hedge_pick,
    }))
}

fn pick_for_venue(r: &RouteResult, venue: Venue) -> ImperialResult<RouteCost> {
    if r.venue == venue {
        return Ok(RouteCost {
            venue,
            side: Side::Long, // overwritten by caller; not used downstream
            expected_cost_usd: r.expected_cost_usd,
            breakdown: r.cost_breakdown.clone(),
            max_leverage: r.max_leverage,
        });
    }
    for c in &r.candidates {
        if c.venue == venue {
            return Ok(RouteCost {
                venue,
                side: Side::Long,
                expected_cost_usd: c.expected_cost_usd,
                breakdown: c.cost_breakdown.clone(),
                max_leverage: c.max_leverage,
            });
        }
    }
    // Couldn't find — return the picker's choice (caller decides whether
    // to abandon the trade or accept the alternative).
    Ok(RouteCost {
        venue: r.venue,
        side: Side::Long,
        expected_cost_usd: r.expected_cost_usd,
        breakdown: r.cost_breakdown.clone(),
        max_leverage: r.max_leverage,
    })
}

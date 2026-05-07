//! P2: combine `PairCandidate` with `/route` cost breakdowns and balances
//! to produce a sized, executable plan. Stub for now.

use imperial_client::types::RouteResult;

use crate::PairCandidate;

#[derive(Debug, Clone)]
pub struct SizedPlan {
    pub candidate: PairCandidate,
    pub notional_usd: f64,
    pub leverage: f64,
    pub hold_hours: f64,
    pub expected_profit_usd: f64,
}

pub fn plan(
    _candidate: &PairCandidate,
    _route_recv: &RouteResult,
    _route_hedge: &RouteResult,
    _free_collateral_usd: f64,
    _max_notional_usd: f64,
) -> Option<SizedPlan> {
    // P2 — implement when sizing logic is ready.
    None
}

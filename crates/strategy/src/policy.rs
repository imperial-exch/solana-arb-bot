//! Entry/exit policy. P2+.

use crate::sizing::SizedPlan;

#[derive(Debug, Clone)]
pub struct PolicyParams {
    pub min_edge_per_hour_pct: f64,
    pub min_profit_after_costs_usd: f64,
    pub target_hold_hours: f64,
}

pub fn should_enter(plan: &SizedPlan, p: &PolicyParams) -> bool {
    plan.candidate.edge_per_hour_pct >= p.min_edge_per_hour_pct
        && plan.expected_profit_usd >= p.min_profit_after_costs_usd
        && plan.hold_hours >= p.target_hold_hours * 0.5
}

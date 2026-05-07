//! Paper / measurement portfolio.
//!
//! Maintains in-memory hypothetical pairs. Each tick the caller passes in
//! the latest `/funding-rates` snapshot and the current time; we accrue
//! per-leg funding/borrow PnL using the fresh rates over the elapsed
//! interval (piecewise-constant approximation). On exit we apply
//! `/route`'s predicted close fee + slippage and write the closed trade
//! to the JSONL ledger.
//!
//! Scope: this module does **no** I/O for opens — the caller has already
//! chosen the candidate and called `/route` to score it; we just record
//! the entry. Exit is decided by the loop and triggers the close path here.

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use imperial_client::types::{Side, UnifiedFundingRow, Venue, VenueFundingRate};
use serde::{Deserialize, Serialize};
use strategy::cost::ScoredCandidate;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenPair {
    pub pair_id: String,
    pub asset: String,
    pub recv_venue: Venue,
    pub recv_side: Side,
    pub hedge_venue: Venue,
    pub hedge_side: Side,
    pub notional_usd: f64,
    pub leverage: f64,
    pub planned_hold_hours: f64,

    pub opened_at: DateTime<Utc>,
    pub last_tick_at: DateTime<Utc>,

    /// Sum of openFee + openSlip across both legs, charged at entry (USD).
    pub entry_fee_usd: f64,
    /// Sum of closeFee + closeSlip + expected_liq_cost across both legs,
    /// charged at exit (USD). Held as a planned exit cost from /route.
    pub planned_exit_fee_usd: f64,

    /// Running funding/borrow accruals (USD). Negative = paying.
    pub accrued_funding_usd: f64,
    pub accrued_borrow_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClosedTrade {
    pub pair_id: String,
    pub asset: String,
    pub recv_venue: Venue,
    pub recv_side: Side,
    pub hedge_venue: Venue,
    pub hedge_side: Side,
    pub notional_usd: f64,
    pub leverage: f64,

    pub opened_at: DateTime<Utc>,
    pub closed_at: DateTime<Utc>,
    pub hold_hours: f64,
    pub exit_reason: ExitReason,

    pub entry_fee_usd: f64,
    pub exit_fee_usd: f64,
    pub funding_pnl_usd: f64,
    pub borrow_pnl_usd: f64,
    pub net_pnl_usd: f64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExitReason {
    HoldHoursReached,
    EdgeFlipped,
    DrawdownHalt,
    Manual,
}

pub struct PaperPortfolio {
    open: HashMap<String, OpenPair>,
    ledger_path: PathBuf,
    next_id: u64,
}

impl PaperPortfolio {
    pub fn new(ledger_path: impl Into<PathBuf>) -> Self {
        Self {
            open: HashMap::new(),
            ledger_path: ledger_path.into(),
            next_id: 0,
        }
    }

    pub fn open_count(&self) -> usize {
        self.open.len()
    }

    pub fn iter_open(&self) -> impl Iterator<Item = &OpenPair> {
        self.open.values()
    }

    pub fn is_open(&self, asset: &str) -> bool {
        self.open.values().any(|p| p.asset == asset)
    }

    /// Record a new hypothetical open. Entry fees are charged immediately.
    pub fn open_pair(&mut self, scored: &ScoredCandidate, now: DateTime<Utc>) -> String {
        self.next_id += 1;
        let pair_id = format!("paper-{}-{}", now.timestamp(), self.next_id);
        let entry_fee = scored.recv_route.breakdown.open_fee
            + scored.recv_route.breakdown.open_slip
            + scored.hedge_route.breakdown.open_fee
            + scored.hedge_route.breakdown.open_slip;
        let exit_fee = scored.recv_route.breakdown.close_fee
            + scored.recv_route.breakdown.close_slip
            + scored.recv_route.breakdown.expected_liq_cost
            + scored.hedge_route.breakdown.close_fee
            + scored.hedge_route.breakdown.close_slip
            + scored.hedge_route.breakdown.expected_liq_cost;
        let pair = OpenPair {
            pair_id: pair_id.clone(),
            asset: scored.candidate.asset.clone(),
            recv_venue: scored.candidate.recv_venue,
            recv_side: scored.candidate.recv_side,
            hedge_venue: scored.candidate.hedge_venue,
            hedge_side: scored.candidate.hedge_side,
            notional_usd: scored.notional_usd,
            leverage: scored.leverage,
            planned_hold_hours: scored.hold_hours,
            opened_at: now,
            last_tick_at: now,
            entry_fee_usd: entry_fee,
            planned_exit_fee_usd: exit_fee,
            accrued_funding_usd: 0.0,
            accrued_borrow_usd: 0.0,
        };
        self.open.insert(pair_id.clone(), pair);
        pair_id
    }

    /// Accrue funding/borrow PnL for every open pair using the latest
    /// `/funding-rates` snapshot.
    pub fn tick(&mut self, rows: &[UnifiedFundingRow], now: DateTime<Utc>) {
        for pair in self.open.values_mut() {
            let dt_hours = (now - pair.last_tick_at).num_milliseconds() as f64 / 3_600_000.0;
            if dt_hours <= 0.0 {
                continue;
            }
            let Some(row) = rows.iter().find(|r| r.symbol == pair.asset) else { continue };
            let recv_rate = row_for_venue(row, pair.recv_venue);
            let hedge_rate = row_for_venue(row, pair.hedge_venue);
            let (recv_funding, recv_borrow) =
                leg_pnl_per_hour_pct(recv_rate, pair.recv_side, pair.recv_venue, &pair.asset);
            let (hedge_funding, hedge_borrow) =
                leg_pnl_per_hour_pct(hedge_rate, pair.hedge_side, pair.hedge_venue, &pair.asset);
            // Cost = funding + borrow per side; PnL = -cost.
            let funding_pnl_pct = -(recv_funding + hedge_funding);
            let borrow_pnl_pct = -(recv_borrow + hedge_borrow);
            let funding_pnl_usd = funding_pnl_pct / 100.0 * pair.notional_usd * dt_hours;
            let borrow_pnl_usd = borrow_pnl_pct / 100.0 * pair.notional_usd * dt_hours;
            pair.accrued_funding_usd += funding_pnl_usd;
            pair.accrued_borrow_usd += borrow_pnl_usd;
            pair.last_tick_at = now;
        }
    }

    /// Close a single pair, write to the ledger, drop it from open set.
    pub fn close(
        &mut self,
        pair_id: &str,
        now: DateTime<Utc>,
        reason: ExitReason,
    ) -> std::io::Result<Option<ClosedTrade>> {
        let Some(p) = self.open.remove(pair_id) else { return Ok(None) };
        let hold_hours = (now - p.opened_at).num_milliseconds() as f64 / 3_600_000.0;
        let net_pnl = p.accrued_funding_usd + p.accrued_borrow_usd
            - p.entry_fee_usd
            - p.planned_exit_fee_usd;
        let trade = ClosedTrade {
            pair_id: p.pair_id,
            asset: p.asset,
            recv_venue: p.recv_venue,
            recv_side: p.recv_side,
            hedge_venue: p.hedge_venue,
            hedge_side: p.hedge_side,
            notional_usd: p.notional_usd,
            leverage: p.leverage,
            opened_at: p.opened_at,
            closed_at: now,
            hold_hours,
            exit_reason: reason,
            entry_fee_usd: p.entry_fee_usd,
            exit_fee_usd: p.planned_exit_fee_usd,
            funding_pnl_usd: p.accrued_funding_usd,
            borrow_pnl_usd: p.accrued_borrow_usd,
            net_pnl_usd: net_pnl,
        };
        self.append_ledger(&trade)?;
        Ok(Some(trade))
    }

    /// Apply the loop's exit policy (hold-hours reached, edge flipped) to
    /// every open pair and close those that should exit. Returns closed trades.
    pub fn check_exits(
        &mut self,
        rows: &[UnifiedFundingRow],
        now: DateTime<Utc>,
    ) -> std::io::Result<Vec<ClosedTrade>> {
        let mut closed = Vec::new();
        let to_close: Vec<(String, ExitReason)> = self
            .open
            .iter()
            .filter_map(|(id, p)| {
                let elapsed = (now - p.opened_at).num_milliseconds() as f64 / 3_600_000.0;
                if elapsed >= p.planned_hold_hours {
                    return Some((id.clone(), ExitReason::HoldHoursReached));
                }
                let Some(row) = rows.iter().find(|r| r.symbol == p.asset) else { return None };
                let recv_rate = row_for_venue(row, p.recv_venue);
                let hedge_rate = row_for_venue(row, p.hedge_venue);
                let (rf, rb) = leg_pnl_per_hour_pct(recv_rate, p.recv_side, p.recv_venue, &p.asset);
                let (hf, hb) = leg_pnl_per_hour_pct(hedge_rate, p.hedge_side, p.hedge_venue, &p.asset);
                let cost_per_hour_pct = rf + rb + hf + hb;
                if cost_per_hour_pct > 0.0 {
                    return Some((id.clone(), ExitReason::EdgeFlipped));
                }
                None
            })
            .collect();
        for (id, reason) in to_close {
            if let Some(t) = self.close(&id, now, reason)? {
                closed.push(t);
            }
        }
        Ok(closed)
    }

    fn append_ledger(&self, trade: &ClosedTrade) -> std::io::Result<()> {
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.ledger_path)?;
        let line = serde_json::to_string(trade).expect("serialize trade");
        writeln!(f, "{line}")?;
        Ok(())
    }
}

fn row_for_venue<'a>(row: &'a UnifiedFundingRow, v: Venue) -> Option<&'a VenueFundingRate> {
    match v {
        Venue::Jupiter => row.jupiter.as_ref(),
        Venue::FlashTrade => row.flash.as_ref(),
        Venue::Phoenix => row.phoenix.as_ref(),
        Venue::Gmtrade => row.gmtrade.as_ref(),
    }
}

/// Returns (funding_per_hour_pct, borrow_per_hour_pct) for `side`. These
/// are *costs* in the venue's sign convention: positive = side pays.
///
/// For Phoenix specifically, we apply the same cap-based filter the
/// strategy ranker uses: an out-of-cap rate is the WS-derivation bug,
/// not real income, so we treat it as 0 for accrual purposes. Otherwise
/// paper PnL on bug-affected markets would look fantastic and never
/// materialise on a live trade.
fn leg_pnl_per_hour_pct(
    rate: Option<&VenueFundingRate>,
    side: Side,
    venue: imperial_client::types::Venue,
    symbol: &str,
) -> (f64, f64) {
    let Some(r) = rate else { return (0.0, 0.0) };
    let mut funding = match side {
        Side::Long => r.long_funding_rate_per_hour_percent,
        Side::Short => r.short_funding_rate_per_hour_percent,
    }
    .unwrap_or(0.0);
    if venue == imperial_client::types::Venue::Phoenix
        && !strategy::phoenix::rate_is_at_or_below_cap(symbol, funding)
    {
        funding = 0.0;
    }
    // No clamp: GMTrade can rebate via negative borrow (GMX-v2 pool subsidy).
    let borrow = match side {
        Side::Long => r.long_borrow_rate_per_hour_percent,
        Side::Short => r.short_borrow_rate_per_hour_percent,
    }
    .unwrap_or(0.0);
    (funding, borrow)
}

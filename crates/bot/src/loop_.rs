//! Paper / measurement loop.
//!
//! - Every `scan_interval_secs`: pull funding rates, accrue PnL on open
//!   pairs, check exits, then top up with new opens from the ranked
//!   candidates that clear `min_edge_per_hour_pct` after `/route` costs.
//! - Live trading mode is intentionally not wired up here yet (P4).

use crate::config::Config;
use anyhow::Result;
use chrono::Utc;
use executor::paper::PaperPortfolio;
use executor::Mode;
use imperial_client::types::{PhoenixDepthResponse, Venue};
use imperial_client::Client;
use std::time::Duration;
use strategy::cost::ScoredCandidate;
use strategy::PairCandidate;

pub async fn run(client: &Client, cfg: &Config, mode: Mode) -> Result<()> {
    match mode {
        Mode::Live => {
            anyhow::bail!("live mode not implemented yet — see PLAN.md §4 P4");
        }
        Mode::Paper => run_paper(client, cfg).await,
    }
}

async fn run_paper(client: &Client, cfg: &Config) -> Result<()> {
    let mut portfolio = PaperPortfolio::new(&cfg.paper.ledger_path);
    let mut ticker = tokio::time::interval(Duration::from_secs(cfg.loop_cfg.scan_interval_secs));
    tracing::info!(
        notional_usd = cfg.paper.notional_usd,
        leverage = cfg.paper.leverage,
        hold_hours = cfg.paper.hold_hours,
        ledger = %cfg.paper.ledger_path,
        "paper loop starting"
    );

    loop {
        ticker.tick().await;
        if let Err(e) = paper_tick(client, cfg, &mut portfolio).await {
            tracing::warn!(error = ?e, "tick failed, continuing");
        }
    }
}

async fn paper_tick(
    client: &Client,
    cfg: &Config,
    portfolio: &mut PaperPortfolio,
) -> Result<()> {
    let now = Utc::now();
    let funding = client.get_funding_rates().await?;

    // 1. Mark open pairs to market.
    portfolio.tick(&funding.rows, now);

    // 2. Apply exit policy. Logs each closed trade.
    for trade in portfolio.check_exits(&funding.rows, now)? {
        tracing::info!(
            pair = %trade.pair_id,
            asset = %trade.asset,
            net_pnl_usd = trade.net_pnl_usd,
            hold_hours = trade.hold_hours,
            reason = ?trade.exit_reason,
            "closed"
        );
    }

    // 3. Rank candidates and try to open new ones, top-K by gross edge.
    let assets: std::collections::HashSet<&str> =
        cfg.strategy.assets.iter().map(|s| s.as_str()).collect();
    let asset_filter_active = !assets.is_empty();
    let max_funding_pct = cfg.strategy.max_funding_rate_per_hour_bps / 100.0;
    let ranked: Vec<_> = strategy::funding::rank_with_filter(&funding.rows, max_funding_pct)
        .into_iter()
        .filter(|c| !asset_filter_active || assets.contains(c.asset.as_str()))
        .filter(|c| c.edge_per_hour_pct >= cfg.strategy.min_edge_per_hour_pct())
        .take(cfg.paper.score_top_k)
        .collect();

    // Pull Phoenix depth once per tick. We only fetch if at least one
    // candidate has a Phoenix leg.
    let needs_depth = ranked
        .iter()
        .any(|c| c.recv_venue == Venue::Phoenix || c.hedge_venue == Venue::Phoenix);
    let depth: Option<PhoenixDepthResponse> = if needs_depth {
        match client.get_phoenix_depth().await {
            Ok(d) => Some(d),
            Err(e) => {
                tracing::warn!(error = ?e, "phoenix depth fetch failed; skipping Phoenix-leg candidates this tick");
                None
            }
        }
    } else {
        None
    };

    for cand in ranked {
        if portfolio.is_open(&cand.asset) {
            continue;
        }
        if portfolio.open_count() as u32 >= cfg.risk.max_open_pairs {
            break;
        }

        // 4. Depth-cap notional based on which leg(s) hit Phoenix.
        let effective_notional = match depth_cap_notional(&cand, depth.as_ref(), cfg) {
            DepthDecision::Use(n) => n,
            DepthDecision::Skip(reason) => {
                tracing::debug!(asset = %cand.asset, reason, "skipped: depth filter");
                continue;
            }
        };

        let scored: Option<ScoredCandidate> = match strategy::cost::score(
            client,
            &cand,
            effective_notional,
            cfg.paper.leverage,
            cfg.paper.hold_hours,
        )
        .await
        {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(asset = %cand.asset, error = ?e, "score failed");
                continue;
            }
        };
        let Some(scored) = scored else { continue };
        if scored.net_edge_per_hour_pct < cfg.strategy.min_edge_per_hour_pct() {
            continue;
        }
        if scored.expected_profit_usd < cfg.strategy.min_profit_after_costs_usd {
            continue;
        }
        let pair_id = portfolio.open_pair(&scored, now);
        tracing::info!(
            pair = %pair_id,
            asset = %scored.candidate.asset,
            recv = ?scored.candidate.recv_venue,
            recv_side = ?scored.candidate.recv_side,
            hedge = ?scored.candidate.hedge_venue,
            notional_usd = scored.notional_usd,
            net_edge_per_hr_pct = scored.net_edge_per_hour_pct,
            expected_profit_usd = scored.expected_profit_usd,
            "opened"
        );
    }

    let total_unrealized: f64 = portfolio
        .iter_open()
        .map(|p| p.accrued_funding_usd + p.accrued_borrow_usd - p.entry_fee_usd)
        .sum();
    tracing::debug!(
        open_pairs = portfolio.open_count(),
        unrealized_usd = total_unrealized,
        "tick done"
    );
    Ok(())
}

enum DepthDecision {
    Use(f64),
    Skip(&'static str),
}

/// Cap the candidate's notional based on Phoenix book depth on whichever
/// leg(s) hit Phoenix. Pool venues (Jupiter / Flash / GMTrade) trust
/// `/route`'s slippage estimate and aren't depth-capped here.
fn depth_cap_notional(
    cand: &PairCandidate,
    depth: Option<&PhoenixDepthResponse>,
    cfg: &Config,
) -> DepthDecision {
    let mut effective = cfg.paper.notional_usd;
    let phoenix_depth_for = |asset: &str| -> Option<&imperial_client::types::PhoenixDepthSnapshot> {
        depth.and_then(|d| d.snapshots.get(asset))
    };

    if cand.recv_venue == Venue::Phoenix {
        let Some(snap) = phoenix_depth_for(&cand.asset) else {
            return DepthDecision::Skip("phoenix depth unavailable for asset");
        };
        let cap = strategy::phoenix::max_notional_in_band(
            snap,
            cand.recv_side,
            cfg.paper.phoenix_depth_band_bps,
            cfg.paper.phoenix_depth_consume_fraction,
        );
        effective = effective.min(cap);
    }
    if cand.hedge_venue == Venue::Phoenix {
        let Some(snap) = phoenix_depth_for(&cand.asset) else {
            return DepthDecision::Skip("phoenix depth unavailable for asset");
        };
        let cap = strategy::phoenix::max_notional_in_band(
            snap,
            cand.hedge_side,
            cfg.paper.phoenix_depth_band_bps,
            cfg.paper.phoenix_depth_consume_fraction,
        );
        effective = effective.min(cap);
    }

    if effective < cfg.paper.min_trade_notional_usd {
        return DepthDecision::Skip("depth-limited below min trade size");
    }
    DepthDecision::Use(effective)
}

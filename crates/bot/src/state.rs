//! Read the paper-trade JSONL ledger and produce a summary.

use anyhow::Result;
use executor::paper::ClosedTrade;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

pub fn read_ledger(path: impl AsRef<Path>) -> Result<Vec<ClosedTrade>> {
    let f = match File::open(&path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.into()),
    };
    let mut out = Vec::new();
    for line in BufReader::new(f).lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        out.push(serde_json::from_str::<ClosedTrade>(&line)?);
    }
    Ok(out)
}

pub fn print_summary(trades: &[ClosedTrade]) {
    if trades.is_empty() {
        println!("no closed trades yet");
        return;
    }
    let n = trades.len();
    let wins = trades.iter().filter(|t| t.net_pnl_usd > 0.0).count();
    let total_funding: f64 = trades.iter().map(|t| t.funding_pnl_usd).sum();
    let total_borrow: f64 = trades.iter().map(|t| t.borrow_pnl_usd).sum();
    let total_fees: f64 = trades.iter().map(|t| t.entry_fee_usd + t.exit_fee_usd).sum();
    let total_net: f64 = trades.iter().map(|t| t.net_pnl_usd).sum();
    let total_notional: f64 = trades.iter().map(|t| t.notional_usd).sum();
    let total_hours: f64 = trades.iter().map(|t| t.hold_hours).sum();
    let median_hold = {
        let mut hh: Vec<f64> = trades.iter().map(|t| t.hold_hours).collect();
        hh.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        hh[hh.len() / 2]
    };
    let best = trades
        .iter()
        .max_by(|a, b| a.net_pnl_usd.partial_cmp(&b.net_pnl_usd).unwrap())
        .unwrap();
    let worst = trades
        .iter()
        .min_by(|a, b| a.net_pnl_usd.partial_cmp(&b.net_pnl_usd).unwrap())
        .unwrap();

    println!("=== Paper PnL summary ===");
    println!("trades:           {n}");
    println!(
        "wins:             {wins} ({:.1}%)",
        100.0 * wins as f64 / n as f64
    );
    println!("notional·hours:   ${:.0}·hr", total_notional * total_hours / n as f64);
    println!("median hold:      {median_hold:.2} h");
    println!();
    println!("funding PnL:      ${total_funding:>10.2}");
    println!("borrow PnL:       ${total_borrow:>10.2}");
    println!("fees paid:        ${total_fees:>10.2}");
    println!("-----");
    println!("net PnL:          ${total_net:>10.2}");
    println!();
    println!(
        "best:             {} ${:.2} ({:.2}h, {:?})",
        best.asset, best.net_pnl_usd, best.hold_hours, best.exit_reason
    );
    println!(
        "worst:            {} ${:.2} ({:.2}h, {:?})",
        worst.asset, worst.net_pnl_usd, worst.hold_hours, worst.exit_reason
    );

    println!("\n=== Per-asset ===");
    let mut by_asset: BTreeMap<&str, (f64, f64, usize)> = BTreeMap::new();
    for t in trades {
        let e = by_asset.entry(t.asset.as_str()).or_default();
        e.0 += t.net_pnl_usd;
        e.1 += t.notional_usd * t.hold_hours;
        e.2 += 1;
    }
    println!(
        "{:<10} {:>6} {:>12} {:>14}",
        "asset", "n", "net_usd", "notl·hr_usd"
    );
    for (asset, (net, ntl_hr, n)) in by_asset {
        println!("{asset:<10} {n:>6} {net:>12.2} {ntl_hr:>14.0}");
    }
}

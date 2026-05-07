//! `bot` — the binary entrypoint.
//!
//! P0 subcommands:
//!   * `bot status` — health-check Imperial + auth round-trip + funding snapshot
//!   * `bot scan`   — print ranked opportunities (read-only)
//!   * `bot run`    — full loop (paper by default; `--live` to trade)

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use imperial_client::Client;
use signer::WalletSigner;

mod config;
mod loop_;
mod state;

#[derive(Debug, Parser)]
#[command(name = "bot", version)]
struct Cli {
    /// Path to TOML config (default: ./config/bot.toml)
    #[arg(long, env = "BOT_CONFIG", default_value = "config/bot.toml")]
    config: String,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// Health-check + auth round-trip + funding snapshot.
    Status,
    /// Print ranked funding-rate opportunities (no orders).
    Scan,
    /// Run the bot loop.
    Run {
        /// Trade for real. Without this flag the bot runs in paper mode.
        #[arg(long)]
        live: bool,
        /// Required to actually fire live orders even when --live is set.
        #[arg(long, requires = "live")]
        confirm: bool,
    },
    /// Summarise the paper-trade ledger.
    Pnl,
    /// Probe Phoenix per-market funding rate + cap + depth-elasticity.
    /// Prints a table you can eyeball to size into specific markets.
    Probe {
        /// Target premium tolerance in bps when computing full-compression size.
        #[arg(long, default_value_t = 5.0)]
        target_bps: f64,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    let cfg = config::Config::load(&cli.config)
        .with_context(|| format!("loading config from {}", cli.config))?;
    let client = Client::new(&cfg.imperial.base_url)?;

    match cli.cmd {
        Cmd::Status => cmd_status(&client, &cfg).await,
        Cmd::Scan => cmd_scan(&client, &cfg).await,
        Cmd::Run { live, confirm } => {
            let mode = if live && confirm {
                executor_mode_live()
            } else {
                executor_mode_paper()
            };
            loop_::run(&client, &cfg, mode).await
        }
        Cmd::Pnl => {
            let trades = state::read_ledger(&cfg.paper.ledger_path)?;
            state::print_summary(&trades);
            Ok(())
        }
        Cmd::Probe { target_bps } => cmd_probe(&client, target_bps).await,
    }
}

async fn cmd_probe(client: &Client, target_bps: f64) -> Result<()> {
    let funding = client.get_funding_rates().await?;
    let depth = client.get_phoenix_depth().await?;
    let marks = client.get_mark_prices().await?;

    println!(
        "{:<10} {:>10} {:>9} {:>10} {:>11} {:>14} {:>14}",
        "sym", "rate%/hr", "cap%/hr", "in-cap?", "premium_bps", "size_to_close", "max_$/hr@cap"
    );
    println!("{}", "-".repeat(85));

    let mut rows: Vec<_> = funding.rows.iter().collect();
    rows.sort_by(|a, b| {
        let abs_rate = |r: &&imperial_client::types::UnifiedFundingRow| {
            r.phoenix
                .as_ref()
                .and_then(|p| p.long_funding_rate_per_hour_percent)
                .map(f64::abs)
                .unwrap_or(0.0)
        };
        abs_rate(b).partial_cmp(&abs_rate(a)).unwrap_or(std::cmp::Ordering::Equal)
    });

    for r in rows {
        let Some(ph) = r.phoenix.as_ref() else { continue };
        let rate_pct = ph.long_funding_rate_per_hour_percent.unwrap_or(0.0);
        let cap_pct = strategy::phoenix::funding_cap_per_hour_pct(&r.symbol);
        let in_cap = strategy::phoenix::rate_is_at_or_below_cap(&r.symbol, rate_pct);

        let snap = depth.snapshots.get(&r.symbol);
        let mark_row = marks.rows.iter().find(|m| m.symbol == r.symbol);
        let index = mark_row
            .and_then(|m| m.phoenix.as_ref())
            .map(|p| p.price)
            .or_else(|| mark_row.and_then(|m| m.gmtrade.as_ref()).map(|p| p.price))
            .or_else(|| snap.map(|s| s.mid));

        let (premium_bps_str, size_str) = match (snap, index) {
            (Some(s), Some(idx)) => {
                let report = strategy::phoenix::estimate_compression_size(s, idx, target_bps);
                let sz = match report.size_to_close_usd {
                    Some(v) => format!("${v:>11.0}"),
                    None if report.premium_bps.abs() <= target_bps => format!("(premium~0; bid${:.0}/ask${:.0})", report.bid_depth_within_usd, report.ask_depth_within_usd),
                    None => "    insufficient".to_string(),
                };
                (format!("{:>11.2}", report.premium_bps), sz)
            }
            _ => ("        --".to_string(), "        --".to_string()),
        };

        let cap_str = cap_pct.map(|c| format!("{c:>9.3}")).unwrap_or_else(|| "       --".into());
        let max_per_hr = cap_pct.map(|c| c / 100.0 * 1000.0).unwrap_or(0.0); // $/hr ceiling on $1k notional
        println!(
            "{:<10} {:>10.4} {} {:>10} {} {:>14} ${:>11.2}",
            r.symbol,
            rate_pct,
            cap_str,
            if in_cap { "yes" } else { "NO (bug)" },
            premium_bps_str,
            size_str,
            max_per_hr
        );
    }
    println!("\nmax_$/hr@cap = uncompressed ceiling per $1,000 of notional");
    Ok(())
}

async fn cmd_status(client: &Client, cfg: &config::Config) -> Result<()> {
    let status = client.get_status().await?;
    println!("status: {status:#?}");

    let signer = WalletSigner::from_file(shellexpand::tilde(&cfg.imperial.keypair_path).as_ref())?;
    let (msg, sig, _nonce) = signer.sign_connect_message();
    let connect = client
        .mobile_connect(&signer.pubkey_b58(), &msg, &sig)
        .await?;
    let exch = client.mobile_exchange(&connect.code).await?;
    println!("authed: jwt expires_at={}", exch.expires_at);

    let funding = client.get_funding_rates().await?;
    println!("funding rows: {}", funding.rows.len());
    Ok(())
}

async fn cmd_scan(client: &Client, cfg: &config::Config) -> Result<()> {
    let funding = client.get_funding_rates().await?;
    let max_pct = cfg.strategy.max_funding_rate_per_hour_bps / 100.0;
    let ranked = strategy::funding::rank_with_filter(&funding.rows, max_pct);
    for c in ranked.iter().take(20) {
        println!(
            "{:8} recv={:?}/{:?}  hedge={:?}/{:?}  edge/hr={:.5}%",
            c.asset, c.recv_venue, c.recv_side, c.hedge_venue, c.hedge_side, c.edge_per_hour_pct
        );
    }
    Ok(())
}

fn executor_mode_paper() -> executor::Mode {
    executor::Mode::Paper
}
fn executor_mode_live() -> executor::Mode {
    executor::Mode::Live
}

# solana-arb-bot

A Rust bot for **delta-neutral, cross-venue funding-rate arbitrage** on Solana
perp DEXs (Jupiter, Flash Trade, Phoenix, GMTrade), executed through the
[Imperial](https://imperial.space) trading API.

See [PLAN.md](./PLAN.md) for strategy, architecture, and phased delivery.

## Layout

```
crates/
  imperial-client/    Async HTTP client over the Imperial API
  signer/             Solana keypair + ed25519 signing for JWT issuance
  strategy/           Pure opportunity detection / sizing
  executor/           Order placement + position management
  risk/               Pre-trade and runtime guardrails
  bot/                Binary entrypoint
docs/
  imperial-openapi.json   Vendored API spec
```

## Quick start

Paper / measurement mode needs **no auth, no env vars** — just run from the
repo root:

```sh
cargo build
cargo run --release -p bot -- run               # paper loop (default)
cargo run -p bot -- pnl                         # summarise the ledger
```

Read-only diagnostics:

```sh
cargo run -p bot -- scan                        # ranked candidates
cargo run -p bot -- probe                       # Phoenix per-market funding+depth
```

Auth round-trip (loads `~/.config/solana/id.json`, issues a JWT — only
needed before live trading):

```sh
cargo run -p bot -- status
```

Live trading (`--live --confirm`) is intentionally not wired yet — see
PLAN.md §4 P4.

## Tuning before a long run

Edit `config/bot.toml`:

- `[strategy].assets = []` — empty list = consider every market.
- `[strategy].min_edge_per_hour_bps = 0.05` — drop the gate so the active
  markets (SUI, NEAR, etc.) pass it under current rates.
- `[strategy].min_profit_after_costs_usd = 0.0` — record any non-loss
  trade.
- `[paper].notional_usd`, `[paper].leverage`, `[paper].hold_hours` — the
  hypothetical position parameters. Phoenix legs get auto-sized down to
  `phoenix_depth_consume_fraction` of the book within
  `phoenix_depth_band_bps`.

## Useful env vars (all optional)

- `RUST_LOG=info` — default. `RUST_LOG=debug` surfaces depth-skip reasons.
- `BOT_CONFIG=path/to.toml` — alternative config path.
- `BOT__SECTION__KEY=value` — overrides any TOML field inline.

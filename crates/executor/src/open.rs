//! Open both legs of a delta-neutral pair.
//!
//! Strategy: open the hedge leg first (typically the LP-pool venue with
//! deeper liquidity). On hedge success, open the receive leg. If receive
//! fails, immediately close the hedge to flatten exposure.

// P3: implement using imperial_client::Client::create_order_batch.

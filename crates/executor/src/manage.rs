//! Periodically reconcile open pairs:
//!   - residual delta beyond `epsilon` → re-hedge
//!   - mark-to-liq buffer below floor → add collateral
//!   - exit conditions met (funding flip, hold-hours met, drawdown) → trigger close
//!
//! P5.

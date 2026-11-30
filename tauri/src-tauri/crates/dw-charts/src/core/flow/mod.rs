//! Order flow (port of the pure parts of src/charts/core): exact prices in ticks, the aggTrade reader, the aggressor
//! side and the trade tape, Big Trades (aggregation and detection) and the footprint.
pub mod bands;
pub mod big_trades;
pub mod binance_msg;
pub mod footprint;
pub mod fp_archive;
pub mod heatmap;
pub mod liq_calibration;
pub mod liquidation;
pub mod ticks;
pub mod trades;

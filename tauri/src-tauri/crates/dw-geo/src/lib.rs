//! Services of the "geo" domain (Geo tab): sea traffic from historical data only (no live AIS stream).
//! - [`portwatch`]: Geo › History's daily chokepoint transits and world port calls, from IMF PortWatch.
//! - [`exports`]: Geo › History's tanker exports of Russia's ports, from IMF PortWatch.
//! - [`gfw`]: Geo › History's monthly heat map of merchant ships, from Global Fishing Watch (the user's own token).
//! - [`vhp`]: Geo › Geo's crop health, the weekly satellite vegetation health of the growing regions, from NOAA STAR.
//!
//! The commodity sites, shipping lanes and chokepoints of Geo › Geo are files of the interface (public/geo, with their
//! sources); the commodity prices are dw-market's quotes.
//!
//! RPC methods: `geo.history`, `geo.exports`, `geo.heatmap`, `geo.crops` (typed wrappers in ui/api/geo.ts).
pub mod exports;
pub mod gfw;
pub mod portwatch;
pub mod vhp;

use dw_core::Registry;

pub fn register(r: &mut Registry) {
    portwatch::register(r);
    exports::register(r);
    gfw::register(r);
    vhp::register(r);
}

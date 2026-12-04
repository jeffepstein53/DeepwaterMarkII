//! Services of the "geo" domain (Geo tab):
//! - [`ais`]: live positions of the large cargo ships and tankers from AISStream.io (the user's own key, settings key
//!   `keys.aisstream`), streamed only while the Geo page asks for them.
//!
//! The commodity sites, shipping lanes and chokepoints are files of the interface (public/geo, with their sources);
//! the commodity prices are dw-market's quotes.
//!
//! RPC methods: `geo.ships` (typed wrapper in ui/api/geo.ts).
pub mod ais;

use dw_core::Registry;

pub fn register(r: &mut Registry) {
    ais::register(r);
}

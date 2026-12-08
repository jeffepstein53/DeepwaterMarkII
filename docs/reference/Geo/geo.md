# Geo › Geo — reference spec

Visual reference: the user's screenshot of 2026-12-01 (an orthographic globe on a warm-black squared backdrop, dark land
with thin borders, a 15° graticule, a soft halo outside the limb, ▶ / + / − / ⟲ buttons at the bottom right and the hint
"Drag to spin · scroll to zoom · click a dot" at the bottom left). The user asked for the globe in the centre and a
sidebar on the left with two subjects: commodities, and the sea traffic of container ships and supertankers.

## 1. Purpose

Where the commodities come from (their largest production sites), their live prices, the crop health of the growing
regions (satellite vegetation health, added 2026-12-08 at the user's ask for macro edge from satellite data), and the
sea lanes and chokepoints of container ships and tankers. No live ship positions (the user dropped AISStream, 2026-12-08): the history of sea
traffic is Geo › History (history.md).

## 2. Layout

- Sidebar, 320–380 px (22 % of the width), panels top to bottom: **COMMODITIES**, **CROP HEALTH** (ring
  switch, then the growing regions of the commodities shown, lowest VHI first: VHI coloured, Δ to the week's normal),
  **SHIPPING**; it scrolls when the
  window is short.
- **DETAIL**: a 320 px card at the top left of the globe while something is selected (✕ closes it); on phones it spans
  the globe's width.
- Globe: the rest of the page, in a thin border. Radius 46 % of the shorter side at zoom 1; zoom 0.8 to 14.
- Phones (width < 760): globe on top (min(92vw, 70vh) high), sidebar under it, 44 px buttons.

## 3. Data

| Layer | Where from |
|---|---|
| Land | `public/macro/countries.json` (Natural Earth 1:110m, outer rings) |
| Sites | `public/geo/sites.json`, every entry with its source URL (`public/geo/SOURCES.txt`) |
| Chokepoints | `public/geo/chokepoints.json`, figures from the EIA and the canal authorities, with their year |
| Lanes | `public/geo/routes.json`, drawn by Deepwater from waypoints (geodesic segments), checked not to cross the 1:110m land except the canals (Suez, Panama) and the Dardanelles, which the 1:110m data fills in |
| Prices | `quotes.subscribe` (dw-market, Yahoo futures), the instruments' own decimals |
| Crop health | `geo.crops` (crates/dw-geo vhp.rs): NOAA STAR VHP `get_TS_admin.php`, one province under one crop mask per growing site (`vhp` of sites.json, e.g. USA-16-MAIZ), weekly VCI/TCI/VHI since 1982; store `<cache>/geo/vhp.json`, whole history once then from the year before the last week, at most every 12 h; a week ~6 days after it ends; no key |

## 4. Behaviour

- COMMODITIES: a row shows or hides one commodity's sites; a group's header (checkbox full / half / empty, "n/m" when
  partly on) shows or hides all of its sites; its ▾ / ▸ folds or unfolds its rows. Settings `geo.geo.commodities`,
  `geo.geo.folded`.
- Drag rotates (1:1 at the surface), wheel zooms, a click without movement picks the nearest item (chokepoint, then
  site). Hover outlines the item and labels it.
- ▶ spins at 4°/s and moves the lanes' dashes, at 20 fps, only while the page is active. Stopped, the globe repaints
  only on input or data changes.
- ⟲ flies back to 20° W 25° N at zoom 1 (700 ms). Choosing a chokepoint in the sidebar flies to it.

- Crop health: VHI colour down (≤ 20) → accent (50) → up (≥ 70); NOAA's reading < 40 stress, < 20 severe, > 60
  good. The site's DETAIL adds week and dates, normal of the week (mean of earlier years), rank among earlier years,
  4 weeks and a year earlier, VCI · TCI, and a two-year SVG line against each week's normal (dashed) with the < 40 and
  > 60 bands. Ring: a 2 px circle round the site in its colour (setting `geo.geo.cropRings`). Cattle sites have no
  region (no pasture mask).

## 5. Hooks

`DW_GEO_VIEW=lon,lat[,zoom]` (centre of the view at start), `DW_GEO_PLAY=1` (spinning at start).

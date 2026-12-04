# Geo › Geo — reference spec

Visual reference: the user's screenshot of 2026-12-01 (an orthographic globe on a warm-black squared backdrop, dark land
with thin borders, a 15° graticule, a soft halo outside the limb, ▶ / + / − / ⟲ buttons at the bottom right and the hint
"Drag to spin · scroll to zoom · click a dot" at the bottom left). The user asked for the globe in the centre and a
sidebar on the left with two subjects: commodities, and the sea traffic of container ships and supertankers.

## 1. Purpose

Where the commodities come from (their largest production sites), their live prices, and the sea lanes and chokepoints
of container ships and tankers, with the live AIS positions of large merchant ships when the user has an AISStream key.

## 2. Layout

- Sidebar, 320–380 px (22 % of the width), panels top to bottom: **COMMODITIES**, **SHIPPING**; it scrolls when the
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
| Ships | `geo.ships` (crates/dw-geo): AISStream.io websocket, user's key `keys.aisstream`, open only while the page polls (every 10 s while visible), closed 60 s after the last call |

## 4. Behaviour

- COMMODITIES: a row shows or hides one commodity's sites; a group's header (checkbox full / half / empty, "n/m" when
  partly on) shows or hides all of its sites; its ▾ / ▸ folds or unfolds its rows. Settings `geo.geo.commodities`,
  `geo.geo.folded`.
- Drag rotates (1:1 at the surface), wheel zooms, a click without movement picks the nearest item (chokepoint, then
  site, then ship). Hover outlines the item and labels it.
- ▶ spins at 4°/s and moves the lanes' dashes, at 20 fps, only while the page is active. Stopped, the globe repaints
  only on input or data changes.
- ⟲ flies back to 20° W 25° N at zoom 1 (700 ms). Choosing a chokepoint in the sidebar flies to it.
- Ships: AIS types 70–79 cargo, 80–89 tanker; length = A + B; positions older than 3 h not drawn, older than 30 min
  faded; at zoom ≥ 3 a 7 px tick shows the course of a moving ship.

## 5. Hooks

`DW_GEO_VIEW=lon,lat[,zoom]` (centre of the view at start), `DW_GEO_PLAY=1` (spinning at start).

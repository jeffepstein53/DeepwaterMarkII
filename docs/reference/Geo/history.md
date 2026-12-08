# Geo › History — reference spec

The user's ask (2026-12-08): the history of world sea traffic, in a Geo sub-tab of its own. The user chose (asked): history
from IMF PortWatch and Global Fishing Watch only (no positions recorded by Deepwater); replay on the globe, traffic
curves, chokepoint transits; no per-ship track (no free source). Then the user dropped AISStream (the service is being
wound down): Geo has no live ships, sea traffic is historical data only.

## 1. Purpose

How sea traffic moved since 2019: ships through the 28 chokepoints and the world's port calls, day by day and by vessel
type, replayed on a globe, with a monthly heat map of where merchant ships went.

## 2. Layout

- Sidebar (Geo's): **PERIOD** (1M 3M 1Y 3Y ALL; 7-DAY AVERAGE / EACH DAY), **LAYERS** (chokepoint circles; heat map
  with its status and "Powered by Global Fishing Watch"), **CHOKEPOINTS** (28 rows, busiest over the period first: the
  day's value, its gap to the period's average, red < −10 %, green > +10 %), and before it **RUSSIA'S TANKER EXPORTS**
  (last 28 days in Mt or kt, change on the same days a year earlier, then the 10 largest ports with theirs).
- Centre: the globe (GeoGlobe.tsx with `points` and `heat`), DETAIL card of the chosen chokepoint (ships by type that
  day, total, 7-day average, period average, gap).
- Time bar under the globe: ▶ / ❚❚, speeds 1 D/S, 1 W/S, 1 M/S (days per second, 20 fps), a slider over the period, the
  date.
- Three charts, 240 px high: WORLD PORT CALLS, TRANSITS (chosen chokepoint, or the 28 summed), stacked areas by type
  (container, dry bulk, general cargo, ro-ro, tanker), and RUSSIA · TANKER EXPORTS (thousand tonnes a day by sea:
  Baltic, Black Sea & Azov, Arctic, Pacific, Caspian, other), legend with the day's values, the day shown as an accent line;
  click or drag picks a day.
- Phones (< 760 px): one column, globe first, charts one under the other, no speed pills.

## 3. Data

| What | Where from |
|---|---|
| Transits | `geo.history` (crates/dw-geo portwatch.rs): ArcGIS table Daily_Chokepoints_Data (n_container, n_dry_bulk, n_general_cargo, n_roro, n_tanker), pages of 10,000 rows |
| Chokepoints | PortWatch_chokepoints_database (portid, portname, lat, lon), 7-day HTTP cache |
| Port calls | Daily_Ports_Data summed by date (ArcGIS outStatistics, groupByFieldsForStatistics=date), pages of 1,000 |
| Store | `<cache>/geo/portwatch.json`: first call since 2019-01-01, then from 14 days before the last stored day, at most every 6 h; a failed refresh keeps the stored days and reports the error |
| Heat map | `geo.heatmap` (gfw.rs): Global Fishing Watch 4Wings, dataset public-global-presence:latest, filter vessel_type "cargo" (cargo ships and tankers), POST generate-png (style of the month) then the 16 PNG tiles of zoom 2 with the user's token `keys.gfw`; past months cached 30 days, the current one 1 day; up to 4 days ago |

| Russian exports | `geo.exports` (exports.rs): Daily_Ports_Data rows with ISO3 'RUS' and export_tanker > 0 (date, portid, export_tanker in tonnes, portcalls_tanker), the table's last day by outStatistics max(date); ports from PortWatch_ports_database (48), grouped by sea from their position; store `<cache>/geo/exports-rus.json`, all since 2019 once (~33 requests), then from 14 days before the last day (those days replaced), at most every 6 h |

PortWatch's own world series (Daily_Trade_Data_WLD) stopped on 2025-04-25: not used. The tanker tonnes are a floor
(AIS gaps, spoofing; the CPC terminal is not a PortWatch port; Kozmino is in Nakhodka): the page says to read the trend.

## 4. Behaviour

- Circles: area for the day's value (7-day average or raw), radius 4 + 20·√(v / largest period average), at most 30 px;
  colour accent → down below the period average (full at −50 %), accent → up above it (full at +50 %).
- The heat picture (1024 px Web Mercator) is traced onto the sphere pixel by pixel (inverse orthographic, checked
  against d3's invert), at most 560 px across at rest and 260 px while the globe moves; asked for the month of the day
  shown once it stays 500 ms (a replay skips through months).
- The page loads `geo.history` once (all days, ~1.2 MB) and slices the period itself; refreshed hourly while visible.
- Port calls end ~2 days before transits: a chart past its series' last day shows that day's values, dated.

## 5. Settings

`geo.history.range`, `geo.history.smooth`, `geo.history.points`, `geo.history.heat`.

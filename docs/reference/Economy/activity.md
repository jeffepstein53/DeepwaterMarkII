# Economy › Activity — reference spec

The user's ask (2026-12-08): satellite data for a macro edge. After a check of the free sources, the user chose all three
proposals: crop health on Geo's sites (NOAA VHP), Russia's tanker exports (PortWatch), and NO2 for China and the emerging
economies (this page). Untested against the live API at the time of writing: it needs the user's Copernicus OAuth client.

## 1. Purpose

Industrial activity seen from space: the tropospheric NO2 over 22 industrial regions, daily since 2019, each region's last
28 days against the same days a year earlier and against the mean of those days in every earlier year. Evidence: Banque
de France WP 847 (2021, industrial production nowcasts, turning points ~2.5 months ahead), ECB WP 3198 (2026, oil demand).

## 2. Layout

- No key: one card (INDUSTRIAL ACTIVITY FROM SPACE) with what the page does and the three steps (account, OAuth client in
  the Sentinel Hub dashboard, paste `<client id>:<client secret>` in Sources), links out and to Sources.
- Otherwise, left (470 px): **REGIONS** with 1Y / 3Y / ALL pills; groups CHINA, INDIA, OTHER EMERGING, ADVANCED, each a
  header row (mean of its regions' Y/Y and VS NORMAL) then its regions (flag, name, NO2 µmol/m², Y/Y, VS NORMAL; red
  ≤ −10 %, green ≥ +10 %). Right: **NO2 · region** (28-day mean, the same days a year earlier dashed; not for a group)
  and **YEAR ON YEAR · region or group** (ratio − 1, green / red area to zero), then the Copernicus credit line.
- Phones (< 760 px): one column.

## 3. Data

| What | Where from |
|---|---|
| Token | POST identity.dataspace.copernicus.eu …/openid-connect/token, client_credentials with the user's `keys.copernicus` ("id:secret"); kept until a minute before `expires_in`; one per refresh, before the regions |
| NO2 | POST sh.dataspace.copernicus.eu/statistics/v1: `sentinel-5p-l2`, band NO2 (mol/m², ×1e6 shown), minQa 75, bbox in EPSG:4326 at 0.05°, P1D intervals, a year per request; mean, sampleCount, noDataCount per day |
| Store | `<cache>/economy/no2.json`: per region the days [mean, share seen] and the last day read; all since 2019-01-01 once, then from 10 days before that day (NRTI replaced by OFFL), at most every 6 h |
| Regions | `REGIONS` in crates/dw-economy/src/activity.rs: boxes drawn by Deepwater round each cluster |

Cost: ~0.01 processing unit a region-day (box ≤ 110 × 80 px, one band); the free tier is 10,000 units and requests a
month.

## 4. Behaviour

- A day counts when ≥ 20 % of the box was seen; a 28-day mean needs ≥ 7 such days. Y/Y compares with the 28 days ending
  364 days earlier (same weekdays); normal is the mean of every earlier year's same window.
- Errors: a refused key ("check them in Sources"), 429 (quota), other HTTP errors with Copernicus's message; stored days
  are shown with "Not refreshed".

## 5. Settings

`economy.activity.region` (a region id or `group:cn|in|em|dm`), `economy.activity.range` (1y, 3y, all).

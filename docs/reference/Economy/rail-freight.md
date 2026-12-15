# Economy › Rail Freight — reference spec

The user's ask (2026-12-15): a widget "Rail freight" with the history of rail freight volume by country in the main
economies, and the type of goods. Widget only (`economy/rail-freight`, on custom tabs); no page of its own.

## 1. Purpose

How much the railways of the main economies carry, at each one's own frequency and unit, and what they carry. Rail
volume is an early, physical read of industrial production, trade (intermodal = containers) and energy (coal).

## 2. Layout

- Top: one chip per country with data (flag + ISO code; tooltip: name, frequency, "by goods") and **COMPARE**; under
  560 px wide, a menu in their place.
- **History** (a country): the measure pills when it has two (CARLOADS / TONNES / TONNE-KM), 5Y / 10Y / MAX; the latest
  value of each line with its change on a year earlier, and LAST (period, frequency, SA); the chart (value axis on the
  right, years below, crosshair with each line's value and its change on a year earlier).
- **By type of goods**: the window and the year-earlier window it is set against, the unit; one row per family (name, a
  bar of its share, share %, change, a sparkline when ≥ 300 px), the total; tooltip with the absolute values and the
  source's categories in the family. A country with none: "No breakdown by goods published for <country>."
- **COMPARE**: INDEX 2019 = 100 (each country's first series, its trailing year's mean, so units mix and seasons cancel
  out) or Y/Y % (monthly series: 3-month mean against a year earlier); lines 8–13 dashed (12 colours); beside it each
  country's latest change and period, hover highlights its line, click opens it.
- Layout by size: goods / list beside the chart from 720 px wide (and 300 high), below it from 600 px high, else
  HISTORY / BY GOODS (CHART / COUNTRIES) tabs. Footnote: source, unit, frequency, SA, last period, goods source; the
  sources not refreshed.

## 3. Data

| Country | Series (unit, frequency, since) | Goods |
|---|---|---|
| US | BTS `data.bts.gov` Socrata `bw6n-ddqk` (Transportation Services Index data): `rail_frt_carloads_d11`, `rail_frt_intermodal_d11` (units, M, SA, 2000-01; the AAR weekly reports, the series FRED republishes); ITF tonne-km (Q, 2004–2024) | STB EP 724 consolidated workbook (`www.stb.gov` rail service data page → `EP724 Consolidated Data through <date>.xlsx`, ~8 MB): weekly carloads originated by 22 commodity groups of the Class I railroads (BNSF, UP, CSX, NS, CN, CP + KCS → CPKC from 2025-05-14), whole weeks only; last 13 weeks against the 13 weeks 364 days earlier; sparkline 26 blocks of 4 weeks |
| CA | Statistics Canada 23-10-0216-01 (WDS `getDataFromCubePidCoordAndLatestNPeriods`): tonnes loaded in Canada, non-intermodal carload (member 2) and intermodal (73) (t, M, 1999-01); ITF tonne-km (M, 2008) | the 64 commodities (members 3–66) + intermodal (73): last 3 months against the same months a year earlier; sparkline 36 months |
| DE FR IT PL ES | Eurostat `rail_go_quartal`: THS_T and MIO_TKM (Q, 2004) | Eurostat `rail_go_grpgood` (THS_T, NST 2007 GT01–GT20, A, 2008): last year against the one before |
| CN GB AU | OECD ITF `DSD_TRENDS@DF_TRENDSFREIGHT` (tonne-km, A, 1990) | none |
| JP MX KR | OECD ITF `DSD_ST@DF_STFREIGHT` (tonne-km, M, 2000) | none |

Families (`rail/goods.rs`): coal & coke, petroleum & gas, chemicals & fertilisers, grain/farm/food, minerals & aggregates,
metals & ores, forest products, vehicles & machinery, intermodal & containers, waste & other. Mappings: STB's 22
categories, StatCan's 64 commodities, NST groups (GT19 "unidentifiable" = containers → intermodal).

Left out: China's monthly NBS series (403 to programs), Russia (no ITF or Eurostat series; no other source tried), India (ITF
stops in 2017), the EU27 aggregate (Eurostat's quarterly tonne-km stop in 2012), Italy's ITF monthly (stops 2007), FRED's
keyless CSV (refuses the app's user agent).

## 4. Behaviour

- Store `<cache>/economy/rail.json` (~0.5 MB): per source part its series, last check, last success, error. Each part is
  asked once a day (an hour after a failure); a failure keeps its series. The STB workbook is downloaded only when the
  page links a newer date (weekly), parsed streaming (calamine cells reader).
- `rail.freight {wait}` answers from the store at once and refreshes the due parts in the background (event `rail`);
  `wait: true` (first run, the daemon's hourly job) waits. Sources declared: bts, stb, statcan, eurostat, oecd.
- YoY: same period 12 months (52 weeks) earlier. AI tool `get_rail_freight` (read_data, optional `country`).

## 5. Settings

Per widget: `rail.country` (code or COMPARE), `rail.measure` (code → measure id), `rail.range` (0 5Y, 1 10Y, 2 MAX),
`rail.compare` (index, yoy), `rail.pane` (0, 1).

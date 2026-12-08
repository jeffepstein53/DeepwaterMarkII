# Geo

The Geo tab puts raw materials on a map: where the world's commodities come from, what they are worth right now, and the sea lanes that carry them. It has two sub-tabs: **Geo**, where commodities come from, the health of their crops and the sea lanes that carry them, and **History**, the sea traffic since 2019. In Geo, a sidebar on the left holds the layers; the globe fills the rest of the page. On a narrow window held upright, the globe moves to the top and the sidebar goes below it.

## The globe

Drag the globe to turn it, use the mouse wheel (or **+** and **−**) to zoom, and click a dot or a diamond to see its details in the sidebar. **▶** spins the globe slowly and sets the dashes of the sea lanes moving; press it again to stop. **⟲** brings back the starting view, centred on the Atlantic. The globe only moves while the page is on screen.

## Commodities

The **COMMODITIES** panel lists the sixteen commodities that have a live price in Market › Markets Watch, in five groups: energy, precious metals, industrial metals, grains and livestock, softs. Each row gives the number of sites drawn for it, the price of its front-month future (Yahoo Finance, the same quote as Markets Watch) and its change on the day. Crude oil shows Brent; refined products show RBOB gasoline; the detail of a site shows every price tied to its commodity (Brent and WTI, gasoline and heating oil).

Click a row to show or hide that commodity's sites; **ALL** and **NONE** switch them all at once. Click a group's name (ENERGY, PRECIOUS METALS…) to hide or show every site of that group: its box is full when all of them are shown, half when only some are, with the count shown. The ▾ at the end of a group's name folds its rows, to shorten the list; ▸ unfolds them. Both choices are kept. The dots take the colour of their group.

The sites are the largest oil and gas fields, refineries, mines and growing regions of each commodity. Each one comes with a short note and a link to the source it was checked against; the list and its sources are in the app's `geo/SOURCES.txt`. Deepwater shows no production figure that its source does not give.

## Crop health

The **CROP HEALTH** panel shows how the crops of the growing regions are doing, seen from space. For each region it gives NOAA's weekly Vegetation Health Index (**VHI**, 0 to 100) of the region's land under that crop, from the [NOAA STAR Vegetation Health Products](https://www.star.nesdis.noaa.gov/smcd/emb/vci/VH/vh_browse.php): satellites measure how green the vegetation is (VCI) and how hot it is (TCI), each against the lowest and highest seen in that week of the year since 1982. Under 40 the crops are stressed (drought or heat), under 20 severely; over 60 they are in good health. NOAA publishes each week about six days after it ends; no key is needed.

- The list holds the regions of the commodities shown (corn, wheat, soybeans, coffee, sugar, cocoa, cotton), the most stressed first. **Δ NORMAL** is the gap to the mean of the same week in every year since 1982. Click a row to turn the globe to the region and open its detail.
- **Ring the regions on the globe** draws a ring round each growing region in its health's colour: red for stress, amber near normal, green for good health.
- A region's detail adds its week, how it compares with the same week of earlier years (**Better than** n % of them), four weeks and a year earlier, and the last two years against the normal of each week.

The index matters in the growing season. Between harvest and sowing the land is bare and a low value says little: winter wheat in December, the US Corn Belt after the harvest. It often moves before the official crop reports (USDA, CONAB), since those reports use the same kind of satellite data. Cattle regions have no index: NOAA has no pasture mask.

## Shipping

The **SHIPPING** panel has three layers:

- **Container lanes** (blue) and **Tanker lanes** (red): the main routes of container ships and of crude tankers, such as Asia – Europe through Malacca and Suez or around the Cape of Good Hope, the transpacific, the Persian Gulf to East Asia, West Africa to Europe and Asia. Deepwater draws them from their usual waypoints. They show where the trade goes, not how many ships sail on them.
- **Chokepoints** (diamonds): the straits and canals that the trade has to pass through, such as Hormuz, Malacca, Suez, Bab el-Mandeb, Panama, the Turkish Straits and the Cape of Good Hope. Click one, on the globe or in the list under the switch, to turn the globe to it and read its oil flow and traffic figures (from the EIA and the canal authorities, with their year) and the lanes drawn through it.

Geo shows no live ship positions: how many ships went through the chokepoints and called at ports, day by day, is in the History sub-tab.

## History

The **History** sub-tab shows how sea traffic has moved since 1 January 2019, day by day, from [IMF PortWatch](https://portwatch.imf.org): the IMF and the UN Global Platform count the ships from their AIS reports and publish each day a few days later. It needs no key. The first visit reads everything (about fifteen seconds); later ones only the last two weeks, at most every six hours.

- **PERIOD**: one month to all the years since 2019. **7-DAY AVERAGE** smooths the day-to-day swings (a canal's traffic varies a lot from one day to the next); **EACH DAY** shows the raw counts.
- **CHOKEPOINTS**: PortWatch's 28 straits and canals, the busiest first. Each row gives the ships that went through on the day shown and how far that is from the chokepoint's average over the period. Click one to turn the globe to it, open its detail (ships by type that day) and chart it; click it again to chart all of them.
- **The globe**: each chokepoint is a circle as large as its traffic on the day shown, red when it is well below its average over the period, amber near it, green well above it. A closed or avoided strait shows at once.
- **The time bar**: **▶** replays the period at one day, one week (**1 W/S**) or one month (**1 M/S**) a second; the slider picks a day. The date is on the right.
- **WORLD PORT CALLS**: the port calls of a day at PortWatch's 2,071 ports, by vessel type: container ships, dry bulk carriers, general cargo ships, ro-ro ships and tankers, stacked. Port calls come about two days after the transits, so their last day can be earlier than the day shown.
- **TRANSITS**: the same for the chosen chokepoint, or the 28 summed when none is chosen (a ship that goes through several is then counted at each one). Click or drag in a chart to pick a day.

- **RUSSIA'S TANKER EXPORTS**: the tonnes loaded on tankers at Russia's ports over the last 28 days PortWatch has, against the same days a year earlier, port by port. The chart **RUSSIA · TANKER EXPORTS** gives them day by day in thousand tonnes, stacked by sea: Baltic (Primorsk, Ust-Luga…), Black Sea and Azov (Novorossiysk, Tuapse…), Arctic, Pacific and Caspian. The IMF estimates each load from the ship's draught before and after its call. It covers crude oil, refined products, liquefied gas and chemicals together. It is a floor, not the whole trade: tankers that switch AIS off or fake their position (the shadow fleet) are missed, and some terminals are not PortWatch ports (the CPC terminal near Novorossiysk, which loads mostly Kazakh crude; Kozmino is counted with Nakhodka). Read its trend and its breaks rather than its level.

A ship is counted again at the same chokepoint only after 48 hours.

### The heat map

**Where ships went (heat map)** lays on the globe the places where cargo ships and tankers spent their hours during the month of the day shown, from [Global Fishing Watch](https://globalfishingwatch.org)'s AIS vessel presence (satellite and coastal receivers, published up to four days ago). It needs a free token: create one at [globalfishingwatch.org/our-apis/tokens](https://globalfishingwatch.org/our-apis/tokens) and paste it in Sources › Data Sources, on the Global Fishing Watch row. Global Fishing Watch allows non-commercial use only. While the replay runs, the heat map changes once the month has stayed on screen for half a second.

Neither source keeps the past positions of each ship: History shows traffic, not the route of one vessel.

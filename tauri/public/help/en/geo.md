# Geo

The Geo tab puts raw materials on a map: where the world's commodities come from, what they are worth right now, and the sea lanes that carry them. A sidebar on the left holds the layers; the globe fills the rest of the page. On a narrow window held upright, the globe moves to the top and the sidebar goes below it.

## The globe

Drag the globe to turn it, use the mouse wheel (or **+** and **−**) to zoom, and click a dot or a diamond to see its details in the sidebar. **▶** spins the globe slowly and sets the dashes of the sea lanes moving; press it again to stop. **⟲** brings back the starting view, centred on the Atlantic. The globe only moves while the page is on screen.

## Commodities

The **COMMODITIES** panel lists the sixteen commodities that have a live price in Market › Markets Watch, in five groups: energy, precious metals, industrial metals, grains and livestock, softs. Each row gives the number of sites drawn for it, the price of its front-month future (Yahoo Finance, the same quote as Markets Watch) and its change on the day. Crude oil shows Brent; refined products show RBOB gasoline; the detail of a site shows every price tied to its commodity (Brent and WTI, gasoline and heating oil).

Click a row to show or hide that commodity's sites; **ALL** and **NONE** switch them all at once. Click a group's name (ENERGY, PRECIOUS METALS…) to hide or show every site of that group: its box is full when all of them are shown, half when only some are, with the count shown. The ▾ at the end of a group's name folds its rows, to shorten the list; ▸ unfolds them. Both choices are kept. The dots take the colour of their group.

The sites are the largest oil and gas fields, refineries, mines and growing regions of each commodity. Each one comes with a short note and a link to the source it was checked against; the list and its sources are in the app's `geo/SOURCES.txt`. Deepwater shows no production figure that its source does not give.

## Shipping

The **SHIPPING** panel has four layers:

- **Container lanes** (blue) and **Tanker lanes** (red): the main routes of container ships and of crude tankers, such as Asia – Europe through Malacca and Suez or around the Cape of Good Hope, the transpacific, the Persian Gulf to East Asia, West Africa to Europe and Asia. Deepwater draws them from their usual waypoints. They show where the trade goes, not how many ships sail on them.
- **Chokepoints** (diamonds): the straits and canals that the trade has to pass through, such as Hormuz, Malacca, Suez, Bab el-Mandeb, Panama, the Turkish Straits and the Cape of Good Hope. Click one, on the globe or in the list under the switch, to turn the globe to it and read its oil flow and traffic figures (from the EIA and the canal authorities, with their year) and the lanes drawn through it.
- **Live ships (AIS)**: the positions that large merchant ships broadcast, from AISStream.io.

### Live ships

Live ships need a free key from [aisstream.io](https://aisstream.io) (you sign in there with a GitHub account). Paste it in Sources › Data Sources, on the AISStream.io row. Without a key, the panel says so and links to both places.

With a key, Deepwater opens the stream while the Geo page is on screen and closes it a minute after you leave. Ships appear as their reports come in: a position arrives every few seconds from a ship under way, but its type and size only every six minutes, and a ship is drawn once both are known. Expect the map to fill over the first minutes. What was received stays in memory until Deepwater quits, so the next visit starts where you left.

- **CARGO** are AIS types 70 to 79, **TANKERS** types 80 to 89. AIS does not tell a container ship from a bulk carrier: both are cargo ships. The numbers next to the buttons count the ships of each kind heard in the last three hours.
- **ANY LENGTH**, **≥ 200 M**, **≥ 300 M** leave out the smaller ships. Very large crude carriers and the biggest container ships are over 300 m long.
- The line under the buttons counts the ships shown, the ships heard and those whose type is known.

AISStream relays coastal receivers, so a ship far out at sea keeps its last position until it comes back in range; positions older than three hours are not drawn, and a faded dot is more than 30 minutes old. Click a ship to see its name, length, speed, course, declared destination and the age of its last report.

# Dan-K-Reports/Cannabis-Price-Tracker

https://github.com/Dan-K-Reports/Cannabis-Price-Tracker · static HTML/CSS/JS (no dependencies) · last commit 2026-10-13

A one-page monthly bulletin of average flower price per gram by state, built from state regulators' published figures. Live at prices.dankreports.com.

## Features in the README
- **States covered.** 8 markets: CA, CO, IL, ME, MD, MA, MI and OR.
- **Sources.** Each state links to its official regulator dashboard.
- **Updates.** Monthly; states publish around the 5th–15th of each month.
- **Interface.** Color-coded price ranges, sortable table, mobile layout.
- **Snapshot in the README.** Lowest Michigan $2.96/g, highest Maryland $8.28/g, median $4.13/g.

## Features found only in the code
- **The page has outgrown the README.** It covers **27 reporting markets** from Jan 2022 to Aug 2026, not 8.
- **State tile map.** One square per state, colored by price band (under $3.50, 3.50–5.49, 5.50–7.49, 7.50–9.99, $10+). Hatched means medical-only with no adult-use competition. There is a separate "no published price" shade.
- **Dot plot.** Every market against the median, with hollow dots for medical-only markets.
- **Ranked table.** State, $/g, a bar scale, program type, reporting period, source link and an analysis link.
- **Footnotes on comparability.** California uses eighth-format prices, while the bulk half-oz floor is $3.14/g. New York is an annual average. Vermont had a POS weight-reporting correction. Minnesota is a trailing 12-month average. Alaska is a 2022 figure.
- **Search engine data.** schema.org Dataset, Place (with each state's coordinates) and author markup.
- **Data lives in the page.** All figures are embedded in the HTML for simple monthly edits.
- **Oklahoma appears in the place list**, but the page's own wording calls some markets medical-only or unpublished.

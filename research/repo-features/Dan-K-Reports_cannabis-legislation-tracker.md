# Dan-K-Reports/cannabis-legislation-tracker

https://github.com/Dan-K-Reports/cannabis-legislation-tracker · Python + static HTML · last commit 2026-10-09

Tracks cannabis bills in all 50 states plus federal using the LegiScan API. It publishes a static page (tracker.dankreports.com).

## Features in the README
- **Coverage.** Every state plus federal, fetched from the LegiScan API with your own key.
- **Search and filters.** By state, status, keyword and date, with a federal-only view.
- **Analysis links.** Significant bills link to the author's analysis.
- **Responsive page.** Hosted on GitHub Pages.
- **API budget.** The free LegiScan tier allows 30,000 requests a month. A full scan uses 200–500, so daily runs fit. The first run takes 10–20 minutes because of polite rate limiting.

## Features found only in the code
- **One script does both jobs.** It fetches and builds the page. `--render-only` rebuilds the page from the saved `bills.json` without calling the API. It also warns if any other script in the folder could overwrite `index.html`.
- **Bill relevance filter.** A bill must mention cannabis or marijuana and one of about 70 policy terms (banking, 280E, licensing, dispensary, testing, potency, equity, expungement, tribal, possession, DUI, hemp, ...).
- **Status fix.** LegiScan marks bills killed when a session ends as "Enacted", so the script reads each bill's history for words like "failed", "sine die", "tabled" or "pursuant to" and corrects the status.
- **Status mapping.** Introduced, In Committee, Passed Chamber, Passed Both, Sent to Executive, Enacted, Vetoed, Failed, Override Attempt.
- **Page parts.** A state cartogram shaded by bill count with enacted states marked, a stage progress bar, bill cards with status colors, and HTML escaping.
- **Why potHole might care.** It is a ready source for "is this state medical-only or rec, and is that changing", which is relevant to whether a traveler can buy there.

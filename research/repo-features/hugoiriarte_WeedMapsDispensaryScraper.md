# hugoiriarte/WeedMapsDispensaryScraper

https://github.com/hugoiriarte/WeedMapsDispensaryScraper · Python (Selenium) · last commit 2019-01-16

Opens every dispensary page for one state on weedmaps.com and saves contact details and license numbers.

## Features in the README
- Grabs all dispensaries' data for a state and writes a CSV

## Features found only in the code
- **Store list.** Reads every store link from the state listing page (hard-coded to California).
- **Store pages.** Opens each store in a fresh Chrome window and clicks through the "over 18" pop-up when it shows.
- **Fields.** Name, phone, email, website, full address and **state license numbers** (from the licenses box on the page).
- **Output.** A CSV with fixed "Initiated By" and "Company" columns for a sales or lead list.
- **Brittle selectors.** It uses generated styled-components class names and hard-coded Windows paths.

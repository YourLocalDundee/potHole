# bbvenega/Dutchie-Scraper

https://github.com/bbvenega/Dutchie-Scraper · Python · last commit 2025-08-19

A store-side tool. It logs into a dispensary's own Dutchie Backoffice account and copies inventory into Google Sheets. It does not read public menus.

## Features in the README
- Logs into an authorized Dutchie Backoffice account with headless Chrome (undetected-chromedriver + Selenium)
- Reads product name, package ID, available amount, inventory date, batch ID, THC % and storage room
- Groups products by the part of the name before the hyphen and writes each group to its own Google Sheets tab
- Re-runs every 30 seconds
- Can be packed into an .exe with PyInstaller
- Planned: column order that doesn't depend on the account's table layout, and a GUI for choosing fields

## Features found only in the code
- **Credentials from a `.env` file.** These include separate saved filter URLs for "bulk flower", "fridge 1" and "fridge 2" rooms, so each room is scraped from its own Backoffice view.
- **Paging.** It scrolls the MUI virtual data grid and de-duplicates rows by row index to collect every row.
- **Sheet management.** Each category's tab is cleared before writing, and missing tabs are created.
- **Second script, `ConversionDetailing.py`.** A Tkinter date-range picker runs the Backoffice "Conversion Detail Costing" report. It exports the report to Excel, trims header rows and columns with pandas, then uploads one Google Sheets tab per product in batched API calls. The chosen dates go on a "Home" tab.
- **PyInstaller support.** Finds `.env`, `token.json` and the service-account file inside a bundled exe.

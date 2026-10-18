# supermarkt/checkjebon

https://github.com/supermarkt/checkjebon · JavaScript (Vue, Fuse.js, Tesseract.js, Tailwind) · last commit 2026-10-14

Checkjebon.nl. Type or scan a shopping list and see what it would cost at each Dutch supermarket. Everything runs in the browser.

## Features in the README
- **Shopping list compare.** Enter a list (generic like "milk" or exact brand and amount) and see the total per supermarket.
- **Receipt scan.** Reads a photo of a receipt with Tesseract.js, then matches the text to real product names. You fix mistakes by hand.
- **Shopping mode.** Pick a store and check items off as you shop.
- **Share a list** with family, or move it from desktop to phone.
- **Matching rules.**
  1. Exact name match first.
  2. Otherwise a fuzzy match where the letters appear in order.
  3. If an amount in liters or kg is given, smaller products are dropped (unless that leaves nothing).
  4. Sort by closest match, then by price, and take the top one.
- **Estimated price** when a store has no match, based on the average at other stores.
- **Covered stores and missing ones.** 12 supermarkets covered. The README lists the others and why they're missing (no online prices, account needed, not indexed yet).
- **Privacy.** The list never leaves the device. All prices are downloaded once and the list is saved in localStorage.
- **Open data.** `data/supermarkets.json` (updated often) can be reused, for example for price alerts or trend checks. A separate `checkjebon-js` library loads it.

## Features found only in the code
- **Multi-store shopping plan.** "Shop at more than one supermarket" with a max number of stores. Picks which items to buy where for the lowest total.
  - Shows the plan total, the best single-store total and name, and how much the split saves.
  - Counts items that were estimated (not found) per store.
- **Store picker** for which supermarkets the plan may use.
- **Share** with the phone's share sheet, or a link with the list in the URL hash. Opening a shared link asks before replacing your own list.
- **"Prices last updated"** date shown.
- **Compact price data.** One JSON file with store code, product name, link, price and size per item.

## What matters for potHole
- **Shopping list across stores with a max-stores limit.** "Get these 3 items, visiting at most 2 stores" with savings vs the best single store. This is the travel-aware version of the basket idea and fits potHole's "worth the drive" goal.
- **Mark estimated or missing items** in a store's total, so a store isn't shown as cheaper because it's missing items.
- **Share a search by link.**

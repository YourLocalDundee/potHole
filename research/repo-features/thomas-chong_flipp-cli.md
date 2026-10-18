# thomas-chong/flipp-cli

https://github.com/thomas-chong/flipp-cli · TypeScript (Node CLI) · MIT · last commit 2026-05-24

A command-line tool for Flipp's weekly flyer and deals data, built to be easy for AI agents to call. No login or key, just a postal/ZIP code.

## Features in the README
- **Commands.** Search items, list flyers in the area, list merchants, top discounted deals, detect postal code from IP, and a machine-readable command list (`describe`).
- **Output.** Data on stdout, JSON when piped, a table on a terminal. Progress on stderr. Errors as JSON with code, message and hint.
- **Flags on every command.** `--json`, `--ndjson`, `--pretty`, `--raw`, `--fields`, `--limit`, `--postal`, `--locale` (en-ca, en-us, fr-ca).
- **Exit codes** 0–6 (usage, not found, auth, conflict, network/rate-limit).
- **Postal code order.** Flag, then env var, then saved config, then IP lookup.
- **Unit price.**
  - `--unit-price` reads the size from the item name (4L, 675g, 12 x 355mL) and gives $/kg or $/L.
  - The README gives coverage by category, and notes it's near 0% for produce sold by weight.
- **Bundle warning.** "Milk OR cheese $6.19" style listings get a `compound_item` warning so the unit price isn't trusted.
- **Image fallback.** `--with-images` lets an agent read the size from the flyer image when the name has none.
- **Deals.** Runs 4–20 keyword searches in parallel and combines them.
- **No price history.** The README suggests diffing `item_id + price` across scheduled runs to build one.
- **Agent skill file** (`skills/flipp-cli/SKILL.md`) installable with `npx skills add`.
- **Not affiliated with Flipp.** Uses the same open endpoints flipp.com uses, and may break if they change.

## Features found only in the code
- **Search options.**
  - Sort by relevancy, price low/high, biggest discount, or lowest unit price.
  - Type flyer, ecom or all.
  - Filter by merchant, max price and min discount.
  - Several queries in one call (bulk).
- **Deals options.**
  - Category packs of keywords (default groceries) or a custom keyword list.
  - Min discount, and "ending soon" (valid-to within N days).
  - Include items with no computed discount but a sale story (BOGO, $X off).
  - Sort by discount, price or ending soon.
- **Coupons command** (in the code and skill file). Regular, loyalty and flyer-item coupons, filtered by merchant and category.
- **Unit price parser details.** Multipack sizes ("12 x 355mL"), all sizes found in a name, an "ambiguous sizes" warning, and "or/and/&/+/BUNDLE" detection for bundles.

## What matters for potHole
- **"Ending soon" filter** for deals with an end date.
- **"Has a deal note but no computed discount"** (BOGO, bundle) shown as its own filter.
- **Warnings on prices that can't be trusted** (bundles, two sizes in one name), similar to potHole's existing price flags.
- **Agent-friendly API output** (fields, NDJSON, JSON errors with hints), if potHole's search API should be usable by Claude or scripts.

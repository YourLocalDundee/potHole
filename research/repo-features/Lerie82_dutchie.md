# Lerie82/dutchie

https://github.com/Lerie82/dutchie · Bash + jq · last commit 2022-05-18

A shell-script experiment that pulls one store's menu straight from Dutchie's public GraphQL endpoint. It goes with a blog post, "Mining a Dispensary".

## Features in the README
- Only a title and a link to the blog post

## Features found only in the code
- **Direct GraphQL call.** It calls `dutchie.com/graphql` with the `FilteredProducts` operation as a persisted query (a fixed sha256 hash in the URL), so no browser is needed.
- **Query options it exposes.** Dispensary ID, pricing type (rec or med), product types (e.g. Pre-Rolls), strain types, subcategories, active-only status, sort by price, and 50 per page.
- **A second query, `ConsumerDispensaries`.** It looks up a store by name or ID (`cNameOrID`).
- **Fields pulled with jq.** Status, prices, strain type, image, name, quantity available, product type, the canonical brand name from the POS data, and the size option.
- **Output.** It glues the fields back together into `final.json`, one object per product.
- **Sample responses included** for stores in Casa Grande and Cottonwood.

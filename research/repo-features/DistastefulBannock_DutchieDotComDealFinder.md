# DistastefulBannock/DutchieDotComDealFinder

https://github.com/DistastefulBannock/DutchieDotComDealFinder · Java (OkHttp, Gson) · last commit 2025-07-07

A small console program that ranks products across chosen Dutchie dispensaries by how much product you get per dollar.

## Features in the README
- **Best price-to-weight ratio** across several dutchie.com dispensaries.
- **Medical menu by default.**
- **You choose the stores** (by Dutchie dispensary id) and the categories to search.
- **Ranked console output,** best deal first, top 50 by default.

## Features found only in the code
- **Ranking metric.** mg of product per dollar = net weight (mg) ÷ the first medical price. The code prints a warning when the weight unit isn't milligrams.
- **Dutchie GraphQL.** Calls `FilteredProducts` on `dutchie.com/api-4/graphql` with a persisted-query sha256 hash. The code warns the hash changes when Dutchie changes the query.
- **Paging.** Walks pages until `queryInfo.totalPages`.
- **Filter variables.** Dispensary id, product types, strain types, subcategories, status "All", sort by price, and a choice to include hidden or below-threshold items (off by default).
- **How to find a store's id.** A comment explains copying `dispensaryId` from the `FilteredProducts` request in the browser's network tab.
- **Dutchie product fields mapped** (useful as a field list).
  - Prices: `medicalPrices`, `recPrices`, `medicalSpecialPrices`, `recSpecialPrices`, `wholesalePrices`, `medicalOnly`, `recOnly`.
  - Product: `Options`/`rawOptions` (sizes), `measurements.netWeight` (value + unit), `THCContent`, `CBDContent`, `cannabinoidsV2`, `effects`, `strainType`, `subcategory`, `brand` and `brandLogo`.
  - Store limits and deals: `limitsPerCustomer`, `specialIdsPerOption`, `specialData`, `featured`, `comingSoon`.
  - Lab and POS: `certificateOfAnalysisEnabled`, POS metadata with batch tags, lab result URL and SKU.
  - Quantity available per size.
- **Spoofed browser headers.** It sends a faked browser User-Agent, `Sec-Ch-Ua` headers and a random `X-Dutchie-Session`.

## What matters for potHole
- **Dutchie separates medical and recreational prices** (and medical/rec sale prices). In medical-only Oklahoma, the medical price is the one to show.
- **Sort concentrates by price per gram** (this repo's mg-per-dollar is the same idea flipped).
- **Field list** to map Dutchie data into potHole's tables, if Dutchie data is ever available through an allowed route.

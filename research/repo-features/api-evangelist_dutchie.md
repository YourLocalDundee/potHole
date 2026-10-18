# api-evangelist/dutchie

https://github.com/api-evangelist/dutchie · machine-readable API profile (YAML, GraphQL schema, Postman collection) · created 2026-07-03

A third-party profile of Dutchie's public API surface by API Evangelist. It has no code. The profile says it is assembled from public material only, and some of it is "modeled" rather than tested.

## What the profile documents
- **Dutchie Plus.** A GraphQL API for building a dispensary's own branded storefront. Endpoint: `https://plus.dutchie.com/plus/2021-07/graphql`.
- **Auth.** A per-retailer Bearer API key, so each key only sees one retailer.
- **Menu query (confirmed).** `menu(filter, pagination)` returns products with id, name, description, image, category, strain type, brand, THC/CBD potency (formatted), and variants with option, `priceRec`, `priceMed`, `specialPriceRec` and `specialPriceMed`. Filters by category (enum), with limit/offset paging.
- **Retailers query (modeled).** Retailer metadata, address, hours, order types (pickup/delivery) and pricing types (rec/med).
- **Specials query (modeled).** Active deals that produce the special prices.
- **Checkout mutations (confirmed).** `createCheckout`, `addItem`, `updateQuantity`, `removeItem`, `updateCheckout`, and the `checkout(id)` query. Returns a `redirectUrl` to finish a compliant order.
- **Full GraphQL schema file** with enums for Category, StrainType, OrderType and PricingType, and types for Product, Variant, Potency, Retailer, Address, RetailerHours, Special, Checkout and CheckoutTotals.
- **Postman and OpenCollection files** for trying the calls.

## What matters for potHole
- **Access model.** Plus is enterprise and sold to dispensaries, quote-based, with keys issued per retailer. There is no public or self-serve key for a third-party price-comparison app.
- **Sunset.** The profile says Dutchie announced a 2026 sunset of the Plus API. This is not verified here.
- **Rate limits.** No public numbers. Expect HTTP 429 and cache menu reads.
- Also included: daily "Kin score" rating files, security notes and an integrations graph.

# api-evangelist/weedmaps

https://github.com/api-evangelist/weedmaps · API profile (YAML) · created 2026-07-03

A third-party profile of Weedmaps' partner API suite. It has no code.

## What the profile documents
- **Menu API.** Keep a retailer's Weedmaps menu in sync with its POS. List menus and items, and create, update, delete, or upsert items by external ID. Supports separate medical and rec menus.
- **Brand Catalog API.** Brands, brand products and reviews, for mapping menu items to Weedmaps' catalog.
- **Taxonomy API.** Read-only lists of cannabinoids, categories (flat and tree), strains, terpenes and discovery tags.
- **Orders API.** Receive and update online orders in a partner POS, plus discounts, schedule windows and documents.
- **Base URLs.** `api-g.weedmaps.com/wm/2025-07/partners` and `api-g.weedmaps.com/oos/2026-01`. Versions are dated, with releases in January and July and about two years of support each.
- **Auth.** OAuth2 client credentials. The token endpoint allows 1 call per minute, so cache the token.
- **Rate limit.** 2,500 requests per minute per integrator, enforced as 420 per 10 seconds. HTTP 429 on overage.
- **Pricing.** No per-call fee. The cost is a Weedmaps for Business listing (reported about $495/month for a retailer, $395 for delivery).

## What matters for potHole
- **Partner-gated.** A Listing Owner has to pick you as their POS provider.
- **Closed to new partners.** The profile notes that new integrations are not currently being onboarded.
- **Not a read-everything API.** It is for writing one store's menu, not reading all menus.
- **Taxonomy is the reusable part.** Its categories, strains, terpenes and tags are what potHole would want for normalizing product types, if access were available.
- **What potHole uses today.** The public `discovery/v1` endpoints the weedmaps.com site itself loads.

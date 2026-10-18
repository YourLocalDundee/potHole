# api-evangelist/iheartjane

https://github.com/api-evangelist/iheartjane · API profile (YAML) · created 2026-07-03

A third-party profile of Jane Technologies' (iHeartJane) API surface. It has no code.

## What the profile documents
- **Jane overview.** Real-time online menus, POS and kiosk checkout, reservations, and the Jane Universal Product Catalog for 2,500+ dispensaries and brands in the US and Canada.
- **Jane Menu Products API.** A Swagger-documented HTTP API at `api.iheartjane.com/jane-api-docs` for live store menu products and access tokens. The docs and the API sit behind Cloudflare and need credentials from a Jane account rep.
- **Jane DM (Digital Merchandising) SDK.** A TypeScript/JavaScript SDK for personalized "Recommended Row", "Recommended Sort", sponsored "Top of Menu" and "Cart Topper" widgets. It needs Jane's approval per menu.
- **Integrations.** 70+ POS integrations, and Jane syncs menus out to Leafly and Weedmaps.

## What matters for potHole
- **Partner-gated, no public API.** Endpoints in the profile are modeled, not tested, and no pricing or rate-limit data is published.
- **Same menus on other sites.** Jane pushes menus to Leafly and Weedmaps, so the same store and products can appear on several sources. This matters for de-duplication.
- **What the scrapers use instead.** The community scrapers in this collection use Jane's public Algolia search indexes (see hezi-q/iheartjane-products-crawler and Skarlett/iheartjane).

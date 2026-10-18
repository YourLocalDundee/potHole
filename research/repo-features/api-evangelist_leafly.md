# api-evangelist/leafly

https://github.com/api-evangelist/leafly · API profile (YAML, OpenAPI, Postman) · created 2026-07-03

A third-party profile of Leafly's API surface. It has no code.

## What the profile documents
- **Leafly Menu Integration API (public docs, V1, V1.1 and V2).** Dispensaries and their POS push menus into Leafly.
  - Base URL: `api.leafly.com/v2/menu_integration`, with a sandbox at `api-sandbox.leafly.io`.
  - Auth: OAuth2 client credentials (V2) or an API key (V1).
  - Endpoints: GET the menu, POST a full sync, PUT upserts, DELETE items, and GET status.
  - Updates apply asynchronously, in about 5 minutes in production. Leafly recommends one full sync a day plus batched changes.
- **Leafly Order (Reservations) API.** For POS providers to receive Leafly orders. Beta since 2023 and partner-only. The spec is behind Cloudflare Access.
- **Also included.** OpenAPI files, a Postman collection, auth notes, scopes, plans, rate limits, and a review saying there is no WebSocket API.

## What matters for potHole
- **No consumer API.** The profile states Leafly has no consumer-facing strain or dispensary data API.
- **Access needs a retailer.** Both APIs require a paid Leafly for Retailers subscription and a `menu_integration_key` scoped to one dispensary. They are for writing a store's own menu, not for reading everyone's.
- **What the scrapers use instead.** They read the public pages and the `consumer-api.leafly.com` endpoints the website itself calls (see 9ft6/leakly). Leafly menu pages now sit behind a Cloudflare bot check (seen during potHole's own testing).

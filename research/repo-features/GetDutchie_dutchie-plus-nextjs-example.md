# GetDutchie/dutchie-plus-nextjs-example

https://github.com/GetDutchie/dutchie-plus-nextjs-example · TypeScript (Next.js, Apollo GraphQL, styled-components, Material UI) · last commit 2021-01-26

Dutchie's own sample storefront showing how a dispensary builds its website on the Dutchie Plus API.

## Features in the README
- **Full sample storefront** using Dutchie Plus.
- **Setup.** Copy `.env.example`, `yarn install`, local HTTPS with mkcert (required), `yarn dev` on port 9999.

## Features found only in the code
- **Official Dutchie Plus GraphQL API.** Endpoint `https://plus.dutchie.com/plus/2020-10/graphql` with a Bearer key per retailer (`NEXT_PUBLIC_DUTCHIE_PLUS_KEY`).
- **Menu query.** Filter by category, with limit/offset paging.
- **Product fields.** Brand, category, description, id, image, name, THC and CBD potency (formatted), strain type, and variants.
- **Variant fields.** Size option, medical price, recreational price, medical sale price and recreational sale price.
- **Categories.** Flower, Vaporizers, Concentrates, Edibles, Tinctures, Topicals, Accessories, Pre-Rolls.
- **Checkout mutations.** Create checkout (order type + pricing type, medical or recreational), add item, remove item, update quantity, update checkout.
- **Home page.** Top products with a category picker.
- **Menu page.** Category filter checkboxes (desktop and mobile), product cards, product modal and strain-type label.
- **Cart** saved in localStorage, with desktop and mobile cart views.
- **Display price.** Uses the "1g" size when a product has several sizes. Sale prices are a TODO.
- **Category and filters kept in the URL** (query params).
- **Storybook stories** for UI parts, and Jest config.

## What matters for potHole
- **This is the official API behind the "get our own keys" plan.** Each key belongs to one retailer, so it only returns that store's menu. A consumer app would need a key from every store, and Dutchie has reportedly said Plus is being retired in 2026.
- **The variant shape** (size + med/rec price + med/rec sale price) matches what potHole's prices table needs.
- **Keep filters in the URL** so a search can be shared or bookmarked.

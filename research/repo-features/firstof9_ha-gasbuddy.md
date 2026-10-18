# firstof9/ha-gasbuddy

https://github.com/firstof9/ha-gasbuddy · Python (Home Assistant custom integration, py_gasbuddy 0.7.1) · last commit 2026-10-14

A Home Assistant add-on that tracks GasBuddy fuel prices (and EV charger details) for chosen stations or for whichever nearby station is cheapest.

## Features in the README
- **Ways to add a station.** By GasBuddy station id, by searching near the Home Assistant home location, or by ZIP/postal code.
- **"Track cheapest nearby gas."** Follows whichever nearby station is cheapest right now for a chosen fuel and price type.
  - Fuel: Regular, Midgrade, Premium, Diesel, E85, UNL88.
  - Price type: Best (lowest of credit, cash and deal), Credit, Cash, or Deal/GasBuddy Pay.
  - Include and exclude filters by brand or by station.
- **Per-brand price adjustments.** A YAML/JSON map such as `Walmart: -0.10` for a membership discount. Used when picking the cheapest station, and optionally shown as the price.
- **Per-station options.** Polling interval (default 1 hour), price per liter or gallon, show on map, EV sensors, fetch gas prices, show discounted price.
- **Price sensors** for credit, cash and deal price per fuel.
  - Attributes: source credit, when the price was last updated, formatted price, deal price, phone, star rating, address, amenities, coordinates.
- **EV charger sensors.** Network, pricing, access hours, payment, last confirmed, charger counts and connector types with power.
- **Services.** Look up prices by a device's GPS or by ZIP (limit 1–99), look up EV stations by GPS or ZIP with a radius, and clear cache.
- **Area average and trend.** The ZIP lookup returns regional and national averages and lowest prices, usable in a template sensor.
- **Cloudflare.** GasBuddy added Cloudflare in May 2025. The README suggests FlareSolverr to get past it.
- **Translations** (English, Spanish, French, Portuguese) and HACS install.

## Features found only in the code
- **Cheapest search.** Pulls up to 20 nearby stations and drops ones without the chosen fuel. Applies include/exclude and brand adjustments, then picks the lowest finite price. A clear error says when nothing is left after filtering.
- **Brand matching** by brand id or name, case-insensitive.
- **Login token cache file** for GasBuddy's CSRF token, with a clear-cache service.
- **Diagnostics download** with personal fields redacted.
- **Longitude difference** that handles the date line.
- **Address formatting** from GasBuddy's address parts.

## What matters for potHole
- **Price type choice.** "Best of regular, sale, member/first-time price" vs only the posted price. This maps to dispensary sale prices and audience-only deals.
- **Personal per-store or per-brand adjustments,** for example "I get 10% off at store X with my patient card", applied when ranking.
- **Include and exclude stores or brands** in a search.
- **"Follow the cheapest nearby" alert** for one product type and size.
- **Show when each price was last updated** on the source.

# Plan: the trip's bill

Joseph, 2026-10-18: "I WANT TO TRACK THE BILL LIKE SUBTOTAL FOR THE money for the trip". Not legislation: the money for a
shopping trip, what it should cost, what it did cost, and what it saved. **Built 2026-10-18** with Joseph's choices: estimated tax, history synced across devices like the cart, no budget
(FEATURES.md "The trip's bill").

## Today

The cart (`src/components/CartPanel.tsx`) adds up the menu prices: "$84.50 for 6 items at 3 stores". It shows no tax,
nothing about what was paid, and no history. The search already knows, per price, the store's tax rate, whether the store
says its prices include tax, the after-tax price, the user's discounts and the typical price nearby. The cart doesn't
keep any of that yet.

## The bill

1. **A bill per store, and for the whole trip,** in the cart and on the trip checklist:
   - **Subtotal:** menu prices, with your discounts and deals you qualify for.
   - **Tax:** the state and local rate potHole has for the store, medical or recreational. It says "price includes tax"
     where the store says so, and "tax unknown" where potHole has no rate.
   - **Total at the register.**
   - **Savings:** how much under the typical price nearby the trip is, and how much the sales took off.
2. **What you paid:** on the checklist, each store gets a "Paid $___" box (the receipt total). The bill then shows
   planned against paid and the difference.
3. **A budget** for the trip, if you want one: what's left as you add items, and a warning when the cart goes over.
4. **Trip history:** "Finish trip" saves the bill to your profile, so it follows you to other devices like the cart does.
   A History list shows each trip's date, stores, planned, paid and saved, with totals by month.
5. **Receipt photo** (later, with the camera feature already on the list): attach a photo of each store's receipt to its
   line in the history.

## How it'd be built

- **Cart items keep the money facts at the time they're added:**
  - the price after your discounts, the original price, and whether it was on sale;
  - the tax rate and whether tax is included;
  - the typical price nearby;
  - whether it's a medical or recreational price.
  Carts saved before this get them filled in from a quick lookup.
- **`src/lib/bill.ts`:** works out each store's bill and the trip's bill from the cart; the cart, checklist and history all
  use it.
- **The server:**
  - a `trips` table (profile, finished at, the stores and items, planned, paid per store, saved);
  - `GET` and `POST /api/trips`, by profile like the cart.
  The phone keeps its own copy too when it's on its own data.
- **Screens:**
  - **Cart:** the bill under the items.
  - **Checklist:** the Paid boxes and planned against paid.
  - **A History tab:** past trips, monthly totals.
  - **Settings:** an optional default budget.

## Decisions for Joseph

1. Tax: show the estimate (suggested), or leave tax out until you enter what you paid?
2. History: keep it per profile and synced across your devices (suggested, like the cart), or only on the device?
3. A budget: yes (suggested, optional per trip), or no?

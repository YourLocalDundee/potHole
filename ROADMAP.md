# Roadmap

The order to work in. Each step points at the matching item in `FEATURES.md` ("To do") where there is one.
Work top to bottom; a step marked **Joseph decides** waits for his answer before anything is built.
Started 2026-10-15.

## Step 1. Decisions (Joseph decides)

- [x] **Host on minime?** Joseph: yes, if it's fast. The speed test says it can (66 Mbps up, 364 Mbps down, 10 GiB RAM free,
      135 GB disk free; HANDOFF.md). If yes, step 4 happens.
- [x] **Jane:** Joseph: yes. Free to use, no account. Query Jane's store search with the public search key that Jane's own website gives every
      visitor's browser.
- [x] **CannMenus:** Joseph: no, it isn't free. (Was: a paid menu-data API.) Check which platforms it covers (Dutchie especially) and the
      price before deciding.
- [x] **"Save this menu" browser extension:** Joseph: later, not now; look for a better way to import open menus first. (Was: when Joseph opens a Dutchie (or Leafly) menu in his own
      browser, the extension saves the menu he's looking at to potHole. It only reads pages he opens
      himself; no background crawling.)

## Step 2. Find out what's reachable from home

Every "blocked" result so far came from a cloud datacenter. Nothing has been tried from a home address.

- [x] From minime (home IP), one request per URL: a Leafly menu
      page (`/dispensary-info/nfuze-dispensary/menu`), a Dutchie menu page
      (`/dispensary/miami-natural-health`), a Jane store page, and the store websites of the 9 Miami-area
      stores that have no menu on any app (HANDOFF.md). Record the status and whether the reply is the real
      page or a challenge page. Done 2026-10-16: Leafly loads from home, Dutchie is a Cloudflare challenge,
      Jane loads, and none of the 9 stores has a working website.
- [x] Write the results into HANDOFF.md ("What was learned about the sources").

## Step 3. More results from what works

- [x] Weedmaps deals feed (`/discovery/v1/deals`): FEATURES.md "Weedmaps' own deals aren't pulled".
- [x] Leafly menus, if step 2 shows they load from home. Done 2026-10-16 through Leafly's JSON API.
- [x] Store-website menus built on Dutchie, and Dutchie itself (Joseph, 2026-10-16: "do the whole thing").
      Done 2026-10-16: Dutchie by area through curl, and the "websites" refresh (FEATURES.md). Shopify, Joint
      Commerce, Sweed and Hytiva menus aren't built (none seen near Miami). Dutchie on the phone gets tested
      with Jane.
- [x] Jane, per step 1. Built 2026-10-17 through curl (Jane's search refuses Node's fetch). Still to do: try it
      once from the phone app on a real phone, with Dutchie.
- [x] OMMA's licensed-dispensary list as the master store list (built 2026-10-18 with MO, MI and more: PLAN-REGISTRIES.md), so potHole shows which stores have no menu
      anywhere (FEATURES.md "Not started"). Only in OMMA Verify, one license at a time. Checking the license
      numbers potHole has is built (2026-10-16); the full list isn't.

## Step 4. Host on minime (if step 1 says yes)

Joseph, 2026-10-17: plan how to run potHole without an always-on Node server on the desktop (CPU).
Brief and plan: `PLAN-NO-NODE.md`. Joseph's order: the server moves to minime as it is (done), then to Bun
(not started).

Fix these first, because the server will be reachable from outside the house:
- [x] "API open to the network when run from source" (FEATURES.md bugs). Fixed 2026-10-17.
- [x] "Server errors come back as an empty 500". Fixed 2026-10-17.
- [x] "Refresh lock can stick". Fixed 2026-10-17.

Then:
- [x] Docker Compose on minime: potHole server, Postgres + PostGIS, scheduled refreshes. Running since 2026-10-17
      (`~/docker/pothole`, HANDOFF.md "Server on minime"). Routing from minime's own whole-US Valhalla, with the
      public server as the backup (step 6).
- [x] Access: public at `https://pothole.minijoe.dev` through Caddy, open to anyone with the app (Joseph: no
      Headscale, no passwords). Only the owner's changes need the key. Done 2026-10-17.
- [x] The desktop is a browser app now: installable from the website; the old Windows app and Docker Desktop
      were removed from Joseph's PC (2026-10-17).
- [x] Move the server from Next.js on Node to Bun (PLAN-NO-NODE.md, "Joseph's answers"). Done 2026-10-17.
- [x] Database backup, kept off minime too. On minime since 2026-10-17: first 03:30 every night onto the media
      drive (a second disk), 14 kept. Changed the same day (Joseph): a backup after each full 12-hour refresh, tried
      again every 30 minutes if it fails. Off minime: the PC copies the newest one to the desktop ("potHole
      backups", 14 kept), checking every 30 minutes (HANDOFF.md "Server on minime").
- [ ] Down alert that runs somewhere other than minime (healthchecks.io or Uptime Kuma elsewhere).
- [ ] Joseph's hardware side: BIOS power-on after power loss (set 2026-10-19), Docker restart policies (set), UPS and smart plug (not now).

## Step 5. Phone and desktop together

- [x] Shopping cart and "Add to trip" first: it replaces the list-builder trip form (done 2026-10-17, app 0.3.0).
      "Send to phone" then sends the cart.

- [x] Phone app talks to the minime server, keeping its standalone mode as the fallback when minime is down
      (app 0.2.x, 2026-10-17). Still to do: downloaded areas for that fallback (PLAN-NO-NODE.md "Phone backup").
- [x] "Send to phone": done another way (2026-10-17). The cart is saved under the profile, so a phone set to the
      computer's profile code (Settings > Your profile) has the same cart. Was: the desktop shows a QR code (and
      can send a link) carrying the shopping list, area, state lock, start point and the chosen stores and items. Stores and items go by their Weedmaps/Leafly
      ids, because each database numbers them differently. The phone opens it through its `pothole://` link.
- [~] With minime hosting: saved lists and trips show up on both, like continuing in a browser. Saved searches
      do, per profile, with the profile code on the second device (2026-10-17), and so does the cart. A planned
      route isn't saved (it's re-planned from the cart).
- [x] On the phone: a checklist per stop, "navigate to next stop", "re-plan from here" (2026-10-17; in the cart's
      planned route, on the website too).

## Step 6. Map

- [x] Clear state borders (2026-10-17).
- [x] Surveillance camera layer toggle (2026-10-17, OpenStreetMap). Cameras along a planned route: built 2026-10-19.
- [x] Road maps for every state: minime routes the whole US since 2026-10-17 (HANDOFF.md "Valhalla on minime"),
      with the public server as the backup.

## Step 7. Accuracy and polish

- Collapsible groups inside Products (FEATURES.md "Planned").

- Column-header sorting, the flower kind filter and the store tier filter (FEATURES.md "Planned").

The rest of the FEATURES.md bug list, in this order (deal weekdays, deal noise and size parsing fixed 2026-10-17):
- shake and ground flower in searches (the flower kind filter covers it);
- "no shake" search;
- deal type filter;
- trip planner speed (only the old /api/trip API now);
- snapshot pruning.

Next: `NEXT-SESSION.md` (Joseph's 2026-10-17 evening requests and the plan brief for the next session).

Then the "Needs Joseph's decision" items and the docs items.

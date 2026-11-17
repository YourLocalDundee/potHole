# potHole: ways to make money

Researched 2026-11-17 for Joseph ("compile best things for profit"). Ranked best first. Figures come from
agencies, blogs and roundups, not official rate cards, so treat them as rough. Confirm with each company before
signing up.

## The rules every option has to fit

- **Google Play:** Play bans apps that sell or help deliver cannabis, even where it's legal. Info and price
  comparison apps stay; Weedmaps and Eaze stayed after removing in-app ordering. potHole must never take orders or
  payments for weed. Ads and sponsored listings are fine.
- **Google ads (AdMob):** Google's ad rules ban promoting THC cannabis. Showing AdMob ads in a cannabis app risks
  a ban on the AdMob account, which can spread to the Google account. Not used.
- **State ad rules:** Colorado and Connecticut allow cannabis ads to phones only in an app the person installed
  themselves, aged 21+, with an easy way to turn them off. potHole's sponsored spots are inside the app, but they
  still need a "21+" gate before showing cannabis offers to new users. Ask before building that.
- **No accounts and no money handling inside the app (Joseph, 2026-11-17).** Billing for sponsors happens outside
  the app (Stripe or Square invoices), so no payment code is needed in potHole.

## 1. Sponsored spots, sold to dispensaries directly (built, app 0.6.3)

The best fit. potHole already has every store's menu. A store pays to have its best offer shown at the top of
searches near it, labeled "Sponsored". There's no middleman cut.

- **What directories charge:** Weedmaps premium placement is reported at $500 to $2,000 a month in most markets,
  $399 to $10,000 by city, and $20,000 to $30,000+ for top spots in big California cities. Dispensaries complain
  about those prices, which is room to undercut.
- **Suggested start:** $100 to $300 a month per store, one sponsored spot per search, 1 to 3 stores per city. Ten
  stores at $200 is $2,000 a month.
- **How it works now:** `deploy/minime/site/sponsors.json` lists paying stores:
  `[{"storeId": 273, "name": "Elite, Denver", "until": "2026-12-31"}]`. The app picks it up within 6 hours. After
  the "until" date the spot stops on its own. Tell Claude the store and the dates, and it looks up the id and
  uploads the file.
- **Selling it:** a one-page offer showing how many searches potHole gets near that store. Counting searches per
  area is not built; it's the next thing worth building for this, since stores will ask.

## 2. Mantis, the cannabis ad network

Mantis calls itself the biggest cannabis ad network: display ads from licensed dispensaries and brands, on
cannabis publishers. Publishers apply; it's selective.

- **Catch 1:** it's built for websites. No Android SDK turned up, so ads would show through a web view, which
  Mantis has to approve.
- **Catch 2:** the publisher revenue share isn't public; reviews disagree.
- **Next step (Joseph):** apply at mantisadnetwork.com/monetize as an app publisher and ask about in-app ads and
  the revenue share. Worth it only once potHole has a few thousand users; ad networks pay by the thousand views.

## 3. Affiliate links (not built; ask first)

A commission when someone buys through a link. It fits non-THC products that ship legally:

| Program | Commission | Notes |
|---|---|---|
| MSNL Seeds | up to 35% | aimed at publishers and platforms |
| True North Seed Bank | up to 25% | 180-day cookie |
| Seedsman | up to 20% | 60-day cookie |
| Green Roads CBD | 30% | 30-day cookie |
| Joy Organics CBD | 25% | |
| cbdMD | 20% | |
| Smoke Cartel (accessories) | 7 to 12% | |

potHole's users are looking for weed prices, not seeds or CBD, so expect small amounts. A "Grow your own" or
"Accessories" link in the app is the most it would be. Seeds that ship into states where growing isn't legal are
a legal question.

## 4. Selling the price data (later)

potHole tracks prices across 40+ states from four sources. That's what Headset and BDSA sell to brands and stores:
average prices, markup and who carries what. Their customers number in the thousands.

- **What could be sold:** a monthly price report per state, or a "your prices against the stores near you" page
  for a dispensary (which pairs with sponsored spots).
- **Catch:** the data comes from the stores' public menus on Dutchie, Weedmaps, Jane and Leafly. Reselling it
  needs a lawyer's read of those sites' terms first.

## 5. Premium features (not recommended now)

Google Play's billing would take 15% and requires Play's own billing for in-app purchases. Charging users for
alerts or price history in a cannabis app is untested against Play's rules, and it needs accounts. Skip until
there are users asking for it.

## What to do, in order

1. Sell sponsored spots to 2 or 3 dispensaries near home (the feature is built).
2. Build search counts per area, so the sales pitch has numbers (ask first).
3. Apply to Mantis once there are users.
4. Revisit affiliates and data sales after that.

## Sources

- Google Ads cannabis policy (March 2026): https://support.google.com/adspolicy/answer/16989811
- Google recreational drugs ad policy: https://support.google.com/adspolicy/answer/16489299
- Google Play bans selling marijuana (2019): https://www.androidpolice.com/2019/05/29/no-chill-google-just-banned-marijuana-delivery-apps-from-the-play-store
- Weedmaps and Eaze kept on Play without ordering: https://www.engadget.com/2019/05/29/google-play-store-policy-bans-marijuana-sale-apps/
- Cannabis ad compliance 2026: https://www.cannabisbusinesstimes.com/business-issues-benchmarks/cannabis-advertising/news/15767791/cannabis-advertising-compliance-2026-strategies-that-scale
- Mantis: https://www.mantisadnetwork.com/ and https://www.mantisadnetwork.com/monetize
- Cannabis ad networks overview: https://dabconnection.penguinpetes.com/2021/01/08/cannabis-ad-networks/
- Weedmaps placement costs: https://www.radiantelephant.com/why-massachusetts-cannabis-dispensaries-are-losing-revenue-to-weedmaps/ ,
  https://www.mediajel.com/webinars/weedmaps-advertising-pay-to-play , https://techpos.ca/is-weedmaps-worth-it-for-dispensaries/
- Affiliate programs: https://uppromote.com/blog/marijuana-affiliate-programs ,
  https://cdn.qualityunit.com/affiliate-program-directory/true-north-seed-bank-affiliate-program ,
  https://staging2.msnlseeds.com/affiliates-program , https://uppromote.com/blog/cbd-affiliate-programs
- Price data market: https://mjbizdaily.com/?p=617249 , https://bdsa.com/?p=2493 , https://www.headset.io/markets

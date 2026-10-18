# Repo features

One note per sample repo (69 in all). The repos themselves are in `D:\Projects\sampleRepos`.

Each note lists the repo's features in two parts. "Features in the README" is what the repo says it does. "Features found only in the code" is what I found by reading the source, docs and data that the README leaves out. Most notes end with the parts that matter for potHole.

The features worth adding to potHole are collected in `FEATURES.md` at the project root.

## Cannabis menu scrapers and search tools

| Repo | What it is |
|---|---|
| [chunkygravy/missouri-dutchie-search](chunkygravy_missouri-dutchie-search.md) | A one-page Next.js site for searching a few Missouri dispensary menus at once. |
| [forehead-prosthesis/dispo-scrape-search](forehead-prosthesis_dispo-scrape-search.md) | A static search page over a published snapshot of every Pennsylvania medical dispensary menu. The scraper itself is not in this repo, only its output (`stores.json`, `products/PA.json`). |
| [chase-jepson/cannabis-menu-scraper](chase-jepson_cannabis-menu-scraper.md) | A command-line tool that scrapes one dispensary's full menu from Leafly, Dutchie or Weedmaps into one shared format. |
| [jcorjaycee/dutchie_scraper](jcorjaycee_dutchie_scraper.md) | Scrapes one store's public dutchie.com menu with Selenium and saves it to SQLite. |
| [Lerie82/dutchie](Lerie82_dutchie.md) | A shell-script experiment that pulls one store's menu straight from Dutchie's public GraphQL endpoint. It goes with a blog post, "Mining a Dispensary". |
| [Cannahelp/dutchiescraper](Cannahelp_dutchiescraper.md) | Scrapes West Virginia dispensary menus that run on Dutchie. There is no README. |
| [DistastefulBannock/DutchieDotComDealFinder](DistastefulBannock_DutchieDotComDealFinder.md) | A small console program that ranks products across chosen Dutchie dispensaries by how much product you get per dollar. |
| [coredweller/DispensaryScraper](coredweller_DispensaryScraper.md) | Watches one dispensary's Dutchie menu (Krystal Leaves) for chosen flower brands and emails a daily report. |
| [CodingCara/Rosin_Hunter](CodingCara_Rosin_Hunter.md) | Personal scripts that pull Dutchie menus from a list of Portland and Bend, Oregon dispensaries into SQLite to find rosin and other concentrates in stock. |
| [BendITGuy/StrainScout](BendITGuy_StrainScout.md) | A pitch prototype for "find a strain at nearby Dutchie stores" in Bend, Oregon. There is no README. All results are simulated. |
| [bbvenega/Dutchie-Scraper](bbvenega_Dutchie-Scraper.md) | A store-side tool. It logs into a dispensary's own Dutchie Backoffice account and copies inventory into Google Sheets. It does not read public menus. |
| [GetDutchie/dutchie-plus-nextjs-example](GetDutchie_dutchie-plus-nextjs-example.md) | Dutchie's own sample storefront showing how a dispensary builds its website on the Dutchie Plus API. |
| [SnarlsBarkely/JaneScraper](SnarlsBarkely_JaneScraper.md) | A Windows desktop tool that dumps every product of one Jane (iheartjane) store to a text file. |
| [hezi-q/iheartjane-products-crawler](hezi-q_iheartjane-products-crawler.md) | Two scrapers that use Jane's own search and REST endpoints around a latitude/longitude. |
| [pengubco/iheartjane-stores](pengubco_iheartjane-stores.md) | Enumerates every Jane store by numeric ID and reports how many are active, by state. |
| [Skarlett/iheartjane](Skarlett_iheartjane.md) | Small analysis tools for one Jane store's menu. |
| [darwin403/weedmaps-listings-scraper](darwin403_weedmaps-listings-scraper.md) | A freelance job: download every Weedmaps listing in a region with its contact and license details into Excel. |
| [nachuamah/WeedMaps](nachuamah_WeedMaps.md) | Downloads every Weedmaps dispensary, delivery and doctor listing in the US and Puerto Rico into SQLite. |
| [gangabass/weedmaps](gangabass_weedmaps.md) | A Scrapy spider for Weedmaps' brand catalog (brands and their products, not store menus). |
| [hugoiriarte/WeedMapsDispensaryScraper](hugoiriarte_WeedMapsDispensaryScraper.md) | Opens every dispensary page for one state on weedmaps.com and saves contact details and license numbers. |
| [matthewnha/Weedmaps-Listing-Search](matthewnha_Weedmaps-Listing-Search.md) | A command-line search for "which nearby dispensaries carry an item matching these words". |
| [neostoic/wm-browser](neostoic_wm-browser.md) | An unfinished 2016 Laravel app that queried Weedmaps' search server directly for listings in a map box. |
| [xerohour/CanaData](xerohour_CanaData.md) | Pulls every Weedmaps storefront and delivery listing and every menu item for a city or state into CSV files, then filters them into HTML reports. |
| [PropylBenzene/Leafly-Extracted](PropylBenzene_Leafly-Extracted.md) | A Portland, Oregon price-comparison pipeline that pulled Leafly menus, sorted them and published PDFs to a website. |
| [9ft6/leakly](9ft6_leakly.md) | A fast async downloader for Leafly's strain library and user reviews, with a desktop browser for the results. It has no menus or prices. |

## Cannabis price apps, pipelines and data

| Repo | What it is |
|---|---|
| [richard-burhans/rung](richard-burhans_rung.md) | A polite scraping framework built on one Postgres database. It ships with a dispensary reference pipeline (state license lists, operators' own sites, then store menus) and a large set of cannabis normalization rules. The per-platform menu scrapers (Dutchie, Jane, Weedmaps, Leafly recipes) are kept in a private plugin and are not in this repo. |
| [jsorisho715/TopShelfDeals](jsorisho715_TopShelfDeals.md) | Finds top-shelf cannabis deals around Phoenix from about 46 live menus, ranks them with a score you can see the reasons for, and catches fake "sales" using price history. Has a web dashboard and a Telegram bot. |
| [MunasingheMGP/cannabis-price-finder-burlington](MunasingheMGP_cannabis-price-finder-burlington.md) | Price comparison and store finder for licensed stores within 35 km of Burlington, Ontario. |
| [DKLOCHANA/cannabis-burlington-platform](DKLOCHANA_cannabis-burlington-platform.md) | Price comparison and store discovery for 26 licensed stores around Burlington, Ontario. It was built as a technical exercise for the same brief as the MunasingheMGP repo. |
| [LJrobinson/menu-clone-hunter](LJrobinson_menu-clone-hunter.md) | Flags probable duplicate product names in a menu CSV, e.g. "GLP Miss X Eighth" vs "G.L.P. Miss X 1/8". |
| [LJrobinson/MenuGoblinNormalizer](LJrobinson_MenuGoblinNormalizer.md) | Splits a messy product name into brand, product, category and weight. For example, "Green Life Productions - Miss X - 3.5g" becomes GLP / Miss X / Flower / 3.5g. |
| [LJrobinson/CannabisMath](LJrobinson_CannabisMath.md) | One cannabis retail math library implemented the same way in five languages. All versions are tested against one shared set of JSON test cases so they give identical answers. |
| [TheoV823/cannabis-price-index](TheoV823_cannabis-price-index.md) | The method behind CannabisDealsUS's weekly Cannabis Price Index: how prices in each product subcategory move compared with a fixed starting week. |
| [Dan-K-Reports/Cannabis-Price-Tracker](Dan-K-Reports_Cannabis-Price-Tracker.md) | A one-page monthly bulletin of average flower price per gram by state, built from state regulators' published figures. Live at prices.dankreports.com. |
| [sarmis500-web/cannabis-price-index](sarmis500-web_cannabis-price-index.md) | The open dataset from WeedBuddy, a working price-comparison app for 1,239 licensed rec dispensaries in MI, AZ, OH, CO, MD, CA and NV (about 1 million live listings). It publishes only state and city medians, no per-store data. It is the closest real product to potHole found in this search. |
| [amitkaps/weed](amitkaps_weed.md) | A data-analysis workshop that uses US weed prices (crowd-sourced, 2014) as its example dataset. |
| [Dan-K-Reports/cannabis-legislation-tracker](Dan-K-Reports_cannabis-legislation-tracker.md) | Tracks cannabis bills in all 50 states plus federal using the LegiScan API. It publishes a static page (tracker.dankreports.com). |

## Platform API profiles and data standards

| Repo | What it is |
|---|---|
| [api-evangelist/dutchie](api-evangelist_dutchie.md) | A third-party profile of Dutchie's public API surface by API Evangelist. It has no code. The profile says it is assembled from public material only, and some of it is "modeled" rather than tested. |
| [api-evangelist/iheartjane](api-evangelist_iheartjane.md) | A third-party profile of Jane Technologies' (iHeartJane) API surface. It has no code. |
| [api-evangelist/leafly](api-evangelist_leafly.md) | A third-party profile of Leafly's API surface. It has no code. |
| [api-evangelist/weedmaps](api-evangelist_weedmaps.md) | A third-party profile of Weedmaps' partner API suite. It has no code. |
| [openthc/api](openthc_api.md) | A proposed common data model and REST interface for cannabis software (seed-to-sale, compliance, labs and retail), so different systems can exchange data. |

## Price comparison outside cannabis

| Repo | What it is |
|---|---|
| [jdula02/gassaver](jdula02_gassaver.md) | A map of nearby gas stations colored by price, where every price says where it came from and how old it is. |
| [firstof9/ha-gasbuddy](firstof9_ha-gasbuddy.md) | A Home Assistant add-on that tracks GasBuddy fuel prices (and EV charger details) for chosen stations or for whichever nearby station is cheapest. |
| [apsun/gastrak](apsun_gastrak.md) | Scrapes Costco gas prices near a set location on a schedule and shows them on a map with a price history chart. |
| [RamonWill/price-comparison-project (SuperMarkIt)](RamonWill_price-comparison-project.md) | A small Django site that compares the same grocery items across three UK supermarkets and totals a basket at each. |
| [TooMuch4U/pisspricer](TooMuch4U_pisspricer.md) | A New Zealand liquor price comparison site (pisspricer.co.nz) with a REST API, a web app and scheduled store scrapers. |
| [thomas-chong/flipp-cli](thomas-chong_flipp-cli.md) | A command-line tool for Flipp's weekly flyer and deals data, built to be easy for AI agents to call. No login or key, just a postal/ZIP code. |
| [openfoodfacts/open-prices](openfoodfacts_open-prices.md) | An open, crowd-sourced database of real shop prices around the world, with photo proof of every price. |
| [supermarkt/checkjebon](supermarkt_checkjebon.md) | Checkjebon.nl. Type or scan a shopping list and see what it would cost at each Dutch supermarket. Everything runs in the browser. |
| [codeinthehole/food-scraper](codeinthehole_food-scraper.md) | A "git scraper" that checks Ocado prices for a fixed product list every day, records changes in a JSON file in the repo, and draws price charts. |

## Matching the same store or product across sources

| Repo | What it is |
|---|---|
| [dedupeio/dedupe](dedupeio_dedupe.md) | A machine-learning library for fuzzy matching, removing duplicates and linking records between datasets, trained from a few examples a person labels. |
| [J535D165/recordlinkage](J535D165_recordlinkage.md) | A toolkit for linking records within or between datasets: pick candidate pairs, score how alike they are, and classify them as match or not. |
| [moj-analytical-services/splink](moj-analytical-services_splink.md) | Probabilistic record linkage and deduplication from the UK Ministry of Justice. It predicts which rows are the same entity and groups them under an estimated id. |
| [zinggAI/zingg](zinggAI_zingg.md) | A machine-learning tool for entity resolution and master data at large scale (millions of records) on Spark. |

## Maps, drawing and spatial tools

| Repo | What it is |
|---|---|
| [JamesLMilner/terra-draw](JamesLMilner_terra-draw.md) | The map drawing library potHole already uses. One set of drawing tools that works across several map libraries through adapters. |
| [rbbydotdev/mapthing](rbbydotdev_mapthing.md) | Draw a polygon on Google Maps, search for places of a kind inside it, collect results across several searches, and export CSV. Live at mapthing.vercel.app. |
| [Wildhoney/Leaflet.FreeDraw](Wildhoney_Leaflet.FreeDraw.md) | Freehand "draw a blob" search areas for Leaflet maps, like the draw-your-own-area search on property sites. |
| [Leaflet/Leaflet.draw](Leaflet_Leaflet.draw.md) | The standard drawing and editing toolbar for Leaflet maps. |
| [skeate/Leaflet.buffer](skeate_Leaflet.buffer.md) | Adds an "expand" tool to Leaflet.draw: click a drawn shape and drag to grow or shrink it. |
| [Turfjs/turf](Turfjs_turf.md) | A modular spatial-analysis library for GeoJSON that runs in the browser or in Node. |
| [postgis/postgis](postgis_postgis.md) | The spatial extension potHole's database already runs on (the Docker image is postgis/postgis:16-3.4). |

## Routing and drive time

| Repo | What it is |
|---|---|
| [routingpy/routingpy](routingpy_routingpy.md) | One Python client for many routing services: directions, reachable-area polygons (isochrones) and travel-time tables. |
| [traffordDataLab/leaflet.reachability](traffordDataLab_leaflet.reachability.md) | A Leaflet control that draws "how far can I get" areas by travel time or road distance, using the openrouteservice isochrones API. |
| [GIScience/openrouteservice](GIScience_openrouteservice.md) | A routing server on OpenStreetMap data from HeiGIT (Heidelberg). Use it through the free hosted API with a key, or run it yourself in Docker. |
| [Project-OSRM/osrm-backend](Project-OSRM_osrm-backend.md) | A fast self-hosted routing engine on OpenStreetMap data, with an HTTP API, a C++ library and a Node wrapper. |
| [valhalla/valhalla](valhalla_valhalla.md) | An open-source routing engine on OpenStreetMap data with routes, travel-time matrices, isochrones, elevation, map matching and trip optimization. |

## Scraping frameworks

| Repo | What it is |
|---|---|
| [scrapy/scrapy](scrapy_scrapy.md) | The standard Python framework for crawling websites and extracting structured data, maintained by Zyte. |
| [apify/crawlee](apify_crawlee.md) | A Node scraping and browser automation library from Apify, with one interface for plain HTTP and real-browser crawling. |

CREATE EXTENSION IF NOT EXISTS postgis;

-- State outlines (US Census cartographic boundaries), used to lock a search to one state.
CREATE TABLE IF NOT EXISTS states (
  stusps text PRIMARY KEY,
  name   text NOT NULL,
  geom   geometry(MultiPolygon, 4326) NOT NULL
);
CREATE INDEX IF NOT EXISTS states_geom_idx ON states USING gist (geom);

-- One row per physical storefront, merged across sources.
CREATE TABLE IF NOT EXISTS stores (
  id         serial PRIMARY KEY,
  name       text NOT NULL,
  address    text,
  city       text,
  state      text,            -- USPS code, e.g. OK
  zip        text,
  phone      text,
  geom       geometry(Point, 4326) NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS stores_geom_idx ON stores USING gist (geom);

-- How each source lists a store. Several sources can point at one store.
CREATE TABLE IF NOT EXISTS store_sources (
  source              text NOT NULL,          -- weedmaps, leafly, ...
  source_store_id     text NOT NULL,
  store_id            int  NOT NULL REFERENCES stores(id) ON DELETE CASCADE,
  slug                text,
  name                text,
  address             text,
  city                text,
  state               text,
  zip                 text,
  phone               text,
  lat                 double precision,
  lon                 double precision,
  menu_url            text,
  has_menu            boolean,
  taxes_included_flag boolean,                -- what the source's API flag says
  says_out_the_door   boolean,                -- store's own text says prices include tax
  raw                 jsonb,
  fetched_at          timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (source, source_store_id)
);
CREATE INDEX IF NOT EXISTS store_sources_store_idx ON store_sources (store_id);

-- Data problems found while merging (renamed stores, bad map pins, ...).
CREATE TABLE IF NOT EXISTS store_flags (
  store_id int  NOT NULL REFERENCES stores(id) ON DELETE CASCADE,
  flag     text NOT NULL,
  PRIMARY KEY (store_id, flag)
);

CREATE TABLE IF NOT EXISTS menu_items (
  id                bigserial PRIMARY KEY,
  source            text NOT NULL,
  source_item_id    text NOT NULL,
  store_id          int  NOT NULL REFERENCES stores(id) ON DELETE CASCADE,
  name              text NOT NULL,
  brand             text,
  product_type      text,     -- Flower, Concentrates, Vape Pens, Edibles, ...
  subtype           text,     -- Rosin, Badder, Gummies, ...
  strain_type       text,
  thc               numeric,
  thc_unit          text,
  thc_mg            numeric,
  item_url          text,
  source_updated_at timestamptz,
  fetched_at        timestamptz NOT NULL DEFAULT now(),
  UNIQUE (source, source_item_id)
);
CREATE INDEX IF NOT EXISTS menu_items_store_idx ON menu_items (store_id);
CREATE INDEX IF NOT EXISTS menu_items_type_idx ON menu_items (product_type);

-- One row per size/price option of a menu item (1 g, 1/8 oz, ...).
CREATE TABLE IF NOT EXISTS prices (
  menu_item_id        bigint  NOT NULL REFERENCES menu_items(id) ON DELETE CASCADE,
  tier                int     NOT NULL,
  price               numeric NOT NULL,
  original_price      numeric,
  on_sale             boolean,
  label               text,
  weight_g            numeric,
  weight_source       text,
  price_per_g         numeric,
  price_per_100mg_thc numeric,
  flags               text[]  NOT NULL DEFAULT '{}',
  PRIMARY KEY (menu_item_id, tier)
);
CREATE INDEX IF NOT EXISTS prices_ppg_idx ON prices (price_per_g);
CREATE INDEX IF NOT EXISTS prices_weight_idx ON prices (weight_g);

-- ---------------------------------------------------------------------------
-- Added later. Every statement here is safe to run again on an existing
-- database: `npm run migrate` runs this whole file.
-- ---------------------------------------------------------------------------

-- Store hours. hours = {"sun": [[openMin, closeMin]], ...} in the store's local time,
-- minutes after midnight. A close past 1440 means the store closes after midnight.
-- An empty list means closed that day. NULL means no source gave hours.
ALTER TABLE stores        ADD COLUMN IF NOT EXISTS hours        jsonb;
ALTER TABLE stores        ADD COLUMN IF NOT EXISTS timezone     text;
ALTER TABLE stores        ADD COLUMN IF NOT EXISTS license_type text;   -- medical, recreational, hybrid (what the source says)
ALTER TABLE store_sources ADD COLUMN IF NOT EXISTS hours        jsonb;
ALTER TABLE store_sources ADD COLUMN IF NOT EXISTS timezone     text;
ALTER TABLE store_sources ADD COLUMN IF NOT EXISTS license_type text;

-- When this source's menu for the store was last replaced, and whether the last
-- refresh was kept back (failed, empty or much smaller than before).
ALTER TABLE store_sources ADD COLUMN IF NOT EXISTS menu_fetched_at timestamptz;
ALTER TABLE store_sources ADD COLUMN IF NOT EXISTS menu_status     text;   -- fresh, kept
ALTER TABLE store_sources ADD COLUMN IF NOT EXISTS menu_note       text;   -- why the last refresh was kept back

-- Product details used by the filters.
ALTER TABLE menu_items ADD COLUMN IF NOT EXISTS form     text;     -- concentrate or vape type: Rosin, Live Resin, Cartridge, ...
ALTER TABLE menu_items ADD COLUMN IF NOT EXISTS infused  boolean;  -- flower or pre-roll with added concentrate
ALTER TABLE menu_items ADD COLUMN IF NOT EXISTS cbd      numeric;
ALTER TABLE menu_items ADD COLUMN IF NOT EXISTS cbd_unit text;
CREATE INDEX IF NOT EXISTS menu_items_form_idx ON menu_items (form);

-- Who the item is sold to, as the source says: medical or recreational. Stores that sell both
-- list the same product twice on Weedmaps, once per license, sometimes at different prices.
ALTER TABLE menu_items ADD COLUMN IF NOT EXISTS license_type text;
CREATE INDEX IF NOT EXISTS menu_items_license_idx ON menu_items (license_type);

-- Data problems found by comparing prices with each other (recomputed after every ingest).
ALTER TABLE prices ADD COLUMN IF NOT EXISTS auto_flags text[] NOT NULL DEFAULT '{}';

-- Every price a menu item has had. A row is added only when the price changes.
CREATE TABLE IF NOT EXISTS price_history (
  source         text        NOT NULL,
  source_item_id text        NOT NULL,
  tier           int         NOT NULL,
  weight_g       numeric,
  price          numeric     NOT NULL,
  original_price numeric,
  on_sale        boolean,
  observed_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS price_history_item_idx ON price_history (source, source_item_id, tier, observed_at DESC);

-- Store details used by the filters and tags: state license number, services the store
-- offers (storefront, pickup, delivery), paid placement as the source labels it, website.
ALTER TABLE stores        ADD COLUMN IF NOT EXISTS license_number text;
ALTER TABLE stores        ADD COLUMN IF NOT EXISTS services       text[];
ALTER TABLE store_sources ADD COLUMN IF NOT EXISTS license_number text;
ALTER TABLE store_sources ADD COLUMN IF NOT EXISTS services       text[];
ALTER TABLE store_sources ADD COLUMN IF NOT EXISTS paid_placement text;   -- e.g. "Weedmaps listing_plus", "Leafly sponsored"
ALTER TABLE store_sources ADD COLUMN IF NOT EXISTS website        text;
-- Set every time a refresh sees the listing. missing_count counts refreshes of the same area in
-- a row that didn't list the store, for the "closed" event.
ALTER TABLE store_sources ADD COLUMN IF NOT EXISTS last_seen_at   timestamptz;
ALTER TABLE store_sources ADD COLUMN IF NOT EXISTS missing_count  int NOT NULL DEFAULT 0;

-- Menu items are kept when they drop off a menu: removed_at is set instead of deleting the row,
-- so their ids, price history and user reports survive.
ALTER TABLE menu_items ADD COLUMN IF NOT EXISTS removed_at    timestamptz;
ALTER TABLE menu_items ADD COLUMN IF NOT EXISTS first_seen_at timestamptz NOT NULL DEFAULT now();
-- Product matching: the master key (brand + product + type, plus dose for edibles), the source's
-- own catalog product id, the product photo, and the product name split into parts.
ALTER TABLE menu_items ADD COLUMN IF NOT EXISTS product_key   text;
ALTER TABLE menu_items ADD COLUMN IF NOT EXISTS catalog_id    text;
ALTER TABLE menu_items ADD COLUMN IF NOT EXISTS image_url     text;
ALTER TABLE menu_items ADD COLUMN IF NOT EXISTS name_parts    jsonb;   -- {brand, product, category, weightG, confidence}
ALTER TABLE menu_items ADD COLUMN IF NOT EXISTS strain_source text;    -- where strain_type came from: genetics tag, name
ALTER TABLE menu_items ADD COLUMN IF NOT EXISTS thca          numeric; -- % when the source lists THCa separately
ALTER TABLE menu_items ADD COLUMN IF NOT EXISTS terpenes      jsonb;   -- [{name, value, unit}] when the source lists them
ALTER TABLE menu_items ADD COLUMN IF NOT EXISTS deal_title    text;    -- the item's own deal text, when the source gives one
ALTER TABLE menu_items ADD COLUMN IF NOT EXISTS pack_count    int;     -- pieces in a multipack ("5pk 0.5g")
CREATE INDEX IF NOT EXISTS menu_items_key_idx     ON menu_items (product_key);
CREATE INDEX IF NOT EXISTS menu_items_catalog_idx ON menu_items (catalog_id);
CREATE INDEX IF NOT EXISTS menu_items_image_idx   ON menu_items (image_url);
CREATE INDEX IF NOT EXISTS menu_items_live_idx    ON menu_items (store_id) WHERE removed_at IS NULL;
CREATE EXTENSION IF NOT EXISTS pg_trgm;
CREATE INDEX IF NOT EXISTS menu_items_key_trgm_idx  ON menu_items USING gin (product_key gin_trgm_ops);
CREATE INDEX IF NOT EXISTS menu_items_name_trgm_idx ON menu_items USING gin (name gin_trgm_ops);

-- Two product keys that are the same product, merged by hand on the Products screen.
CREATE TABLE IF NOT EXISTS product_merges (
  from_key  text PRIMARY KEY,
  to_key    text NOT NULL,
  merged_at timestamptz NOT NULL DEFAULT now()
);

-- Deals a store posts: from the source's deal fields, or read out of the store's own announcement
-- text. kind: sale, bundle, bogo, pct_off, dollar_off, loyalty. eligibility: who the deal is for.
CREATE TABLE IF NOT EXISTS store_deals (
  source         text NOT NULL,
  source_deal_id text NOT NULL,
  store_id       int  NOT NULL REFERENCES stores(id) ON DELETE CASCADE,
  title          text NOT NULL,
  discount_label text,
  kind           text,
  pct            numeric,
  amount         numeric,
  eligibility    text[] NOT NULL DEFAULT '{}',   -- veteran, senior, first_time, industry, student
  weekdays       int[]  NOT NULL DEFAULT '{}',   -- recurring deal days, 0 = Sunday
  ends_at        timestamptz,
  fetched_at     timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (source, source_deal_id)
);
CREATE INDEX IF NOT EXISTS store_deals_store_idx ON store_deals (store_id);

-- One compact copy of each store's full menu per day.
CREATE TABLE IF NOT EXISTS menu_snapshots (
  store_id int  NOT NULL REFERENCES stores(id) ON DELETE CASCADE,
  source   text NOT NULL,
  day      date NOT NULL,
  items    jsonb NOT NULL,   -- [[source_item_id, name, brand, product_type, [[weight_g, price, original_price], ...]], ...]
  taken_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (store_id, source, day)
);

-- Store opened, closed, renamed and license-changed (possible new owner) events.
CREATE TABLE IF NOT EXISTS store_events (
  id       serial PRIMARY KEY,
  store_id int  NOT NULL REFERENCES stores(id) ON DELETE CASCADE,
  source   text,
  kind     text NOT NULL,     -- opened, closed, reopened, renamed, license_changed
  detail   text,
  at       timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS store_events_store_idx ON store_events (store_id, at DESC);

-- One row per ingest run, with what failed.
CREATE TABLE IF NOT EXISTS ingest_runs (
  id            serial PRIMARY KEY,
  source        text NOT NULL,
  args          jsonb NOT NULL DEFAULT '{}',
  trigger       text NOT NULL DEFAULT 'manual',   -- manual, schedule, cli
  started_at    timestamptz NOT NULL DEFAULT now(),
  finished_at   timestamptz,
  status        text NOT NULL DEFAULT 'running',  -- running, ok, partial, failed
  stores_total  int NOT NULL DEFAULT 0,
  stores_ok     int NOT NULL DEFAULT 0,
  stores_kept   int NOT NULL DEFAULT 0,           -- last menu kept back
  stores_failed int NOT NULL DEFAULT 0,
  items         int NOT NULL DEFAULT 0,
  failures      jsonb NOT NULL DEFAULT '[]',      -- [{store, error}]
  log           text NOT NULL DEFAULT ''
);

-- Areas the scheduled refresh keeps up to date (what `npm run ingest` was given).
CREATE TABLE IF NOT EXISTS refresh_areas (
  id          serial PRIMARY KEY,
  source      text NOT NULL,      -- weedmaps, leafly
  args        jsonb NOT NULL,     -- {"bbox": "..."} or {"state": "...", "towns": "..."}
  every_hours numeric NOT NULL DEFAULT 24,
  enabled     boolean NOT NULL DEFAULT true,
  last_run_at timestamptz,
  UNIQUE (source, args)
);

-- "Report this price" and user-entered prices. A user price (kind user_price) replaces the menu
-- price in searches while it is newer than the menu and less than 14 days old, unless rejected.
CREATE TABLE IF NOT EXISTS price_reports (
  id             serial PRIMARY KEY,
  menu_item_id   bigint REFERENCES menu_items(id) ON DELETE CASCADE,
  tier           int,
  store_id       int REFERENCES stores(id) ON DELETE CASCADE,
  kind           text NOT NULL,   -- wrong_price, wrong_size, not_in_stock, other, user_price
  reported_price numeric,
  note           text,
  photo          bytea,
  photo_type     text,
  status         text NOT NULL DEFAULT 'open',   -- open, accepted, rejected
  created_at     timestamptz NOT NULL DEFAULT now(),
  reviewed_at    timestamptz,
  review_note    text
);
CREATE INDEX IF NOT EXISTS price_reports_item_idx ON price_reports (menu_item_id, tier, created_at DESC);
CREATE TABLE IF NOT EXISTS price_report_log (
  report_id int NOT NULL REFERENCES price_reports(id) ON DELETE CASCADE,
  at        timestamptz NOT NULL DEFAULT now(),
  action    text NOT NULL,       -- created, accepted, rejected, reopened
  note      text
);
-- The menu price when the report was made: an accepted report hides the price only while the
-- menu still shows that price.
ALTER TABLE price_reports ADD COLUMN IF NOT EXISTS menu_price numeric;
-- Set when an accepted report says this price is wrong; searches skip it.
ALTER TABLE prices ADD COLUMN IF NOT EXISTS hidden_by_report int;

-- Saved searches, and the alerts they raise after each refresh.
CREATE TABLE IF NOT EXISTS saved_searches (
  id              serial PRIMARY KEY,
  name            text NOT NULL,
  query           jsonb NOT NULL,   -- the search request
  alert           text,             -- null, new_low, drop, new_match, follow_cheapest
  drop_pct        numeric,          -- "drop": alert when the best price falls by at least this percent
  digest          text,             -- null, daily, weekly
  last_best       numeric,
  last_best_label text,
  seen_keys       text[] NOT NULL DEFAULT '{}',
  created_at      timestamptz NOT NULL DEFAULT now(),
  checked_at      timestamptz,
  digest_sent_at  timestamptz
);
CREATE TABLE IF NOT EXISTS alerts (
  id              serial PRIMARY KEY,
  saved_search_id int REFERENCES saved_searches(id) ON DELETE CASCADE,
  kind            text NOT NULL,
  title           text NOT NULL,
  body            text,
  data            jsonb,
  created_at      timestamptz NOT NULL DEFAULT now(),
  read_at         timestamptz,
  sent_at         timestamptz       -- no longer used (was: pushed to Telegram)
);

-- Tax layers in percent. A row with city '' applies statewide; a row with a city applies there.
-- applies_to: all, medical or recreational. Edited on the Settings screen.
CREATE TABLE IF NOT EXISTS tax_rates (
  state      text NOT NULL,
  city       text NOT NULL DEFAULT '',
  layer      text NOT NULL,   -- state_sales, cannabis_excise, county_sales, city_sales
  applies_to text NOT NULL DEFAULT 'all',
  rate       numeric NOT NULL,
  note       text,
  PRIMARY KEY (state, city, layer, applies_to)
);
-- Oklahoma: 4.5% state sales tax and the 7% medical marijuana excise tax. Local sales tax varies
-- by city and county, so it is left for the Settings screen.
-- Oklahoma has no recreational program, so the excise applies to every sale there (some menus
-- still label items "recreational").
INSERT INTO tax_rates (state, city, layer, applies_to, rate, note) VALUES
  ('OK', '', 'state_sales', 'all', 4.5, 'Oklahoma state sales tax'),
  ('OK', '', 'cannabis_excise', 'all', 7, 'Oklahoma medical marijuana excise tax')
ON CONFLICT DO NOTHING;
-- Databases seeded before that: move the excise from "medical only" to every sale.
DELETE FROM tax_rates WHERE state = 'OK' AND city = '' AND layer = 'cannabis_excise' AND applies_to = 'medical'
   AND note = 'Oklahoma medical marijuana excise tax'
   AND EXISTS (SELECT 1 FROM tax_rates t WHERE t.state = 'OK' AND t.city = '' AND t.layer = 'cannabis_excise' AND t.applies_to = 'all');
UPDATE tax_rates SET applies_to = 'all'
 WHERE state = 'OK' AND city = '' AND layer = 'cannabis_excise' AND applies_to = 'medical'
   AND note = 'Oklahoma medical marijuana excise tax';

-- Key/value settings shared by every screen (the refresh schedule switch, ...).
CREATE TABLE IF NOT EXISTS app_settings (
  key   text PRIMARY KEY,
  value jsonb NOT NULL
);
-- The Telegram bot was removed; drop its token and chat if one was saved.
DELETE FROM app_settings WHERE key IN ('telegramToken', 'telegramChatId', 'botSearchId', 'digestHour');

-- State license records, looked up by license number (OMMA Verify for Oklahoma). One row per license;
-- found = false when the state's lookup has no such license.
CREATE TABLE IF NOT EXISTS licenses (
  license_number text PRIMARY KEY,
  state          text NOT NULL,          -- USPS code
  found          boolean NOT NULL DEFAULT true,
  license_type   text,                   -- Dispensary, ...
  status         text,                   -- Active, Expired, Suspended, Cancelled, Active - Renewal Pending, ...
  legal_name     text,
  trade_name     text,
  address        text,
  phone          text,
  hours          text,
  expires_on     date,
  checked_at     timestamptz NOT NULL DEFAULT now()
);

-- What each store's own website runs its menu on (the "websites" refresh), and the Dutchie store or
-- storefront page potHole found there.
CREATE TABLE IF NOT EXISTS store_websites (
  store_id        int PRIMARY KEY REFERENCES stores(id) ON DELETE CASCADE,
  url             text NOT NULL,
  platform        text NOT NULL,          -- Dutchie embed, Buddy (Dutchie), Jane, WordPress, none found, unreachable, ...
  dutchie_id      text,                   -- the Dutchie store the site names, or the nearby Dutchie match
  storefront_url  text,                   -- the site's own page that lists products, when it has one
  note            text,
  checked_at      timestamptz NOT NULL DEFAULT now()
);

-- New refresh areas come back every 12 hours (Joseph, 2026-10-17).
ALTER TABLE refresh_areas ALTER COLUMN every_hours SET DEFAULT 12;

-- Each person's own saved searches and alerts (2026-10-17, several people share one server): the private
-- profile id their phone or browser sends (x-pothole-profile). NULL rows are from before profiles.
ALTER TABLE saved_searches ADD COLUMN IF NOT EXISTS profile_id text;
CREATE INDEX IF NOT EXISTS saved_searches_profile_idx ON saved_searches (profile_id);
ALTER TABLE price_reports ADD COLUMN IF NOT EXISTS profile_id text;

-- Each profile's trip cart, so it's the same on every device that uses the profile's code ("Send to phone").
-- The devices keep their own copy too; the newest change wins.
CREATE TABLE IF NOT EXISTS carts (
  profile_id text PRIMARY KEY,
  items      jsonb NOT NULL DEFAULT '[]',
  updated_at timestamptz NOT NULL DEFAULT now()
);

-- Street cameras from OpenStreetMap (the map's camera layer), fetched per 0.25-degree square and kept a week.
CREATE TABLE IF NOT EXISTS camera_cells (
  cell       text PRIMARY KEY,          -- "lat:lon" of the square's south-west corner, in quarter degrees
  cameras    jsonb NOT NULL,
  fetched_at timestamptz NOT NULL DEFAULT now()
);

-- Refreshes run in their own process (PLAN-SCALE.md 1a). "Refresh now" and "Load stores and menus here" mark the
-- area, and whichever process runs the refreshes takes marked areas first, in the order they were asked for.
ALTER TABLE refresh_areas ADD COLUMN IF NOT EXISTS requested_at timestamptz;
-- Each process that runs refreshes checks in here, so the Data screen can say whether one is running and its last error.
CREATE TABLE IF NOT EXISTS refresh_workers (
  id         text PRIMARY KEY,
  seen_at    timestamptz NOT NULL DEFAULT now(),
  last_error text
);

-- Refresh tiers (PLAN-SCALE.md 1c; Joseph, 2026-10-17). Each area's state, and when each state was last searched.
ALTER TABLE refresh_areas ADD COLUMN IF NOT EXISTS state text;
CREATE TABLE IF NOT EXISTS state_use (
  stusps       text PRIMARY KEY,
  last_used_at timestamptz NOT NULL DEFAULT now()
);
-- How often each refresh area comes due:
-- - in Joseph's states (the coreStates setting; Oklahoma, Missouri and Michigan) every every_hours (12), or every 24 hours
--   when the last scheduled pass took longer than that ("if it takes longer than 12 hours ... every 24 hours"). A source
--   runs one area at a time, so the rule counts the source's passes over all of Joseph's states together (Dutchie: about
--   10 of every 12 hours for the three, which left the rest of the country almost no Dutchie time);
-- - elsewhere weekly while someone has searched the state in the last two weeks, else every two weeks ("the states that
--   don't have any access in it like every two weeks").
-- `recent`: searched in the last hour, so a due area someone is using goes before other due areas.
CREATE OR REPLACE VIEW refresh_schedule AS
SELECT a.id, x.core, x.used, x.recent,
       (CASE WHEN x.core THEN CASE WHEN a.every_hours < 24 AND GREATEST(x.last_pass_hours, x.source_pass_hours) > a.every_hours
                                   THEN 24 ELSE a.every_hours END
             ELSE greatest(a.every_hours, 168) * CASE WHEN x.used THEN 1 ELSE 2 END END)::numeric AS hours
  FROM refresh_areas a
  CROSS JOIN LATERAL (
    SELECT COALESCE(a.state IN (SELECT jsonb_array_elements_text(COALESCE(
                      (SELECT value FROM app_settings WHERE key = 'coreStates'), '["OK", "MO", "MI"]'::jsonb))), false) AS core,
           EXISTS (SELECT 1 FROM state_use u WHERE u.stusps = a.state AND u.last_used_at > now() - interval '14 days') AS used,
           EXISTS (SELECT 1 FROM state_use u WHERE u.stusps = a.state AND u.last_used_at > now() - interval '1 hour') AS recent,
           (SELECT extract(epoch FROM r.finished_at - r.started_at) / 3600 FROM ingest_runs r
             WHERE r.source = a.source AND r.args = a.args AND r.trigger = 'schedule' AND r.status IN ('ok', 'partial')
             ORDER BY r.id DESC LIMIT 1) AS last_pass_hours,
           -- The source's latest pass over each of Joseph's states, added up.
           (SELECT sum(h) FROM (
              SELECT (SELECT extract(epoch FROM r.finished_at - r.started_at) / 3600 FROM ingest_runs r
                       WHERE r.source = b.source AND r.args = b.args AND r.status IN ('ok', 'partial')
                       ORDER BY r.id DESC LIMIT 1) AS h
                FROM refresh_areas b
               WHERE b.source = a.source AND b.enabled AND b.state IN (SELECT jsonb_array_elements_text(COALESCE(
                       (SELECT value FROM app_settings WHERE key = 'coreStates'), '["OK", "MO", "MI"]'::jsonb)))) y)
             AS source_pass_hours
  ) x;

-- When a refresh last finished this store from this source (details, deals and menu, with no failed menu fetch), by any
-- area. A refresh skips stores another area just got (Joseph, 2026-10-17: "as soon as something has already been got
-- then no need to get it again"); src/ingest/run.ts gotRecently.
ALTER TABLE store_sources ADD COLUMN IF NOT EXISTS got_at timestamptz;

-- A deal's full text when the source gives more than a title (Weedmaps' deal text), for the Store deals list.
ALTER TABLE store_deals ADD COLUMN IF NOT EXISTS detail text;

-- A refresh source resting after its site refused potHole (PLAN-SCALE.md 2e): the scheduler leaves its areas until then.
CREATE TABLE IF NOT EXISTS source_pauses (
  source text PRIMARY KEY,
  until  timestamptz NOT NULL,
  reason text NOT NULL
);

-- Random accuracy checks (PLAN-SCALE.md step 4, src/server/accuracy.ts). kind 'store': a store's menu against a fresh
-- copy from its source, per size: matched, missing (potHole lists it, the source no longer does), extra (the source
-- lists it, potHole doesn't), price_diff, and changed (changed at the source after potHole's copy, not counted).
-- kind 'town': the stores Weedmaps lists around a town against potHole's.
CREATE TABLE IF NOT EXISTS accuracy_checks (
  id         bigserial PRIMARY KEY,
  checked_at timestamptz NOT NULL DEFAULT now(),
  kind       text NOT NULL,
  source     text NOT NULL,
  store_id   int REFERENCES stores(id) ON DELETE SET NULL,
  label      text NOT NULL,
  matched    int NOT NULL,
  missing    int NOT NULL,
  extra      int NOT NULL,
  price_diff int NOT NULL,
  changed    int NOT NULL,
  score      numeric,
  samples    jsonb NOT NULL DEFAULT '{}'
);
CREATE INDEX IF NOT EXISTS accuracy_checks_at_idx ON accuracy_checks (checked_at DESC);

-- Old time zone names to current ones (canonicalZone() in src/lib/hours.ts does it on save). Postgres 18's image
-- doesn't know "US/Eastern" and the like, which broke the Reports screen (2026-10-19).
WITH z(old, cur) AS (VALUES ('US/Eastern', 'America/New_York'), ('US/Central', 'America/Chicago'),
  ('US/Mountain', 'America/Denver'), ('US/Pacific', 'America/Los_Angeles'), ('US/Alaska', 'America/Anchorage'),
  ('US/Hawaii', 'Pacific/Honolulu'), ('US/Arizona', 'America/Phoenix'), ('US/Michigan', 'America/Detroit'),
  ('US/East-Indiana', 'America/Indiana/Indianapolis'), ('US/Indiana-Starke', 'America/Indiana/Knox'),
  ('US/Aleutian', 'America/Adak'), ('US/Samoa', 'Pacific/Pago_Pago'))
UPDATE store_sources s SET timezone = z.cur FROM z WHERE s.timezone = z.old;
WITH z(old, cur) AS (VALUES ('US/Eastern', 'America/New_York'), ('US/Central', 'America/Chicago'),
  ('US/Mountain', 'America/Denver'), ('US/Pacific', 'America/Los_Angeles'), ('US/Alaska', 'America/Anchorage'),
  ('US/Hawaii', 'Pacific/Honolulu'), ('US/Arizona', 'America/Phoenix'), ('US/Michigan', 'America/Detroit'),
  ('US/East-Indiana', 'America/Indiana/Indianapolis'), ('US/Indiana-Starke', 'America/Indiana/Knox'),
  ('US/Aleutian', 'America/Adak'), ('US/Samoa', 'Pacific/Pago_Pago'))
UPDATE stores s SET timezone = z.cur FROM z WHERE s.timezone = z.old;

-- Item filters worked out from what the menus say (FEATURES.md, 2026-10-18; Joseph: "make them all").
-- The kind of a deal from its title, the same rules as classifyDeal() in src/lib/deals.ts.
CREATE OR REPLACE FUNCTION deal_kind_of(t text) RETURNS text LANGUAGE sql IMMUTABLE AS $$
  SELECT CASE
    WHEN t IS NULL OR btrim(t) = '' THEN NULL
    WHEN t ~* '\m(bogo|b[0-9]+g[0-9]+|2\s*for\s*1)\M' OR t ~* '\mbuy\s+(one|[0-9]+)\s*,?\s*get\s+(one|[0-9]+)' THEN 'bogo'
    WHEN t ~* '[0-9]+(\.[0-9]+)?\s*(g|grams?|oz|ct|pk|pack)?\s*(/|for)\s*\$\s*[0-9]+' OR t ~* '\m[0-9]+\s*for\s*[0-9]+'
      OR t ~* 'bundle|mix\s*(and|&|n)\s*match' THEN 'bundle'
    WHEN t ~* '[0-9]{1,2}(\.[0-9]+)?\s*%\s*off|percent\s*off' THEN 'pct_off'
    WHEN t ~* '\$\s*[0-9]+(\.[0-9]{1,2})?\s*off' THEN 'dollar_off'
    WHEN t ~* '\m(loyalty|points|rewards?|punch\s*card)\M' THEN 'loyalty'
    ELSE 'sale' END
$$;
-- The kind of flower, from the stores' own labels: the source's subtype (Weedmaps: Buds, Smalls, Ground, Infused Flower)
-- and shake or trim in the name. NULL for other product types.
CREATE OR REPLACE FUNCTION flower_kind_of(product_type text, subtype text, name text, infused boolean)
RETURNS text LANGUAGE sql IMMUTABLE AS $$
  SELECT CASE
    WHEN product_type IS DISTINCT FROM 'Flower' THEN NULL
    WHEN name ~* '\m(shake|trim)\M' OR subtype ~* 'shake|trim' THEN 'Shake'
    WHEN subtype ~* 'ground' OR name ~* '\mground\M' THEN 'Ground'
    WHEN subtype ~* 'small' OR name ~* '\msmalls\M' THEN 'Smalls'
    WHEN infused IS TRUE OR subtype ~* 'infused' THEN 'Infused'
    WHEN subtype ~* 'bud' THEN 'Buds'
    ELSE 'Flower' END
$$;
-- The shelf a store puts in an item's name ("Exotic", "Top Shelf", "Mids", ...); NULL when the name doesn't say one.
CREATE OR REPLACE FUNCTION tier_of(name text) RETURNS text LANGUAGE sql IMMUTABLE AS $$
  SELECT CASE
    WHEN name ~* '\mtop[\s-]*shelf\M' THEN 'Top shelf'
    WHEN name ~* '\mmid[\s-]*shelf\M' THEN 'Mid shelf'
    WHEN name ~* '\mexotics?\M' THEN 'Exotic'
    WHEN name ~* '\mpremium\M' THEN 'Premium'
    WHEN name ~* '\mreserve\M' THEN 'Reserve'
    WHEN name ~* '\mvip\M' THEN 'VIP'
    WHEN name ~* '\mmids\M' THEN 'Mids'
    WHEN name ~* '\mcraft\M' THEN 'Craft'
    WHEN name ~* '\mvalue\M' THEN 'Value'
    END
$$;

-- How many of a size the store has, when the source says (Dutchie's POS count; NULL otherwise).
ALTER TABLE prices ADD COLUMN IF NOT EXISTS stock int;

-- What's holding new refreshes back (the 24-hour backup waiting for the running ones to finish), for the Data screen.
ALTER TABLE refresh_workers ADD COLUMN IF NOT EXISTS held text;

-- The trip's bill (PLAN-BILLS.md; Joseph, 2026-10-18). What the receipt said at each store on the current trip, kept with
-- the cart; and finished trips, per profile, with their bill and receipt photos.
ALTER TABLE carts ADD COLUMN IF NOT EXISTS paid jsonb NOT NULL DEFAULT '{}';
CREATE TABLE IF NOT EXISTS trips (
  id          bigserial PRIMARY KEY,
  profile_id  text NOT NULL,
  finished_at timestamptz NOT NULL DEFAULT now(),
  bill        jsonb NOT NULL,   -- src/lib/bill.ts TripBill: per store subtotal, tax, total, paid, savings
  items       jsonb NOT NULL,   -- the cart's items when the trip was finished
  total       numeric NOT NULL,
  paid        numeric,
  saved       numeric NOT NULL DEFAULT 0,
  photo_key   text NOT NULL DEFAULT md5(random()::text)   -- in receipt photo links, which can't send the profile
);
CREATE INDEX IF NOT EXISTS trips_profile_idx ON trips (profile_id, finished_at DESC);
CREATE TABLE IF NOT EXISTS trip_photos (
  trip_id    bigint NOT NULL REFERENCES trips(id) ON DELETE CASCADE,
  store_id   int NOT NULL,
  photo      bytea NOT NULL,
  photo_type text NOT NULL,
  added_at   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (trip_id, store_id)
);

-- Suspected Flock cameras from Flock Finder (WiGLE WiFi sightings; src/server/suspected-cameras.ts), US only.
CREATE TABLE IF NOT EXISTS suspected_cameras (
  id         text PRIMARY KEY,   -- the network's MAC address (netid)
  lat        float8 NOT NULL,
  lon        float8 NOT NULL,
  confidence text,               -- ssid_correlated or oui_only
  ssid       text,
  last_seen  timestamptz,
  loaded_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS suspected_cameras_latlon_idx ON suspected_cameras (lat, lon);

-- Areas kept on the phone for when minime and the internet are out of reach (PLAN-NO-NODE.md "Phone backup", items 3
-- and 7; Joseph, 2026-10-18). Only the phone fills these (/api/offline/import): the area, and minime's drive times from
-- every store, and from points about 3 miles apart, to every store in it.
CREATE TABLE IF NOT EXISTS offline_areas (
  id            serial PRIMARY KEY,
  name          text NOT NULL,
  area          jsonb NOT NULL,      -- the search area's GeoJSON geometry
  store_ids     int[] NOT NULL,
  items         int NOT NULL,
  bytes         int NOT NULL,
  downloaded_at timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE IF NOT EXISTS offline_drive (
  area_id    int NOT NULL REFERENCES offline_areas(id) ON DELETE CASCADE,
  from_lat   float8 NOT NULL,
  from_lon   float8 NOT NULL,
  to_store   int NOT NULL,
  sec        float8 NOT NULL,
  miles      float8 NOT NULL
);
CREATE INDEX IF NOT EXISTS offline_drive_to_idx ON offline_drive (to_store);

-- Price trend (FEATURES.md, 2026-10-19; Joseph: "Number three first"). Each day, how the prices of the same items moved:
-- only prices that existed the whole day count (a store's own changes, not new stores or states being loaded), each
-- item's change as a log ratio, averaged over every such price, so the index chains from day to day. Built by the worker
-- (src/server/price-index.ts); state 'US' is the whole country and category 'All' every category.
CREATE OR REPLACE FUNCTION index_category_of(t text) RETURNS text LANGUAGE sql IMMUTABLE AS $$
  SELECT CASE
    WHEN t = 'Flower' THEN 'Flower'
    WHEN t IN ('Pre-rolls', 'Infused Pre-rolls') THEN 'Pre-rolls'
    WHEN t = 'Vape Pens' THEN 'Vapes'
    WHEN t IN ('Concentrates', 'Solventless') THEN 'Concentrates'
    WHEN t IN ('Edibles', 'Drinks') THEN 'Edibles' END
$$;
CREATE TABLE IF NOT EXISTS price_index (
  day       date   NOT NULL,   -- Central time
  state     text   NOT NULL,
  category  text   NOT NULL,
  items     int    NOT NULL,   -- prices that existed the whole day
  up        int    NOT NULL,
  down      int    NOT NULL,
  log_paid  float8 NOT NULL,   -- average log change of the price paid (sale prices count)
  log_shelf float8 NOT NULL,   -- the same for the regular price (sales left out)
  PRIMARY KEY (state, category, day)
);

-- Other people's published medians, to check potHole's against: WeedBuddy's open dataset (CC BY 4.0), monthly.
CREATE TABLE IF NOT EXISTS outside_medians (
  source    text    NOT NULL,
  as_of     date    NOT NULL,
  state     text    NOT NULL,
  city      text    NOT NULL DEFAULT '',   -- '' for the whole state
  size      text    NOT NULL,              -- '3.5 g', '28 g'
  median    numeric NOT NULL,
  sample    int,
  loaded_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (source, state, city, size)
);

-- Slow reports kept for the Reports screen (src/server/report-cache.ts), rebuilt in the background when old.
CREATE TABLE IF NOT EXISTS report_cache (
  key      text PRIMARY KEY,
  body     jsonb NOT NULL,
  built_at timestamptz NOT NULL DEFAULT now()
);

-- Multipacks too cheap for the whole pack are one piece's price (packTier() in src/lib/products.ts, 2026-10-19). Prices
-- saved before then: back to one piece's weight. The next refresh writes them the same way.
UPDATE prices SET weight_g = (substring(weight_source FROM ' × ([0-9.]+) g\)'))::numeric,
       price_per_g = price / (substring(weight_source FROM ' × ([0-9.]+) g\)'))::numeric,
       weight_source = 'one piece of a ' || substring(weight_source FROM '\(([0-9]+) ×') || '-pack (too cheap for the whole pack)'
 WHERE weight_source LIKE 'multipack in name (%' AND weight_g > 0 AND price / weight_g < 0.3;

-- A whole-US refresh (Joseph, 2026-10-20: "start the whole us refresh"): every area marked runs once more, fetching each
-- store fresh even if a scheduled pass got it this week. It runs after Joseph's states' due refreshes and after anyone's
-- "Load stores and menus here", so neither waits days behind it (src/server/scheduler.ts). Cleared as each area finishes.
ALTER TABLE refresh_areas ADD COLUMN IF NOT EXISTS pass_requested_at timestamptz;

# Plan: cannabis bill tracking

Joseph, 2026-10-18: "Bill tracking ... lets plan it out". On 2026-10-15 he'd said no bill tracking was needed; this
replaces that. Nothing is built yet.

## What it would do

- **Find the bills:** in every state with a program, find the bills that could change it: purchase or possession
  limits, taxes, the medical program, adult-use legalization, delivery, licensing, and hemp/THC rules that reach
  dispensaries.
- **Follow each one** through the legislature: introduced, in committee, passed one chamber, passed both, signed or
  vetoed, and the date it takes effect.
- **Show them in potHole:**
  - a **Bills** list on the Reports screen, by state, with status, the last action and its date, and a link to the
    bill;
  - a line under Size where a state's purchase limits are shown: "2 bills could change Missouri's limits", linking to
    them;
  - a notice when a bill in Oklahoma, Missouri or Michigan moves: it passes a chamber, is signed or vetoed, or takes
    effect.
- **Keep the limits table honest:** when a bill that changes limits becomes law, potHole flags that state's row in
  `src/lib/limits.ts` as "law changed on DATE, check the new limits". Updating the numbers stays a check by hand, since
  bill text is too varied to read automatically.

## Where the data comes from

| | LegiScan | Open States (Plural) |
|---|---|---|
| Coverage | All 50 states and Congress | All 50 states |
| Free tier | Yes. Its own pages say 10,000 queries a month (other sources say 30,000) | Yes; the rate limit isn't published |
| Key | Free account at legiscan.com, then an API key | Free account at open.pluralpolicy.com |
| Search by words | `getSearch` per state ("cannabis OR marijuana") | `/bills?q=` per state |
| Change detection | Each bill has a `change_hash`, so only changed bills are fetched again | `updated_since` |
| Weekly data dumps | Yes, per state per session | Yes, bulk downloads |

**Suggestion: LegiScan.** The change hash keeps the query count low and its documentation is clear.

**Query budget, roughly:**
- 40 states searched once a week is about 170 searches a month.
- Joseph's three states searched daily is about 90.
- Fetching changed bills again is a few hundred more.
- About 500 to 1,000 queries a month in all, well under the free 10,000.

## How it'd be built

- **Tables:**
  - `bills`: state, bill number, session, title, status, last action and date, URL, LegiScan id, `change_hash`, topics,
    and whether it touches limits;
  - `bill_events`: each status change, for the notices and a history.
- **Topics:** read from the bill's title and LegiScan's subjects with word rules (limit / possession / ounce → limits;
  tax; medical; adult-use / legalize; delivery; license; hemp / THC).
- **A worker job, `src/server/bills.ts`:**
  - weekly for every state with a program, daily for Joseph's three;
  - it stores the key like the others, in `.env` on minime (`LEGISCAN_API_KEY`), never in the repo;
  - it runs alongside the refreshes, since it's a different site.
- **Screens:** the Bills list on Reports; the line under Size; notices on the Search screen and the Data screen. The
  phone app shows minime's list (the phone doesn't fetch bills itself).

## Open questions for Joseph

1. LegiScan (suggested) or Open States?
2. Which states: every state with a program (suggested), or only Oklahoma, Missouri and Michigan?
3. Notices for bills moving in which states: just your three (suggested), or every state you've searched lately?

Once those are answered, Joseph makes the free account and gives the key (it goes into minime's `.env`, never into chat
history or the repo).

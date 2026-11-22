# potHole: what's waiting on Joseph

Written 2026-11-19, updated 2026-11-21. Nothing needs you right now; these are here so nothing is left hanging. HANDOFF.md has the history.

## 1. Push messages: dropped (your call, 2026-11-21)

You didn't want Firebase: Google now requires 2-step sign-in to use it, and every Android app's background push goes
through it, so there's no way around that. Phones stay on what they do today: a check every minute while the app is
open, and about every 15 minutes in the background. The app and server pieces stay in the repo, unused
(`rs/android/app/src/push`, `deploy/minime/push`), in case you ever change your mind.

## 2. Cloudflare for downloads (your call from Nov 17 still stands)

On 2026-11-17 you turned this off: "R2 isn't free past a point and is risky without security in place". I listed it
as waiting on you in my last report; that was wrong, it's a decision you already made. Nothing here needs doing
unless you change your mind.

**If you do, here is what it would take and cost:**
- minime's download folder is 16.7 GB today (state files, maps, roads). Cloudflare R2 stores the first 10 GB free,
  then $0.015 per GB a month: about 10 cents a month now.
- Downloads from R2 are free at any size. Requests are free up to 10 million reads a month, then 36 cents per
  million. Each phone makes about 3,000 a month from its background checks, so that's roughly 3,400 phones before
  the first cent, unless Cloudflare's cache sits in front (then repeat reads don't count).
- It needs a card on file with Cloudflare. You can set a billing alert, but R2 has no hard spending cap.
- The script is written (`deploy/minime/r2/publish.sh setup ...`): you'd make a bucket named `pothole-states` and an
  API token for it, and give me the account id and the token's two keys.

**When it starts to matter:** your home line uploads at about 66 Mbps. A new phone downloading Oklahoma (20 MB)
takes 3 seconds of that. It becomes a problem at roughly dozens of new installs in the same minute, not before.

## 3. Speed testing (nothing for you to do)

Speed is measured on the emulator on the desktop, not by you on a phone (your call, 2026-11-19). The numbers for
0.6.9 and 0.6.10, Tulsa at 25 miles: the search itself 25 to 50 ms, 31 to 53 ms with the answer read; opening the app about
0.6 s. The emulator runs the PC's kind of processor, so these show what got faster and by how much; they can't say
what a particular phone will show. Running a phone's processor on the PC is far slower than any phone, so it
wouldn't say either.

Still yours from before, whenever you have the app on your phone: the home screen widget, and a trip's "Navigate"
link opening your map app.

# potHole: what's waiting on Joseph

Written 2026-11-19. One thing needs you (push messages); the other two are here so nothing is left hanging. HANDOFF.md has the history.

## 1. Push messages (new prices reach a phone in the background at once)

**What it does:** today a phone that isn't open checks for new prices every 15 minutes at best. With this, minime
tells the phone the moment a state has a newer file and the phone fetches it right then.

**What's already built and tested:**
- The app side (`rs/android/app/src/push`). It's left out of the app until Firebase's file is in place, so today's
  app is unchanged. A test build with a made-up file compiled, started Firebase and ran on the emulator; it's
  0.45 MB bigger and opens just as fast.
- The server side (`deploy/minime/push/push.py`). Tested on the PC against a stand-in for Google's servers.
- Not tested, because it needs your project: a real message going from minime through Google to a phone.

**Cost:** free. Firebase Cloud Messaging has no charge and needs no card.

**Your part (about 10 minutes):**
1. Go to https://console.firebase.google.com and sign in with the Google account you want to own this.
2. **Create a project.** Name it `potHole`. Turn Google Analytics **off** when it asks.
3. **Add an Android app** (the Android icon on the project's front page).
   - Package name: `com.pothole.app.next`
   - Nickname: `potHole next`
   - Skip the signing certificate box.
   - Click **Register app**, then **Download google-services.json**. Skip the rest of that wizard.
4. **Add a second Android app** the same way, for the Play Store build later.
   - Package name: `com.pothole.app`
   - Download google-services.json again. This second download holds both apps; it's the one to keep.
5. Save that file as `D:\Projects\potHole\rs\android\app\google-services.json`.
6. **Get the server's key:** gear icon > **Project settings** > **Service accounts** > **Generate new private key**.
   It downloads a `.json` file. Leave it in Downloads for now.
7. Tell me both files are in place (or run the two commands below yourself).

**My part once the files are there:**
```
bash deploy/minime/push/setup.sh "C:/Users/yourl/Downloads/<the key file>.json"
bash deploy/minime/push/setup.sh try OK
```
The first copies the key to minime (readable only by you there) and starts the sender. The second sends one test
message. Then I build the app as 0.6.16 with push in it, try it on the emulator, and put it on the download page.
After that, move the key file from Downloads to your SECRETS drive and delete the copy in Downloads.

**Three things to know:**
- Neither file goes into git. The key file is a password for sending messages as your project: don't share it.
- Messages are sent at normal priority. A phone in use gets them at once. A phone asleep in a pocket gets them when
  it next wakes, which is still sooner than the 15-minute check. High priority would wake a sleeping phone, but
  Android cuts an app back when its high-priority messages don't show the person anything. It's one setting
  (`POTHOLE_PUSH_PRIORITY=HIGH`) if you want to try it.
- Firebase gives each install its own id so messages can reach it. That id goes to Google. Nothing about searches,
  location or the person does.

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

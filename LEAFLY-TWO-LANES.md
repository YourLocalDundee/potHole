# Leafly with two lanes (2026-11-23)

Goal: read Leafly menus about twice as fast by running two **lanes** side by side, and make sure a bad network day
on either lane can never take the fetcher (or anything a phone depends on) down with it.

## Where it stands

- **Built, committed (`688a691`) and deployed.** With `POTHOLE_LEAFLY_LANES` unset (or 1) the code reads Leafly over
  one lane exactly as before.
- **Measured (section 1): a second lane from minime's own address doesn't work.** Leafly counts the address. Lane 2
  needs an address of its own.
- **Found 2026-11-24: minime already has a second address, the ProtonVPN one.** gluetun (the media stack's VPN
  container) runs an HTTP proxy on `127.0.0.1:8888`. Leafly read 40 and then 120 stores through it at 700 ms with no
  refusal, while the live run went on from the home address with none either. So lane 2 =
  `POTHOLE_LANE2_VIA=http://127.0.0.1:8888`: no rented server, nothing changed on the router, on minime or in the
  media stack.
- **Live since 2026-11-24 22:02 UTC (`pothole-fetcherd:ce7eaba`), whole nation read on two lanes 2026-11-25
  03:16 to 05:41 UTC:** 40 areas, 10,427 stores, 957,015 items in 132 min of Leafly reading; no refusal on either
  lane, no failed store. One lane the day before: 980,157 items in 289 min. 7,247 items a minute against 3,387.
- **IPv6 on the home line was tried on paper and dropped after a safety check (2026-11-23, section 7).** It would
  put minime's and the PC's open services one router setting away from the internet and would let devices skip
  Pi-hole. Nothing was changed on the router or on minime. The code keeps the option (`POTHOLE_LANE2_VIA=ipv6`), unused.
- Why it's worth it: a pass of the country is about 1 h of Dutchie, 2 to 3 h of Weedmaps and **3 h of Leafly**, twice
  a day. Leafly is the slowest of the three; two lanes should bring its pass to about 1.5 h.

## 0. What we know

- Only **fetcherd on minime** talks to Leafly. Phones read the packed state files and never call Leafly, so the app
  itself can't crash from a Leafly problem. The thing to protect is fetcherd and the refresh runs.
- Leafly's limit is **pace from one address**: menus at 700 ms spacing are clean, 500 ms and 250 ms drew 429s on
  about a third of stores (HANDOFF, 2026-11-19). `POTHOLE_STORES_AT_ONCE` doesn't help, the spacing is the limit.
- Leafly sits behind Cloudflare, answers on IPv4 and IPv6, and sets a `__cf_bm` cookie.
- minime and the PC have **no public IPv6 address** today (only the home IPv4 and Tailscale), and Tailscale has no
  exit node. Checked 2026-11-23.

## 1. What an "identity" is: measured

| Test | Result |
|---|---|
| A. One lane, 700 ms | Clean (the 120-store soak of 2026-11-19, and every refresh since). |
| B. Two clocks, **same address**, 700 ms each | **Refused.** 2026-11-24 02:33 UTC: `pothole-cli pace leafly /data/lmdb 40 700` beside the live California run (itself one clock at 700 ms): 29 of 40 stores failed with 429, 133 requests in 208 s. The 429s came as Cloudflare's own refusal (none was retried as a plain rate limit). The live run kept running, no pause, no error. |
| B2. Same address, lane 2 with its own cookies | Not run. It needs a quiet hour (no live Leafly run) to be a fair test, and test B says not to expect much: the refusal looks counted by address. Ready to run: `POTHOLE_LEAFLY_LANES=2` with `POTHOLE_LANE2_VIA` empty does exactly this. |
| C1. **VPN address alone**, 700 ms, beside the live run on the home address | **Clean.** 2026-11-24 05:07 UTC: 40 stores, 40 ok, 494 requests in 353 s, no 429. 05:13 UTC: 120 stores, 120 ok, 1567 requests in 1109 s, no 429, 0.55 s an answer (same as from home). The live run had no refusal in either. The test tool was sent through the proxy by `HTTPS_PROXY` (the clients take a proxy from the environment). Exit address 89.187.180.33 both times. |
| C2. Both lanes in one process (home + VPN), 80 stores | **Spoiled, and it cost the live engine an hour.** 05:32 UTC: a live Leafly run (area 156) had started seconds before, so the home address had two clocks again (the live run and the test's lane 1). Leafly refused and the live engine rested Leafly for its hour from 05:33:44 UTC; the Leafly areas due in that hour failed and are read at the next pass. The test hit its time limit with no summary. Lesson below. |

So: **the limit follows the address.** A second lane is worth exactly as much as a second address, and the VPN
address is accepted at the tested pace.

**Lesson (C2): never test Leafly from the home address beside the live engine.** The live engine starts Leafly runs
at any moment (small ones too), so "no run right now" protects nothing. A side test may only go out by another
address (as C1 did). Two real lanes can only be proven in the live engine itself, where each address has one clock.

## 2. What a lane is (as built)

A lane = **its own way out** + **its own cookie jar** + **its own pacing and health state**.

- `Net` keeps its pace clock, slowdown, refusal list and rests per **(site, lane)**. Each lane keeps the proven 700 ms
  on its own clock, so two lanes make about 2.8 requests a second and neither goes faster than what was tested.
- `Net::on_lane` gives each store one lane (the open lane with the fewest stores on it) for its whole read: details,
  deals and every menu page. The refresh saves a menu only when its read finished, so a lane dying mid-store leaves
  no half menu.
- Lane 1 is today's, unchanged (no cookies). Lane 2 goes out by `POTHOLE_LANE2_VIA`:
  - `ipv6`: minime's IPv6 address, whichever it has that day (the provider can change it). Lane 1 is then held to
    IPv4, so the two lanes never leave from the same address, or
  - an IP address of minime's own to send from (a second line), or
  - a proxy on a machine of ours: `socks5://host:port` or `http://host:port` (gluetun's on minime is
    `http://127.0.0.1:8888`), or
  - empty: same way out, own connections and cookies (test B2 only).
- No pools of rotating or borrowed addresses, no spoofed locations.

## 3. Never crashing (as built)

1. **Lane 2 is optional.** If it can't be set up (bad `POTHOLE_LANE2_VIA`), fetcherd prints one line and reads
   Leafly over one lane. A lane 2 that is set up but dead is handled by rule 4, so nothing is rebuilt on a timer.
2. **Network failures are values, never panics.** Every lock in `Net` now survives a panic in another task (it used
   `lock().unwrap()`, where one panic would have stopped the pace clock for everyone).
3. **30-second limit on a Leafly request** (was the clients' 90 s; Leafly answers in about half a second). This one
   also applies with one lane.
4. **A rest per lane, two kinds of trouble kept apart.**
   - *Network trouble* (no connection, DNS, TLS, timeout): 5 in a minute rest the lane for 2 minutes. If the first
     request after the rest fails too the rest doubles (up to 30 minutes); an answer ends it.
   - *Refusals* (429, 403, 406, bot check): as before, but per lane: the gap doubles up to 8x, and three in 10
     minutes rest **that lane** for an hour.
5. **Network trouble moves to the other lane; a refusal never does.** A request that failed on the network is asked
   again on the other lane (3 tries in all). A store whose lane is resting after refusals fails for this run and is
   read at the next one; the other lane keeps its own pace and takes the new stores.
6. **Both lanes resting = today's pause.** `check_open` fails only when every lane is resting; the refresh ends as it
   does now and the next scheduled run tries again. Phones keep the last good data.
7. **Kill switch:** `POTHOLE_LEAFLY_LANES=1` (or unset), with `deploy-rs.sh --no-build TAG --env POTHOLE_LEAFLY_LANES=1`.
8. **Run report.** A Leafly run on two lanes ends with a line a lane: answers, refused, network errors, open or
   resting, and how many requests were asked again after network trouble. The pace test prints the same.

Left out on purpose: the breaker and the moving between lanes are only active for a site on two lanes, so Dutchie,
Weedmaps and one-lane Leafly behave as they did.

## 4. What was built, and the checks

- `rs/crates/net/src/lib.rs`: lanes, the per-lane state, `on_lane`, `lane_report`, the poison-proof locks, the Leafly
  timeout. `rs/crates/net/Cargo.toml`: wreq's `cookies` and `socks` features.
- `rs/crates/store/src/run.rs`: each Leafly store read inside `net.on_lane`, the lane lines in the run's log.
- `rs/crates/store/src/accuracy.rs`: the pace test reads each store on a lane and prints the lane lines.
- Tests (`cargo test -p net`, 10 pass on the PC):
  - one lane rests the site as before;
  - stores are spread over the lanes and given back;
  - refusals rest their own lane and aren't moved;
  - network trouble rests a lane and an answer ends it; both lanes down pauses the site;
  - a lane 2 that can't be set up is left out;
  - lane 2 by IPv6: lane 1 held to IPv4 still answers, and a lane 2 with no IPv6 to use hands its request to lane 1;
  - a panic holding a lock stops nobody;
  - **a dead lane 2 fails no request**: lane 2 pointed at a proxy nobody listens at, 8 requests from stores on lane 2,
    all 8 answered by lane 1, lane 2 resting after its 5 failures.
- `fetcherd` and `pothole-cli` compile with the change; clippy shows nothing new in `net`.
- Not yet done: a run of two real lanes against Leafly (needs the second address), and the 120-store soak.

## 5. The live test, and what's left

**Test C, in the live engine (2026-11-25 03:16 to 05:41 UTC).** Every Leafly area was asked for at once
(`pothole-cli request ID /data/lmdb`), so the whole nation was read state by state on two lanes:

| | One lane (pass of 2026-11-24) | Two lanes |
|---|---|---|
| Leafly reading time | 289 min | **132 min** |
| Stores / items | 10,567 / 980,157 | 10,427 / 957,015 |
| Items a minute | 3,387 | **7,247** |
| Refusals | (a rest in the middle of the pass) | **0 on lane 1, 0 on lane 2** |
| Failed stores | 0 | 0 |
| Answers | | lane 1 9,776, lane 2 9,034 (2.4 a second; one lane's ceiling is 1.4, two lanes' 2.8) |

Largest states on two lanes: California 54 min (1,021 stores, 193,034 items), Oregon 29, Missouri 28, Washington 25,
Illinois 23, New York 22, Arizona 20, Oklahoma 20. West Virginia (29 stores, no Leafly menus) wasn't asked for and
runs on its schedule.

Left:
- The gap between 2.4 and 2.8 requests a second. Lane 2 gets about 48% of the answers: requests made outside a
  store's read (a state's store-list pages) all go by lane 1, and a tie between lanes goes to lane 1. Not changed.
- The phone app links the same network code. Compile-checked for Android (arm64, `cargo ndk check -p ffi`) with the
  change on 2026-11-24: passes. Note: `rs/android/build.sh` still defaults to the SDK's old place (`C:\Android\sdk`);
  it is at `D:\Dev\Android\sdk`.
- Back to one lane at any time: `bash deploy/minime/deploy-rs.sh --no-build ce7eaba --env POTHOLE_LEAFLY_LANES=1`.

Things to know about a VPN lane:
- The exit address is shared with other ProtonVPN users and changes when gluetun reconnects. If someone else gets
  it refused, lane 2 rests for its hour and lane 1 carries on at today's speed.
- If gluetun is down or restarting, lane 2's requests are answered by lane 1 (the dead-proxy test) and lane 2 rests.
- Lane 2 shares the VPN line with qBittorrent. Leafly's answers are small; no effect seen in the tests.

Not to be done (section 7): IPv6 on the router, `accept_ra=2` or any IPv6 on minime. No rented server (Joseph,
2026-11-23).

## 6. Standing caveat

A second address is a way around a per-address limit, and it doubles what we ask of Leafly. Each lane stays at the
tested pace, a refusal is never moved to the other lane, the one-hour rest stays, and one env change puts it back to
one lane. Only Leafly can be given two lanes today; Weedmaps (about as slow) would be a separate decision.

## 7. Safety check before touching the network (2026-11-23, read-only)

Asked by Joseph before any network change. Nothing was changed to find this out.

- **The code change by itself:** only potHole's `net` crate and two callers. Not deployed. With
  `POTHOLE_LEAFLY_LANES` unset the only differences once deployed are the 30-second limit on a Leafly request and
  locks that survive a panic. It opens no port and listens on nothing. The Android build with the two new wreq
  features (`cookies`, `socks`) has not been built yet.
- **Torrent traffic (qBittorrent, FlareSolverr):** both live inside gluetun's network (ProtonVPN, WireGuard,
  gluetun's firewall on). That network has no IPv6 address but loopback and no IPv6 route, and its Docker network has
  IPv6 off, so nothing there can leave around the VPN by IPv6, whatever the host or router does. fetcherd is on the
  host's network and never touches gluetun. Lanes don't change any of this.
- **Why IPv6 on minime is a bad idea as things are:**
  - minime has **no firewall of its own** (ufw is installed, `ENABLED=no`). Listening on IPv6 today: SSH (22),
    Pi-hole DNS (53) and its admin page (8080), Caddy (80, 443), Jellyfin (8096), FlareSolverr (8191), gluetun's HTTP
    proxy (8888), and 8090. With IPv4 the router's NAT hides them. With a public IPv6 address the router's IPv6
    firewall would be the only thing between them and the internet.
  - The MWD group poster runs on the host (cron, 9 times a day). With IPv6 on the host it could start reaching
    Facebook from a new address.
- **Why IPv6 on the router is a bad idea as things are:** every device in the house gets a public IPv6 address. The
  PC listens for SSH and Windows file sharing on IPv6 (Windows Firewall is on). And the house's DNS is Pi-hole
  (10.10.10.10, handed out by the router): with IPv6 on, routers usually hand devices an IPv6 DNS server too, and
  devices using it skip Pi-hole. That last part is likely, not checked: the router shows no IPv6 DNS setting while
  IPv6 is off.
- **The router as it is set today** (Joseph logged in, 2026-11-23; looked at, nothing changed):
  - IPv6: **off**. Its LAN type is preset to SLAAC+Stateless DHCP, and the IPv6 page has a "Firewall Rules" list to
    *allow* devices and services, empty. So with IPv6 on, incoming IPv6 would be blocked unless a rule is added (read
    from the page's wording, not tested).
  - DHCP hands out **10.10.10.10 (Pi-hole) as the only DNS**; no second DNS.
  - Port forwarding: only **80 and 443 to minime (Caddy)**. UPnP off, DMZ off, remote management off.
  - Firewall: SPI on, no answer to pings from the internet.
- **So:** no IPv6 for this.
- **Lane 2 by gluetun's proxy (2026-11-24):** fetcherd sends lane 2's Leafly requests *into* the VPN by the proxy
  gluetun already runs. Leafly sees ProtonVPN's address for those, never the home one. Nothing leaves the VPN that
  was inside it: qBittorrent and FlareSolverr are untouched and still can only go out by the VPN. Nothing is opened
  or changed on the router, on minime or in the media stack; gluetun is not restarted or reconfigured. Already true
  before this and unchanged: the proxy has no password and listens on all of minime's addresses (port 8888), so any
  device in the house can use it; the router forwards only 80 and 443, so the internet can't.

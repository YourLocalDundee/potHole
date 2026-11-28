//! Polite HTTP for the sources (`src/ingest/http.ts` and `src/lib/net.ts`): a pause between requests to the same site,
//! an honest User-Agent, a few retries on rate limits and server errors, and the client fallback order. Each client
//! speaks with a browser's TLS and HTTP/2 fingerprint (wreq, which rquest became); when one is met with a bot check
//! the next is tried, and the one that answered a host is tried first next time. This replaces today's Node fetch,
//! curl and Perl.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use wreq_util::Profile;

pub const USER_AGENT: &str = "potHole/0.1 (personal price comparison)";

/// The clients in the order they're tried: two desktop browsers, then Safari, then Android's OkHttp.
const CLIENTS: [(&str, Profile); 4] = [
    ("chrome", Profile::Chrome149),
    ("firefox", Profile::Firefox151),
    ("safari", Profile::Safari26_4),
    ("okhttp", Profile::OkHttp5),
];

/// A site that pushes back is asked more slowly: its gap doubles with each refusal, up to 8 times, and eases back
/// toward normal with each answer that gets through.
const MAX_SLOWDOWN: f64 = 8.0;
const EASE: f64 = 0.97;

/// The menu sources' own sites. Three refusals from one of them in 10 minutes rest it for an hour: everything comes
/// from minime's one address, so a block would cost every area.
const WATCHED: [&str; 4] = ["weedmaps.com", "dutchie.com", "iheartjane.com", "leafly.com"];
const REFUSALS_TO_PAUSE: usize = 3;
const REFUSAL_WINDOW: Duration = Duration::from_secs(10 * 60);
pub const PAUSE: Duration = Duration::from_secs(60 * 60);

/// Leafly can be read over two lanes (`POTHOLE_LEAFLY_LANES=2`, LEAFLY-TWO-LANES.md): each lane has its own clients,
/// cookies, pace clock, slowdown and rests, so each keeps the pace one lane was tested at. Lane 1 is today's. Lane 2
/// goes out by `POTHOLE_LANE2_VIA`: `ipv6` (this machine's IPv6 address, whatever it is that day), an address of this
/// machine's to send from, a proxy (`socks5://` or `http://`), or nothing for the same way out with its own
/// connections and cookies. When lane 2 goes by IPv6, lane 1 is held to IPv4, so the two never share an address.
/// One lane (the default) is exactly as before.
const LEAFLY: &str = "leafly.com";
/// Leafly answers in about half a second; a request that hangs gives up after this and not the clients' 90 seconds.
const LEAFLY_TIMEOUT: Duration = Duration::from_secs(30);
/// Network trouble on a lane of a site read over two (no connection, DNS, TLS, a timeout): five in a minute rest the
/// lane for two minutes. A failure on the first request after a rest doubles it, up to 30 minutes; an answer ends it.
const NET_ERRORS_TO_REST: usize = 5;
const NET_ERROR_WINDOW: Duration = Duration::from_secs(60);
const NET_REST: Duration = Duration::from_secs(2 * 60);
const NET_REST_MAX: Duration = Duration::from_secs(30 * 60);
/// A request that met network trouble is asked again on the other lane (or the same one when the other is resting),
/// this many times in all. A refusal is never moved to the other lane.
const TRIES_ACROSS_LANES: usize = 3;

tokio::task_local! {
    /// The lane the store being read was given (`Net::on_lane`).
    static LANE: usize;
}

/// A lock that outlives a panic in a task that held it: one bad task mustn't stop the pace clock for every other.
fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug)]
pub enum Error {
    /// The site is resting after refusals.
    Paused { site: String, reason: String },
    Http(wreq::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Paused { site, reason } => write!(f, "{site} is paused: {reason}"),
            Error::Http(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<wreq::Error> for Error {
    fn from(e: wreq::Error) -> Error {
        Error::Http(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
    /// The headers as they came, names in lower case; a name can repeat (set-cookie).
    pub headers: Vec<(String, String)>,
    /// Where the answer came from, after any redirects.
    pub url: String,
    /// Which client got it ("chrome", "firefox", ...), for the run report.
    pub client: &'static str,
    challenge_header: bool,
}

impl Response {
    /// The first value of a header.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    /// Every value of a header (set-cookie comes once per cookie).
    pub fn header_all<'s>(&'s self, name: &'s str) -> impl Iterator<Item = &'s str> {
        self.headers.iter().filter(move |(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json(&self) -> std::result::Result<serde_json::Value, serde_json::Error> {
        serde_json::from_slice(&self.body)
    }

    /// A Cloudflare (or similar) bot check instead of the answer (`isChallenge` in http.ts).
    pub fn is_challenge(&self) -> bool {
        if !matches!(self.status, 403 | 429 | 503) {
            return false;
        }
        if self.challenge_header {
            return true;
        }
        let head = String::from_utf8_lossy(&self.body[..self.body.len().min(64 * 1024)]).to_lowercase();
        ["just a moment", "attention required", "cf-chl", "challenge-platform"].iter().any(|w| head.contains(w))
    }
}

/// One lane of a site: a site read over one lane has only lane 0.
#[derive(Default)]
struct Site {
    next_slot: Option<Instant>,
    slowdown: f64,
    refusals: Vec<Instant>,
    paused: Option<(Instant, String)>,
    /// Stores being read on this lane now (`Net::on_lane`).
    holding: usize,
    /// Network trouble lately, and the rest it led to: until when, and how long that rest was.
    net_errors: Vec<Instant>,
    down: Option<Instant>,
    down_for: Duration,
    /// For the run report (`Net::lane_report`).
    answers: u64,
    refused: u64,
    net_failed: u64,
}

/// An answer that counts as a refusal of the lane (`Net::note`): a rate limit, a plain refusal or a bot check.
fn refusal(res: &Response) -> bool {
    matches!(res.status, 429 | 403 | 406) || res.is_challenge()
}

/// Why a lane can't be asked now: resting after refusals, or after network trouble.
fn resting(s: Option<&Site>, now: Instant) -> Option<String> {
    let s = s?;
    match &s.paused {
        Some((until, reason)) if *until > now => return Some(reason.clone()),
        _ => {}
    }
    s.down.filter(|until| *until > now).map(|_| "network trouble".to_owned())
}

/// Gives a store's lane back when its read ends, however it ends.
struct Held<'a> {
    net: &'a Net,
    site: String,
    lane: usize,
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        if let Some(s) = locked(&self.net.sites).get_mut(&(std::mem::take(&mut self.site), self.lane)) {
            s.holding = s.holding.saturating_sub(1);
        }
    }
}

pub enum Body<'a> {
    None,
    Json(&'a serde_json::Value),
    Form(&'a [(&'a str, &'a str)]),
    /// A POST of bytes as they are, with their content type.
    Raw(&'a str, &'a [u8]),
    /// A multipart/form-data POST.
    Multipart(&'a [Part<'a>]),
}

pub enum Part<'a> {
    Text { name: &'a str, value: &'a str },
    File { name: &'a str, file_name: &'a str, mime: &'a str, bytes: &'a [u8] },
}

fn multipart(parts: &[Part<'_>]) -> Result<wreq::multipart::Form> {
    let mut form = wreq::multipart::Form::new();
    for p in parts {
        form = match p {
            Part::Text { name, value } => form.text(name.to_string(), value.to_string()),
            Part::File { name, file_name, mime, bytes } => form.part(
                name.to_string(),
                wreq::multipart::Part::bytes(bytes.to_vec()).file_name(file_name.to_string()).mime_str(mime)?,
            ),
        };
    }
    Ok(form)
}

pub struct Net {
    /// Each lane's clients: lane 1 (today's) first, then lane 2 when it's set up.
    lanes: Vec<Vec<(&'static str, wreq::Client)>>,
    /// The sites read over more than one lane, and over how many.
    site_lanes: Mutex<HashMap<String, usize>>,
    /// By site and lane.
    sites: Mutex<HashMap<(String, usize), Site>>,
    /// The client that last answered each host on each lane.
    answered_by: Mutex<HashMap<(String, usize), usize>>,
    /// Per site: requests answered and the seconds spent waiting for their answers (`answer_times`).
    answered: Mutex<HashMap<String, (u64, f64)>>,
    /// Requests asked again after a 429 or a 5xx (`retried`).
    retried: std::sync::atomic::AtomicU64,
    /// Requests asked again after network trouble on a lane (`lane_report`).
    moved: std::sync::atomic::AtomicU64,
}

/// The address lane 2 sends from, when `via` names one: `ipv6` is any IPv6 address of this machine's.
fn lane2_from(via: &str) -> Option<std::net::IpAddr> {
    if via.eq_ignore_ascii_case("ipv6") {
        return Some(std::net::Ipv6Addr::UNSPECIFIED.into());
    }
    via.parse().ok()
}

/// A lane's clients. `via` is lane 2's way out (see `LEAFLY`); lane 1 has none and keeps no cookies, as before.
/// `from` is the address lane 1 sends from, when it's held to one.
fn clients(via: Option<&str>, from: Option<std::net::IpAddr>) -> Result<Vec<(&'static str, wreq::Client)>> {
    CLIENTS
        .iter()
        .map(|(name, profile)| {
            // wreq follows no redirects unless told to; fetch follows up to 20.
            let mut b = wreq::Client::builder().emulation(*profile).timeout(Duration::from_secs(90)).redirect(wreq::redirect::Policy::limited(20));
            if let Some(ip) = from {
                b = b.local_address(ip);
            }
            if let Some(via) = via {
                b = b.cookie_store(true);
                if let Some(ip) = lane2_from(via) {
                    b = b.local_address(ip);
                } else if !via.is_empty() {
                    b = b.proxy(wreq::Proxy::all(via)?);
                }
            }
            Ok((*name, b.build()?))
        })
        .collect()
}

/// The longest a request to this site may take, when that's less than the clients' 90 seconds.
fn site_timeout(url: &str) -> Option<Duration> {
    (site_of(url) == LEAFLY).then_some(LEAFLY_TIMEOUT)
}

/// api-g.weedmaps.com and weedmaps.com count as one site.
pub fn site_of(url: &str) -> String {
    let host = host_of(url);
    let host = host.split(':').next().unwrap_or("");
    let parts: Vec<&str> = host.split('.').collect();
    parts[parts.len().saturating_sub(2)..].join(".")
}

fn host_of(url: &str) -> String {
    url.split("://").nth(1).unwrap_or(url).split(['/', '?']).next().unwrap_or("").to_owned()
}

impl Net {
    pub fn new() -> Result<Net> {
        let lanes = std::env::var("POTHOLE_LEAFLY_LANES").ok().and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(1);
        Net::with_lanes(LEAFLY, lanes, &std::env::var("POTHOLE_LANE2_VIA").unwrap_or_default())
    }

    /// `site` read over `lanes` lanes (1 or 2), lane 2 going out by `via`. A lane 2 that can't be set up is left out
    /// with a line on stderr: the site is then read over one lane, as always.
    fn with_lanes(site: &str, lanes: usize, via: &str) -> Result<Net> {
        let via = via.trim();
        let mut second = None;
        if lanes >= 2 {
            match clients(Some(via), None) {
                Ok(c) => second = Some(c),
                Err(e) => eprintln!("net: lane 2 not set up ({e}); {site} stays on one lane"),
            }
        }
        // Lane 2 by IPv6: lane 1 sends from IPv4 only (as it always has, on a line without IPv6).
        let v4_only = second.is_some() && lane2_from(via).is_some_and(|ip| ip.is_ipv6());
        let mut all = vec![clients(None, v4_only.then_some(std::net::Ipv4Addr::UNSPECIFIED.into()))?];
        let mut site_lanes = HashMap::new();
        if let Some(c) = second {
            all.push(c);
            site_lanes.insert(site.to_owned(), 2);
        }
        Ok(Net {
            lanes: all,
            site_lanes: Mutex::new(site_lanes),
            sites: Mutex::default(),
            answered_by: Mutex::default(),
            answered: Mutex::default(),
            retried: Default::default(),
            moved: Default::default(),
        })
    }

    fn lanes_of(&self, site: &str) -> usize {
        locked(&self.site_lanes).get(site).copied().unwrap_or(1)
    }

    /// Runs a store's whole read on one lane of the site at `url`: the open lane with the fewest stores on it, and of
    /// two with as many, the one whose turn comes first. A site read over one lane just runs it. Requests outside any
    /// `on_lane` (Leafly's state and town pages) go by whichever open lane's turn comes first (`free_lane`).
    pub async fn on_lane<F: std::future::Future>(&self, url: &str, read: F) -> F::Output {
        let site = site_of(url);
        let lanes = self.lanes_of(&site);
        if lanes < 2 {
            return read.await;
        }
        let lane = {
            let mut sites = locked(&self.sites);
            let now = Instant::now();
            let lane = (0..lanes)
                .filter(|l| resting(sites.get(&(site.clone(), *l)), now).is_none())
                .min_by_key(|l| sites.get(&(site.clone(), *l)).map_or((0, now), |s| (s.holding, s.next_slot.map_or(now, |t| t.max(now)))))
                .unwrap_or(0);
            sites.entry((site.clone(), lane)).or_default().holding += 1;
            lane
        };
        let _held = Held { net: self, site, lane };
        LANE.scope(lane, read).await
    }

    /// The open lane whose next turn comes first (fewer stores on it, then lane 1, when they're even): for a request
    /// that isn't part of a store's read, so lane 2 isn't idle while lane 1 reads a state's pages one after another.
    /// Lane 1 when every lane is resting (the request then fails as it always has).
    fn free_lane(&self, site: &str, lanes: usize) -> usize {
        let sites = locked(&self.sites);
        let now = Instant::now();
        (0..lanes)
            .filter(|l| resting(sites.get(&(site.to_owned(), *l)), now).is_none())
            .min_by_key(|l| sites.get(&(site.to_owned(), *l)).map_or((now, 0), |s| (s.next_slot.map_or(now, |t| t.max(now)), s.holding)))
            .unwrap_or(0)
    }

    /// For each site read over two lanes, a line a lane: answers, refusals, network errors and whether it's open,
    /// since this `Net` began. Nothing for a site on one lane.
    pub fn lane_report(&self) -> Vec<String> {
        let mut site_lanes: Vec<(String, usize)> = locked(&self.site_lanes).iter().map(|(s, n)| (s.clone(), *n)).collect();
        site_lanes.sort();
        let sites = locked(&self.sites);
        let now = Instant::now();
        let mut out = Vec::new();
        for (site, lanes) in site_lanes {
            for lane in 0..lanes {
                let s = sites.get(&(site.clone(), lane));
                let (answers, refused, failed) = s.map_or((0, 0, 0), |s| (s.answers, s.refused, s.net_failed));
                let state = resting(s, now).map_or("open".to_owned(), |why| format!("resting ({why})"));
                out.push(format!("{site} lane {}: {answers} answers, {refused} refused, {failed} network errors, {state}", lane + 1));
            }
        }
        if !out.is_empty() {
            out.push(format!(
                "{} requests asked again on the other lane (network trouble, or a page refused)",
                self.moved.load(std::sync::atomic::Ordering::Relaxed)
            ));
        }
        out
    }

    /// Per site: requests answered so far and the seconds spent waiting for their answers.
    pub fn answer_times(&self) -> HashMap<String, (u64, f64)> {
        locked(&self.answered).clone()
    }

    /// How many requests were asked again after a 429 or a 5xx. A run's log shows only the ones that never got
    /// through, so this is how a pace that's a little too fast shows.
    pub fn retried(&self) -> u64 {
        self.retried.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn client_names() -> impl Iterator<Item = &'static str> {
        CLIENTS.iter().map(|(n, _)| *n)
    }

    /// Fails when the site is resting after refusals (`assertSourceOpen`): every lane of it, for a site read over two.
    pub fn check_open(&self, url: &str) -> Result<()> {
        let site = site_of(url);
        let lanes = self.lanes_of(&site);
        let sites = locked(&self.sites);
        let now = Instant::now();
        let mut why = None;
        for lane in 0..lanes {
            match resting(sites.get(&(site.clone(), lane)), now) {
                None => return Ok(()),
                Some(reason) => why = why.or(Some(reason)),
            }
        }
        Err(Error::Paused { site, reason: why.unwrap_or_default() })
    }

    /// Waits for the lane's turn at the site. The slot is taken before waiting, so callers running at once queue up.
    async fn wait_turn(&self, site: &str, lane: usize, delay: Duration) {
        let at = {
            let mut sites = locked(&self.sites);
            let s = sites.entry((site.to_owned(), lane)).or_default();
            let now = Instant::now();
            let at = s.next_slot.map_or(now, |t| t.max(now));
            s.next_slot = Some(at + delay.mul_f64(s.slowdown.max(1.0)));
            at
        };
        tokio::time::sleep_until(at.into()).await;
    }

    fn note(&self, site: &str, lane: usize, refused: Option<&str>) {
        let mut sites = locked(&self.sites);
        let s = sites.entry((site.to_owned(), lane)).or_default();
        match refused {
            Some(_) => s.refused += 1,
            None => s.answers += 1,
        }
        match refused {
            Some(why) if WATCHED.contains(&site) => {
                let now = Instant::now();
                s.refusals.retain(|t| now - *t < REFUSAL_WINDOW);
                s.refusals.push(now);
                s.slowdown = (s.slowdown.max(1.0) * 2.0).min(MAX_SLOWDOWN);
                if s.refusals.len() >= REFUSALS_TO_PAUSE {
                    s.paused = Some((now + PAUSE, format!("{} refusals ({why}) in 10 minutes", s.refusals.len())));
                    s.refusals.clear();
                }
            }
            Some(_) => {}
            // An answer that gets through ends the run of refusals (one store's own refusal shouldn't add up to a
            // pause over a whole state's refresh).
            None if s.slowdown > 1.0 => {
                s.refusals.clear();
                s.slowdown *= EASE;
                if s.slowdown <= 1.0 {
                    s.slowdown = 0.0;
                }
            }
            None => s.refusals.clear(),
        }
    }

    /// Network trouble, or its end, on a lane of a site read over two (`NET_ERRORS_TO_REST`).
    fn note_network(&self, site: &str, lane: usize, failed: bool) {
        let mut sites = locked(&self.sites);
        let s = sites.entry((site.to_owned(), lane)).or_default();
        if !failed {
            s.net_errors.clear();
            s.down = None;
            s.down_for = Duration::ZERO;
            return;
        }
        s.net_failed += 1;
        let now = Instant::now();
        match s.down {
            // A request sent before the rest began.
            Some(until) if until > now => {}
            // The first request after a rest failed too: a longer rest.
            Some(_) => {
                s.down_for = (s.down_for * 2).clamp(NET_REST, NET_REST_MAX);
                s.down = Some(now + s.down_for);
            }
            None => {
                s.net_errors.retain(|t| now - *t < NET_ERROR_WINDOW);
                s.net_errors.push(now);
                if s.net_errors.len() >= NET_ERRORS_TO_REST {
                    s.net_errors.clear();
                    s.down_for = NET_REST;
                    s.down = Some(now + NET_REST);
                }
            }
        }
    }

    /// Whether the lane can be asked now.
    fn lane_open(&self, site: &str, lane: usize) -> bool {
        resting(locked(&self.sites).get(&(site.to_owned(), lane)), Instant::now()).is_none()
    }

    #[allow(clippy::too_many_arguments)]
    async fn send_once(&self, lane: usize, client: usize, url: &str, body: &Body<'_>, headers: &[(&str, &str)], follow: bool, timeout: Option<Duration>) -> Result<Response> {
        let (name, c) = &self.lanes[lane][client];
        let mut req = match body {
            Body::None => c.get(url),
            Body::Json(v) => c.post(url).json(v),
            Body::Form(f) => c.post(url).form(f),
            Body::Raw(kind, bytes) => c.post(url).header("content-type", *kind).body(bytes.to_vec()),
            Body::Multipart(parts) => c.post(url).multipart(multipart(parts)?),
        };
        if !follow {
            req = req.redirect(wreq::redirect::Policy::none());
        }
        if let Some(t) = timeout {
            req = req.timeout(t);
        }
        req = req.header("user-agent", USER_AGENT);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let started = Instant::now();
        let res = req.send().await?;
        let status = res.status().as_u16();
        let challenge_header = res.headers().get("cf-mitigated").is_some_and(|v| v == "challenge");
        let headers = res
            .headers()
            .iter()
            .map(|(k, v)| (k.as_str().to_owned(), String::from_utf8_lossy(v.as_bytes()).into_owned()))
            .collect();
        let final_url = res.uri().to_string();
        let body = res.bytes().await?.to_vec();
        {
            let mut a = locked(&self.answered);
            let e = a.entry(site_of(url)).or_default();
            e.0 += 1;
            e.1 += started.elapsed().as_secs_f64();
        }
        Ok(Response { status, body, headers, url: final_url, client: name, challenge_header })
    }

    /// The lane's clients in the order to try them for this host: the one that answered last time first.
    fn order(&self, url: &str, lane: usize) -> Vec<usize> {
        let first = locked(&self.answered_by).get(&(host_of(url), lane)).copied().unwrap_or(0);
        std::iter::once(first).chain((0..self.lanes[lane].len()).filter(|i| *i != first)).collect()
    }

    /// Sends a request through each of the lane's clients in turn until one isn't met with a bot check or a refusal.
    /// On a site read over two lanes (`two`) network trouble ends it at once: the other lane is next, not the next
    /// client.
    async fn fallback(&self, lane: usize, two: bool, url: &str, body: &Body<'_>, headers: &[(&str, &str)], follow: bool) -> Result<Response> {
        let mut last = None;
        for i in self.order(url, lane) {
            match self.send_once(lane, i, url, body, headers, follow, site_timeout(url)).await {
                // A bot check, or a plain refusal of this client's look: Weedmaps' menus answer the browser clients
                // 406 with nothing (2026-11-15) and OkHttp 200, so the next client is asked and, getting through,
                // goes first for that host from then on.
                Ok(r) if r.is_challenge() || matches!(r.status, 403 | 406) => last = Some(Ok(r)),
                Ok(r) => {
                    locked(&self.answered_by).insert((host_of(url), lane), i);
                    return Ok(r);
                }
                Err(e) if two => return Err(e),
                Err(e) => last = Some(Err(e)),
            }
        }
        last.expect("at least one client")
    }

    /// One polite request: waits for the site's turn, retries rate limits and server errors (4 more tries, the wait
    /// doubling each time), and notes refusals for the site's pace and rest.
    pub async fn request(&self, url: &str, body: Body<'_>, headers: &[(&str, &str)], delay: Duration) -> Result<Response> {
        self.send(url, body, headers, delay, true).await
    }

    /// `request` without following redirects, for a caller that keeps its own cookies across them.
    pub async fn request_no_redirect(&self, url: &str, body: Body<'_>, headers: &[(&str, &str)], delay: Duration) -> Result<Response> {
        self.send(url, body, headers, delay, false).await
    }

    async fn send(&self, url: &str, body: Body<'_>, headers: &[(&str, &str)], delay: Duration, follow: bool) -> Result<Response> {
        let site = site_of(url);
        let lanes = self.lanes_of(&site);
        if lanes < 2 {
            self.check_open(url)?;
            return self.send_on(&site, 0, false, url, &body, headers, delay, follow).await;
        }
        // The store's lane. Resting after refusals, the request fails: a refusal isn't taken to the other lane.
        // Resting after network trouble, the request goes by a lane that's open.
        let pinned = LANE.try_with(|l| *l).ok().filter(|l| *l < lanes);
        let mut lane = pinned.unwrap_or_else(|| self.free_lane(&site, lanes));
        {
            let sites = locked(&self.sites);
            let now = Instant::now();
            let home = sites.get(&(site.clone(), lane));
            match home.and_then(|s| s.paused.as_ref()) {
                Some((until, reason)) if *until > now => {
                    return Err(Error::Paused { site: format!("{site} lane {}", lane + 1), reason: reason.clone() });
                }
                _ => {}
            }
            if resting(home, now).is_some() {
                match (0..lanes).find(|l| resting(sites.get(&(site.clone(), *l)), now).is_none()) {
                    Some(open) => lane = open,
                    None => return Err(Error::Paused { site, reason: "network trouble on every lane".into() }),
                }
            }
        }
        let mut tries = 1;
        let mut refused_once = false;
        loop {
            let err = match self.send_on(&site, lane, true, url, &body, headers, delay, follow).await {
                // A request outside a store's read (a state's page) refused on one lane is asked once on the other,
                // when it's open: such a page has no identity to keep, and one lane's refusal (a bot check on the
                // VPN's address) mustn't fail a whole state's refresh. The refusal still counts against its lane.
                Ok(res) if pinned.is_none() && !refused_once && refusal(&res) => {
                    match (0..lanes).find(|l| *l != lane && self.lane_open(&site, *l)) {
                        Some(other) => {
                            refused_once = true;
                            lane = other;
                            self.moved.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            continue;
                        }
                        None => return Ok(res),
                    }
                }
                Err(Error::Http(e)) if tries < TRIES_ACROSS_LANES => e,
                done => return done,
            };
            tries += 1;
            lane = match (0..lanes).find(|l| *l != lane && self.lane_open(&site, *l)) {
                Some(other) => other,
                None if self.lane_open(&site, lane) => lane,
                None => return Err(Error::Http(err)),
            };
            self.moved.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// One request on one lane: its turn, the retries, and what the answer says about the lane.
    #[allow(clippy::too_many_arguments)]
    async fn send_on(&self, site: &str, lane: usize, two: bool, url: &str, body: &Body<'_>, headers: &[(&str, &str)], delay: Duration, follow: bool) -> Result<Response> {
        let mut attempt = 0;
        loop {
            self.wait_turn(site, lane, delay).await;
            let res = match self.fallback(lane, two, url, body, headers, follow).await {
                Ok(res) => res,
                Err(e) => {
                    if two {
                        self.note_network(site, lane, true);
                        // What the trouble was: the first 30 since the start, then each 50th.
                        static SEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
                        let n = SEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if n < 30 || n % 50 == 0 {
                            let mut why = e.to_string();
                            let mut src = std::error::Error::source(&e);
                            while let Some(s) = src {
                                why.push_str(": ");
                                why.push_str(&s.to_string());
                                src = s.source();
                            }
                            eprintln!("net: {site} lane {} network trouble #{}: {why}", lane + 1, n + 1);
                        }
                    }
                    return Err(e);
                }
            };
            if two {
                self.note_network(site, lane, false);
            }
            if (res.status == 429 || res.status >= 500) && !res.is_challenge() && attempt < 4 {
                self.retried.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                tokio::time::sleep(delay * 2u32.pow(attempt)).await;
                attempt += 1;
                continue;
            }
            if res.status == 429 {
                self.note(site, lane, Some("rate limit"));
            } else if matches!(res.status, 403 | 406) && !res.is_challenge() {
                // A plain refusal (Weedmaps answered every menu 406 for hours on 2026-11-15 while each refresh kept
                // asking): slow down, and rest the site after three in a row.
                self.note(site, lane, Some(if res.status == 403 { "403 refused" } else { "406 refused" }));
            } else if res.is_challenge() {
                self.note(site, lane, Some("bot check"));
            } else if res.ok() {
                self.note(site, lane, None);
            }
            return Ok(res);
        }
    }

    pub async fn get(&self, url: &str, delay: Duration) -> Result<Response> {
        self.request(url, Body::None, &[], delay).await
    }

    /// A large file (a phone's state file): the first client, no pacing or retries, and `timeout` for the whole of it
    /// rather than the usual 90 seconds.
    pub async fn download(&self, url: &str, timeout: Duration) -> Result<Response> {
        self.send_once(0, 0, url, &Body::None, &[], true, Some(timeout)).await
    }

    /// `download` with headers of its own (a conditional request: `if-none-match`, `if-modified-since`).
    pub async fn download_with(&self, url: &str, timeout: Duration, headers: &[(&str, &str)]) -> Result<Response> {
        self.send_once(0, 0, url, &Body::None, headers, true, Some(timeout)).await
    }

    pub async fn post_json(&self, url: &str, body: &serde_json::Value, headers: &[(&str, &str)], delay: Duration) -> Result<Response> {
        self.request(url, Body::Json(body), headers, delay).await
    }

    /// One request with one named client: no pacing, fallback or retries. For checking which clients a site answers.
    pub async fn probe(&self, client: &str, url: &str, body: Body<'_>, headers: &[(&str, &str)]) -> Result<Response> {
        let i = self.lanes[0].iter().position(|(n, _)| *n == client).expect("a name from client_names");
        self.send_once(0, i, url, &body, headers, true, None).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites() {
        assert_eq!(site_of("https://api-g.weedmaps.com/discovery/v1/x"), "weedmaps.com");
        assert_eq!(site_of("https://dutchie.com/graphql"), "dutchie.com");
        assert_eq!(site_of("https://search.iheartjane.com:443/1/indexes"), "iheartjane.com");
        assert_eq!(host_of("https://search.iheartjane.com/1/indexes?x"), "search.iheartjane.com");
    }

    const LEAFLY_URL: &str = "https://leafly.com/";

    fn leafly(lanes: usize) -> Net {
        Net::with_lanes(LEAFLY, lanes, "").expect("clients")
    }

    #[test]
    fn one_lane_rests_the_site_as_before() {
        let net = leafly(1);
        assert!(net.lane_report().is_empty());
        for _ in 0..REFUSALS_TO_PAUSE {
            net.note(LEAFLY, 0, Some("rate limit"));
        }
        assert!(matches!(net.check_open(LEAFLY_URL), Err(Error::Paused { .. })));
    }

    #[tokio::test]
    async fn stores_are_spread_over_the_lanes_and_given_back() {
        let net = leafly(2);
        let lanes = net
            .on_lane(LEAFLY_URL, async {
                let second = net.on_lane(LEAFLY_URL, async { (LANE.get(), net.on_lane(LEAFLY_URL, async { LANE.get() }).await) }).await;
                (LANE.get(), second.0, second.1)
            })
            .await;
        assert_eq!(lanes, (0, 1, 0));
        assert!(locked(&net.sites).values().all(|s| s.holding == 0));
    }

    #[tokio::test]
    async fn refusals_rest_their_own_lane_and_arent_moved() {
        let net = leafly(2);
        for _ in 0..REFUSALS_TO_PAUSE {
            net.note(LEAFLY, 0, Some("rate limit"));
        }
        // Lane 2 goes on, and new stores are put on it.
        assert!(net.check_open(LEAFLY_URL).is_ok());
        assert_eq!(net.on_lane(LEAFLY_URL, async { LANE.get() }).await, 1);
        // A store that was on lane 1 fails; its request isn't asked on lane 2.
        match LANE.scope(0, net.get(LEAFLY_URL, Duration::ZERO)).await {
            Err(Error::Paused { site, .. }) => assert_eq!(site, "leafly.com lane 1"),
            other => panic!("asked anyway: {:?}", other.map(|r| r.status)),
        }
        for _ in 0..REFUSALS_TO_PAUSE {
            net.note(LEAFLY, 1, Some("bot check"));
        }
        assert!(matches!(net.check_open(LEAFLY_URL), Err(Error::Paused { .. })));
    }

    #[test]
    fn network_trouble_rests_a_lane_and_an_answer_ends_it() {
        let net = leafly(2);
        for _ in 0..NET_ERRORS_TO_REST - 1 {
            net.note_network(LEAFLY, 1, true);
        }
        assert!(net.lane_open(LEAFLY, 1));
        net.note_network(LEAFLY, 1, true);
        assert!(!net.lane_open(LEAFLY, 1));
        assert!(net.lane_open(LEAFLY, 0) && net.check_open(LEAFLY_URL).is_ok());
        // The rest is over and the first request fails too: twice the rest.
        locked(&net.sites).get_mut(&(LEAFLY.to_owned(), 1)).unwrap().down = Some(Instant::now());
        net.note_network(LEAFLY, 1, true);
        assert_eq!(locked(&net.sites)[&(LEAFLY.to_owned(), 1)].down_for, NET_REST * 2);
        assert!(!net.lane_open(LEAFLY, 1));
        net.note_network(LEAFLY, 1, false);
        assert!(net.lane_open(LEAFLY, 1));
        // Both lanes without a network: the site is paused, as with one lane.
        for lane in 0..2 {
            for _ in 0..NET_ERRORS_TO_REST {
                net.note_network(LEAFLY, lane, true);
            }
        }
        assert!(matches!(net.check_open(LEAFLY_URL), Err(Error::Paused { .. })));
    }

    #[test]
    fn a_lane_two_that_cant_be_set_up_is_left_out() {
        let net = Net::with_lanes(LEAFLY, 2, "http://[not an address").expect("lane 1 alone");
        assert_eq!(net.lanes_of(LEAFLY), 1);
        assert_eq!(net.lanes.len(), 1);
    }

    #[test]
    fn lane_two_by_ipv6() {
        assert_eq!(lane2_from("ipv6"), Some("::".parse().unwrap()));
        assert_eq!(lane2_from("2001:db8::7"), Some("2001:db8::7".parse().unwrap()));
        assert_eq!(lane2_from("socks5://10.0.0.2:1080"), None);
        assert_eq!(lane2_from(""), None);
        assert_eq!(Net::with_lanes(LEAFLY, 2, "ipv6").expect("clients").lanes_of(LEAFLY), 2);
    }

    /// Lane 1 held to IPv4 still reaches a server on this machine, and lane 2 by IPv6 can't reach an IPv4-only one:
    /// its requests are answered by lane 1.
    #[tokio::test]
    async fn lanes_keep_to_their_own_address_family() {
        let port = local_server().await;
        let url = format!("http://127.0.0.1:{port}/menu");
        let site = site_of(&url);
        let net = Net::with_lanes(&site, 2, "ipv6").expect("clients");
        let res = LANE.scope(0, net.get(&url, Duration::from_millis(1))).await.expect("lane 1 by IPv4");
        assert!(res.ok());
        let res = LANE.scope(1, net.get(&url, Duration::from_millis(1))).await.expect("answered by lane 1");
        assert!(res.ok());
        let report = net.lane_report();
        assert!(report[0].contains("lane 1: 2 answers") && report[1].contains("lane 2: 0 answers, 0 refused, 1 network errors"), "{report:?}");
    }

    /// A state's pages, asked one after another outside any store's read, go by both lanes: the second doesn't wait
    /// out lane 1's gap.
    #[tokio::test]
    async fn pages_outside_a_store_take_the_free_lane() {
        let port = local_server().await;
        let url = format!("http://127.0.0.1:{port}/page");
        let site = site_of(&url);
        let net = Net::with_lanes(&site, 2, "").expect("clients");
        let started = Instant::now();
        for _ in 0..2 {
            assert!(net.get(&url, Duration::from_secs(5)).await.expect("answered").ok());
        }
        assert!(started.elapsed() < Duration::from_secs(4), "waited out a lane's gap: {:?}", started.elapsed());
        let report = net.lane_report();
        assert!(report[0].contains("lane 1: 1 answers") && report[1].contains("lane 2: 1 answers"), "{report:?}");
    }

    /// A server that refuses everything (403), standing in for an address the site bot-checks. As lane 2's proxy it
    /// answers lane 2's requests itself.
    async fn refusing_server() -> u16 {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut request = [0u8; 4096];
                    let _ = socket.read(&mut request).await;
                    let _ = socket.write_all(b"HTTP/1.1 403 Forbidden\r\ncontent-length: 2\r\nconnection: close\r\n\r\nno").await;
                });
            }
        });
        port
    }

    /// A state's page refused on lane 2 is answered by lane 1; inside a store's read it isn't moved.
    #[tokio::test]
    async fn a_page_refused_on_one_lane_is_asked_on_the_other() {
        let (port, refusing) = (local_server().await, refusing_server().await);
        let url = format!("http://127.0.0.1:{port}/page");
        let site = site_of(&url);
        let net = Net::with_lanes(&site, 2, &format!("http://127.0.0.1:{refusing}")).expect("clients");
        // Lane 1's turn is later, so the page goes to lane 2 first.
        locked(&net.sites).entry((site.clone(), 0)).or_default().next_slot = Some(Instant::now() + Duration::from_millis(300));
        let res = net.get(&url, Duration::from_millis(1)).await.expect("answered");
        assert!(res.ok() && res.text() == "ok");
        let report = net.lane_report();
        assert!(report[0].contains("lane 1: 1 answers") && report[1].contains("lane 2: 0 answers, 1 refused"), "{report:?}");
        let res = LANE.scope(1, net.get(&url, Duration::from_millis(1))).await.expect("an answer");
        assert_eq!(res.status, 403);
    }

    /// Two lanes with a store each: the next store goes to the lane whose turn comes first.
    #[tokio::test]
    async fn an_even_split_goes_to_the_lane_free_first() {
        let net = leafly(2);
        locked(&net.sites).entry((LEAFLY.to_owned(), 0)).or_default().next_slot = Some(Instant::now() + Duration::from_secs(5));
        let lane = net.on_lane(LEAFLY_URL, async { LANE.get() }).await;
        assert_eq!(lane, 1);
    }

    #[test]
    fn a_panic_holding_a_lock_stops_nobody() {
        let net = std::sync::Arc::new(leafly(2));
        let held = net.clone();
        let _ = std::thread::spawn(move || {
            let _sites = held.sites.lock().unwrap();
            panic!("on purpose, for the test");
        })
        .join();
        assert!(net.sites.is_poisoned());
        assert!(net.check_open(LEAFLY_URL).is_ok());
        net.note(LEAFLY, 0, None);
    }

    /// A server on this machine that answers every request 200; its port.
    async fn local_server() -> u16 {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut request = [0u8; 4096];
                    let _ = socket.read(&mut request).await;
                    let _ = socket.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok").await;
                });
            }
        });
        port
    }

    #[tokio::test]
    async fn a_dead_lane_two_fails_no_request() {
        let port = local_server().await;
        let url = format!("http://127.0.0.1:{port}/menu");
        let site = site_of(&url);
        // Lane 2 goes out by a proxy nobody is listening at.
        let net = Net::with_lanes(&site, 2, "http://127.0.0.1:1").expect("clients");
        for _ in 0..NET_ERRORS_TO_REST + 3 {
            // Every request from a store on lane 2.
            let res = LANE.scope(1, net.get(&url, Duration::from_millis(1))).await.expect("answered by lane 1");
            assert!(res.ok() && res.text() == "ok");
        }
        // Lane 2 rested after its five failures; the last three requests went straight by lane 1.
        assert!(!net.lane_open(&site, 1) && net.lane_open(&site, 0));
        assert_eq!(net.moved.load(std::sync::atomic::Ordering::Relaxed), NET_ERRORS_TO_REST as u64);
        let report = net.lane_report();
        assert!(report[0].contains("lane 1: 8 answers, 0 refused, 0 network errors, open"), "{report:?}");
        assert!(report[1].contains("lane 2: 0 answers, 0 refused, 5 network errors, resting (network trouble)"), "{report:?}");
    }
}

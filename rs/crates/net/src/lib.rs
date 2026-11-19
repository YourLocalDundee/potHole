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

#[derive(Default)]
struct Site {
    next_slot: Option<Instant>,
    slowdown: f64,
    refusals: Vec<Instant>,
    paused: Option<(Instant, String)>,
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
    clients: Vec<(&'static str, wreq::Client)>,
    sites: Mutex<HashMap<String, Site>>,
    /// The client that last answered each host.
    answered_by: Mutex<HashMap<String, usize>>,
    /// Per site: requests answered and the seconds spent waiting for their answers (`answer_times`).
    answered: Mutex<HashMap<String, (u64, f64)>>,
    /// Requests asked again after a 429 or a 5xx (`retried`).
    retried: std::sync::atomic::AtomicU64,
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
        let clients = CLIENTS
            .iter()
            .map(|(name, profile)| {
                // wreq follows no redirects unless told to; fetch follows up to 20.
                let client = wreq::Client::builder()
                    .emulation(*profile)
                    .timeout(Duration::from_secs(90))
                    .redirect(wreq::redirect::Policy::limited(20))
                    .build()?;
                Ok((*name, client))
            })
            .collect::<Result<_>>()?;
        Ok(Net { clients, sites: Mutex::default(), answered_by: Mutex::default(), answered: Mutex::default(), retried: Default::default() })
    }

    /// Per site: requests answered so far and the seconds spent waiting for their answers.
    pub fn answer_times(&self) -> HashMap<String, (u64, f64)> {
        self.answered.lock().unwrap().clone()
    }

    /// How many requests were asked again after a 429 or a 5xx. A run's log shows only the ones that never got
    /// through, so this is how a pace that's a little too fast shows.
    pub fn retried(&self) -> u64 {
        self.retried.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn client_names() -> impl Iterator<Item = &'static str> {
        CLIENTS.iter().map(|(n, _)| *n)
    }

    /// Fails when the site is resting after refusals (`assertSourceOpen`).
    pub fn check_open(&self, url: &str) -> Result<()> {
        let site = site_of(url);
        let sites = self.sites.lock().unwrap();
        match sites.get(&site).and_then(|s| s.paused.as_ref()) {
            Some((until, reason)) if *until > Instant::now() => Err(Error::Paused { site, reason: reason.clone() }),
            _ => Ok(()),
        }
    }

    /// Waits for the site's turn. The slot is taken before waiting, so callers running at once queue up.
    async fn wait_turn(&self, url: &str, delay: Duration) {
        let at = {
            let mut sites = self.sites.lock().unwrap();
            let s = sites.entry(site_of(url)).or_default();
            let now = Instant::now();
            let at = s.next_slot.map_or(now, |t| t.max(now));
            s.next_slot = Some(at + delay.mul_f64(s.slowdown.max(1.0)));
            at
        };
        tokio::time::sleep_until(at.into()).await;
    }

    fn note(&self, url: &str, refused: Option<&str>) {
        let site = site_of(url);
        let mut sites = self.sites.lock().unwrap();
        let s = sites.entry(site.clone()).or_default();
        match refused {
            Some(why) if WATCHED.contains(&site.as_str()) => {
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

    async fn send_once(&self, client: usize, url: &str, body: &Body<'_>, headers: &[(&str, &str)], follow: bool, timeout: Option<Duration>) -> Result<Response> {
        let (name, c) = &self.clients[client];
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
            let mut a = self.answered.lock().unwrap();
            let e = a.entry(site_of(url)).or_default();
            e.0 += 1;
            e.1 += started.elapsed().as_secs_f64();
        }
        Ok(Response { status, body, headers, url: final_url, client: name, challenge_header })
    }

    /// The clients in the order to try them for this host: the one that answered last time first.
    fn order(&self, url: &str) -> Vec<usize> {
        let first = self.answered_by.lock().unwrap().get(&host_of(url)).copied().unwrap_or(0);
        std::iter::once(first).chain((0..self.clients.len()).filter(|i| *i != first)).collect()
    }

    /// Sends a request through each client in turn until one isn't met with a bot check or a refusal.
    async fn fallback(&self, url: &str, body: &Body<'_>, headers: &[(&str, &str)], follow: bool) -> Result<Response> {
        let mut last = None;
        for i in self.order(url) {
            match self.send_once(i, url, body, headers, follow, None).await {
                // A bot check, or a plain refusal of this client's look: Weedmaps' menus answer the browser clients
                // 406 with nothing (2026-11-15) and OkHttp 200, so the next client is asked and, getting through,
                // goes first for that host from then on.
                Ok(r) if r.is_challenge() || matches!(r.status, 403 | 406) => last = Some(Ok(r)),
                Ok(r) => {
                    self.answered_by.lock().unwrap().insert(host_of(url), i);
                    return Ok(r);
                }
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
        self.check_open(url)?;
        let mut attempt = 0;
        loop {
            self.wait_turn(url, delay).await;
            let res = self.fallback(url, &body, headers, follow).await?;
            if (res.status == 429 || res.status >= 500) && !res.is_challenge() && attempt < 4 {
                self.retried.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                tokio::time::sleep(delay * 2u32.pow(attempt)).await;
                attempt += 1;
                continue;
            }
            if res.status == 429 {
                self.note(url, Some("rate limit"));
            } else if matches!(res.status, 403 | 406) && !res.is_challenge() {
                // A plain refusal (Weedmaps answered every menu 406 for hours on 2026-11-15 while each refresh kept
                // asking): slow down, and rest the site after three in a row.
                self.note(url, Some(if res.status == 403 { "403 refused" } else { "406 refused" }));
            } else if res.is_challenge() {
                self.note(url, Some("bot check"));
            } else if res.ok() {
                self.note(url, None);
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
        self.send_once(0, url, &Body::None, &[], true, Some(timeout)).await
    }

    /// `download` with headers of its own (a conditional request: `if-none-match`, `if-modified-since`).
    pub async fn download_with(&self, url: &str, timeout: Duration, headers: &[(&str, &str)]) -> Result<Response> {
        self.send_once(0, url, &Body::None, headers, true, Some(timeout)).await
    }

    pub async fn post_json(&self, url: &str, body: &serde_json::Value, headers: &[(&str, &str)], delay: Duration) -> Result<Response> {
        self.request(url, Body::Json(body), headers, delay).await
    }

    /// One request with one named client: no pacing, fallback or retries. For checking which clients a site answers.
    pub async fn probe(&self, client: &str, url: &str, body: Body<'_>, headers: &[(&str, &str)]) -> Result<Response> {
        let i = self.clients.iter().position(|(n, _)| *n == client).expect("a name from client_names");
        self.send_once(i, url, &body, headers, true, None).await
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
}

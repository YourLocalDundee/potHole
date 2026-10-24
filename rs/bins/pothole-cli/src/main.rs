//! Hand runs: one area, one store, explain-search, migrate.
//!
//!   pothole-cli probe    which of net's clients each source answers (one request each, 5 s apart)

use net::{Body, Net};
use serde_json::json;
use std::time::Duration;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("probe") => probe().await,
        _ => {
            eprintln!("usage: pothole-cli probe");
            std::process::exit(2);
        }
    }
}

/// The search settings a Jane store page carries; the key is read each run and never saved or printed.
fn jane_settings(html: &str) -> Option<(String, String)> {
    let block = |id: &str| -> Option<serde_json::Value> {
        let start = html.find(&format!("id=\"{id}\""))?;
        let open = start + html[start..].find('>')? + 1;
        let close = open + html[open..].find("</script>")?;
        serde_json::from_str(&html[open..close]).ok()
    };
    let st = block("jane-app-settings")?;
    let sec = block("jane-app-secrets")?;
    Some((st["algoliaAppId"].as_str()?.to_owned(), sec["algoliaApiKey"].as_str()?.to_owned()))
}

/// One request per source per client, so a refresh can know which clients get through from here. This is the
/// check PLAN-REWRITE.md milestone 4 asks for: Dutchie and Jane answering with no curl or Perl.
async fn probe() {
    let net = Net::new().expect("clients");
    let gap = Duration::from_secs(5);
    let dutchie_query = json!({
        "query": "query FilteredDispensaries($f: dispensariesFilterInput!) { filteredDispensaries(filter: $f) { id cName name } }",
        "variables": { "f": { "nearLat": 36.87, "nearLng": -94.88, "distance": 15, "activeOnly": true, "sortBy": "distance", "type": "Dispensary" } },
    });
    let jane_page = "https://www.iheartjane.com/stores/6908/terrabis-springfield-mo-rec-med/menu";
    let weedmaps = "https://api-g.weedmaps.com/discovery/v1/listings?filter%5Bplural_types%5D%5B%5D=dispensaries&filter%5Bbounding_box%5D=36.7,-95.1,37.0,-94.7&page_size=5&page=1";
    let leafly = "https://consumer-api.leafly.com/api/dispensaries/v1/nfuze-dispensary";

    println!("{:<8} {:<16} {:>6}  answer", "client", "request", "status");
    for client in Net::client_names() {
        let row = |what: &str, r: &net::Result<net::Response>, note: String| match r {
            Ok(r) => {
                let answer = if r.is_challenge() { "bot check" } else if r.ok() { "ok" } else { "refused" };
                println!("{client:<8} {what:<16} {:>6}  {answer}{note}", r.status);
            }
            Err(e) => println!("{client:<8} {what:<16} {:>6}  error: {e}", "-"),
        };

        let r = net.probe(client, "https://dutchie.com/graphql", Body::Json(&dutchie_query), &[]).await;
        let n = r.as_ref().ok().and_then(|r| r.json().ok()).and_then(|v| v["data"]["filteredDispensaries"].as_array().map(Vec::len));
        row("dutchie graphql", &r, n.map_or(String::new(), |n| format!(", {n} stores near Miami, OK")));
        tokio::time::sleep(gap).await;

        let r = net.probe(client, "https://dutchie.com/cities", Body::None, &[]).await;
        row("dutchie page", &r, String::new());
        tokio::time::sleep(gap).await;

        let page = net.probe(client, jane_page, Body::None, &[]).await;
        let settings = page.as_ref().ok().filter(|r| r.ok()).and_then(|r| jane_settings(&r.text()));
        row("jane store page", &page, if settings.is_some() { ", search settings found".into() } else { String::new() });
        tokio::time::sleep(gap).await;
        if let Some((app, key)) = &settings {
            let body = json!({ "params": "aroundLatLng=37.21,-93.29&aroundRadius=80000&hitsPerPage=5" });
            let headers = [("x-algolia-api-key", key.as_str()), ("x-algolia-application-id", app.as_str())];
            let url = "https://search.iheartjane.com/1/indexes/stores-production/query";
            let r = net.probe(client, url, Body::Json(&body), &headers).await;
            let n = r.as_ref().ok().and_then(|r| r.json().ok()).and_then(|v| v["hits"].as_array().map(Vec::len));
            row("jane search", &r, n.map_or(String::new(), |n| format!(", {n} stores near Springfield, MO")));
            tokio::time::sleep(gap).await;
        }

        let r = net.probe(client, weedmaps, Body::None, &[]).await;
        row("weedmaps api", &r, String::new());
        tokio::time::sleep(gap).await;

        let r = net.probe(client, leafly, Body::None, &[]).await;
        row("leafly api", &r, String::new());
        tokio::time::sleep(gap).await;
    }
}

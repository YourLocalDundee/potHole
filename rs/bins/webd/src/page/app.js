// potHole on the web: the Android app's search, asked of minime (webd). Everything shown is put on the page as text,
// never as HTML, since names come from the stores' menus.
"use strict";

const $ = (id) => document.getElementById(id);
const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null) e.textContent = text;
  return e;
};
const money = (v) => (v == null ? "" : "$" + Number(v).toFixed(2));
const KEEP = "pothole.web";

let spot = null; // { lat, lon, label }
let lastState = "";

function saved() {
  try {
    return JSON.parse(localStorage.getItem(KEEP) || "{}");
  } catch {
    return {};
  }
}

function keep() {
  const k = {
    spot,
    what: $("what").value,
    type: $("type").value,
    miles: $("miles").value,
    sort: $("sort").value,
    sale: $("sale").checked,
    group: $("group").checked,
  };
  try {
    localStorage.setItem(KEEP, JSON.stringify(k));
  } catch {}
}

function say(text, error) {
  const s = $("status");
  s.textContent = text;
  s.className = error ? "error" : "";
}

function setSpot(p) {
  spot = p;
  $("where").value = p.label;
  const s = $("spot");
  s.hidden = false;
  s.textContent = "Searching around " + p.label + ".";
  $("places").hidden = true;
}

async function ask(path) {
  const res = await fetch(path, { headers: { accept: "application/json" } });
  let body = {};
  try {
    body = await res.json();
  } catch {}
  if (!res.ok) throw new Error(body.error || "potHole couldn't be reached. Try again.");
  return body;
}

// Typed text to a place: the first match is used, and the others are offered in case it's the wrong one.
async function findPlace(text) {
  const found = (await ask("api/places?q=" + encodeURIComponent(text))).places || [];
  if (!found.length) throw new Error("No place called “" + text + "” was found. Try a city and state, or a ZIP code.");
  setSpot(found[0]);
  const box = $("places");
  box.replaceChildren();
  if (found.length > 1) {
    const other = el("button", "link", "Not the right place?");
    other.type = "button";
    const list = el("div", "others");
    list.hidden = true;
    other.addEventListener("click", () => {
      list.hidden = !list.hidden;
    });
    box.append(other, list);
    for (const p of found.slice(1, 5)) {
      const b = el("button", null, p.label);
      b.type = "button";
      b.addEventListener("click", () => {
        setSpot(p);
        search();
      });
      list.append(b);
    }
    box.hidden = false;
  }
}

// Refresh by demand, as the Android app does: the searched spot's menus are kept fresh on minime. A random id for
// this browser and the spot, about once an hour for each 5-mile square.
function checkIn(lat, lon) {
  try {
    let id = localStorage.getItem("pothole.id");
    if (!id) {
      id = crypto.randomUUID ? crypto.randomUUID() : String(Math.random()).slice(2) + Date.now();
      localStorage.setItem("pothole.id", id);
    }
    const cell = Math.floor(lat / 0.07) + "," + Math.floor(lon / 0.07);
    const last = JSON.parse(localStorage.getItem("pothole.pin") || "{}");
    if (last.cell === cell && Date.now() - last.at < 3600000) return;
    localStorage.setItem("pothole.pin", JSON.stringify({ cell, at: Date.now() }));
    const body = JSON.stringify({ profile: id, pins: [{ lat: +lat.toFixed(4), lon: +lon.toFixed(4) }] });
    fetch("/checkin", { method: "POST", headers: { "content-type": "application/json" }, body, keepalive: true }).catch(() => {});
  } catch {}
}

async function search() {
  const go = $("go");
  go.disabled = true;
  try {
    const where = $("where").value.trim();
    if (!spot || (where && where !== spot.label)) {
      if (!where) throw new Error("Type a city or ZIP code, or tap Use my location.");
      say("Finding " + where + "…");
      await findPlace(where);
    }
    keep();
    say("Searching…");
    $("results").replaceChildren();
    const q = new URLSearchParams({
      lat: spot.lat,
      lon: spot.lon,
      miles: $("miles").value,
      q: $("what").value.trim(),
      type: $("type").value,
      sort: $("sort").value,
      sale: $("sale").checked ? "1" : "0",
      group: $("group").checked ? "1" : "0",
    });
    const found = await ask("api/search?" + q);
    checkIn(spot.lat, spot.lon);
    show(found);
  } catch (e) {
    say(e.message, true);
  } finally {
    go.disabled = false;
  }
}

function show(f) {
  lastState = f.state;
  const list = $("results");
  list.replaceChildren();
  if (!f.rows.length) {
    say("Nothing found within " + $("miles").value + " miles. Try more miles, another type, or fewer words.");
    return;
  }
  const n = f.offers.toLocaleString();
  say(n + (f.offers === 1 ? " offer" : " offers") + " at " + f.storesMatched + (f.storesMatched === 1 ? " store" : " stores") + ", " + f.stateName + ".");
  for (const r of f.rows) {
    const s = f.stores[r.store] || {};
    const li = el("li");
    li.append(el("div", "name", r.name));
    const price = el("div", "price");
    const was = r.was != null && r.was > r.price ? r.was : r.listed > r.price ? r.listed : null;
    if (was != null) price.append(el("span", "was", money(was)));
    price.append(document.createTextNode(money(r.price)));
    li.append(price);
    const what = [r.brand, r.size, r.type, r.thc != null ? r.thc + (r.thcUnit === "mg" ? " mg THC" : "% THC") : null].filter(Boolean).join(" · ");
    li.append(el("div", "what", what));
    const per = r.perG != null ? money(r.perG) + "/g" : r.per100mg != null ? money(r.per100mg) + "/100 mg" : "";
    li.append(el("div", "per", per));
    const where = el("div", "where");
    const b = el("button", null, s.name || "Store");
    b.type = "button";
    b.addEventListener("click", () => openStore(r.store));
    where.append(b);
    const bits = [s.city, r.miles != null ? r.miles.toFixed(1) + " mi" : null];
    if (r.stores > 1) bits.push("also at " + (r.stores - 1) + (r.stores === 2 ? " other store" : " other stores"));
    if (s.menuDays != null && s.menuDays >= 7) bits.push("menu " + s.menuDays + " days old");
    where.append(document.createTextNode(" · " + bits.filter(Boolean).join(" · ")));
    li.append(where);
    list.append(li);
  }
  if (f.offers > f.rows.length) {
    list.append(el("li", "more", "Showing the first " + f.rows.length + ". Add words or a type to narrow it down."));
  }
}

function safeLink(url) {
  if (!url) return null;
  try {
    const u = new URL(/^https?:\/\//i.test(url) ? url : "https://" + url);
    return u.protocol === "https:" || u.protocol === "http:" ? u.href : null;
  } catch {
    return null;
  }
}

function link(text, href) {
  const a = el("a", null, text);
  a.href = href;
  if (/^https?:/.test(href)) {
    a.target = "_blank";
    a.rel = "noopener noreferrer";
  }
  return a;
}

const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

async function openStore(id) {
  const box = $("storeBody");
  box.replaceChildren(el("p", "quiet", "Loading…"));
  const d = $("store");
  if (!d.open) d.showModal();
  try {
    const s = await ask("api/store?st=" + encodeURIComponent(lastState) + "&id=" + id);
    box.replaceChildren();
    box.append(el("h2", null, s.name));
    if (s.status) box.append(el("p", s.openNow === true ? "open" : s.openNow === false ? "closed" : "", s.status));
    const place = [s.address, s.city, s.zip].filter(Boolean).join(", ");
    if (place) box.append(el("p", null, place));
    const links = el("div", "links");
    const q = encodeURIComponent([s.name, place].filter(Boolean).join(", "));
    links.append(link("Apple Maps", "https://maps.apple.com/?q=" + q + "&ll=" + s.lat + "," + s.lon));
    links.append(link("Google Maps", "https://www.google.com/maps/search/?api=1&query=" + s.lat + "," + s.lon));
    if (s.phone) links.append(link("Call", "tel:" + String(s.phone).replace(/[^0-9+]/g, "")));
    const web = safeLink(s.website);
    if (web) links.append(link("Website", web));
    box.append(links);
    if (s.week && s.week.length) {
      box.append(el("h3", null, "Hours"));
      const ul = el("ul");
      for (const w of s.week) ul.append(el("li", null, w));
      box.append(ul);
    }
    if (s.deals && s.deals.length) {
      box.append(el("h3", null, "Deals"));
      const ul = el("ul");
      for (const x of s.deals) {
        const days = x.weekdays && x.weekdays.length && x.weekdays.length < 7 ? " (" + x.weekdays.map((i) => DAYS[i]).join(", ") + ")" : "";
        const who = x.for && x.for.length ? " For " + x.for.join(", ") + "." : "";
        ul.append(el("li", null, [x.title, x.label].filter(Boolean).join(": ") + days + "." + who));
      }
      box.append(ul);
    }
  } catch (e) {
    box.replaceChildren(el("p", "error", e.message));
  }
}

function useMyLocation() {
  if (!navigator.geolocation) return say("This browser can't share its location. Type a city or ZIP code.", true);
  say("Finding you…");
  navigator.geolocation.getCurrentPosition(
    (p) => {
      setSpot({ lat: p.coords.latitude, lon: p.coords.longitude, label: "My location" });
      search();
    },
    () => say("Location wasn't shared. Type a city or ZIP code instead.", true),
    { enableHighAccuracy: false, timeout: 15000, maximumAge: 600000 },
  );
}

document.addEventListener("DOMContentLoaded", () => {
  const k = saved();
  if (k.spot && typeof k.spot.lat === "number") setSpot(k.spot);
  for (const id of ["what", "type", "miles", "sort"]) if (k[id] != null) $(id).value = k[id];
  $("sale").checked = !!k.sale;
  $("group").checked = !!k.group;
  $("ask").addEventListener("submit", (e) => {
    e.preventDefault();
    document.activeElement && document.activeElement.blur();
    search();
  });
  $("here").addEventListener("click", useMyLocation);
  $("close").addEventListener("click", () => $("store").close());
  $("store").addEventListener("click", (e) => {
    if (e.target === $("store")) $("store").close();
  });
});

"use client";

import { useCallback, useEffect, useState } from "react";
import { api } from "@/lib/api";
import { REGISTRY_STATES } from "@/lib/registry-states";
import { ago, dateTime } from "../ui";
import styles from "../App.module.css";

interface Area {
  id: number; source: string; args: Record<string, string>; every_hours: number; enabled: boolean; last_run_at: string | null;
  next_run_at: string | null; requested_at: string | null;
  /** Refresh tiers (PLAN-SCALE.md 1c): the area's state, whether it's one of Joseph's, searched lately, and how often it really comes due. */
  state: string | null; core: boolean; used: boolean; due_hours: number;
  /** Minutes its last finished refresh took. */
  last_minutes: number | null;
}

/** "1 h 20 min", "35 min". */
const duration = (min: number) => {
  const m = Math.max(1, Math.round(min));
  return m < 60 ? `${m} min` : `${Math.floor(m / 60)} h${m % 60 ? ` ${m % 60} min` : ""}`;
};

/** Time left for a running refresh, from its own pace so far. */
function timeLeft(r: Run, now: number): string | null {
  const done = r.stores_ok + r.stores_kept + r.stores_failed;
  if (!done || !r.stores_total || done >= r.stores_total) return null;
  const perStore = (now - Date.parse(r.started_at)) / 60000 / done;
  return `about ${duration(perStore * (r.stores_total - done))} left`;
}

const hoursText = (h: number) => (h < 48 ? `${h} h` : `${h / 24} d`);
interface Run {
  id: number; source: string; args: Record<string, string>; trigger: string; started_at: string; finished_at: string | null;
  status: string; stores_total: number; stores_ok: number; stores_kept: number; stores_failed: number; items: number; failure_count: number;
}
interface Status {
  areas: Area[]; runs: Run[];
  scheduler: { started: boolean; running: string | null; lastError: string | null; held?: string | null };
  /** Sources resting after their site refused potHole (PLAN-SCALE.md 2e). */
  pauses?: { source: string; until: string; reason: string }[];
  stats: { stores: number; items: number; newest_menu: string | null; oldest_menu: string | null };
}

const BOX_SOURCES: Record<string, string> = { weedmaps: "Weedmaps", dutchie: "Dutchie", jane: "Jane", websites: "Store websites" };

const describe = (source: string, args: Record<string, string>) =>
  BOX_SOURCES[source] ? `${BOX_SOURCES[source]} box ${args.bbox}${args.noMenus ? " (stores only)" : ""}`
    : source === "omma" ? "OMMA license check (Oklahoma)"
    : source === "registry" ? `State license list (${args.inState})`
    : args.towns ? `Leafly ${args.state}: ${args.towns}` : args.bbox ? `Leafly box ${args.bbox}` : `Leafly, all of ${args.state}`;

interface Setup { status: { states: number; stores: number; items: number; areas: number; runs: number } }

/** First-run steps: state outlines, a starting area, the first refresh. Hidden once there are menus. */
function SetupSteps({ onChange }: { onChange: () => void }) {
  const [s, setS] = useState<Setup["status"] | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const load = useCallback(() => {
    api<Setup>("/api/setup").then((r) => setS(r.status)).catch((e) => setError((e as Error).message));
  }, []);
  useEffect(load, [load]);
  if (!s || (s.states > 0 && s.items > 0)) return null;
  async function run(action: string) {
    setBusy(action);
    setError(null);
    try {
      await api("/api/setup", { body: { action } });
      load();
      onChange();
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(null);
    }
  }
  return (
    <div className={styles.card}>
      <h3>Getting started</h3>
      <ol>
        <li>
          State outlines (for &quot;stay inside state&quot;): {s.states ? `${s.states} loaded ✓` : (
            <button type="button" onClick={() => run("load-states")} disabled={!!busy}>{busy === "load-states" ? "Loading…" : "Load them"}</button>
          )}
        </li>
        <li>
          Areas to pull stores and menus from: {s.areas ? `${s.areas} set ✓` : (
            <button type="button" onClick={() => run("starter-areas")} disabled={!!busy}>Add northeast Oklahoma (Tulsa to Miami)</button>
          )}{" "}<span className={styles.hint}>or search a place on the Search screen and press <b>Load stores and menus here</b>.</span>
        </li>
        <li>Press <b>Refresh now</b> on an area below. The first Weedmaps refresh of the northeast Oklahoma area takes about 15 minutes.</li>
      </ol>
      {error && <p className={styles.error}>{error}</p>}
    </div>
  );
}

/** Menu refreshes: the areas kept up to date, "refresh now", and a report for every run. */
export default function DataView() {
  const [st, setSt] = useState<Status | null>(null);
  // When the status was read: time left and what's due are worked out from it.
  const [now, setNow] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [log, setLog] = useState<{ id: number; text: string; failures: { store: string; error: string }[] } | null>(null);
  const [add, setAdd] = useState({ source: "weedmaps", bbox: "", state: "oklahoma", towns: "", everyHours: 12 });

  const load = useCallback(() => {
    api<Status>("/api/refresh").then((r) => { setSt(r); setNow(Date.now()); }).catch((e) => setError((e as Error).message));
  }, []);
  useEffect(() => {
    load();
    const t = setInterval(load, 5000);
    return () => clearInterval(t);
  }, [load]);

  async function call(body: unknown, method = "POST") {
    setError(null);
    try {
      await api("/api/refresh", { method, body });
      load();
    } catch (e) {
      setError((e as Error).message);
    }
  }

  async function showLog(id: number) {
    const r = await api<{ run: { log: string; failures: { store: string; error: string }[] } }>(`/api/runs/${id}`);
    setLog({ id, text: r.run.log, failures: r.run.failures });
  }

  const running = st?.runs.filter((r) => r.status === "running") ?? [];
  // Areas due or asked for that aren't running yet, in the order the worker takes them.
  const busy = (a: Area) => running.some((r) => r.source === a.source && JSON.stringify(r.args) === JSON.stringify(a.args));
  const queue = (st?.areas ?? [])
    .filter((a) => !busy(a) && (a.requested_at || (a.enabled && (!a.next_run_at || Date.parse(a.next_run_at) <= now))))
    .sort((a, b) => (a.requested_at ? 0 : 1) - (b.requested_at ? 0 : 1) || Date.parse(a.last_run_at ?? "1970") - Date.parse(b.last_run_at ?? "1970"));
  // The longest source's share: sources run side by side, one area each.
  const bySource = new Map<string, number>();
  for (const a of queue) bySource.set(a.source, (bySource.get(a.source) ?? 0) + (a.last_minutes ?? 0));
  const queueMinutes = Math.max(0, ...bySource.values());
  return (
    <div className={styles.view}>
      <h2>Data</h2>
      {st && (
        <p>
          {st.stats.stores} stores, {st.stats.items.toLocaleString()} menu items.
          {st.stats.newest_menu && ` Newest menu ${ago(st.stats.newest_menu)}, oldest ${ago(st.stats.oldest_menu)}.`}
          {" "}Scheduled refresh is {st.scheduler.started ? "on" : "off in this server"}
          {st.scheduler.lastError ? ` (last error: ${st.scheduler.lastError})` : ""}.
        </p>
      )}
      {st?.scheduler.held && <p className={styles.notice}>{st.scheduler.held}.</p>}
      {st?.pauses?.map((p) => (
        <p key={p.source} className={styles.error}>
          {p.source} is paused until {dateTime(p.until)} because its site started refusing potHole ({p.reason}). Its areas
          wait until then; the other sources keep going.
        </p>
      ))}
      {running.map((r) => (
        <p key={r.id} className={styles.notice}>
          Refreshing {describe(r.source, r.args)}: {r.stores_ok + r.stores_kept + r.stores_failed} of {r.stores_total || "?"} stores
          {timeLeft(r, now) ? `, ${timeLeft(r, now)}` : "…"}
        </p>
      ))}
      {queue.length > 0 && (
        <details>
          <summary>Waiting to run: {queue.length} area{queue.length === 1 ? "" : "s"}
            {queueMinutes > 0 ? `, about ${duration(queueMinutes)} of refreshing (sources run side by side)` : ""}</summary>
          <ol>
            {queue.map((a) => (
              <li key={a.id}>
                {describe(a.source, a.args)}{a.requested_at ? " (asked for)" : !a.last_run_at ? " (first load)" : ""}
                {a.last_minutes ? ` · took ${duration(a.last_minutes)} last time` : ""}
              </li>
            ))}
          </ol>
        </details>
      )}
      {error && <p className={styles.error}>{error}</p>}
      <SetupSteps onChange={load} />

      <h3>Areas kept up to date</h3>
      <p className={styles.hint}>
        Every area added here or from the Search screen (or loaded with <code>npm run ingest</code>) is refreshed when it&apos;s due
        while potHole is open, one area per source at a time (Dutchie and Weedmaps can run side by side), with its stores spread
        out so they aren&apos;t all fetched at once. <b>Refresh now</b> queues an area ahead of the schedule. Turn the schedule off
        in Settings.
      </p>
      <div className={styles.scrollX}>
        <table className={styles.table}>
          <thead><tr><th>Area</th><th>Every</th><th>Last refresh</th><th>Next</th><th>On</th><th></th></tr></thead>
          <tbody>
            {st?.areas.map((a) => (
              <tr key={a.id}>
                <td>{describe(a.source, a.args)}{a.state && ` · ${a.state}`}</td>
                <td><select value={a.every_hours} onChange={(e) => call({ id: a.id, everyHours: Number(e.target.value) }, "PATCH")}>
                  {[6, 12, 24, 48, 168].map((h) => <option key={h} value={h}>{h < 48 ? `${h} h` : `${h / 24} d`}</option>)}
                  {![6, 12, 24, 48, 168].includes(a.every_hours) && <option value={a.every_hours}>{a.every_hours} h</option>}
                </select>
                {a.due_hours !== a.every_hours && (
                  <span className={styles.hint}>
                    {" "}now {hoursText(a.due_hours)}: {a.core ? "the last pass took longer" : a.used ? "outside your states" : "not searched in 2 weeks"}
                  </span>
                )}</td>
                <td>{a.last_run_at ? ago(a.last_run_at) : "never"}</td>
                <td>{a.requested_at ? "queued" : a.enabled ? (a.next_run_at ? dateTime(a.next_run_at) : "soon") : "off"}</td>
                <td><input type="checkbox" checked={a.enabled} aria-label="Refresh on schedule" onChange={(e) => call({ id: a.id, enabled: e.target.checked }, "PATCH")} /></td>
                <td className={styles.row}>
                  <button type="button" disabled={!!a.requested_at} onClick={() => call({ areaId: a.id })}>{a.requested_at ? "Queued" : "Refresh now"}</button>
                  <button type="button" onClick={async () => { await api(`/api/refresh?id=${a.id}`, { method: "DELETE" }); load(); }}>Remove</button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {st && !st.areas.length && <p className={styles.hint}>No areas yet.</p>}

      <details className={styles.group}>
        <summary>Add an area</summary>
        <div className={styles.form}>
          <label>Source
            <select value={add.source} onChange={(e) => setAdd({ ...add, source: e.target.value })}>
              <option value="dutchie">Dutchie (stores, specials and menus; its menus are used first)</option>
              <option value="weedmaps">Weedmaps (stores, deals; menus for stores without a Dutchie menu)</option>
              <option value="jane">Jane (stores, specials; menus for stores without a Dutchie or Weedmaps menu)</option>
              <option value="websites">Store websites (what each runs on; menus from Dutchie-run sites)</option>
              <option value="leafly">Leafly (stores, hours, deals; menus for stores without a Dutchie or Weedmaps menu)</option>
              <option value="omma">OMMA license check (Oklahoma license numbers potHole has)</option>
              <option value="registry">State license list (every licensed store, including ones with no menu online)</option>
            </select>
          </label>
          {add.source === "omma" ? null : add.source === "registry" ? (
            <label>State{" "}
              <select value={add.state} onChange={(e) => setAdd({ ...add, state: e.target.value })}>
                <option value="">Pick one</option>
                {REGISTRY_STATES.map((s) => <option key={s} value={s}>{s}</option>)}
              </select>
            </label>
          ) : BOX_SOURCES[add.source] ? (
            <label>Box: minLat,minLon,maxLat,maxLon
              <input value={add.bbox} placeholder="36.0,-96.6,37.1,-94.4" onChange={(e) => setAdd({ ...add, bbox: e.target.value })} />
            </label>
          ) : (
            <>
              <label>State (as in Leafly&apos;s address, e.g. oklahoma)
                <input value={add.state} onChange={(e) => setAdd({ ...add, state: e.target.value })} />
              </label>
              <label>Towns, comma-separated
                <input value={add.towns} placeholder="miami,grove,vinita" onChange={(e) => setAdd({ ...add, towns: e.target.value })} />
              </label>
            </>
          )}
          <button type="button" className={styles.primary} onClick={() => call({
            source: add.source, everyHours: add.everyHours,
            args: add.source === "omma" ? { state: "oklahoma" } : add.source === "registry" ? { inState: add.state }
              : BOX_SOURCES[add.source] ? { bbox: add.bbox.replace(/\s+/g, "") } : { state: add.state, towns: add.towns.replace(/\s+/g, "") },
          })}>Add</button>
        </div>
      </details>

      <h3>Refresh runs</h3>
      <div className={styles.scrollX}>
        <table className={styles.table}>
          <thead><tr><th>Started</th><th>Area</th><th>How</th><th>Result</th><th>Stores</th><th>Items</th><th></th></tr></thead>
          <tbody>
            {st?.runs.map((r) => (
              <tr key={r.id}>
                <td>{dateTime(r.started_at)}</td>
                <td>{describe(r.source, r.args)}</td>
                <td>{r.trigger}</td>
                <td className={r.status === "failed" ? styles.error : r.status === "partial" ? styles.flags : ""}>{r.status}</td>
                <td>{r.stores_ok} ok{r.stores_kept ? `, ${r.stores_kept} kept last menu` : ""}{r.stores_failed ? `, ${r.stores_failed} failed` : ""} of {r.stores_total}</td>
                <td>{r.items.toLocaleString()}</td>
                <td><button type="button" onClick={() => showLog(r.id)}>Report</button></td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {log && (
        <div className={styles.card}>
          <div className={styles.cardHead}><strong>Run {log.id}</strong><button type="button" onClick={() => setLog(null)}>Close</button></div>
          {log.failures.length > 0 && (
            <>
              <h3>Failures</h3>
              <ul className={styles.plainList}>{log.failures.map((f, i) => <li key={i}><b>{f.store}</b>: {f.error}</li>)}</ul>
            </>
          )}
          <pre className={styles.pre}>{log.text || "(no log)"}</pre>
        </div>
      )}
      <AccuracyChecks />
    </div>
  );
}

interface Check {
  id: number; checked_at: string; kind: string; source: string; label: string; matched: number; missing: number;
  extra: number; price_diff: number; changed: number; score: number | null;
  samples: { missing?: string[]; extra?: string[]; price?: string[]; menuAgeHours?: number };
}
interface Score { source: string; kind: string; checks: number; score: number; missing: number; extra: number; price_diff: number }

const SOURCE_LABELS: Record<string, string> = { weedmaps: "Weedmaps", dutchie: "Dutchie", jane: "Jane" };

/** Random accuracy checks (PLAN-SCALE.md step 4): a score per source and the latest checks with what didn't match. */
function AccuracyChecks() {
  const [data, setData] = useState<{ scores: Score[]; checks: Check[] } | null>(null);
  useEffect(() => {
    api<{ scores: Score[]; checks: Check[] }>("/api/accuracy").then(setData).catch(() => setData({ scores: [], checks: [] }));
  }, []);
  if (!data) return null;
  return (
    <>
      <h3>Accuracy checks</h3>
      <p className={styles.hint}>
        Once a day potHole fetches 10 random stores&apos; menus fresh (mostly in Oklahoma, Missouri and Michigan) and
        compares them size by size with what it shows, and checks which stores Weedmaps lists around 1 random town.
        Items the store changed after potHole&apos;s last refresh don&apos;t count against it.
      </p>
      {data.scores.length === 0 ? <p className={styles.hint}>No checks yet: the first runs an hour after the worker starts.</p> : (
        <ul className={styles.plainList}>
          {data.scores.map((x) => (
            <li key={`${x.kind}:${x.source}`}>
              <b>{SOURCE_LABELS[x.source] ?? x.source} {x.kind === "town" ? "store lists" : "menus"}: {x.score}%</b> match over
              {" "}{x.checks} check{x.checks === 1 ? "" : "s"} in the last 7 days
              {x.kind === "store" ? ` (${x.price_diff} price differences, ${x.missing} gone at the store, ${x.extra} missing from potHole)` : ""}
            </li>
          ))}
        </ul>
      )}
      {data.checks.length > 0 && (
        <details>
          <summary>Latest checks</summary>
          <ul className={styles.plainList}>
            {data.checks.map((c) => (
              <li key={c.id}>
                {dateTime(c.checked_at)} · {c.label} ({SOURCE_LABELS[c.source] ?? c.source}{c.kind === "town" ? " store list" : ""}):{" "}
                <b>{c.score ?? "?"}%</b> · {c.matched} match
                {c.price_diff ? `, ${c.price_diff} price` : ""}{c.missing ? `, ${c.missing} gone` : ""}{c.extra ? `, ${c.extra} not in potHole` : ""}
                {c.changed ? `, ${c.changed} changed since potHole's copy` : ""}
                {c.samples.menuAgeHours !== undefined ? ` · potHole's copy was ${c.samples.menuAgeHours} h old` : ""}
                {[...(c.samples.price ?? []), ...(c.samples.missing ?? []).map((m) => `gone: ${m}`),
                  ...(c.samples.extra ?? []).map((m) => `not in potHole: ${m}`)].length > 0 && (
                  <ul>
                    {[...(c.samples.price ?? []), ...(c.samples.missing ?? []).map((m) => `gone: ${m}`),
                      ...(c.samples.extra ?? []).map((m) => `not in potHole: ${m}`)].slice(0, 8).map((m) => <li key={m} className={styles.sub}>{m}</li>)}
                  </ul>
                )}
              </li>
            ))}
          </ul>
        </details>
      )}
    </>
  );
}

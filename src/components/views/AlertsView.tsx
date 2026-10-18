"use client";

import { useCallback, useEffect, useState } from "react";
import { api } from "@/lib/api";
import { dateTime } from "../ui";
import styles from "../App.module.css";

export interface Alert {
  id: number;
  saved_search_id: number | null;
  search_name: string | null;
  kind: string;
  title: string;
  body: string | null;
  created_at: string;
  read_at: string | null;
}

export default function AlertsView({ onChange }: { onChange: () => void }) {
  const [alerts, setAlerts] = useState<Alert[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    api<{ alerts: Alert[] }>("/api/alerts").then((r) => setAlerts(r.alerts)).catch((e) => setError((e as Error).message));
  }, []);
  useEffect(load, [load]);

  async function markRead(read: number[] | "all") {
    await api("/api/alerts", { body: { read } }).catch((e) => setError((e as Error).message));
    load();
    onChange();
  }

  return (
    <div className={styles.view}>
      <h2>Alerts</h2>
      <div className={styles.row}>
        <button type="button" onClick={() => markRead("all")} disabled={!alerts?.some((a) => !a.read_at)}>Mark all read</button>
      </div>
      {error && <p className={styles.error}>{error}</p>}
      {alerts && !alerts.length && <p className={styles.hint}>No alerts yet. Turn on an alert for a saved search on the Saved screen.</p>}
      <div className={styles.cards}>
        {alerts?.map((a) => (
          <div key={a.id} className={`${styles.card} ${a.read_at ? "" : styles.unread}`}>
            <div className={styles.cardHead}>
              <strong>{a.title}</strong>
              <span className={styles.hint}>{dateTime(a.created_at)}</span>
            </div>
            {a.body && <pre className={styles.pre}>{a.body}</pre>}
            {!a.read_at && <button type="button" onClick={() => markRead([a.id])}>Mark read</button>}
          </div>
        ))}
      </div>
    </div>
  );
}

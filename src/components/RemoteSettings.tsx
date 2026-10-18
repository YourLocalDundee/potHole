"use client";

// Settings > Server, in the phone app: where potHole on minime is, the owner key (optional), and the switch that
// tries the phone's own mode (src/lib/remote.ts).
import { useState, useSyncExternalStore } from "react";
import { getRemoteStatus, loadRemote, onRemoteStatus, saveRemote, type RemoteSettings as Settings } from "@/lib/remote";
import { ago } from "./ui";
import styles from "./App.module.css";

const STATE_TEXT = {
  off: "No server address: this phone uses its own data.",
  online: "Connected to minime.",
  offline: "Using this phone's own data",
  "wrong-key": "minime refused the access key. Using this phone's own data.",
} as const;

export default function RemoteSettings() {
  const [r, setR] = useState<Settings>(() => loadRemote());
  const [saved, setSaved] = useState(false);
  const s = useSyncExternalStore(onRemoteStatus, getRemoteStatus, getRemoteStatus);
  const save = (next: Settings) => { setR(next); saveRemote(next); setSaved(true); };
  return (
    <section className={styles.card}>
      <h3>Server</h3>
      <p className={styles.hint}>
        This phone gets its menus, searches and trips from potHole on minime; anyone with the app can use it.
        When minime can&apos;t be reached, or its menus are more than a day old, the phone switches to its own data
        and refreshes menus itself until minime is back.
      </p>
      <div className={styles.form}>
        <label>Address
          <input value={r.url} inputMode="url" autoCapitalize="none" autoCorrect="off" spellCheck={false}
            onChange={(e) => { setR({ ...r, url: e.target.value }); setSaved(false); }} />
        </label>
        <label>Owner key (leave empty; only for removing refresh areas and server-wide settings)
          <input type="password" value={r.key} autoCapitalize="none" autoCorrect="off" spellCheck={false}
            onChange={(e) => { setR({ ...r, key: e.target.value }); setSaved(false); }} />
        </label>
        <label className={styles.check}>
          <input type="checkbox" checked={r.pretendDown} onChange={(e) => save({ ...r, pretendDown: e.target.checked })} />
          Pretend minime is down (to try the phone&apos;s own mode before a trip)
        </label>
        <button type="button" className={styles.primary} onClick={() => save(r)}>Save</button>
      </div>
      <p className={styles.hint}>
        {STATE_TEXT[s.state]}
        {s.state === "offline" && s.reason ? `: ${s.reason}.` : ""}
        {s.lastRefresh ? ` minime's last refresh: ${ago(s.lastRefresh)}.` : ""}
        {saved ? " Saved." : ""}
      </p>
    </section>
  );
}

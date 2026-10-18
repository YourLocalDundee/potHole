"use client";

// Settings > Your profile: this device's private profile code, and switching to the code from another
// device so both show the same saved searches and alerts (src/lib/profile.ts).
import { useState } from "react";
import { getProfile, switchProfile } from "@/lib/profile";
import styles from "./App.module.css";

export default function ProfileSettings() {
  const [shown, setShown] = useState(false);
  const [code, setCode] = useState("");
  const [msg, setMsg] = useState<string | null>(null);
  const mine = typeof window === "undefined" ? "" : getProfile();
  return (
    <section className={styles.card}>
      <h3>Your profile</h3>
      <p className={styles.hint}>
        Your saved searches and alerts belong to this phone or browser, so other people using potHole don&apos;t see
        them. To have the same ones on another device, enter this code there. Keep it to yourself: anyone with the
        code sees your saved searches.
      </p>
      <p>
        Your code: <code>{shown ? mine : "••••••••••••••••••••••"}</code>{" "}
        <button type="button" onClick={() => setShown(!shown)}>{shown ? "Hide" : "Show"}</button>{" "}
        {shown && <button type="button" onClick={() => navigator.clipboard?.writeText(mine).then(() => setMsg("Copied."), () => undefined)}>Copy</button>}
      </p>
      <div className={styles.form}>
        <label>Code from your other device
          <input value={code} autoCapitalize="none" autoCorrect="off" spellCheck={false} onChange={(e) => setCode(e.target.value)} />
        </label>
        <button type="button" onClick={() => {
          if (!switchProfile(code)) return setMsg("That isn't a profile code.");
          setMsg("Switched. Your saved searches from the other device show up now.");
          setCode("");
          window.location.reload();
        }}>Use this code here</button>
      </div>
      {msg && <p className={styles.hint}>{msg}</p>}
    </section>
  );
}

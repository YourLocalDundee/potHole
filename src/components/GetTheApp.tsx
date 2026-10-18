"use client";

// Settings > Get the app, on the website: install it on this computer (Chrome or Edge), or download the
// Android app. Both use the same server, with no sign-in.
import { useSyncExternalStore } from "react";
import { canInstall, install, installed, onInstallChange } from "@/lib/install";
import styles from "./App.module.css";

export default function GetTheApp() {
  const offer = useSyncExternalStore(onInstallChange, canInstall, () => false);
  const android = typeof navigator !== "undefined" && /Android/i.test(navigator.userAgent);
  if (installed()) return null;
  return (
    <section className={styles.card}>
      <h3>Get the app</h3>
      {android ? (
        <p>
          <a className={styles.primary} href="/downloads/potHole.apk" download>Download the Android app</a>{" "}
          <span className={styles.hint}>
            About 29 MB. Open it when it&apos;s downloaded and allow installing when Android asks. It keeps working on its
            own data when this server can&apos;t be reached.
          </span>
        </p>
      ) : offer ? (
        <p>
          <button type="button" className={styles.primary} onClick={() => void install()}>Install potHole on this computer</button>{" "}
          <span className={styles.hint}>
            It opens in its own window, from the Start menu or the desktop. For a phone, open this page on the phone to
            download the Android app.
          </span>
        </p>
      ) : (
        <p className={styles.hint}>
          To install potHole as its own window, open this page in Chrome or Edge and choose <b>Install potHole</b> from
          the install icon in the address bar (or the browser&apos;s menu). On an Android phone, open this page there to
          download the Android app.
        </p>
      )}
    </section>
  );
}

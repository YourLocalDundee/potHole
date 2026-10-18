// Installing potHole from the website: Chrome and Edge offer it once the page has a manifest
// (src/app/manifest.ts). The offer comes as an event early on, so it's kept here until Settings shows
// the button.

interface InstallPrompt extends Event { prompt: () => Promise<void>; userChoice: Promise<{ outcome: string }> }

let offer: InstallPrompt | null = null;
const listeners = new Set<() => void>();

if (typeof window !== "undefined") {
  window.addEventListener("beforeinstallprompt", (e) => {
    e.preventDefault();
    offer = e as InstallPrompt;
    listeners.forEach((f) => f());
  });
  window.addEventListener("appinstalled", () => {
    offer = null;
    listeners.forEach((f) => f());
  });
}

export const canInstall = () => offer !== null;

export function onInstallChange(f: () => void) {
  listeners.add(f);
  return () => { listeners.delete(f); };
}

/** Shows the browser's install dialog. */
export async function install(): Promise<boolean> {
  if (!offer) return false;
  await offer.prompt();
  const { outcome } = await offer.userChoice;
  offer = null;
  listeners.forEach((f) => f());
  return outcome === "accepted";
}

/** True when potHole is running as an installed app window. */
export const installed = () =>
  typeof window !== "undefined" && window.matchMedia?.("(display-mode: standalone)").matches;

// This phone's or browser's private profile: a random id it makes for itself the first time and sends with
// every call (x-pothole-profile), so each person's saved searches and alerts stay their own on a shared server.
// No accounts or passwords. To use the same profile on another device, enter its code there (Settings).

const STORE = "pothole.profile";
const VALID = /^[A-Za-z0-9_-]{16,64}$/;
let memory: string | null = null;

function newId(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  return btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

/** This device's profile id, made on first use. */
export function getProfile(): string {
  if (memory) return memory;
  try {
    const saved = localStorage.getItem(STORE);
    if (saved && VALID.test(saved)) return (memory = saved);
    memory = newId();
    localStorage.setItem(STORE, memory);
  } catch {
    // no storage: a profile for this visit only
    memory ??= newId();
  }
  return memory;
}

/** Switches this device to another device's profile code. False when the code isn't valid. */
export function switchProfile(code: string): boolean {
  const c = code.trim();
  if (!VALID.test(c)) return false;
  memory = c;
  try {
    localStorage.setItem(STORE, c);
    // The cart on this device was the old profile's; the new one's comes from the server (src/lib/cart.ts).
    localStorage.removeItem("pothole.cart");
  } catch {
    // kept for this visit
  }
  return true;
}

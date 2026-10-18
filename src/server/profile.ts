// Which person a request is from: the private profile id their phone or browser makes for itself and sends
// with every call (x-pothole-profile, src/lib/profile.ts). There are no accounts or passwords; knowing the id
// is what makes it yours. Saved searches and their alerts belong to a profile.

const VALID = /^[A-Za-z0-9_-]{16,64}$/;

/** The request's profile id, or null (calls from before profiles, or scripts). */
export function profileOf(req: Request): string | null {
  const v = req.headers.get("x-pothole-profile");
  return v && VALID.test(v) ? v : null;
}

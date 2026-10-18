// The line across the top of the phone app while it uses its own data instead of minime's.
import { useSyncExternalStore } from "react";
import { getRemoteStatus, onRemoteStatus } from "@/lib/remote";

export default function RemoteBanner() {
  const s = useSyncExternalStore(onRemoteStatus, getRemoteStatus);
  if (s.state !== "offline" && s.state !== "wrong-key") return null;
  const text = s.state === "wrong-key"
    ? "minime refused the access key: check it in Settings. Using this phone's own data."
    : `Using this phone's own data: ${s.reason ?? "minime can't be reached"}.`;
  return (
    <div role="status" style={{
      background: "#fff4ce", color: "#5c4400", padding: "6px 16px", fontSize: 14, borderBottom: "1px solid #e6d28a",
    }}>
      {text}
    </div>
  );
}

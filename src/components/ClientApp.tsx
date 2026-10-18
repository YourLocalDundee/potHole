"use client";

import dynamic from "next/dynamic";

// The whole app runs in the browser: it reads the page address and device settings when it starts,
// and the phone app bundles the same code with no server rendering at all.
const App = dynamic(() => import("./App"), { ssr: false, loading: () => <p style={{ padding: 16 }}>Loading potHole…</p> });

export default function ClientApp() {
  return <App />;
}

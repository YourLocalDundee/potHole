// Guards the API against other websites: a page on another site open in your browser can't
// change anything here (save searches, edit settings, file reports). Requests that change data
// must come from this app's own pages. The phone app reaches the API through the LAN proxy
// (see src/lan/proxy.ts), which checks its access key and calls in from this machine.
import { NextResponse, type NextRequest } from "next/server";

const SAFE = new Set(["GET", "HEAD", "OPTIONS"]);

export function proxy(request: NextRequest) {
  if (SAFE.has(request.method)) return NextResponse.next();
  const origin = request.headers.get("origin");
  if (origin) {
    let host: string | null = null;
    try {
      host = new URL(origin).host;
    } catch {
      host = null;
    }
    if (host !== request.headers.get("host")) {
      return NextResponse.json({ error: "Requests from other sites are not allowed" }, { status: 403 });
    }
  }
  return NextResponse.next();
}

export const config = {
  matcher: "/api/:path*",
};

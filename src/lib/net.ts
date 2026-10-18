// Requests to other websites: menus, drive times, state outlines. The phone app swaps this file for
// mobile/src/server/net.ts, which goes through Android's own HTTP client (a web page can't set its
// User-Agent, and most of these sites don't take requests from another site's page).
import { execFile } from "node:child_process";

export function outFetch(url: string, init?: RequestInit): Promise<Response> {
  return fetch(url, init);
}

type Fetcher = (url: string, init?: RequestInit) => Promise<Response>;

/** Runs a program that makes the request and prints "status<TAB>content-type" and the body, in either order. */
function runClient(
  name: string, cmd: string, args: string[], stdin: string | null,
  parse: (out: Buffer) => { status: number; type: string; body: Buffer } | null,
): Promise<Response> {
  return new Promise((resolve, reject) => {
    const child = execFile(cmd, args, { encoding: "buffer", maxBuffer: 256 * 1024 * 1024, windowsHide: true },
      (err, stdout, stderr) => {
        if (err) {
          const why = stderr.toString().trim().split(/\r?\n/)[0] || err.message;
          return reject(new Error(why.startsWith(`${name}:`) ? why : `${name}: ${why}`));
        }
        const r = parse(stdout);
        if (!r) return reject(new Error(`${name}: no status in its output`));
        const headers = new Headers(r.type ? { "content-type": r.type } : {});
        resolve(new Response(r.status === 204 || r.status === 304 ? null : new Uint8Array(r.body), { status: r.status, headers }));
      });
    if (stdin !== null) child.stdin?.end(stdin);
  });
}

function textBody(init: RequestInit, who: string): string | null {
  if (init.body != null && typeof init.body !== "string") throw new Error(`${who} sends text and JSON bodies only`);
  return typeof init.body === "string" ? init.body : null;
}

const STATUS_MARK = "\n<<potHole-status:";

/**
 * The same request made with the curl program (built into Windows 10 and later, and Linux). Dutchie
 * and Jane answer curl and refuse Node's fetch on the PC (HANDOFF.md, "Node's fetch and Cloudflare").
 * Redirects are followed.
 */
export function curlFetch(url: string, init: RequestInit = {}): Promise<Response> {
  const body = textBody(init, "curlFetch");
  const args = ["-s", "-S", "-L", "--compressed", "-m", "90", "-X", init.method ?? "GET",
    "-w", `${STATUS_MARK}%{http_code}|%{content_type}>>`];
  new Headers(init.headers).forEach((v, k) => args.push("-H", `${k}: ${v}`));
  if (body !== null) args.push("--data-binary", "@-");
  args.push(url);
  return runClient("curl", "curl", args, body, (out) => {
    const at = out.lastIndexOf(STATUS_MARK);
    if (at < 0) return null;
    const [status, type] = out.subarray(at + STATUS_MARK.length).toString().replace(/>>$/, "").split("|");
    return { status: Number(status), type, body: out.subarray(0, at) };
  });
}

// Perl's own HTTP clients: LWP when it's installed, else HTTP::Tiny (part of Perl). Reads the request as
// JSON on stdin and prints "status<TAB>content-type", a newline, then the body.
const PERL = String.raw`
use strict; use warnings; use JSON::PP;
binmode STDIN; binmode STDOUT;
my $r = decode_json(do { local $/; <STDIN> });
my %h = %{$r->{headers} || {}};
my $agent = delete $h{'user-agent'} // '';
my ($status, $type, $body);
if (eval { require LWP::UserAgent; require HTTP::Request; require LWP::Protocol::https; 1 }) {
  my $ua = LWP::UserAgent->new(agent => $agent, timeout => 90, max_redirect => 5);
  my $req = HTTP::Request->new($r->{method}, $r->{url}, [%h], $r->{body});
  my $res = $ua->request($req);
  ($status, $type, $body) = ($res->code, scalar($res->header('content-type')) // '', $res->content);
  die "perl: " . $res->message . "\n" if $status >= 500 && ($res->header('client-warning') // '') eq 'Internal response';
} else {
  require HTTP::Tiny;
  my $res = HTTP::Tiny->new(agent => $agent, timeout => 90)->request($r->{method}, $r->{url},
    { headers => \%h, defined $r->{body} ? (content => $r->{body}) : () });
  die "perl: $res->{content}\n" if $res->{status} == 599;
  my $t = $res->{headers}{'content-type'} // '';
  ($status, $type, $body) = ($res->{status}, ref $t ? $t->[0] : $t, $res->{content});
}
print "$status\t$type\n", $body // '';
`;

/** The same request made with Perl. On minime, Dutchie answers Perl and refuses curl (HANDOFF.md, "Step 2 retry"). */
export function perlFetch(url: string, init: RequestInit = {}): Promise<Response> {
  const headers: Record<string, string> = {};
  new Headers(init.headers).forEach((v, k) => { headers[k] = v; });
  const req = JSON.stringify({ method: init.method ?? "GET", url, headers, body: textBody(init, "perlFetch") });
  return runClient("perl", "perl", ["-e", PERL], req, (out) => {
    const nl = out.indexOf(10);
    if (nl < 0) return null;
    const [status, type] = out.subarray(0, nl).toString().split("\t");
    return Number(status) ? { status: Number(status), type, body: out.subarray(nl + 1) } : null;
  });
}

/**
 * Other programs to try, in order, for sites that refuse Node's fetch. Which one gets through differs by
 * machine: curl on the PC, Perl on minime.
 */
export const OTHER_CLIENTS: [string, Fetcher][] = [["curl", curlFetch], ["perl", perlFetch]];

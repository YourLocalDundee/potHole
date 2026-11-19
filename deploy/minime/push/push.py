#!/usr/bin/env python3
"""Tells phones the moment a state has a newer file (Firebase Cloud Messaging), so they needn't wait for their
15-minute check. Runs on minime beside packd (deploy/minime/push/setup.sh starts it as the `pothole-push` container).

It watches packd's index.json. When a state's number goes up it sends the topic "state-XX" a data message with the
state and the number; the app (rs/android/app/src/push) follows a topic for each state it keeps and updates when its
own file is older. Python's standard library only: the service account's key signs the token request here (RS256).

  push.py                 watch and send                       (POTHOLE_PUSH_KEY, POTHOLE_STATES_DIR)
  push.py --send OK       send Oklahoma's current number once  (to try the key)
  push.py --dry           watch and print what would be sent   (no key needed)

Settings from the environment:
- POTHOLE_PUSH_KEY: the service account's JSON key (default /push/key.json).
- POTHOLE_STATES_DIR: packd's folder (default /data/states).
- POTHOLE_PUSH_PRIORITY: NORMAL (default) or HIGH. NORMAL reaches a phone in use at once and a dozing one at its next
  wake-up; HIGH wakes a dozing phone, and Android cuts an app back when its HIGH messages show the person nothing.
"""
import base64, hashlib, json, os, sys, time, urllib.error, urllib.parse, urllib.request

KEY = os.environ.get('POTHOLE_PUSH_KEY', '/push/key.json')
STATES = os.environ.get('POTHOLE_STATES_DIR', '/data/states')
PRIORITY = os.environ.get('POTHOLE_PUSH_PRIORITY', 'NORMAL').upper()
SCOPE = 'https://www.googleapis.com/auth/firebase.messaging'
LOOK_EVERY = 5


def log(text):
    print(time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime()), text, flush=True)


def b64(data):
    return base64.urlsafe_b64encode(data).rstrip(b'=')


def der(data, at=0):
    """One DER value at `at`: its tag, its content, and where the next value starts."""
    tag, n, at = data[at], data[at + 1], at + 2
    if n & 0x80:
        count = n & 0x7F
        n, at = int.from_bytes(data[at:at + count], 'big'), at + count
    return tag, data[at:at + n], at + n


def der_list(data):
    out, at = [], 0
    while at < len(data):
        tag, body, at = der(data, at)
        out.append((tag, body))
    return out


def rsa_key(pem):
    """The modulus and private exponent of a PKCS#8 ("BEGIN PRIVATE KEY") RSA key, as Google's JSON keys carry."""
    body = ''.join(l for l in pem.strip().splitlines() if not l.startswith('-----'))
    _, outer, _ = der(base64.b64decode(body))
    parts = der_list(outer)                      # version, algorithm, the key as an octet string
    _, inner, _ = der(parts[2][1])
    numbers = [int.from_bytes(b, 'big') for _, b in der_list(inner)]   # version, n, e, d, ...
    return numbers[1], numbers[3]


def sign(message, n, d):
    """RSASSA-PKCS1-v1_5 with SHA-256."""
    size = (n.bit_length() + 7) // 8
    digest = bytes.fromhex('3031300d060960864801650304020105000420') + hashlib.sha256(message).digest()
    padded = b'\x00\x01' + b'\xff' * (size - len(digest) - 3) + b'\x00' + digest
    return pow(int.from_bytes(padded, 'big'), d, n).to_bytes(size, 'big')


class Sender:
    def __init__(self, key_path):
        self.account = json.load(open(key_path, encoding='utf-8'))
        self.n, self.d = rsa_key(self.account['private_key'])
        self.token, self.until = None, 0

    def access_token(self):
        if self.token and time.time() < self.until - 60:
            return self.token
        now = int(time.time())
        claims = {'iss': self.account['client_email'], 'scope': SCOPE, 'aud': self.account['token_uri'], 'iat': now, 'exp': now + 3600}
        head = b64(json.dumps({'alg': 'RS256', 'typ': 'JWT'}).encode()) + b'.' + b64(json.dumps(claims).encode())
        jwt = head + b'.' + b64(sign(head, self.n, self.d))
        body = urllib.parse.urlencode({'grant_type': 'urn:ietf:params:oauth:grant-type:jwt-bearer', 'assertion': jwt.decode()}).encode()
        with urllib.request.urlopen(urllib.request.Request(self.account['token_uri'], body), timeout=30) as r:
            answer = json.load(r)
        self.token, self.until = answer['access_token'], time.time() + answer.get('expires_in', 3600)
        return self.token

    def send(self, state, seq):
        message = body(state, seq)
        url = f"https://fcm.googleapis.com/v1/projects/{self.account['project_id']}/messages:send"
        req = urllib.request.Request(url, json.dumps(message).encode(), {'Authorization': 'Bearer ' + self.access_token(), 'Content-Type': 'application/json'})
        with urllib.request.urlopen(req, timeout=30) as r:
            return json.load(r).get('name', '')


def body(state, seq):
    """The message: the state and its number, kept 15 minutes for a phone that's off the network (its own check
    catches up after that), and only the newest one of a state kept waiting."""
    topic = 'state-' + state
    return {'message': {'topic': topic, 'data': {'state': state, 'seq': str(seq)}, 'android': {'priority': PRIORITY, 'ttl': '900s', 'collapse_key': topic}}}


def numbers():
    """Each state's newest number from packd's index; none when it can't be read (packd is writing it, or it isn't there yet)."""
    try:
        with open(os.path.join(STATES, 'index.json'), encoding='utf-8') as f:
            return {st: int(e['seq']) for st, e in json.load(f)['states'].items()}
    except (OSError, ValueError, KeyError):
        return None


def describe(e):
    return f"HTTP {e.code}: {e.read()[:300].decode('utf-8', 'replace')}" if isinstance(e, urllib.error.HTTPError) else str(e)


def main(args):
    dry = '--dry' in args
    sender = None if dry else Sender(KEY)
    if '--send' in args:
        state = args[args.index('--send') + 1].upper()
        seq = (numbers() or {}).get(state)
        if seq is None:
            sys.exit(f'no {state} in {STATES}/index.json')
        try:
            log(f'sent {state} {seq}: {sender.send(state, seq)}')
        except Exception as e:
            sys.exit(f'{state} {seq} not sent: {describe(e)}')
        return
    seen = None
    while seen is None:
        seen = numbers()
        if seen is None:
            time.sleep(LOOK_EVERY)
    log(f"watching {STATES}/index.json: {len(seen)} states{', printing only' if dry else ''}")
    stamp = None
    while True:
        time.sleep(LOOK_EVERY)
        try:
            now_stamp = os.stat(os.path.join(STATES, 'index.json')).st_mtime_ns
        except OSError:
            continue
        if now_stamp == stamp:
            continue
        now = numbers()
        if now is None:
            continue
        stamp = now_stamp
        for state, seq in sorted(now.items()):
            if seq <= seen.get(state, 0):
                continue
            if dry:
                log('would send ' + json.dumps(body(state, seq)))
            else:
                try:
                    log(f'sent {state} {seq}: {sender.send(state, seq)}')
                except Exception as e:
                    # Not sent again: the phones' own checks catch up within 15 minutes.
                    log(f'{state} {seq} not sent: {describe(e)}')
            seen[state] = seq


if __name__ == '__main__':
    main(sys.argv[1:])

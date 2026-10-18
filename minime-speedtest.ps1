# Starts Claude Code in the potHole folder with one task: SSH into minime and measure its internet
# upload speed, to see whether minime can host potHole for use away from home.
# Run it from PowerShell:  powershell -ExecutionPolicy Bypass -File D:\Projects\potHole\minime-speedtest.ps1
# Claude Code asks before every command it runs on minime. Say yes to go ahead.

Set-Location "D:\Projects\potHole"

$prompt = @'
Task: measure minime's home internet speed so I can decide whether minime can host potHole for when
I'm away from home (see "Hosting on minime" in HANDOFF.md). This is a read-only check.

Rules for this task:
- Don't install anything, change any config, or restart or stop any container or service on minime.
  If something would need that, stop and ask me.
- Ask before each command you run on minime.

1. Find how I reach minime over SSH: look for a minime host in ~/.ssh/config (Windows: %USERPROFILE%\.ssh\config).
   If there isn't one, ask me for the host or address and user. minime is on 10.10.10.0/24.
2. On the minime host itself (not inside the gluetun/VPN container), check where traffic exits:
   curl -s https://speed.cloudflare.com/cdn-cgi/trace
   Tell me the ip and colo lines. If the host's own traffic goes out through ProtonVPN, say so, because
   then the test measures the VPN, not the home connection.
3. If an Ookla "speedtest" or "speedtest-cli" command is already installed, run it once and show the result.
4. Either way, run this test that needs nothing installed, 3 times each, and report the median in Mbps
   (bytes per second x 8 / 1,000,000):
   Download: curl -s -o /dev/null -w '%{speed_download}\n' 'https://speed.cloudflare.com/__down?bytes=100000000'
   Upload:   head -c 25000000 /dev/urandom > /tmp/pothole-up.bin
             curl -s -o /dev/null -w '%{speed_upload}\n' --data-binary @/tmp/pothole-up.bin https://speed.cloudflare.com/__up
             (if the upload is refused for size, use 10000000 bytes instead)
             rm -f /tmp/pothole-up.bin when done
   Latency:  curl -s -o /dev/null -w '%{time_connect}\n' 'https://speed.cloudflare.com/__down?bytes=0'  (5 times)
5. Headroom on minime: nproc, free -h, df -h /, and docker ps --format '{{.Names}}' | wc -l.
6. Tell me the results in plain words: upload, download, latency, whether it went through the VPN, and
   free memory and disk. For reference, a 500-row potHole search reply is about 370 KB before compression,
   and one user needs roughly 5 Mbps of upload or more.
7. Put the same results in HANDOFF.md under "### minime speed test results" (replace "(not run yet)"),
   with today's date. Change nothing else in the project.
'@

claude $prompt

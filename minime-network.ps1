# Starts Claude Code in the potHole folder with one task: find out whether minime's 66 Mbps upload is the
# internet line or minime itself, make sure minime is on Ethernet at its fastest setting, and speed test
# the desktop for comparison.
# Run it from PowerShell:  powershell -ExecutionPolicy Bypass -File D:\Projects\potHole\minime-network.ps1
# Claude Code asks before every command it runs. Say yes to go ahead.

Set-Location "D:\Projects\potHole"

$prompt = @'
Task: minime measured 66 Mbps upload and 364 Mbps download on 2026-10-15 (HANDOFF.md, "### minime speed
test results"). My internet plan is 1 gigabit. I want to know if the cap is the line, my router, or minime
itself (a used N100 mini PC). Make sure minime uses its Ethernet connection at the fastest speed it can,
and speed test the desktop the same way so the two can be compared.

Rules for this task:
- Ask before each command you run, on minime or on this PC.
- Steps 1 to 4 are read-only. Don't install anything or change any setting during them.
- minime had a catastrophic networking failure before. For any network change in step 5, tell me
  exactly what you'll change and why, wait for my yes, keep a backup of every file you change, and
  apply netplan changes with "sudo netplan try" so they undo themselves if SSH drops.
- Don't stop or restart any container. If a test would need that, ask me.

1. SSH into minime the same way as before (joe@10.10.10.10, see HANDOFF.md).

2. minime's network, read-only:
   - ip -br link; ip -br addr; ip route   (which interface carries the default route)
   - Ethernet or Wi-Fi: is the default route on a wired interface (en*/eth*) or wireless (wl*)?
     iw dev 2>/dev/null; nmcli dev 2>/dev/null
   - For the wired interface: cat /sys/class/net/<iface>/speed and /duplex and /carrier.
     If ethtool is installed: ethtool <iface> (Speed, Duplex, Auto-negotiation, supported link modes)
     and ethtool -i <iface> (driver). Otherwise readlink /sys/class/net/<iface>/device/driver.
   - The network card: lspci -nn | grep -i -E 'ethernet|network'
   - Errors and drops: ip -s link show <iface>
   - Netplan config: ls /etc/netplan; cat each file (it may hold Wi-Fi passwords: don't print
     password lines, just say they exist).
   - CPU power: cat /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor | sort | uniq -c;
     grep MHz /proc/cpuinfo
   - Background traffic: read /proc/net/dev for the default interface, wait 10 seconds, read it again,
     and report the upload and download rate in Mbps. A potHole refresh, Jellyfin or the *arr apps may be
     using the line. Say what's running (docker ps --format '{{.Names}}').

3. minime speed test, the same as 2026-10-15 so the numbers compare. Run each 3 times and report the
   median in Mbps (bytes per second x 8 / 1,000,000). Use 25 MB (100 MB was refused last time).
   Download: curl -s -o /dev/null -w '%{speed_download}\n' 'https://speed.cloudflare.com/__down?bytes=25000000'
   Upload:   head -c 25000000 /dev/urandom > /tmp/pothole-up.bin
             curl -s -o /dev/null -w '%{speed_upload}\n' --data-binary @/tmp/pothole-up.bin https://speed.cloudflare.com/__up
             rm -f /tmp/pothole-up.bin when done
   While one upload runs, watch the CPU in a second SSH command (top -b -n 3 -d 1 | head -20, or mpstat
   -P ALL 1 3 if it's there). Say whether any core sits near 100%.
   Then run one upload with 4 at the same time (& and wait) and report the total, to see if one
   connection is the limit rather than the line.

4. Desktop speed test (this PC, Windows):
   - Which adapter is in use: Get-NetAdapter | Where-Object Status -eq 'Up' | Format-Table Name,
     InterfaceDescription, LinkSpeed, MediaType
   - The same 3 download and 3 upload runs with curl.exe (built into Windows), 25 MB, median in Mbps.
     For the upload file: $f="$env:TEMP\pothole-up.bin"; $b=New-Object byte[] 25000000;
     (New-Object Random).NextBytes($b); [IO.File]::WriteAllBytes($f,$b). Delete it afterwards.
   - Run these right after minime's tests, not at the same time, so they don't share the line.

5. Fix, only after my yes for each change:
   - If minime is on Wi-Fi and a cable is connected, switch the default route to Ethernet (netplan try).
     If no cable is connected (carrier 0), tell me so I can plug one in, and stop there.
   - If the wired link negotiated below what the card and my router support (for example 100 Mb/s, or
     half duplex), say so. Usually that's the cable or the router port; tell me which to try.
   - If the CPU governor is "powersave" and a core hit 100% during the upload, propose "performance".
   - After any change, run step 3 again and compare.

6. Tell me in plain words:
   - minime: Ethernet or Wi-Fi, link speed, duplex, driver, CPU during upload, upload and download
     medians, and the 4-at-once total.
   - Desktop: adapter, link speed, upload and download medians.
   - What's capping it. If the desktop also gets about 66 Mbps up, it's the line or the router, not
     minime. If the desktop gets much more, it's minime (link, driver, CPU, or Wi-Fi).
   - What you changed, if anything, and the numbers after.

7. Add the results to HANDOFF.md as a new dated section right after "### minime speed test results"
   (keep the old results). Change nothing else in the project.
'@

claude $prompt

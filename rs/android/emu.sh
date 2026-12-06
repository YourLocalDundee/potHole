#!/usr/bin/env bash
# The test emulator, only while it's needed (Joseph, 2026-11-20: it had grown to 25.8 GB of a 48 GB PC after 37 hours
# left running, and pushed every other program out). It's set to 2 GB, but the emulator itself leaks over hours.
#
#   bash rs/android/emu.sh up       starts pothole_test headless and waits for it to boot
#   bash rs/android/emu.sh down     shuts it down
#   bash rs/android/emu.sh mem      how much memory it holds now
#
# "up" also starts a guard that shuts it down when it holds more than CAP_GB (default 5) or has run MAX_MIN minutes
# (default 90), so a forgotten emulator can't eat the PC. Each test session: up, measure, down.
set -uo pipefail
ADB="/d/Dev/Android/sdk/platform-tools/adb.exe"
EMU="/d/Dev/Android/sdk/emulator/emulator.exe"
QEMU=qemu-system-x86_64-headless.exe
CAP_GB=${CAP_GB:-5}
MAX_MIN=${MAX_MIN:-90}

mem_kb() { tasklist //FI "IMAGENAME eq $QEMU" //FO CSV //NH 2>/dev/null | grep -i qemu | awk -F'","' '{gsub(/[^0-9]/,"",$5); print $5}' | head -1; }
running() { [ -n "$(mem_kb)" ]; }

down() {
  running || { echo "emulator: not running"; return 0; }
  MSYS_NO_PATHCONV=1 "$ADB" emu kill >/dev/null 2>&1
  for _ in $(seq 15); do sleep 2; running || { echo "emulator: stopped"; return 0; }; done
  taskkill //F //IM "$QEMU" >/dev/null 2>&1; echo "emulator: stopped (forced)"
}

guard() {
  local start=$SECONDS
  while running; do
    local kb; kb=$(mem_kb)
    if [ "${kb:-0}" -gt $((CAP_GB * 1024 * 1024)) ]; then echo "emulator guard: $((kb / 1024)) MB, over ${CAP_GB} GB: stopping"; down; return; fi
    if [ $((SECONDS - start)) -gt $((MAX_MIN * 60)) ]; then echo "emulator guard: up ${MAX_MIN} min: stopping"; down; return; fi
    sleep 30
  done
}

case "${1:-}" in
  up)
    if ! running; then
      MSYS_NO_PATHCONV=1 "$EMU" -avd pothole_test -no-window -no-audio -no-snapshot-save -no-boot-anim >/dev/null 2>&1 &
      disown
    fi
    MSYS_NO_PATHCONV=1 "$ADB" wait-for-device
    until [ "$(MSYS_NO_PATHCONV=1 "$ADB" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = 1 ]; do sleep 2; done
    nohup bash "$0" guard >/dev/null 2>&1 &
    disown
    echo "emulator: up ($(( $(mem_kb) / 1024 )) MB); guard stops it over ${CAP_GB} GB or after ${MAX_MIN} min"
    ;;
  down) down ;;
  guard) guard ;;
  mem) running && echo "emulator: $(( $(mem_kb) / 1024 )) MB" || echo "emulator: not running" ;;
  *) sed -n 2,11p "$0"; exit 1 ;;
esac

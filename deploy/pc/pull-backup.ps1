# Copies potHole's newest database backup from minime to D:\Backups\potHole on this PC (the copy off minime;
# Joseph, 2026-10-17). On D:, not the desktop, which syncs to OneDrive (Joseph, 2026-10-19: no OneDrive space for it). minime makes one every 24 hours (deploy/bun/backup.ts; Joseph, 2026-10-18). Windows Task
# Scheduler runs this every 6 hours (Joseph, 2026-10-19): it copies only when minime has a newer backup than the
# folder, so a new one arrives within 6 hours, and a copy that fails (PC off, minime unreachable) is tried again at the
# next run, or as soon as the PC is back on. Keeps the last 7 (a week). Log: pull.log in the same folder.
# The task starts it with `conhost.exe --headless powershell.exe ... -File <this>` so no window flashes on screen.
#   Run by hand:  powershell -ExecutionPolicy Bypass -File D:\Projects\potHole\deploy\pc\pull-backup.ps1
$ErrorActionPreference = "Stop"
$Host_ = "joe@10.10.10.10"
$Remote = "/srv/media/backups/pothole"
$Keep = 7
$Dest = "D:\Backups\potHole"
$Ssh = "$env:WINDIR\System32\OpenSSH\ssh.exe"
$Scp = "$env:WINDIR\System32\OpenSSH\scp.exe"
$Opts = @("-o", "BatchMode=yes", "-o", "ConnectTimeout=15")

New-Item -ItemType Directory -Force -Path $Dest | Out-Null
$Log = Join-Path $Dest "pull.log"
function Say($text) { Add-Content -Path $Log -Value ("{0:yyyy-MM-dd HH:mm} {1}" -f (Get-Date), $text) }

try {
  $newest = & $Ssh @Opts $Host_ "ls -1t $Remote/pothole-*.dump 2>/dev/null | head -1"
  if ($LASTEXITCODE -ne 0) { throw "minime didn't answer (ssh exit $LASTEXITCODE)" }
  $newest = "$newest".Trim()
  if (-not $newest) { throw "no backups on minime yet" }
  $name = Split-Path $newest -Leaf
  $target = Join-Path $Dest $name
  if (Test-Path $target) { exit 0 }  # already have it; nothing to log

  $part = "$target.part"
  & $Scp @Opts -q "${Host_}:$newest" $part
  if ($LASTEXITCODE -ne 0 -or -not (Test-Path $part)) { throw "copy failed (scp exit $LASTEXITCODE)" }
  Move-Item -Force $part $target
  Say ("copied {0} ({1:N1} MB)" -f $name, ((Get-Item $target).Length / 1MB))

  Get-ChildItem $Dest -Filter "pothole-*.dump" | Sort-Object LastWriteTime -Descending | Select-Object -Skip $Keep |
    ForEach-Object { Remove-Item $_.FullName; Say "removed old $($_.Name)" }
} catch {
  # Tried again at the next 30-minute check.
  Say "not copied: $($_.Exception.Message)"
  Get-ChildItem $Dest -Filter "*.part" -ErrorAction SilentlyContinue | Remove-Item -ErrorAction SilentlyContinue
  exit 1
}

# Starts Claude Code in the potHole folder with one task: SSH into minime, free up disk space, and report
# what's left, before potHole's server and a Valhalla routing build go on minime (PLAN-NO-NODE.md).
# Run it from PowerShell:  powershell -ExecutionPolicy Bypass -File D:\Projects\potHole\minime-clean.ps1
# Claude Code asks before every command it runs on minime. Say yes to go ahead.

Set-Location "D:\Projects\potHole"

$prompt = @'
Task: clean up minime's disk before potHole's server and a whole-US Valhalla tile build go on it
(see "Routing plan" in PLAN-NO-NODE.md). Reach minime the same way as for the speed test
(~/.ssh/config, or joe@10.10.10.10).

Rules for this task:
- Ask before each command you run on minime.
- Don't stop, remove or restart any container or service, and don't touch Docker volumes, media,
  app data, configs or anything in the home folder except caches.
- Before anything that deletes, show me what it would remove and how big it is, and wait for my yes.

1. Before: df -h, docker system df, and the 20 biggest folders on the disk
   (sudo du -xh / --max-depth=3 2>/dev/null | sort -rh | head -20).
2. Show what each of these would free, then run the ones I say yes to:
   - sudo apt-get clean
   - sudo apt-get autoremove --purge (show the package list first, including old kernels)
   - sudo journalctl --vacuum-size=500M
   - docker image prune -f (dangling images only)
   - docker builder prune -f (build cache)
   - images not used by any container, running or stopped: list them with sizes, and remove only the
     ones I pick
   - ~/.cache and old files in /tmp (older than 7 days)
3. List anything else over 5 GB that you didn't touch, with what it looks like it belongs to.
4. After: df -h and docker system df again. Tell me in plain words how much was freed and what's free now.
5. Put the before/after numbers and what was removed in HANDOFF.md under "### minime cleanup" (under
   "Hosting on minime"), with today's date. Change nothing else in the project.
'@

claude $prompt

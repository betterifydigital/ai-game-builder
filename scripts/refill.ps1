param([Parameter(Mandatory=$true)][string]$Project, [int]$Batch = 40, [int]$MaxPerDay = 10)
# Planner: when TASKS.md has no open tasks, ask the chosen AI (Claude Code or Codex) for new tasks.
# Settings come from planner.json next to this script (provider, batch, max_per_day).
$ErrorActionPreference = "Continue"
. "$PSScriptRoot\agent_common.ps1"
. "$PSScriptRoot\claude_common.ps1"
$key = ProjectKey $Project
$script:CurTask = "Director: new tasks"
$rc = 0
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$here = $PSScriptRoot
$logf = "$here\refill.log"
function Log($m) { Add-Content -Path $logf -Value ("{0} {1}" -f (Get-Date -Format s), $m) }
function OpenCount { @(Get-Content "$Project\TASKS.md" | Where-Object { $_ -match '^- \[ \] ' }).Count }
function Today { Get-Date -Format 'yyyy-MM-dd' }
function CountToday { $f = "$here\refill_count.txt"; if (Test-Path $f) { $p = (Get-Content $f -Raw).Trim() -split ' '; if ($p[0] -eq (Today)) { return [int]$p[1] } }; return 0 }
function BumpToday { Set-Content "$here\refill_count.txt" ("{0} {1}" -f (Today), ((CountToday) + 1)) }
Log "refill watcher started for $Project"
while ($true) {
  if (Test-Path "$Project\STOP") { Start-Sleep 60; continue }
  $prov = "claude"; $batch = $Batch; $cap = $MaxPerDay
  $cf = "$here\planner.json"
  if (Test-Path $cf) {
    try {
      $c = Get-Content $cf -Raw | ConvertFrom-Json
      if ($c.provider) { $prov = [string]$c.provider }
      if ($c.batch) { $batch = [int]$c.batch }
      if ($c.max_per_day) { $cap = [int]$c.max_per_day }
    } catch { }
  }
  if ($prov -eq "off") { Start-Sleep 60; continue }
  if ((OpenCount) -gt 0) { Start-Sleep 120; continue }
  if ((CountToday) -ge $cap) { Log "daily cap reached"; Start-Sleep 1800; continue }
  $dir = ""
  if (Test-Path "$here\direction.md") { $dir = "`n`nCurrent direction from the owner (follow this first):`n" + (Get-Content "$here\direction.md" -Raw) }
  $prompt = (Get-Content "$here\planner_rules.md" -Raw).Replace('{N}', "$batch") + $dir
  if ($prov -eq "codex") { $prompt = $prompt + "`n`nYou may run read-only shell commands to list and read files, but you must not change, create or delete anything." }
  Log "asking $prov for $batch tasks"
  Push-Location $Project
  if ($prov -eq "codex") {
    $out = ($prompt | & codex exec --sandbox read-only - 2>&1 | Out-String)
  } else {
    # The director model (Opus by default) comes from roles.json, written by the app.
    $dm = SafeModel ((RoleSettings).director_model) 'opus'
    Log "director model: $dm"
    $r = RunClaude $prompt $dm "Read,Glob,Grep" 40
    $out = $r.out; $rc = $r.code
  }
  if ($prov -eq "codex") { $code = $LASTEXITCODE } else { $code = $rc }
  Pop-Location
  if ($code -ne 0 -or [string]::IsNullOrWhiteSpace($out)) {
    Log ("$prov failed, code $code : " + $out.Substring(0, [Math]::Min(300, $out.Length)))
    Start-Sleep 900; continue
  }
  $cur = @(Get-Content "$Project\TASKS.md")
  $good = @()
  foreach ($l in ($out -split "`r?`n")) {
    $l = $l.Trim()
    if ($l -notmatch '^- \[ \] (.+?)\s+FILES:\s*(.+)$') { continue }
    $fileList = $Matches[2]
    if (($cur -contains $l) -or ($good -contains $l)) { continue }
    $ok = $true
    foreach ($e in ($fileList -split ',')) {
      $e = $e.Trim()
      if ($e -like 'read:*') { continue }
      if ($e -match '^(assets/|\.|/)' -or $e -match '\.\.') { $ok = $false; break }
      $full = Join-Path $Project $e
      if ((Test-Path $full) -and (@(Get-Content $full).Count -gt 350)) { $ok = $false; break }
    }
    if ($ok) { $good += $l }
  }
  if ($good.Count -eq 0) { Log "no valid tasks in the answer"; Start-Sleep 900; continue }
  [IO.File]::WriteAllLines("$Project\TASKS.md", [string[]]($cur + $good))
  Push-Location $Project
  git add TASKS.md 2>&1 | Out-Null
  git commit -m "Planner: $($good.Count) new tasks" 2>&1 | Out-Null
  Pop-Location
  BumpToday
  Log "added $($good.Count) tasks"
  Start-Sleep 60
}

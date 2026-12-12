param([Parameter(Mandatory=$true)][string]$Project)
# QA: after new AI commits, copies the last saved version of the game, starts Godot without a window,
# runs the tests and turns any error into a fix task. Uses no AI, so it has no usage limits.
. "$PSScriptRoot\agent_common.ps1"
$key = ProjectKey $Project
$stateF = "$Here\qa_state_$key.txt"
$resF = "$Here\qa_$key.json"
$work = "$Here\qa_work_$key"
AgentLog "qa.log" "QA started for $Project"

function RunGodot([string]$exe, [string[]]$a, [int]$sec) {
  $o = "$env:TEMP\qa_o_$key.txt"; $e = "$env:TEMP\qa_e_$key.txt"
  Remove-Item $o, $e -ErrorAction SilentlyContinue
  $p = Start-Process -FilePath $exe -ArgumentList $a -PassThru -WindowStyle Hidden -RedirectStandardOutput $o -RedirectStandardError $e
  $done = $p.WaitForExit($sec * 1000)
  if (-not $done) { try { $p.Kill() } catch { } }
  $text = ""
  if (Test-Path $o) { $text += (Get-Content $o -Raw) }
  if (Test-Path $e) { $text += "`n" + (Get-Content $e -Raw) }
  $code = -1; if ($done) { $code = $p.ExitCode }
  return @{ timeout = (-not $done); code = $code; text = [string]$text }
}

function ErrorLines([string]$text) {
  $ignore = @(ReadLines "$Here\qa_ignore.txt" | Where-Object { $_.Trim() -ne '' })
  $res = @()
  foreach ($l in ($text -split "`r?`n")) {
    if ($l -notmatch '^\s*(SCRIPT ERROR|ERROR|Parse Error)\b') { continue }
    $skip = $false
    foreach ($ig in $ignore) { if ($l -match $ig) { $skip = $true; break } }
    if (-not $skip) { $res += $l.Trim() }
  }
  return $res
}

# Optional: an AI turns a raw error into one clear fix task. Returns "" when it gives nothing usable.
function AiFixTask([string]$prov, $f, [string[]]$files) {
  $code = ""
  foreach ($x in $files) { $p = "$Project\$x"; if (Test-Path $p) { $c = (Get-Content $p -Raw); if ($c.Length -gt 6000) { $c = $c.Substring(0, 6000) }; $code += "`n--- $x ---`n$c" } }
  $prompt = "A Godot 4 game failed its automatic check.`nProblem ($($f.kind) $($f.name)): $($f.detail)`nFiles:$code`n`nWrite ONE task for a small AI that edits 1 or 2 files. Reply with exactly one line and nothing else:`n- [ ] what to change, naming the function and the fix FILES: " + ($files -join ", ")
  $r = AskProvider $prov $Project $prompt
  if ($r.code -ne 0) { return "" }
  foreach ($l in ($r.out -split "`r?`n")) { $l = $l.Trim(); if (ValidTask $l $Project) { return $l } }
  return ""
}

function FirstRes([string]$text) { if ($text -match 'res://([^\s:"'']+\.gd)') { return $Matches[1] }; return "" }

while ($true) {
  if (Test-Path "$Project\STOP") { Start-Sleep 60; continue }
  $s = AgentSettings
  if (-not $s.qa_on) { Start-Sleep 60; continue }
  EnsureFixTasks $Project $key
  $head = ("" + (git -C $Project rev-parse HEAD 2>$null)).Trim()
  if (-not $head) { Start-Sleep 120; continue }
  $last = if (Test-Path $stateF) { (Get-Content $stateF -Raw).Trim() } else { "" }
  if ($head -eq $last) { Start-Sleep 90; continue }
  $godot = (Get-Command godot -ErrorAction SilentlyContinue | Select-Object -First 1).Source
  if (-not $godot) {
    AgentLog "qa.log" "Godot was not found on PATH"
    WriteJson $resF ([ordered]@{ time = (Get-Date).ToString('s'); commit = $head.Substring(0, 7); ok = $false; error = "Godot was not found. Install it in Settings, Task AI."; failures = @() })
    Start-Sleep 600; continue
  }
  $t0 = Get-Date
  if (Test-Path $work) { Get-ChildItem $work -Force | Where-Object { $_.Name -ne '.godot' } | Remove-Item -Recurse -Force -ErrorAction SilentlyContinue }
  else { New-Item -ItemType Directory -Path $work | Out-Null }
  $tar = "$Here\qa_$key.tar"
  git -C $Project archive --format=tar -o $tar $head 2>$null
  tar -xf $tar -C $work 2>$null
  Remove-Item $tar -ErrorAction SilentlyContinue
  if (-not (Test-Path "$work\project.godot")) {
    AgentLog "qa.log" "no project.godot in the saved version, QA skipped"
    WriteJson $resF ([ordered]@{ time = (Get-Date).ToString('s'); commit = $head.Substring(0, 7); ok = $false; error = "project.godot not found in the saved version"; failures = @() })
    Set-Content $stateF $head; continue
  }
  AgentLog "qa.log" "checking $($head.Substring(0,7))"
  RunGodot $godot @("--headless", "--path", "`"$work`"", "--import") 900 | Out-Null
  $failures = @()
  $boot = RunGodot $godot @("--headless", "--path", "`"$work`"", "--quit-after", "300") 120
  $errs = @(ErrorLines $boot.text)
  if ($boot.timeout) { $failures += [ordered]@{ kind = "start"; name = "game start"; detail = "The game did not finish starting within 2 minutes."; file = "" } }
  elseif ($errs.Count -gt 0) {
    $d = ($errs | Select-Object -First 4) -join " | "
    $failures += [ordered]@{ kind = "start"; name = "game start"; detail = $d; file = (FirstRes $boot.text) }
  }
  $tests = @(Get-ChildItem "$work\tools" -Filter "test_*.gd" -ErrorAction SilentlyContinue)
  foreach ($t in $tests) {
    $r = RunGodot $godot @("--headless", "--path", "`"$work`"", "-s", "res://tools/$($t.Name)") 90
    $bad = $r.timeout -or ($r.code -ne 0) -or ($r.text -match '(?m)^\s*FAIL')
    if ($bad) {
      $lines = @($r.text -split "`r?`n" | Where-Object { $_ -match 'FAIL|ERROR' } | Select-Object -First 3)
      $d = if ($r.timeout) { "The test did not finish in 90 seconds." } elseif ($lines.Count -gt 0) { ($lines -join " | ").Trim() } else { "The test exited with code $($r.code)." }
      $failures += [ordered]@{ kind = "test"; name = $t.Name; detail = $d; file = "tools/$($t.Name)" }
    }
  }
  $secs = [int]((Get-Date) - $t0).TotalSeconds
  WriteJson $resF ([ordered]@{ time = (Get-Date).ToString('s'); commit = $head.Substring(0, 7); ok = ($failures.Count -eq 0); boot_ok = (-not ($failures | Where-Object { $_.kind -eq 'start' })); tests_total = $tests.Count; tests_failed = @($failures | Where-Object { $_.kind -eq 'test' }).Count; seconds = $secs; failures = @($failures) })

  # Fix tasks: the file must be known and real, and the same failure is never added twice while open.
  $cur = @(ReadLines "$Project\TASKS.md")
  $new = @()
  foreach ($f in ($failures | Select-Object -First 3)) {
    $short = $f.detail; if ($short.Length -gt 180) { $short = $short.Substring(0, 180) }
    $short = $short -replace 'FILES:', 'files:'
    $mod = FirstRes $f.detail
    $files = @()
    if ($f.kind -eq 'test') { $files += $f.file; if ($mod -and $mod -ne $f.file) { $files += $mod } }
    elseif ($mod) { $files += $mod }
    $files = @($files | Where-Object { $_ -and (Test-Path "$Project\$_") } | Select-Object -Unique | Select-Object -First 2)
    if ($files.Count -eq 0) { AgentLog "qa.log" "failure without a known file: $short"; continue }
    $line = ""
    $qaProv = [string]$s.qa_ai; if ($qaProv -eq 'same') { $qaProv = PlannerProvider }
    if ($qaProv -ne 'none' -and $qaProv -ne 'off' -and $qaProv) { $line = AiFixTask $qaProv $f $files }
    if (-not $line) { $line = "- [ ] QA fix ($($f.kind) $($f.name)): $short. Make this pass without changing what the feature does. FILES: " + ($files -join ", ")
    $sig = "QA fix ($($f.kind) $($f.name)): " + $short.Substring(0, [Math]::Min(60, $short.Length))
    if (($cur | Where-Object { $_.StartsWith('- [ ] ') -and $_.Contains($sig) }).Count -gt 0) { continue }
    if (ValidTask $line $Project) { $new += $line }
  }
  if ($new.Count -gt 0) { AddFixTasks $Project $key $new "QA: $($new.Count) fix tasks for $($head.Substring(0,7))" }
  Set-Content $stateF $head
  AgentLog "qa.log" ("done in $secs s, " + $failures.Count + " failures, " + $new.Count + " fix tasks")
  Start-Sleep 30
}

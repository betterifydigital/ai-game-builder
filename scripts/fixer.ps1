param([Parameter(Mandatory=$true)][string]$Project, [int]$MaxGroups = 12)
# Fixer: Claude Haiku (through the claude command) repairs the blocked tasks the local model could not do.
# The loop is stopped while this runs (the app does that). Blocked tasks of the same file are fixed together.
# Test tasks (tools/test_*) are skipped. Every fix is checked by loading the project in Godot.
. "$PSScriptRoot\agent_common.ps1"
$key = ProjectKey $Project
$statF = "$Here\fixer_$key.json"
function Status([string]$state, [string]$text, [int]$ok, [int]$bad, [int]$total) {
  WriteJson $statF ([ordered]@{ time = (Get-Date).ToString('s'); state = $state; text = $text; ok = $ok; failed = $bad; total = $total })
}
function Say([string]$m) { AgentLog "fixer.log" $m }

$tasksF = "$Project\TASKS.md"
$raw = @(ReadLines $tasksF)
$groups = [ordered]@{}
foreach ($l in $raw) {
  if ($l -notmatch '^- \[!\] (.+)$') { continue }
  $body = $Matches[1]; $why = ''
  $i = $body.LastIndexOf(' (failed:')
  if ($i -ge 0) { $why = $body.Substring($i + 9).TrimEnd(')').Trim(); $body = $body.Substring(0, $i) }
  $j = $body.IndexOf(' FILES: ')
  if ($j -lt 0) { continue }
  $files = @($body.Substring($j + 8).Split(',') | ForEach-Object { $_.Trim() } | Where-Object { $_ })
  $edit = @($files | Where-Object { $_ -notlike 'read:*' })
  if ($edit.Count -eq 0) { continue }
  if ($edit[0] -like 'tools/test_*') { continue }
  $k = $edit[0]
  if (-not $groups.Contains($k)) { $groups[$k] = @() }
  $groups[$k] += [pscustomobject]@{ line = $l; text = $body.Substring(0, $j); files = $files; why = $why }
}
$keys = @($groups.Keys)
$total = [Math]::Min($keys.Count, $MaxGroups)
if ($total -eq 0) { Status 'done' 'No blocked tasks to fix (tests are skipped).' 0 0 0; exit 0 }

# A clean working tree, so only the fix is committed. Leftovers are saved (stash) first.
$dirty = @(git -C $Project status --porcelain 2>$null)
if ($dirty.Count -gt 0) {
  git -C $Project stash push -u -m "fixer-backup $(Get-Date -Format s)" 2>$null | Out-Null
  Say "working tree was not clean, saved with git stash"
}

$godot = $null
foreach ($d in @('C:\Tools\Godot')) {
  if (Test-Path $d) {
    $godot = Get-ChildItem $d -Recurse -Filter '*console*.exe' -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $godot) { $godot = Get-ChildItem $d -Recurse -Filter 'Godot*.exe' -ErrorAction SilentlyContinue | Select-Object -First 1 }
  }
}

function GodotErrors([string[]]$names) {
  if (-not $godot) { return '' }
  $o = "$env:TEMP\fixer_godot_out.txt"; $e = "$env:TEMP\fixer_godot_err.txt"
  $p = Start-Process -FilePath $godot.FullName -ArgumentList @('--headless', '--path', "`"$Project`"", '--quit-after', '3') -RedirectStandardOutput $o -RedirectStandardError $e -PassThru -WindowStyle Hidden
  if (-not $p.WaitForExit(120000)) { try { $p.Kill() } catch { } }
  $text = ''
  foreach ($f in @($o, $e)) { if (Test-Path $f) { $text += (Get-Content $f -Raw -ErrorAction SilentlyContinue) + "`n" } }
  $bad = @()
  foreach ($l in ($text -split "`r?`n")) {
    if ($l -notmatch 'SCRIPT ERROR|Parse Error|ERROR:|Failed to load|Parse error') { continue }
    foreach ($n in $names) { if ($l -like "*$n*") { $bad += $l.Trim(); break } }
  }
  return (($bad | Select-Object -First 12) -join "`n")
}

$usageF = "$Here\claude_usage_$key.json"
function AddUsage([double]$in, [double]$out, [double]$cost) {
  $u = ReadJson $usageF
  $day = Today
  $t = [ordered]@{ day = $day; today_in = 0; today_out = 0; total_in = 0; total_out = 0; total_cost = 0.0; runs = 0 }
  if ($u) {
    foreach ($p in @('total_in', 'total_out', 'total_cost', 'runs')) { if ($null -ne $u.$p) { $t[$p] = $u.$p } }
    if ($u.day -eq $day) { $t.today_in = [double]$u.today_in; $t.today_out = [double]$u.today_out }
  }
  $t.today_in += $in; $t.today_out += $out; $t.total_in += $in; $t.total_out += $out; $t.total_cost += $cost; $t.runs += 1
  WriteJson $usageF $t
  # One row per task and model, so the Performance tab can show tokens per task.
  $rowsF = "$Here\claude_tasks_$key.json"
  $rows = @(); $old = ReadJson $rowsF; if ($old) { $rows = @($old) }
  $hit = $rows | Where-Object { $_.task -eq $script:CurTask -and $_.model -eq 'claude-haiku' } | Select-Object -First 1
  $ts = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
  if ($hit) { $hit.tin += $in; $hit.tout += $out; $hit.cost += $cost; $hit.ts = $ts }
  else { $rows += [pscustomobject]@{ task = $script:CurTask; model = 'claude-haiku'; tin = $in; tout = $out; cost = $cost; ts = $ts } }
  $rows = @($rows | Sort-Object ts -Descending | Select-Object -First 300)
  WriteJson $rowsF $rows
}
$script:CurTask = ''


function RunClaude([string]$prompt) {
  Push-Location $Project
  $raw = ($prompt | & claude -p --model haiku --output-format json --allowedTools "Read,Glob,Grep,Edit,Write" --max-turns 40 2>&1 | Out-String)
  $code = $LASTEXITCODE
  Pop-Location
  $out = $raw
  try {
    $i = $raw.IndexOf('{')
    if ($i -ge 0) {
      $j = $raw.Substring($i) | ConvertFrom-Json
      if ($null -ne $j.result) { $out = [string]$j.result }
      if ($j.usage) {
        $in = [double]$j.usage.input_tokens + [double]$j.usage.cache_creation_input_tokens + [double]$j.usage.cache_read_input_tokens
        AddUsage $in ([double]$j.usage.output_tokens) ([double]$j.total_cost_usd)
      }
    }
  } catch { }
  return @{ out = $out; code = $code }
}

$ok = 0; $bad = 0; $n = 0
foreach ($k in ($keys | Select-Object -First $total)) {
  $n++
  $g = $groups[$k]
  $allowed = @($g | ForEach-Object { $_.files } | Where-Object { $_ -notlike 'read:*' } | Select-Object -Unique)
  $reads = @($g | ForEach-Object { $_.files } | Where-Object { $_ -like 'read:*' } | ForEach-Object { $_.Substring(5) } | Select-Object -Unique)
  Status 'working' ("Fixing $k ($n of $total)") $ok $bad $total
  Say "start $k with $($g.Count) tasks"
  $script:CurTask = $(if ($g.Count -gt 1) { "$k ($($g.Count) tasks): " } else { "" }) + $g[0].text
  $taskText = ($g | ForEach-Object { "- " + $_.text + $(if ($_.why) { "  [it failed before: " + $_.why + "]" } else { "" }) }) -join "`n"
  $prompt = @"
You repair a Godot 4 game project in the current folder. A small local AI failed these tasks, several of them about the same file. Read HANDOFF.md if it exists, read the files first, then make the files correct so that all of the tasks below are done. Remove anything that is wrong or broken. Do not do work that is already done.

Tasks (several may describe the same change, do each change once):
$taskText

Rules:
- Edit only these files: $($allowed -join ', '). You may read other files, for example: $($reads -join ', ').
- Typed Godot 4 GDScript with explicit types, a header comment, small single-purpose modules, content in data files, no file over 350 lines. Keep existing class_name and public function names that other files use (search for callers before renaming anything).
- Change as little as needed. Never delete working code. Never touch assets/.
- Do not run commands.
End your reply with one line: RESULT: DONE
"@
  $r = RunClaude $prompt
  if ($r.code -ne 0 -or $r.out -notmatch 'RESULT:\s*DONE') {
    $snip = $r.out.Substring(0, [Math]::Min(300, $r.out.Length))
    Say "claude problem, code $($r.code): $snip"
    if ($r.out -match '(?i)limit|login|log in|authenticate|credit|quota|not found|not recognized') {
      Status 'error' "Claude could not run. Open a terminal and run claude once to sign in, or wait for the usage limit. $snip" $ok $bad $total
      exit 1
    }
    $bad++; continue
  }
  # Only the listed files may change.
  $changed = @(git -C $Project status --porcelain 2>$null | ForEach-Object { $_.Substring(3).Trim('"').Replace('/', '\') })
  $okSet = @($allowed | ForEach-Object { $_.Replace('/', '\') })
  foreach ($c in $changed) {
    if ($okSet -contains $c) { continue }
    git -C $Project checkout -- $c 2>$null | Out-Null
    if (Test-Path "$Project\$c") { git -C $Project clean -fdq -- $c 2>$null | Out-Null }
    Say "reverted a change outside the task: $c"
  }
  $names = @($allowed | ForEach-Object { Split-Path $_ -Leaf })
  $err = GodotErrors $names
  if ($err) {
    Say "godot errors after first try: $err"
    $r2 = RunClaude ("Godot reports these errors in the files you changed. Fix them in the same files only, change nothing else, do not run commands. End with RESULT: DONE`n`n" + $err)
    $err = GodotErrors $names
  }
  if ($err) {
    foreach ($f in $okSet) { git -C $Project checkout -- $f 2>$null | Out-Null; if (Test-Path "$Project\$f") { git -C $Project clean -fdq -- $f 2>$null | Out-Null } }
    Say "gave up on $k, files restored"
    $bad++; continue
  }
  foreach ($f in $okSet) { git -C $Project add -- $f 2>$null | Out-Null }
  $title = $g[0].text; if ($title.Length -gt 70) { $title = $title.Substring(0, 70) }
  git -C $Project commit -m "Claude: $title" 2>$null | Out-Null
  # Mark these tasks done in TASKS.md.
  $cur = @(ReadLines $tasksF)
  $set = @{}; foreach ($t in $g) { $set[$t.line] = $true }
  $new = @($cur | ForEach-Object { if ($set.ContainsKey($_)) { '- [x] ' + $_.Substring(6) } else { $_ } })
  [IO.File]::WriteAllLines($tasksF, [string[]]$new)
  CommitTasks $Project "Claude: fixed blocked tasks for $k" | Out-Null
  $ok++
  Say "fixed $k"
}
Status 'done' "Finished. $ok files fixed, $bad could not be fixed." $ok $bad $total
Say "finished, $ok fixed, $bad not fixed"

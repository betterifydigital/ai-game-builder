param([Parameter(Mandatory=$true)][string]$Project)
# Claude builder: does the open tasks of TASKS.md one by one with Claude (Haiku by default).
# Two tries with the builder model, then one try with the escalation model (Sonnet). Every try is checked
# by loading the project in Godot and running the test file the task touched. Then the task is committed
# as "AI: <task>", or marked blocked. It replaces loop.ps1 when Settings, AI team, says Claude builds.
# The app starts it hidden, stops it with the STOP file, and finds it by its name (claude_loop.ps1).
. "$PSScriptRoot\agent_common.ps1"
. "$PSScriptRoot\claude_common.ps1"
$key = ProjectKey $Project
$tasksF = "$Project\TASKS.md"
$logF = "$Project\loop.log"
function Say([string]$m) { Add-Content -Path $logF -Value ("{0} [claude] {1}" -f (Get-Date -Format 'HH:mm:ss'), $m); AgentLog "builder.log" $m }
Say "Claude builder started for $Project"

# Long waits write a line every 5 minutes, so the app does not think the builder is stuck.
function WaitSay([int]$minutes, [string]$m) {
  for ($i = 0; $i -lt $minutes; $i += 5) {
    if (Test-Path "$Project\STOP") { return }
    Start-Sleep 300
    Say "$m ($([Math]::Min($minutes, $i + 5)) of $minutes min)"
  }
}

function NextTask {
  foreach ($l in (ReadLines $tasksF)) {
    if ($l -match '^- \[ \] (.+?)\s+FILES:\s*(.+)$') {
      $files = @($Matches[2].Split(',') | ForEach-Object { $_.Trim() } | Where-Object { $_ })
      return [pscustomobject]@{ line = $l; text = $Matches[1].Trim(); files = $files }
    }
  }
  return $null
}

# Rewrites the one task line in TASKS.md (re-read just before, because other helpers add tasks too).
function SetTaskLine([string]$old, [string]$new) {
  $cur = @(ReadLines $tasksF)
  $out = @(); $hit = $false
  foreach ($l in $cur) { if (-not $hit -and $l -eq $old) { $out += $new; $hit = $true } else { $out += $l } }
  if ($hit) { [IO.File]::WriteAllLines($tasksF, [string[]]$out) }
  return $hit
}

function TaskPrompt($t, [string[]]$allowed, [string[]]$reads, [string]$problem) {
  $extra = ''
  if ($problem) { $extra = "`nA earlier try failed and its changes were undone. This is what went wrong, do not repeat it:`n$problem`n" }
  return @"
You are building a Godot 4 game in the current folder, one small task at a time. Read HANDOFF.md first if it exists, then read the files you need, then do this task and nothing else:

TASK: $($t.text)
$extra
Rules:
- Edit or create only these files: $($allowed -join ', '). You may read other files, for example: $($reads -join ', ').
- Typed Godot 4 GDScript with explicit types, a header comment, small single-purpose modules, content in data files, no file over 350 lines.
- Edit existing files with small targeted changes. Never replace or rewrite a whole existing file. Keep existing class_name and public function names that other files use.
- Never touch assets/. Do not run commands.
- If the task is already done in the files, change nothing.
End your reply with one line: RESULT: DONE
"@
}

# One try. Returns '' when the work passed every check, else the reason (the files are then restored).
function TryTask($t, [string[]]$allowed, [string[]]$reads, [string]$model, [string]$problem) {
  $r = RunClaude (TaskPrompt $t $allowed $reads $problem) $model
  $limitWords = '(?i)usage limit|limit reached|rate limit|resets at|resets \d'
  if (($r.code -ne 0 -and (LimitProblem $r.out)) -or ($r.out -notmatch 'RESULT:\s*DONE' -and $r.out -match $limitWords)) {
    RestoreAll $allowed
    return "LIMIT: " + $r.out.Substring(0, [Math]::Min(200, $r.out.Length))
  }
  if ($r.out -notmatch 'RESULT:\s*DONE') {
    RestoreAll $allowed
    return "$model did not finish the task (code $($r.code))."
  }
  foreach ($x in (RevertOutside $allowed)) { Say "put back a change outside the task: $x" }
  $names = @($allowed | ForEach-Object { Split-Path $_ -Leaf })
  $err = GodotErrors $names
  if (-not $err) {
    foreach ($f in $allowed) {
      if ($f -like 'tools/test_*.gd' -and (Test-Path "$Project\$f")) { $err = GodotTest $f; if ($err) { break } }
    }
  }
  if ($err) { RestoreAll $allowed; return $err }
  return ''
}

$streak = 0
while ($true) {
  if (Test-Path "$Project\STOP") { Say "STOP found, the Claude builder stops"; break }
  if (-not (Get-Command claude -ErrorAction SilentlyContinue)) {
    Say "The claude command was not found. Install Claude Code and sign in, then press Start again."
    Start-Sleep 300; continue
  }
  $t = NextTask
  if (-not $t) { Start-Sleep 60; continue }
  $allowed = @($t.files | Where-Object { $_ -notlike 'read:*' })
  $reads = @($t.files | Where-Object { $_ -like 'read:*' } | ForEach-Object { $_.Substring(5) })
  $title = $t.text; if ($title.Length -gt 70) { $title = $title.Substring(0, 70) }
  $script:CurTask = $t.text
  if ($allowed.Count -eq 0) {
    SetTaskLine $t.line ("- [!] " + $t.line.Substring(6) + " (failed: no file to edit)") | Out-Null
    CommitTasks $Project "AI blocked: $title" | Out-Null
    continue
  }
  if (CleanTree "builder-backup") { Say "working tree was not clean, saved with git stash" }
  $rs = RoleSettings
  $tries = @($rs.builder_model, $rs.builder_model, $rs.escalate_model)
  Say "task: $title"
  $problem = ''; $passed = $false; $limit = $false
  for ($i = 0; $i -lt $tries.Count; $i++) {
    $m = SafeModel $tries[$i] 'haiku'
    Say ("try {0} with {1}" -f ($i + 1), $m)
    $problem = TryTask $t $allowed $reads $m $problem
    if (-not $problem) { $passed = $true; break }
    if ($problem.StartsWith('LIMIT:')) { $limit = $true; break }
    Say ("try failed: " + $problem.Substring(0, [Math]::Min(200, $problem.Length)).Replace("`n", ' '))
  }
  if ($limit) {
    Say "Claude cannot run now ($problem). Waiting 20 minutes, the task stays open."
    WaitSay 20 "still waiting for Claude"; continue
  }
  if ($passed) {
    SetTaskLine $t.line ("- [x] " + $t.line.Substring(6)) | Out-Null
    foreach ($f in $allowed) {
      git -C $Project add -- $f 2>$null | Out-Null
      if (Test-Path "$Project\$f.uid") { git -C $Project add -- "$f.uid" 2>$null | Out-Null }
    }
    git -C $Project add -- TASKS.md 2>$null | Out-Null
    git -C $Project commit -m "AI: $title" 2>$null | Out-Null
    Say "done: $title"
  } else {
    $why = $problem.Substring(0, [Math]::Min(160, $problem.Length)).Replace("`r", ' ').Replace("`n", ' ').Replace('(', '[').Replace(')', ']')
    SetTaskLine $t.line ("- [!] " + $t.line.Substring(6) + " (failed: $why)") | Out-Null
    CommitTasks $Project "AI blocked: $title" | Out-Null
    Say "blocked: $title"
  }
  # Many tasks in a row that Claude could not do usually means Claude itself has a problem (limit, sign-in, network).
  if ($passed) { $streak = 0 } else { $streak++ }
  if ($streak -ge 4) {
    Say "4 tasks in a row were blocked. Pausing 15 minutes, in case Claude has a problem. Check the log lines above."
    $streak = 0
    WaitSay 15 "paused after blocked tasks"
  }
  Start-Sleep 2
}

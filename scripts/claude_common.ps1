# Shared helpers for builder (claude_loop.ps1) and fixer.ps1 (dot-sourced after agent_common.ps1).
# Needs $Project and $key from the calling script. Shipped inside the exe.

$script:CurTask = ''
$script:Godot = $null
foreach ($d in @('C:\Tools\Godot')) {
  if (Test-Path $d) {
    $script:Godot = Get-ChildItem $d -Recurse -Filter '*console*.exe' -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $script:Godot) { $script:Godot = Get-ChildItem $d -Recurse -Filter 'Godot*.exe' -ErrorAction SilentlyContinue | Select-Object -First 1 }
  }
}

function RunGodot([string[]]$gargs, [int]$seconds) {
  if (-not $script:Godot) { return @{ text = ''; code = 0 } }
  $o = "$env:TEMP\agb_godot_out.txt"; $e = "$env:TEMP\agb_godot_err.txt"
  $p = Start-Process -FilePath $script:Godot.FullName -ArgumentList $gargs -RedirectStandardOutput $o -RedirectStandardError $e -PassThru -WindowStyle Hidden
  $null = $p.Handle
  $done = $p.WaitForExit($seconds * 1000)
  if (-not $done) { try { $p.Kill() } catch { } }
  $text = ''
  foreach ($f in @($o, $e)) { if (Test-Path $f) { $text += (Get-Content $f -Raw -ErrorAction SilentlyContinue) + "`n" } }
  $code = 0; if (-not $done) { $code = 124 } else { $code = $p.ExitCode }
  return @{ text = $text; code = $code }
}

# Loads the project headless and returns the error lines that mention one of the changed files.
function GodotErrors([string[]]$names) {
  $r = RunGodot @('--headless', '--path', "`"$Project`"", '--quit-after', '3') 120
  $bad = @()
  foreach ($l in ($r.text -split "`r?`n")) {
    if ($l -notmatch 'SCRIPT ERROR|Parse Error|ERROR:|Failed to load|Parse error') { continue }
    foreach ($n in $names) { if ($l -like "*$n*") { $bad += $l.Trim(); break } }
  }
  return (($bad | Select-Object -First 12) -join "`n")
}

# Runs one tools/test_*.gd file (a SceneTree script). Empty text means it passed.
function GodotTest([string]$rel) {
  if (-not $script:Godot) { return '' }
  $r = RunGodot @('--headless', '--path', "`"$Project`"", '--script', $rel) 120
  if ($r.code -eq 0) { return '' }
  $tail = (($r.text -split "`r?`n" | Where-Object { $_.Trim() } | Select-Object -Last 8) -join "`n")
  if ($r.code -eq 124) { return "The test $rel did not finish in 2 minutes." }
  return "The test $rel failed (exit code $($r.code)).`n$tail"
}

# One row per task and model so the Performance tab can show tokens per task.
function AddUsage([string]$model, [double]$in, [double]$out, [double]$cost) {
  $usageF = "$Here\claude_usage_$key.json"
  $u = ReadJson $usageF
  $day = Today
  $t = [ordered]@{ day = $day; today_in = 0; today_out = 0; total_in = 0; total_out = 0; total_cost = 0.0; runs = 0 }
  if ($u) {
    foreach ($p in @('total_in', 'total_out', 'total_cost', 'runs')) { if ($null -ne $u.$p) { $t[$p] = $u.$p } }
    if ($u.day -eq $day) { $t.today_in = [double]$u.today_in; $t.today_out = [double]$u.today_out }
  }
  $t.today_in += $in; $t.today_out += $out; $t.total_in += $in; $t.total_out += $out; $t.total_cost += $cost; $t.runs += 1
  WriteJson $usageF $t
  $rowsF = "$Here\claude_tasks_$key.json"
  $rows = @(); $old = ReadJson $rowsF; if ($old) { $rows = @($old) }
  $tag = "claude-$model"
  $hit = $rows | Where-Object { $_.task -eq $script:CurTask -and $_.model -eq $tag } | Select-Object -First 1
  $ts = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
  if ($hit) { $hit.tin += $in; $hit.tout += $out; $hit.cost += $cost; $hit.ts = $ts }
  else { $rows += [pscustomobject]@{ task = $script:CurTask; model = $tag; tin = $in; tout = $out; cost = $cost; ts = $ts } }
  $rows = @($rows | Sort-Object ts -Descending | Select-Object -First 300)
  WriteJson $rowsF $rows
}

# Runs Claude Code with one model. It may read and edit files but not run commands.
function RunClaude([string]$prompt, [string]$model, [string]$tools = "Read,Glob,Grep,Edit,Write", [int]$turns = 40) {
  $model = SafeModel $model 'haiku'
  Push-Location $Project
  $raw = ($prompt | & claude -p --model $model --output-format json --allowedTools $tools --max-turns $turns 2>&1 | Out-String)
  $code = $LASTEXITCODE
  Pop-Location
  $out = $raw
  # The json output is one object, or (newer versions) a list of messages with the answer in the "result" one.
  try {
    $s = $raw.Trim()
    $i = $s.IndexOfAny([char[]]@('[', '{'))
    if ($i -ge 0) {
      $parsed = @($s.Substring($i) | ConvertFrom-Json)
      if ($parsed.Count -eq 1 -and $parsed[0] -is [array]) { $parsed = @($parsed[0]) }
      $j = $parsed | Where-Object { $_.type -eq 'result' } | Select-Object -Last 1
      if (-not $j) { $j = $parsed | Where-Object { $_.usage } | Select-Object -Last 1 }
      if ($j) {
        if ($null -ne $j.result) { $out = [string]$j.result }
        if ($j.is_error -eq $true -and $code -eq 0) { $code = 1 }
        if ($j.usage) {
          $in = [double]$j.usage.input_tokens + [double]$j.usage.cache_creation_input_tokens + [double]$j.usage.cache_read_input_tokens
          AddUsage $model $in ([double]$j.usage.output_tokens) ([double]$j.total_cost_usd)
        }
      }
    }
  } catch { AgentLog "builder.log" ("could not read the usage from Claude's answer: " + $_.Exception.Message) }
  return @{ out = $out; code = $code }
}

function LimitProblem([string]$out) { return ($out -match '(?i)usage limit|limit reached|rate limit|log in|login|not logged|authenticate|credit balance|quota|not recognized|not found') }

# Puts a file back to how it is in the last commit (or removes it when it is new).
function RestoreFile([string]$f) {
  git -C $Project checkout -- $f 2>$null | Out-Null
  if (Test-Path "$Project\$f") { git -C $Project clean -fdq -- $f 2>$null | Out-Null }
}

# Only the listed files may change. Everything else the AI touched is put back. Returns the names reverted.
function RevertOutside([string[]]$allowed) {
  $okSet = @($allowed | ForEach-Object { $_.Replace('/', '\'); ($_ + '.uid').Replace('/', '\') }) + @('TASKS.md')
  $changed = @(git -C $Project status --porcelain -uall 2>$null | ForEach-Object { $_.Substring(3).Trim('"').Replace('/', '\') })
  $rev = @()
  foreach ($c in $changed) {
    if ($okSet -contains $c) { continue }
    RestoreFile $c
    $rev += $c
  }
  return $rev
}

# A clean working tree, so only the task is committed. Leftovers are saved with git stash first.
# TASKS.md is never stashed (the app and the helpers write it) and Godot's .uid files do not count as leftovers.
function CleanTree([string]$why) {
  $dirty = @(git -C $Project status --porcelain 2>$null | Where-Object { $_ -notmatch '\.uid"?$' -and $_ -notmatch 'TASKS\.md"?$' })
  if ($dirty.Count -eq 0) { return $false }
  git -C $Project stash push -u -m "$why $(Get-Date -Format s)" -- . ':(exclude)TASKS.md' ':(exclude)*.uid' 2>$null | Out-Null
  return $true
}

# Puts every file of the task back, and anything else the AI touched.
function RestoreAll([string[]]$allowed) {
  foreach ($f in $allowed) { RestoreFile $f; RestoreFile "$f.uid" }
  RevertOutside $allowed | Out-Null
}

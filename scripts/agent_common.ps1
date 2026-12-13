# Shared helpers for reviewer.ps1 and qa.ps1 (dot-sourced). Shipped inside the exe.
$ErrorActionPreference = "Continue"
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$script:Here = $PSScriptRoot

# Same rule as agents.rs: lowercase, every run of other characters becomes one underscore.
function ProjectKey([string]$p) { return (($p.TrimEnd('\', '/') -replace '[^A-Za-z0-9]+', '_').Trim('_').ToLower()) }
function AgentLog([string]$file, [string]$m) { Add-Content -Path "$script:Here\$file" -Value ("{0} {1}" -f (Get-Date -Format s), $m) }
function ReadJson([string]$f) { if (Test-Path $f) { try { return (Get-Content $f -Raw | ConvertFrom-Json) } catch { } }; return $null }
function WriteJson([string]$f, $obj) {
  $json = ConvertTo-Json -InputObject $obj -Depth 6
  [IO.File]::WriteAllText($f, $json, (New-Object Text.UTF8Encoding($false)))
}
function Today { Get-Date -Format 'yyyy-MM-dd' }
function CountToday([string]$f) { if (Test-Path $f) { $p = (Get-Content $f -Raw).Trim() -split ' '; if ($p[0] -eq (Today)) { return [int]$p[1] } }; return 0 }
function BumpToday([string]$f) { Set-Content $f ("{0} {1}" -f (Today), ((CountToday $f) + 1)) }

function AgentSettings {
  $s = [pscustomobject]@{ reviewer_provider = 'same'; review_every = 3; review_max_per_day = 40; qa_on = $true; qa_ai = 'none'; local_model = '' }
  $c = ReadJson "$script:Here\agents.json"
  if ($c) { foreach ($n in @($s.PSObject.Properties.Name)) { if ($null -ne $c.$n) { $s.$n = $c.$n } } }
  return $s
}
# Which Claude model does which job (roles.json, written by the app): the builder does tasks, the escalation model
# takes over when the builder fails twice, the supervisor reviews and tests, the director plans.
function SafeModel([string]$m, [string]$default) { if ($m -match '^[A-Za-z0-9][A-Za-z0-9.\-]*$') { return $m }; return $default }
function RoleSettings {
  $s = [pscustomobject]@{ builder = 'claude'; builder_model = 'haiku'; escalate_model = 'sonnet'; supervisor_model = 'sonnet'; director_model = 'opus' }
  $c = ReadJson "$script:Here\roles.json"
  if ($c) { foreach ($n in @($s.PSObject.Properties.Name)) { if ($c.$n) { $s.$n = [string]$c.$n } } }
  return $s
}
function PlannerProvider { $c = ReadJson "$script:Here\planner.json"; if ($c -and $c.provider) { return [string]$c.provider }; return 'claude' }

# The local model: the one typed in settings, else the one the game's loop.ps1 uses.
function LocalModel([string]$Project) {
  $s = AgentSettings
  if ($s.local_model) { return [string]$s.local_model }
  $f = "$Project\loop.ps1"
  if (Test-Path $f) { $t = Get-Content $f -Raw; if ($t -match 'ollama_chat/([^\s"'']+)') { return $Matches[1] } }
  return 'qwen3-coder:30b'
}

# Asks the local Ollama model, Claude Code or Codex (the last two read-only). Returns @{ out; code }.
function AskProvider([string]$prov, [string]$Project, [string]$prompt) {
  if ($prov -eq 'local') {
    $body = @{ model = (LocalModel $Project); prompt = $prompt; stream = $false; options = @{ num_ctx = 16384; temperature = 0.2 } } | ConvertTo-Json -Depth 4
    try {
      $r = Invoke-RestMethod -Uri 'http://localhost:11434/api/generate' -Method Post -Body ([Text.Encoding]::UTF8.GetBytes($body)) -ContentType 'application/json' -TimeoutSec 1500
      return @{ out = [string]$r.response; code = 0 }
    } catch { return @{ out = ("Ollama did not answer: " + $_.Exception.Message); code = 1 } }
  }
  Push-Location $Project
  if ($prov -eq 'codex') { $out = ($prompt | & codex exec --sandbox read-only - 2>&1 | Out-String) }
  else { $model = SafeModel ((RoleSettings).supervisor_model) 'sonnet'; $out = ($prompt | & claude -p --model $model --allowedTools "Read,Glob,Grep" --max-turns 30 2>&1 | Out-String) }
  $code = $LASTEXITCODE
  Pop-Location
  return @{ out = $out; code = $code }
}

# A task line is accepted only in the planner format and only with safe file paths.
function ValidTask([string]$l, [string]$Project) {
  if ($l -notmatch '^- \[ \] (.+?)\s+FILES:\s*(.+)$') { return $false }
  foreach ($e in ($Matches[2] -split ',')) {
    $e = $e.Trim()
    if ($e -like 'read:*') { continue }
    if ($e -eq '' -or $e -match '^(assets/|\.|/)' -or $e -match '\.\.' -or $e -match '^[A-Za-z]:') { return $false }
  }
  return $true
}

function ReadLines([string]$f) { if (Test-Path $f) { return @(Get-Content $f) }; return @() }

# Puts new task lines in front of the first open task so the AI loop does them next.
function InsertTasks([string]$Project, [string[]]$lines) {
  $f = "$Project\TASKS.md"
  $cur = @(ReadLines $f)
  $idx = -1
  for ($i = 0; $i -lt $cur.Count; $i++) { if ($cur[$i] -match '^- \[ \] ') { $idx = $i; break } }
  if ($idx -lt 0) { $head = $cur; $tail = @() }
  else {
    $head = if ($idx -gt 0) { @($cur[0..($idx - 1)]) } else { @() }
    $tail = @($cur[$idx..($cur.Count - 1)])
  }
  $new = @($head) + @($lines) + @($tail)
  [IO.File]::WriteAllLines($f, [string[]]$new)
}

function CommitTasks([string]$Project, [string]$msg) {
  for ($i = 0; $i -lt 5; $i++) {
    git -C $Project add TASKS.md 2>$null | Out-Null
    git -C $Project commit -m $msg 2>$null | Out-Null
    if ($LASTEXITCODE -eq 0) { return $true }
    Start-Sleep 5
  }
  return $false
}

# Adds fix tasks, remembers them for 10 minutes so a loop that rewrites TASKS.md cannot lose them, commits.
function AddFixTasks([string]$Project, [string]$key, [string[]]$lines, [string]$commitMsg) {
  if ($lines.Count -eq 0) { return }
  InsertTasks $Project $lines
  $stamp = (Get-Date).ToString('s')
  Add-Content -Path "$script:Here\fix_$key.txt" -Value ($lines | ForEach-Object { "$stamp|$_" })
  CommitTasks $Project $commitMsg | Out-Null
}

function EnsureFixTasks([string]$Project, [string]$key) {
  $f = "$script:Here\fix_$key.txt"
  if (-not (Test-Path $f)) { return }
  $keep = @(); $missing = @()
  $text = (ReadLines "$Project\TASKS.md") -join "`n"
  foreach ($row in (ReadLines $f)) {
    $p = $row.IndexOf('|'); if ($p -lt 0) { continue }
    $when = [datetime]$row.Substring(0, $p); $line = $row.Substring($p + 1)
    if (((Get-Date) - $when).TotalMinutes -gt 10) { continue }
    $keep += $row
    $probe = $line.Substring(6, [Math]::Min(60, $line.Length - 6))
    if (-not $text.Contains($probe)) { $missing += $line }
  }
  if ($keep.Count -eq 0) { Remove-Item $f -ErrorAction SilentlyContinue } else { Set-Content $f $keep }
  if ($missing.Count -gt 0) { InsertTasks $Project $missing; CommitTasks $Project "Review: restored $($missing.Count) fix tasks" | Out-Null }
}

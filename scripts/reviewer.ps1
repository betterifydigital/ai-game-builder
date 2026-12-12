param([Parameter(Mandatory=$true)][string]$Project)
# Reviewer: reads the commits the local AI made and writes fix tasks when it finds real problems.
# It only reads. Settings come from agents.json (provider, how often, daily limit).
. "$PSScriptRoot\agent_common.ps1"
$key = ProjectKey $Project
$stateF = "$Here\review_state_$key.txt"
$resF = "$Here\review_$key.json"
$cntF = "$Here\review_count_$key.txt"
AgentLog "review.log" "reviewer started for $Project"

function SaveResult($entry) {
  $old = @()
  $j = ReadJson $resF
  if ($j) { $old = @($j) }
  $all = @($entry) + $old
  if ($all.Count -gt 10) { $all = $all[0..9] }
  WriteJson $resF $all
}

while ($true) {
  if (Test-Path "$Project\STOP") { Start-Sleep 60; continue }
  $s = AgentSettings
  $prov = [string]$s.reviewer_provider
  if ($prov -eq 'same') { $prov = PlannerProvider }
  if ($prov -eq 'off') { Start-Sleep 60; continue }
  EnsureFixTasks $Project $key
  $head = ("" + (git -C $Project rev-parse HEAD 2>$null)).Trim()
  if (-not $head) { Start-Sleep 120; continue }
  $last = if (Test-Path $stateF) { (Get-Content $stateF -Raw).Trim() } else { "" }
  if (-not $last) { Set-Content $stateF $head; AgentLog "review.log" "first run, reviewing from now on ($($head.Substring(0,7)))"; continue }
  if ($head -eq $last) { Start-Sleep 120; continue }
  git -C $Project cat-file -e $last 2>$null
  if ($LASTEXITCODE -ne 0) { Set-Content $stateF $head; continue }
  $subjects = @(git -C $Project log "$last..$head" --format=%s 2>$null)
  $ai = @($subjects | Where-Object { $_ -match '^AI:' })
  if ($ai.Count -lt [int]$s.review_every) { Start-Sleep 120; continue }
  if ((CountToday $cntF) -ge [int]$s.review_max_per_day) { AgentLog "review.log" "daily limit reached"; Start-Sleep 1800; continue }

  $diff = (git -C $Project diff $last $head -- . ':(exclude)assets' ':(exclude)*.import' ':(exclude)*.uid' 2>$null | Out-String)
  $cap = 60000; if ($prov -eq 'local') { $cap = 18000 }
  if ($diff.Length -gt $cap) { $diff = $diff.Substring(0, $cap) + "`n[diff cut here, it was longer]" }
  $rules = (Get-Content "$Here\review_rules.md" -Raw).Replace('{N}', '4')
  $prompt = $rules + "`n`nCommits:`n" + ($ai -join "`n") + "`n`nChanges:`n" + $diff
  AgentLog "review.log" "reviewing $($ai.Count) AI commits with $prov"
  $r = AskProvider $prov $Project $prompt
  if ($r.code -ne 0 -or [string]::IsNullOrWhiteSpace($r.out)) {
    AgentLog "review.log" ("$prov failed, code $($r.code): " + $r.out.Substring(0, [Math]::Min(300, $r.out.Length)))
    Start-Sleep 900; continue
  }
  BumpToday $cntF
  $out = $r.out
  $verdict = "unclear"
  if ($out -match '(?m)^\s*VERDICT:\s*OK') { $verdict = "ok" } elseif ($out -match '(?m)^\s*VERDICT:\s*PROBLEM') { $verdict = "problem" }
  $summary = ""
  if ($out -match '(?m)^\s*SUMMARY:\s*(.+)$') { $summary = $Matches[1].Trim() }
  $cur = @(ReadLines "$Project\TASKS.md")
  $good = @()
  if ($verdict -eq "problem") {
    foreach ($l in ($out -split "`r?`n")) {
      $l = $l.Trim()
      if (-not (ValidTask $l $Project)) { continue }
      if (($cur -contains $l) -or ($good -contains $l)) { continue }
      $good += $l
      if ($good.Count -ge 4) { break }
    }
  }
  $when = (Get-Date).ToString('s')
  SaveResult ([ordered]@{ time = $when; commits = $ai.Count; verdict = $verdict; summary = $summary; tasks = @($good) })
  if ($good.Count -gt 0) { AddFixTasks $Project $key $good "Review: $($good.Count) fix tasks for $($last.Substring(0,7))..$($head.Substring(0,7))" }
  Set-Content $stateF $head
  AgentLog "review.log" "verdict $verdict, $($good.Count) fix tasks. $summary"
  Start-Sleep 30
}

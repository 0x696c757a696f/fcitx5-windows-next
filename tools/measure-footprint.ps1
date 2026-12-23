[CmdletBinding()]
param(
  # An extracted portable package: the directory holding portable.flag and bin/.
  [Parameter(Mandatory)] [string] $PortableRoot,
  # Where the JSON report goes; the table is always printed.
  [string] $ReportPath = '',
  [int] $SettleSeconds = 20,
  [int] $IdleSeconds = 30,
  # Budgets; 0 leaves a budget unchecked. A run over budget fails after the
  # report is written.
  [int] $MaxEngineThreads = 0,
  [double] $MaxContextSwitchesPerSecond = 0,
  [int] $MaxTotalPrivateMiB = 0
)

# Measures what the resident processes of a portable copy cost while nobody
# types: memory, threads, handles, and the CPU time and context switches they
# use over an idle window. A process that sleeps in the kernel shows next to
# no context switches; one that polls shows its timer.

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [IO.Path]::GetFullPath($PortableRoot)
$control = Join-Path $root 'bin/fcitx5-control.exe'
foreach ($required in @($control, (Join-Path $root 'portable.flag'))) {
  if (-not (Test-Path -LiteralPath $required)) { throw "Portable package is missing: $required" }
}
$prefix = $root.TrimEnd('\') + '\'

function Get-PortableProcesses {
  Get-CimInstance Win32_Process | Where-Object {
    $_.ExecutablePath -and
    [IO.Path]::GetFullPath($_.ExecutablePath).StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)
  }
}

function Get-ContextSwitches([int] $processId) {
  $threads = Get-CimInstance Win32_PerfRawData_PerfProc_Thread -Filter "IDProcess = $processId" `
    -ErrorAction SilentlyContinue
  [uint64](($threads | Measure-Object -Property ContextSwitchesPersec -Sum).Sum)
}

function Get-Sample {
  foreach ($process in Get-PortableProcesses) {
    $live = Get-Process -Id $process.ProcessId -ErrorAction SilentlyContinue
    if (-not $live) { continue }
    [pscustomobject]@{
      Id = [int]$process.ProcessId
      Name = $process.Name
      WorkingSetKiB = [int]($live.WorkingSet64 / 1024)
      PrivateKiB = [int]($live.PrivateMemorySize64 / 1024)
      Threads = $live.Threads.Count
      Handles = $live.HandleCount
      CpuMilliseconds = [int]$live.TotalProcessorTime.TotalMilliseconds
      ContextSwitches = Get-ContextSwitches ([int]$process.ProcessId)
    }
  }
}

function Write-StartDiagnostics($launcher) {
  if ($launcher) {
    $launcher.Refresh()
    Write-Host ('launcher: ' + $(if ($launcher.HasExited) { "exited with $($launcher.ExitCode)" } else { 'running' }))
  }
  Write-Host "status: $((& $control --status 2>&1 | Out-String).Trim())"
  Get-CimInstance Win32_Process -Filter "Name LIKE 'fcitx5-%'" |
    Format-Table ProcessId, ParentProcessId, CreationDate, CommandLine -AutoSize |
    Out-String -Width 250 | Write-Host
  foreach ($directory in @((Join-Path $root 'data'), (Join-Path $env:LOCALAPPDATA 'Fcitx5'))) {
    Get-ChildItem -LiteralPath $directory -Filter 'launcher-state.v1' -File -Recurse -ErrorAction SilentlyContinue |
      ForEach-Object { Write-Host "$($_.FullName): $(Get-Content -LiteralPath $_.FullName -Raw)" }
  }
}

$started = $false
$launcher = $null
try {
  if (-not (Get-PortableProcesses | Where-Object Name -eq 'fcitx5-launcher.exe')) {
    & (Join-Path $root 'bin/fcitx5-updater.exe') --materialize-runtime-generation $root | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Portable runtime materialization failed.' }
    $launcher = Start-Process -FilePath (Join-Path $root 'bin/fcitx5-launcher.exe') `
      -ArgumentList '--background' -PassThru
    $null = $launcher.Handle
    $started = $true
  }
  $deadline = [DateTime]::UtcNow.AddSeconds(90)
  $ready = $false
  while (-not $ready -and [DateTime]::UtcNow -lt $deadline) {
    $line = @(& $control --status 2>$null) | Where-Object { "$_".StartsWith('{') } | Select-Object -Last 1
    $ready = $line -and ($line | ConvertFrom-Json).current_input_method_id
    if (-not $ready) { Start-Sleep -Milliseconds 500 }
  }
  if (-not $ready) {
    Write-StartDiagnostics $launcher
    throw 'The input method service did not answer.'
  }

  Start-Sleep -Seconds $SettleSeconds
  $before = @(Get-Sample)
  Start-Sleep -Seconds $IdleSeconds
  $after = @(Get-Sample)

  $rows = foreach ($process in $after) {
    $earlier = $before | Where-Object Id -eq $process.Id | Select-Object -First 1
    if (-not $earlier) { continue }
    [pscustomobject]@{
      process = $process.Name
      working_set_kib = $process.WorkingSetKiB
      private_kib = $process.PrivateKiB
      threads = $process.Threads
      handles = $process.Handles
      idle_cpu_ms = $process.CpuMilliseconds - $earlier.CpuMilliseconds
      idle_context_switches_per_second =
        [math]::Round([math]::Max(0, [double]$process.ContextSwitches - [double]$earlier.ContextSwitches) / $IdleSeconds, 1)
    }
  }
  $rows = @($rows | Sort-Object process)
  $rows | Format-Table -AutoSize | Out-String -Width 200 | Write-Host
  $total = [pscustomobject]@{
    idle_seconds = $IdleSeconds
    total_working_set_kib = ($rows | Measure-Object working_set_kib -Sum).Sum
    total_private_kib = ($rows | Measure-Object private_kib -Sum).Sum
    total_idle_cpu_ms = ($rows | Measure-Object idle_cpu_ms -Sum).Sum
    processes = $rows
  }
  Write-Host ("Total: working set {0:N1} MiB, private {1:N1} MiB, idle CPU {2} ms in {3} s" -f
    ($total.total_working_set_kib / 1024), ($total.total_private_kib / 1024),
    $total.total_idle_cpu_ms, $IdleSeconds)
  if ($ReportPath) {
    $total | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $ReportPath -Encoding utf8
  }
  $over = @()
  $engineRow = $rows | Where-Object process -eq 'fcitx5-engine.exe' | Select-Object -First 1
  if ($MaxEngineThreads -gt 0 -and $engineRow -and $engineRow.threads -gt $MaxEngineThreads) {
    $over += "engine threads $($engineRow.threads) > $MaxEngineThreads"
  }
  if ($MaxContextSwitchesPerSecond -gt 0) {
    foreach ($row in $rows) {
      if ($row.idle_context_switches_per_second -gt $MaxContextSwitchesPerSecond) {
        $over += "$($row.process) idle context switches $($row.idle_context_switches_per_second)/s > $MaxContextSwitchesPerSecond/s"
      }
    }
  }
  if ($MaxTotalPrivateMiB -gt 0 -and $total.total_private_kib / 1024 -gt $MaxTotalPrivateMiB) {
    $over += ('total private memory {0:N1} MiB > {1} MiB' -f ($total.total_private_kib / 1024), $MaxTotalPrivateMiB)
  }
  if ($over.Count -gt 0) { throw ('Idle footprint is over budget: ' + ($over -join '; ')) }
} finally {
  if ($started) {
    Get-PortableProcesses | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
  }
}

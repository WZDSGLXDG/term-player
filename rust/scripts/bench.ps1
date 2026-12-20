# Compare Node and Rust player startup cost.
#   pwsh -File rust\scripts\bench.ps1 -Library D:\glx\Music
# Each run is a fresh process. "--rendertest" is used as a cold-start proxy:
# it scans the library, builds the lyric index and renders one frame at TP_COLS x TP_ROWS.
param(
    [string]$Library = (Join-Path $env:TEMP 'tp-rs-music'),
    [int]$Runs = 5
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$repo = Split-Path -Parent $root
$nodeExe = (Get-Command node).Source
$nodeScript = Join-Path $repo 'player.js'
$rustExe = Join-Path $root 'target\release\tp.exe'
if (-not (Test-Path -LiteralPath $rustExe)) { throw "missing $rustExe (run cargo build --release first)" }
if (-not (Test-Path -LiteralPath $Library)) { throw "library not found: $Library" }

function Invoke-Bench {
    param([string]$File, [string]$Arguments, [hashtable]$ExtraEnv)
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $File
    $psi.Arguments = $Arguments
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true
    foreach ($k in $ExtraEnv.Keys) { $psi.EnvironmentVariables[$k] = $ExtraEnv[$k] }
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $p = [System.Diagnostics.Process]::Start($psi)
    $outTask = $p.StandardOutput.ReadToEndAsync()
    $errTask = $p.StandardError.ReadToEndAsync()
    # .NET 在进程退出后不一定还能读到 PeakWorkingSet64；运行期间刷新并采样峰值。
    $peak = 0.0
    while (-not $p.HasExited) {
        try {
            $p.Refresh()
            if ($p.PeakWorkingSet64 -gt $peak) { $peak = $p.PeakWorkingSet64 }
        } catch { }
        Start-Sleep -Milliseconds 1
    }
    $p.WaitForExit()
    $sw.Stop()
    $null = $outTask.Result
    $err = $errTask.Result
    $code = $p.ExitCode
    $p.Dispose()
    if ($code -ne 0) { throw "exit ${code}: $File $Arguments`n$err" }
    [pscustomobject]@{ Ms = $sw.Elapsed.TotalMilliseconds; PeakMB = $peak / 1MB }
}

function Get-Median { param([double[]]$Values)
    $s = @($Values | Sort-Object)
    $n = $s.Count
    if ($n % 2 -eq 1) { return $s[[int]($n / 2)] }
    return ($s[$n / 2 - 1] + $s[$n / 2]) / 2
}

$qLib = '"' + $Library + '"'
$cases = @(
    @{ Name = '--help'; Env = @{}; Node = '"' + $nodeScript + '" --help'; Rust = '--help' },
    @{ Name = '--rendertest 100x30'; Env = @{ TP_COLS = '100'; TP_ROWS = '30' }; Node = '"' + $nodeScript + '" ' + $qLib + ' --rendertest'; Rust = $qLib + ' --rendertest' },
    @{ Name = '--rendertest 120x30'; Env = @{ TP_COLS = '120'; TP_ROWS = '30' }; Node = '"' + $nodeScript + '" ' + $qLib + ' --rendertest'; Rust = $qLib + ' --rendertest' }
)
$fmt = '| {0} | {1:n1} | {2:n1} | {3:n1}x | {4:n1} | {5:n1} |'
'| case | Node ms (median) | Rust ms (median) | speedup | Node RSS MB | Rust RSS MB |'
'|---|---:|---:|---:|---:|---:|'
foreach ($c in $cases) {
    # one warm-up run each, then $Runs measured runs; alternate order to spread cache/thermal drift
    $null = Invoke-Bench $nodeExe $c.Node $c.Env
    $null = Invoke-Bench $rustExe $c.Rust $c.Env
    $node = @(); $rust = @()
    for ($i = 0; $i -lt $Runs; $i++) {
        if ($i % 2 -eq 0) {
            $node += Invoke-Bench $nodeExe $c.Node $c.Env
            $rust += Invoke-Bench $rustExe $c.Rust $c.Env
        } else {
            $rust += Invoke-Bench $rustExe $c.Rust $c.Env
            $node += Invoke-Bench $nodeExe $c.Node $c.Env
        }
    }
    $nm = Get-Median $node.Ms; $rm = Get-Median $rust.Ms
    $np = Get-Median $node.PeakMB; $rp = Get-Median $rust.PeakMB
    $fmt -f $c.Name, $nm, $rm, ($nm / $rm), $np, $rp
}

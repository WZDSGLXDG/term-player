# Build a distributable zip of the Rust term-player (Windows x64).
#   powershell -ExecutionPolicy Bypass -File rust\scripts\pack-release.ps1
# Output: dist\term-player-rs-<yyyyMMdd>.zip containing tp.exe, README.md, LICENSE, docs\ (screenshots).
# Run "cargo build --release" first (or let this script run it). README.md is the user-facing repo root README.
param([switch]$Build, [switch]$NoDocs)
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path      # rust\scripts
$rust = Split-Path -Parent $here                             # rust
$root = Split-Path -Parent $rust                             # repo root
$exe = Join-Path $rust 'target\release\tp.exe'
if ($Build -or -not (Test-Path $exe)) {
  Push-Location $rust
  try { & cargo build --release --locked; if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" } }
  finally { Pop-Location }
}
if (-not (Test-Path $exe)) { throw "tp.exe not found: $exe" }
$ver = (Get-Date).ToString('yyyyMMdd')
$suffix = if ($NoDocs) { '-nodocs' } else { '' }
$stage = Join-Path $env:TEMP "tp-rs-release-$ver$suffix"
$dist = Join-Path $root 'dist'
$zip = Join-Path $dist "term-player-rs-$ver$suffix.zip"
if (Test-Path $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
$dest = Join-Path $stage 'term-player-rs'
New-Item -ItemType Directory $dest | Out-Null
Copy-Item $exe (Join-Path $dest 'tp.exe')
Copy-Item (Join-Path $root 'README.md') (Join-Path $dest 'README.md')
Copy-Item (Join-Path $root 'LICENSE') (Join-Path $dest 'LICENSE')
if (-not $NoDocs -and (Test-Path (Join-Path $root 'docs'))) { Copy-Item (Join-Path $root 'docs') (Join-Path $dest 'docs') -Recurse }
if (-not (Test-Path $dist)) { New-Item -ItemType Directory $dist | Out-Null }
if (Test-Path $zip) { Remove-Item -LiteralPath $zip -Force }
Compress-Archive -Path $dest -DestinationPath $zip -CompressionLevel Optimal
$sum = (Get-FileHash $zip -Algorithm SHA256).Hash
$files = Get-ChildItem -Path $dest -Recurse -File
Write-Host ""
Write-Host ("packaged: {0}" -f $zip)
Write-Host ("  files   : {0}" -f $files.Count)
Write-Host ("  raw     : {0:N1} KB" -f (($files | Measure-Object Length -Sum).Sum / 1KB))
Write-Host ("  zip     : {0:N1} KB" -f ((Get-Item $zip).Length / 1KB))
Write-Host ("  sha256  : {0}" -f $sum)
Write-Host ""
$files | ForEach-Object { Write-Host ("  {0,-28} {1,9} B" -f $_.FullName.Substring($dest.Length + 1), $_.Length) }
Remove-Item -LiteralPath $stage -Recurse -Force

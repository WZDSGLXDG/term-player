# Package the Rust term-player Android (aarch64) binary.
#   powershell -ExecutionPolicy Bypass -File rust\scripts\pack-android.ps1 [-Build] [-Ndk <dir>]
# Output: dist\term-player-android-arm64-<yyyyMMdd>.zip containing tp, README.md, LICENSE.
# Build first (or -Build to run build-android.ps1). README.md is the user-facing repo root README.
param([switch]$Build, [string]$Ndk = 'D:\chengxu\android-ndk\android-ndk-r27c')
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path      # rust\scripts
$rust = Split-Path -Parent $here                             # rust
$root = Split-Path -Parent $rust                             # repo root
$exe = Join-Path $rust 'target\aarch64-linux-android\release\tp'
if ($Build -or -not (Test-Path $exe)) {
  & (Join-Path $here 'build-android.ps1') -Ndk $Ndk
  if ($LASTEXITCODE -ne 0) { throw "android build failed ($LASTEXITCODE)" }
}
if (-not (Test-Path $exe)) { throw "android tp not found: $exe" }
$ver = (Get-Date).ToString('yyyyMMdd')
$stage = Join-Path $env:TEMP "tp-android-release-$ver"
$dist = Join-Path $root 'dist'
$zip = Join-Path $dist "term-player-android-arm64-$ver.zip"
if (Test-Path $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
$dest = Join-Path $stage 'term-player-android-arm64'
New-Item -ItemType Directory $dest | Out-Null
Copy-Item $exe (Join-Path $dest 'tp')
Copy-Item (Join-Path $root 'README.md') (Join-Path $dest 'README.md')
Copy-Item (Join-Path $root 'LICENSE') (Join-Path $dest 'LICENSE')
$notes = @(
  'term-player Rust edition, Android aarch64 (Termux)',
  '',
  'In Termux:',
  '  pkg install mpv ffmpeg',
  '  mkdir -p $HOME/.local/bin && cp tp $HOME/.local/bin/tp && chmod +x $HOME/.local/bin/tp',
  '  case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) echo ''export PATH="$HOME/.local/bin:$PATH"'' >> ~/.bashrc ;; esac',
  '  tp --set-remote https://star.tail055963.ts.net:8443 --remote-token <token>',
  '  tp',
  '',
  'Config is stored next to the tp binary (or set TP_CONFIG_DIR).',
  '',
  'Optional native build inside Termux (verified in Termux userland on an API 30 x86_64 emulator and on a real Android 15 phone, 4m08s):',
  '  pkg install rust clang mpv ffmpeg',
  '  cargo vendor vendor',
  '  mkdir -p .cargo && printf ''[source.crates-io]\nreplace-with = "vendored-sources"\n[source.vendored-sources]\ndirectory = "vendor"\n'' > .cargo/config.toml',
  '  sh rust/scripts/termux-build.sh --offline',
  '',
  'Verified on a real Android 15 phone (Redmi 2311DRK48C, arm64-v8a): default audio output, local TUI playback, remote playback over Tailscale, and native build inside Termux.'
)
[IO.File]::WriteAllLines((Join-Path $dest 'README-termux.txt'), $notes, (New-Object System.Text.UTF8Encoding($false)))
if (-not (Test-Path $dist)) { New-Item -ItemType Directory $dist | Out-Null }
if (Test-Path $zip) { Remove-Item -LiteralPath $zip -Force }
Compress-Archive -Path $dest -DestinationPath $zip -CompressionLevel Optimal
$sum = (Get-FileHash $zip -Algorithm SHA256).Hash
$files = Get-ChildItem -Path $dest -Recurse -File
Write-Host ""
Write-Host ("packaged: {0}" -f $zip)
Write-Host ("  files   : {0}" -f $files.Count)
Write-Host ("  zip     : {0:N1} KB" -f ((Get-Item $zip).Length / 1KB))
Write-Host ("  sha256  : {0}" -f $sum)
$files | ForEach-Object { Write-Host ("  {0,-28} {1,9} B" -f $_.FullName.Substring($dest.Length + 1), $_.Length) }
Remove-Item -LiteralPath $stage -Recurse -Force

# Build a clean, distributable zip of term-player.
#   powershell -ExecutionPolicy Bypass -File pack-release.ps1
#   powershell -ExecutionPolicy Bypass -File pack-release.ps1 -NoDocs
# Includes: player.js lib\ test\ play.cmd install-tp.cmd README.md LICENSE CONTRIBUTORS.md docs\
#   -NoDocs: skip docs\ (the two screenshots, ~3.4 MB) for a small update zip
# Excludes: config.json (user data: music dir + play progress), meta-cache.json (local ffprobe cache)
param([switch]$NoDocs)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$ver = (Get-Date).ToString('yyyyMMdd')
$suffix = if ($NoDocs) { '-nodocs' } else { '' }
$stage = Join-Path $env:TEMP "tp-release-$ver$suffix"
$dist = Join-Path $root 'dist'
$zip = Join-Path $dist "term-player-$ver$suffix.zip"

if (-not (Test-Path (Join-Path $root 'player.js'))) { throw "player.js not found next to pack-release.ps1" }

if (Test-Path $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
New-Item -ItemType Directory (Join-Path $stage 'term-player') | Out-Null
$dest = Join-Path $stage 'term-player'

Copy-Item (Join-Path $root 'player.js') $dest
Copy-Item (Join-Path $root 'play.cmd') $dest
Copy-Item (Join-Path $root 'install-tp.cmd') $dest
Copy-Item (Join-Path $root 'README.md') $dest
# LICENSE / 贡献者名单：别人拿到 zip 时也该看到授权与署名
Copy-Item (Join-Path $root 'LICENSE') $dest
Copy-Item (Join-Path $root 'CONTRIBUTORS.md') $dest
# docs\ 是 README 里两张界面截图的相对路径；不带上的话解压后 README 全是坏图
# -NoDocs 用于给已经装过的人传更新：跳过截图（约占整包 99%），README 里的图会显示不出来
if (-not $NoDocs) { Copy-Item (Join-Path $root 'docs') (Join-Path $dest 'docs') -Recurse }
foreach ($d in 'lib', 'test') { Copy-Item (Join-Path $root $d) (Join-Path $dest $d) -Recurse }
foreach ($junk in 'config.json', 'meta-cache.json', 'config.json.tmp', 'meta-cache.json.tmp') {
  $p = Join-Path $dest $junk
  if (Test-Path $p) { Remove-Item -LiteralPath $p -Force }
}

if (-not (Test-Path $dist)) { New-Item -ItemType Directory $dist | Out-Null }
if (Test-Path $zip) { Remove-Item -LiteralPath $zip -Force }
Compress-Archive -Path $dest -DestinationPath $zip -CompressionLevel Optimal

$files = Get-ChildItem -Path $dest -Recurse -File
# SHA256：优先 Get-FileHash；有的精简/受限 PowerShell 环境里没有这个 cmdlet，
# 退回 .NET 实现，否则会在打完包后报错、连文件清单都不打印
$sum = $null
try {
  $sum = (Get-FileHash $zip -Algorithm SHA256).Hash
} catch {
  $sha = [System.Security.Cryptography.SHA256]::Create()
  $stream = [System.IO.File]::OpenRead($zip)
  try { $sum = ([BitConverter]::ToString($sha.ComputeHash($stream))).Replace('-', '') }
  finally { $stream.Dispose(); $sha.Dispose() }
}
Write-Host ""
Write-Host ("packaged: {0}" -f $zip)
Write-Host ("  files   : {0}" -f $files.Count)
Write-Host ("  raw     : {0:N1} KB" -f (($files | Measure-Object Length -Sum).Sum / 1KB))
Write-Host ("  zip     : {0:N1} KB" -f ((Get-Item $zip).Length / 1KB))
Write-Host ("  sha256  : {0}" -f $sum)
Write-Host ""
Write-Host "contents:"
$files | ForEach-Object { Write-Host ("  {0,-28} {1,7} B" -f $_.FullName.Substring($dest.Length + 1), $_.Length) }

Remove-Item -LiteralPath $stage -Recurse -Force

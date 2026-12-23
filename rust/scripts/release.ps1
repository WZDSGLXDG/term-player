# Publish a GitHub Release for the Rust term-player (Windows x64 zip; Android zip too when present).
#
# Usage (run from the repo, after committing & pushing to origin/main):
#   pwsh -File rust\scripts\release.ps1 -Tag v2026.12.23
#   pwsh -File rust\scripts\release.ps1 -Tag v2026.12.23 -Notes "修复了 xxx"
#   pwsh -File rust\scripts\release.ps1 -Tag v2026.12.23 -NotesFile notes.md -Draft
#
# What it does:
#   1. refuses to run unless the working tree is clean and HEAD is already pushed to origin/<branch>;
#   2. builds & packs the Windows zip (rust\scripts\pack-release.ps1 -Build) → dist\term-player-rs-<yyyyMMdd>.zip;
#   3. uploads it under the STABLE asset name term-player-rs-win-x64.zip (so friend-setup.ps1 can use
#      https://github.com/<owner>/<repo>/releases/latest/download/term-player-rs-win-x64.zip forever),
#      plus term-player-android-arm64.zip when dist\term-player-android-arm64-<yyyyMMdd>.zip exists,
#      plus SHA256SUMS.txt;
#   4. creates the GitHub Release + tag on the current commit (gh CLI must be logged in; needs `repo` scope).
#
# After a release: nothing to redeploy — friends just re-run the new friend-setup.ps1, which always
# downloads the latest release's stable asset. Older releases stay downloadable by tag.
param(
  [Parameter(Mandatory = $true)][string]$Tag,
  [string]$Notes = '',
  [string]$NotesFile = '',
  [string]$Title = '',
  [string]$Repo = 'WZDSGLXDG/term-player',
  [switch]$SkipBuild,
  [switch]$Draft,
  [switch]$NoAndroid
)

$ErrorActionPreference = 'Stop'
# resolve a relative -NotesFile against the caller's directory before cd-ing to the repo root
if ($NotesFile) { try { $NotesFile = [IO.Path]::GetFullPath($NotesFile) } catch { } }
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$rust = Split-Path -Parent $here
$root = Split-Path -Parent $rust
Set-Location $root

function Get-Sha256([string]$path) {
  $sha = [Security.Cryptography.SHA256]::Create()
  try {
    $fs = [IO.File]::OpenRead($path)
    try { return ([BitConverter]::ToString($sha.ComputeHash($fs))).Replace('-', '').ToLowerInvariant() }
    finally { $fs.Dispose() }
  }
  finally { $sha.Dispose() }
}

# 0) sanity: clean tree, pushed HEAD, gh available
$dirty = (& git status --porcelain)
if ($dirty) { throw "working tree is not clean - commit (and push) first.`n$($dirty -join "`n")" }
$branch = (& git rev-parse --abbrev-ref HEAD).Trim()
$head = (& git rev-parse HEAD).Trim()
$up = (& git rev-parse "origin/$branch" 2>$null)
if ($LASTEXITCODE -ne 0 -or -not $up -or $up.Trim() -ne $head) {
  throw "HEAD ($head) is not pushed to origin/$branch - run: git push origin $branch"
}
if (-not (Get-Command gh -ErrorAction SilentlyContinue)) { throw 'gh CLI not found - install GitHub CLI and run: gh auth login' }

$existing = (& gh release view $Tag --repo $Repo 2>$null)
if ($LASTEXITCODE -eq 0) { throw "release/tag $Tag already exists in $Repo - pick a new tag (e.g. append -2)" }

$ver = (Get-Date).ToString('yyyyMMdd')
$dist = Join-Path $root 'dist'
$winZip = Join-Path $dist "term-player-rs-$ver.zip"

# 1) build + pack (Windows zip; README + LICENSE + docs screenshots)
$pack = Join-Path $here 'pack-release.ps1'
if ($SkipBuild) { & $pack } else { & $pack -Build }
if ($LASTEXITCODE -ne 0 -or -not (Test-Path $winZip)) { throw "pack failed: $winZip not found" }

$androidZip = Join-Path $dist "term-player-android-arm64-$ver.zip"
if ($NoAndroid) { $androidZip = $null }
elseif (-not (Test-Path $androidZip)) {
  Write-Host "[i] no Android zip for $ver (run pack-android.ps1 first if you want it in this release) - skipping"
  $androidZip = $null
}

# 2) stage assets under stable names
$stage = Join-Path $env:TEMP "tp-release-$Tag"
if (Test-Path $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
New-Item -ItemType Directory -Path $stage | Out-Null
$assets = @()
$winAsset = Join-Path $stage 'term-player-rs-win-x64.zip'
Copy-Item -LiteralPath $winZip -Destination $winAsset
$assets += $winAsset
$sums = @("$(Get-Sha256 $winAsset)  term-player-rs-win-x64.zip")
if ($androidZip) {
  $andAsset = Join-Path $stage 'term-player-android-arm64.zip'
  Copy-Item -LiteralPath $androidZip -Destination $andAsset
  $assets += $andAsset
  $sums += "$(Get-Sha256 $andAsset)  term-player-android-arm64.zip"
}
$sumsFile = Join-Path $stage 'SHA256SUMS.txt'
[IO.File]::WriteAllLines($sumsFile, $sums, (New-Object System.Text.UTF8Encoding($false)))
$assets += $sumsFile

# 3) release notes: caller's text/file, else auto from the last commit + fixed footer
if (-not $Title) { $Title = "term-player $Tag" }
if ($NotesFile -and (Test-Path -LiteralPath $NotesFile)) { $Notes = [IO.File]::ReadAllText((Resolve-Path -LiteralPath $NotesFile).Path, [Text.Encoding]::UTF8) }
if (-not $Notes) {
  $subj = (& git log -1 --pretty=%s).Trim()
  $when = (& git log -1 --pretty=%cd --date=short).Trim()
  $Notes = "每日构建版（$ver，$when）：$subj`n`n本版提交：``$($head.Substring(0, 7))``。改动内容见仓库提交历史：https://github.com/$Repo/commits/main"
}
$footer = @"

## 下载
- Windows x64：``term-player-rs-win-x64.zip``（解压后运行 tp.exe；需要 mpv 与 ffmpeg/ffprobe）
- Android aarch64 / Termux：``term-player-android-arm64.zip``（可选）
- SHA256 见 ``SHA256SUMS.txt``

Windows 首次使用：解压 zip 后在解压目录运行
``````
.\tp.exe "<你的音乐目录>" --set-dir "<你的音乐目录>"
.\tp.exe
``````

远程库（朋友）：重新运行新版 ``friend-setup.ps1`` 会自动下载本 Release 的最新稳定资产并写好 ``tp`` 命令；
也可以手动下载上面的 zip 解压后直接运行 ``tp.exe``。
"@
$notesText = $Notes + "`n" + $footer
$notesTmp = Join-Path $stage 'notes.md'
[IO.File]::WriteAllText($notesTmp, $notesText, (New-Object System.Text.UTF8Encoding($false)))

# 4) create release (tag = $Tag on HEAD)
$ghArgs = @('release', 'create', $Tag) + $assets + @('--repo', $Repo, '--target', $head, '--title', $Title, '--notes-file', $notesTmp, '--latest')
if ($Draft) { $ghArgs += '--draft' }
& gh @ghArgs
if ($LASTEXITCODE -ne 0) {
  Write-Host '[..] gh release create failed directly - retrying via local proxy 127.0.0.1:7897 ...'
  $env:HTTPS_PROXY = 'http://127.0.0.1:7897'
  $env:HTTP_PROXY = 'http://127.0.0.1:7897'
  & gh @ghArgs
}
if ($LASTEXITCODE -ne 0) { throw 'gh release create failed' }

Write-Host ''
Write-Host "[ok] release $Tag published from $($head.Substring(0, 7))"
Write-Host "     page : https://github.com/$Repo/releases/tag/$Tag"
Write-Host "     win  : https://github.com/$Repo/releases/latest/download/term-player-rs-win-x64.zip"
foreach ($s in $sums) { Write-Host "     sha256 $s" }
Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue

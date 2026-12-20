# Cross-compile the Rust player for Android/Termux with the Android NDK (aarch64 by default, -Arch x86_64 for emulators).
# Tested with NDK r27c (clang, API 24) on Windows.
# Usage: powershell -ExecutionPolicy Bypass -File rust\scripts\build-android.ps1 [-Ndk <ndk dir>] [-Api 24] [-Arch aarch64|x86_64] [-Check]
param(
    [string]$Ndk = $(if ($env:ANDROID_NDK_HOME) { $env:ANDROID_NDK_HOME } elseif ($env:ANDROID_NDK_ROOT) { $env:ANDROID_NDK_ROOT } else { '' }),
    [int]$Api = 24,
    [ValidateSet('aarch64', 'x86_64')]
    [string]$Arch = 'aarch64',
    [switch]$Check
)
$ErrorActionPreference = 'Stop'
if (-not $Ndk -or -not (Test-Path $Ndk)) {
    Write-Host 'Please pass the Android NDK dir (-Ndk <dir>) or set ANDROID_NDK_HOME. Tested with r27c.'
    exit 1
}
$bin = Join-Path $Ndk 'toolchains\llvm\prebuilt\windows-x86_64\bin'
$target = "$Arch-linux-android"
$cc = Join-Path $bin "$target$Api-clang.cmd"
if (-not (Test-Path $cc)) {
    Write-Host "NDK toolchain not found: $cc"
    exit 1
}
$env:PATH = "$bin;$env:PATH"
$envName = $Arch + '_linux_android'
$cargoName = ($Arch + '_linux_android').ToUpper()
Set-Item -Path "Env:CC_$envName" -Value $cc
Set-Item -Path "Env:AR_$envName" -Value (Join-Path $bin 'llvm-ar.exe')
Set-Item -Path "Env:CARGO_TARGET_${cargoName}_LINKER" -Value $cc
Set-Item -Path "Env:CARGO_TARGET_${cargoName}_AR" -Value (Join-Path $bin 'llvm-ar.exe')
Push-Location (Join-Path $PSScriptRoot '..')
if ($Check) {
    cargo check --target $target
    $code = $LASTEXITCODE
    Pop-Location
    exit $code
}
cargo build --release --target $target
$code = $LASTEXITCODE
if ($code -eq 0) {
    $out = Join-Path (Get-Location) "target\$target\release\tp"
    $size = [math]::Round((Get-Item $out).Length / 1MB, 2)
    Write-Host "OK -> $((Resolve-Path $out).Path) ($size MB)"
    Write-Host 'On Termux: copy tp to ~, chmod +x tp, pkg install mpv ffmpeg, then ./tp; for remote: ./tp --set-remote <url> --remote-token <token>.'
}
Pop-Location
exit $code

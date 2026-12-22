@echo off
setlocal
rem Legacy alias: bind only the "tp-rs" command to the Rust build in this folder.
rem Since 2026-12-22 "tp" itself defaults to Rust via install-tp.cmd; use install-tp-node.cmd to roll back tp to Node.
rem Run it again after moving/renaming the folder or rebuilding elsewhere.
set "BIN=%USERPROFILE%\.local\bin"
set "PROJ=%~dp0"
if "%PROJ:~-1%"=="\" set "PROJ=%PROJ:~0,-1%"
if not exist "%PROJ%\rust\target\release\tp.exe" goto nobin
if not exist "%BIN%" mkdir "%BIN%"
>  "%BIN%\tp-rs.cmd" echo @echo off
>> "%BIN%\tp-rs.cmd" echo rem term-player Rust launcher, written by install-tp-rs.cmd - edit install-tp-rs.cmd instead
>> "%BIN%\tp-rs.cmd" echo chcp 65001 ^>nul
>> "%BIN%\tp-rs.cmd" echo "%PROJ%\rust\target\release\tp.exe" %%*
echo [ok] tp-rs  -^>  "%PROJ%\rust\target\release\tp.exe"
echo Now type "tp-rs" in any terminal. tp is bound by install-tp.cmd (Rust by default). Args pass through.
exit /b 0

:nobin
echo [error] rust\target\release\tp.exe not found: run "cargo build --release" in rust\ first
exit /b 1

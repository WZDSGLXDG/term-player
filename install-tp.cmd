@echo off
setlocal
rem Rebind "tp" to this folder's Rust build (rust\target\release\tp.exe).
rem Writes %USERPROFILE%\.local\bin\tp.cmd and removes stale tp-node/tp-rs aliases.
rem It only touches files in %USERPROFILE%\.local\bin - nothing else on the system.
set "BIN=%USERPROFILE%\.local\bin"
set "PROJ=%~dp0"
if "%PROJ:~-1%"=="\" set "PROJ=%PROJ:~0,-1%"
set "RSEXE=%PROJ%\rust\target\release\tp.exe"
if not exist "%RSEXE%" goto nobuild
if not exist "%BIN%" mkdir "%BIN%"

>  "%BIN%\tp.cmd" echo @echo off
>> "%BIN%\tp.cmd" echo rem term-player launcher (Rust), written by install-tp.cmd - edit install-tp.cmd instead
>> "%BIN%\tp.cmd" echo chcp 65001 ^>nul
>> "%BIN%\tp.cmd" echo "%RSEXE%" %%*
if exist "%BIN%\tp-node.cmd" del /q "%BIN%\tp-node.cmd"
if exist "%BIN%\tp-rs.cmd" del /q "%BIN%\tp-rs.cmd"
echo [ok] tp -^> "%RSEXE%"
echo Now type "tp" in any terminal. Args pass through, e.g. tp --mode shuffle
echo To rebuild: cd rust ^&^& cargo build --release, then run install-tp.cmd again.
exit /b 0

:nobuild
echo [error] Rust build not found: "%RSEXE%"
echo Build it first: cd rust ^&^& cargo build --release
echo Then run install-tp.cmd again.
exit /b 1

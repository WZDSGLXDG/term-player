@echo off
setlocal
rem Rebind "tp" to THIS folder. Default: the Rust build (rust\target\release\tp.exe).
rem If the Rust build is missing (e.g. a Node-only copy), tp falls back to player.js.
rem Always writes tp-node.cmd -> player.js (Node fallback), and tp-rs.cmd when Rust exists.
rem It only rewrites files in %USERPROFILE%\.local\bin - nothing else on the system is touched.
set "BIN=%USERPROFILE%\.local\bin"
set "PROJ=%~dp0"
if "%PROJ:~-1%"=="\" set "PROJ=%PROJ:~0,-1%"
if not exist "%PROJ%\player.js" goto noplayer
set "RSEXE=%PROJ%\rust\target\release\tp.exe"
if not exist "%BIN%" mkdir "%BIN%"

rem --- Node fallback launcher: tp-node ---
>  "%BIN%\tp-node.cmd" echo @echo off
>> "%BIN%\tp-node.cmd" echo rem term-player Node fallback launcher, written by install-tp.cmd
>> "%BIN%\tp-node.cmd" echo chcp 65001 ^>nul
>> "%BIN%\tp-node.cmd" echo node "%PROJ%\player.js" %%*

if exist "%RSEXE%" goto bindrs

rem --- Rust build not found: tp keeps pointing at the Node version ---
>  "%BIN%\tp.cmd" echo @echo off
>> "%BIN%\tp.cmd" echo rem term-player launcher (Node fallback), written by install-tp.cmd - Rust build not found
>> "%BIN%\tp.cmd" echo chcp 65001 ^>nul
>> "%BIN%\tp.cmd" echo node "%PROJ%\player.js" %%*
echo [warn] Rust build not found: "%RSEXE%"
echo [ok] tp      -^>  Node "%PROJ%\player.js"  (Node fallback)
echo [ok] tp-node -^>  Node "%PROJ%\player.js"
echo To use Rust: cd rust, cargo build --release, then run install-tp.cmd again.
exit /b 0

:bindrs
>  "%BIN%\tp.cmd" echo @echo off
>> "%BIN%\tp.cmd" echo rem term-player launcher (Rust), written by install-tp.cmd - edit install-tp.cmd instead
>> "%BIN%\tp.cmd" echo chcp 65001 ^>nul
>> "%BIN%\tp.cmd" echo "%RSEXE%" %%*
>  "%BIN%\tp-rs.cmd" echo @echo off
>> "%BIN%\tp-rs.cmd" echo rem term-player Rust launcher, written by install-tp.cmd - edit install-tp.cmd instead
>> "%BIN%\tp-rs.cmd" echo chcp 65001 ^>nul
>> "%BIN%\tp-rs.cmd" echo "%RSEXE%" %%*
echo [ok] tp      -^>  "%RSEXE%"  (Rust)
echo [ok] tp-rs   -^>  "%RSEXE%"  (Rust alias)
echo [ok] tp-node -^>  "%PROJ%\player.js"  (Node fallback)
echo Now type "tp" in any terminal. Args pass through, e.g. tp --mode shuffle
echo To go back to Node: type "tp-node", or run install-tp-node.cmd to make tp Node again.
exit /b 0

:noplayer
echo [error] player.js not found next to this script: "%PROJ%\player.js"
exit /b 1

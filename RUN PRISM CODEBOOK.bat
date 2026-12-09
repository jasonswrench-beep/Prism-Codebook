@echo off
rem Starts the Prism Codebook window from the source (development build). The first start takes a few minutes while
rem the window's code is compiled.
setlocal
rem Node.js and Rust are found in their usual folders when PATH does not name them.
where where >nul 2>nul || set "PATH=%SystemRoot%\System32;%SystemRoot%;%PATH%"
where node >nul 2>nul || set "PATH=%ProgramFiles%\nodejs;%PATH%"
where cargo >nul 2>nul || set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
cd /d "%~dp0app\ui"
if not exist node_modules call npm ci
cd /d "%~dp0app\src-tauri"
call ..\ui\node_modules\.bin\tauri.cmd dev
if errorlevel 1 pause

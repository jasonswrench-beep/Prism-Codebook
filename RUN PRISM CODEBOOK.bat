@echo off
rem Starts the Prism Codebook window from the source (development build). The first start takes a few minutes while
rem the window's code is compiled.
setlocal
cd /d "%~dp0app\ui"
if not exist node_modules call npm ci
cd /d "%~dp0app\src-tauri"
call ..\ui\node_modules\.bin\tauri.cmd dev
if errorlevel 1 pause

@echo off
rem Runs every automatic check: the engine's tests, the licence list, then the interface's type check and build.
setlocal
rem Node.js and Rust are found in their usual folders when PATH does not name them.
where where >nul 2>nul || set "PATH=%SystemRoot%\System32;%SystemRoot%;%PATH%"
where node >nul 2>nul || set "PATH=%ProgramFiles%\nodejs;%PATH%"
where cargo >nul 2>nul || set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
cd /d "%~dp0"

echo Engine tests...
cargo test --workspace
if errorlevel 1 goto failed

echo.
echo Interface type check and build...
pushd app\ui
if not exist node_modules call npm ci
call npm run build
if errorlevel 1 (
  popd
  goto failed
)
popd

echo.
echo Licences of everything that ships...
python tools\third_party.py --check
if errorlevel 1 goto failed

echo.
echo All checks passed.
pause
exit /b 0

:failed
echo.
echo Something failed; the messages above say what.
pause
exit /b 1

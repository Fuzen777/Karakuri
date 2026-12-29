@echo off
rem Starts Karakuri Dev with live reload (with local Fuzen-Kit JS/CSS), beside the daily Karakuri and with its own library. Pass -LocalRust for local Fuzen-Kit Rust crates.
if exist "%~dp0..\..\Start-Dev.ps1" (
    powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0..\..\Start-Dev.ps1" -Project "%~dp0.." -AppName "Karakuri" %*
    exit /b %errorlevel%
)
cd /d "%~dp0..\karakuri" || exit /b 1
call npm run tauri dev -- --config src-tauri/tauri.dev.conf.json

@echo off
rem Starts Karakuri Dev with live reload, beside the daily Karakuri and with its own library.
cd /d "%~dp0..\karakuri" || exit /b 1
call npm run tauri dev -- --config src-tauri/tauri.dev.conf.json

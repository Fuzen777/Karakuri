@echo off
rem Builds Karakuri Dev as an optimized app and opens it. The daily Karakuri keeps running, untouched.
setlocal
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0..\..\Publish-Portable.ps1" -Project "%~dp0.." -AppName "Karakuri" -Dev -Destination "%~1"
exit /b %errorlevel%

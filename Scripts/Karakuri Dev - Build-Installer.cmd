@echo off
rem Builds Karakuri Dev and packs it into its own setup program, which installs beside the daily Karakuri.
setlocal
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0Build-Installer.ps1" -Dev
exit /b %errorlevel%

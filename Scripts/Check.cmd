@echo off
rem Every check, in the order that fails fastest.
rem Passed or not, it then deletes old builds of our own crates from the build folder it used (Prune-Build.ps1), which
rem would otherwise grow by gigabytes a day. Its exit code stays the checks'.
cd /d "%~dp0.."
call :checks
set "RESULT=%ERRORLEVEL%"
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0Prune-Build.ps1"
exit /b %RESULT%

:checks
cargo fmt --all --check || exit /b 1
pushd karakuri
call npm run check || exit /b 1
popd
cargo clippy --workspace --all-targets -- -D warnings || exit /b 1
cargo test --workspace || exit /b 1
exit /b 0
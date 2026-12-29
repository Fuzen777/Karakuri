@echo off
rem Every check, in the order that fails fastest.
cd /d "%~dp0.."
cargo fmt --all --check || exit /b 1
pushd karakuri
call npm run check || exit /b 1
popd
cargo clippy --workspace --all-targets -- -D warnings || exit /b 1
cargo test --workspace || exit /b 1

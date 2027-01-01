@echo off
cd /d "%~dp0"
where cargo >nul 2>nul || (echo Install Rust with rustup and Visual Studio C++ build tools including the Windows SDK first. & pause & exit /b 1)
cargo build --release --locked --bins
if errorlevel 1 (pause & exit /b 1)
echo Built target\release\paper.exe and paper-cli.exe
pause

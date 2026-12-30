@echo off
cd /d "%~dp0"
where cargo >nul 2>nul || (echo Install Rust with rustup and the Visual Studio C++ build tools first. & pause & exit /b 1)
cargo build --release --locked --bins
if errorlevel 1 (pause & exit /b 1)
echo Built target\release\paperflow.exe and paperflow-cli.exe
pause

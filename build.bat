@echo off
cargo build --release
if errorlevel 1 exit /b %errorlevel%
copy /Y target\release\memeforge.exe MemeForge.exe

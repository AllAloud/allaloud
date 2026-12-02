@echo off
cd /d "%~dp0"
echo AllAloud experimental baseline - press Ctrl+C or run STOP-ALLALOUD.cmd to stop.
echo This is an unsigned portable build. Keep your usual screen reader available.
okur.exe run --keyboard-layout laptop --settings "%LOCALAPPDATA%\AllAloud\experimental-settings"

@echo off
pushd "%~dp0" || exit /b 1
okur.exe setup-natural-voices
set "ALLALOUD_EXIT=%ERRORLEVEL%"
popd
pause
exit /b %ALLALOUD_EXIT%

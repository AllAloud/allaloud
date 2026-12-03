@echo off
pushd "%~dp0" || (
    echo Unable to open the AllAloud directory.
    pause
    exit /b 1
)
echo AllAloud experimental natural voice beta - press Ctrl+C or run STOP-ALLALOUD.cmd to stop.
echo This is an unsigned portable build. Keep your usual screen reader available.
okur.exe beta-start --settings "%LOCALAPPDATA%\AllAloud\natural-beta-settings"

set "ALLALOUD_EXIT=%ERRORLEVEL%"
popd
if not "%ALLALOUD_EXIT%"=="0" (
    echo AllAloud exited with code %ALLALOUD_EXIT%.
    pause
)
exit /b %ALLALOUD_EXIT%

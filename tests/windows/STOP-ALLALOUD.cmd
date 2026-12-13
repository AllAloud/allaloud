@echo off
pushd "%~dp0" || (
    echo Unable to open the AllAloud directory.
    pause
    exit /b 1
)
okur.exe quit-portable

set "ALLALOUD_EXIT=%ERRORLEVEL%"
popd
if not "%ALLALOUD_EXIT%"=="0" (
    echo AllAloud exited with code %ALLALOUD_EXIT%.
    pause
)
exit /b %ALLALOUD_EXIT%

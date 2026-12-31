@echo off
setlocal enableextensions
set "HERE=%~dp0"
set "VSINSTALL="
for /f "usebackq tokens=*" %%i in (`"%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VSINSTALL=%%i"
if not defined VSINSTALL exit /b 2
call "%VSINSTALL%\VC\Auxiliary\Build\vcvars64.bat"
if errorlevel 1 exit /b 3
cl /nologo /std:c++17 /DUNICODE /D_UNICODE /EHsc /MT /W4 /WX /O2 /Fo:"%~1\launcher.obj" /Fe:"%~1\AllAloudLauncher.exe" "%HERE%launcher.cpp" /link /SUBSYSTEM:WINDOWS /MANIFEST:EMBED /MANIFESTUAC:NO /MANIFESTINPUT:"%HERE%launcher.manifest" shell32.lib ole32.lib user32.lib
if errorlevel 1 exit /b 4
mt.exe -nologo -inputresource:"%~1\AllAloudLauncher.exe";#1 -out:"%~1\embedded.manifest"
exit /b %ERRORLEVEL%

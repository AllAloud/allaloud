Unicode true
RequestExecutionLevel user
SetCompressor zlib
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
!ifndef PAYLOAD
  !error "PAYLOAD must be supplied"
!endif
!ifndef OUTPUT
  !error "OUTPUT must be supplied"
!endif
!ifndef SETUP_REVISION
  !error "SETUP_REVISION must be supplied"
!endif
Name "AllAloud Private Beta"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\AllAloud Private Beta"
ShowInstDetails show
ShowUninstDetails show
BrandingText "AllAloud | supervised private beta"
VIProductVersion "0.1.0.${SETUP_REVISION}"
VIAddVersionKey /LANG=1033 "ProductName" "AllAloud Private Beta"
VIAddVersionKey /LANG=1033 "FileDescription" "AllAloud Private Beta Setup (x64)"
VIAddVersionKey /LANG=1033 "CompanyName" "AllAloud"
VIAddVersionKey /LANG=1033 "FileVersion" "0.1.0.${SETUP_REVISION}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "AllAloud contributors; Apache-2.0"
!define MARK ".allaloud-private-beta-install"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\AllAloudPrivateBeta"
!define MUI_WELCOMEPAGE_TITLE "Install AllAloud Private Beta"
!define MUI_WELCOMEPAGE_TEXT "This experimental screen reader installs for your account only. It starts Off. Keep Narrator, NVDA or JAWS available. This unsigned beta is not a replacement for your established reader. Click Next to continue."
!define MUI_FINISHPAGE_TEXT "AllAloud is installed, but not running. Open AllAloud Private Beta from the Start menu. Start reading only when ready."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${PAYLOAD}\LICENSE"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Russian"
Var LockHandle
!macro Guard PREFIX
Function ${PREFIX}AcquireLock
  ; Keep the mutex handle for this process's full lifetime, no forced close.
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\AllAloud.PrivateBeta.SetupOrSession.v1") p .r0 ?e'
  Pop $1
  ${If} $0 == 0
  ${OrIf} $1 == 183
    MessageBox MB_OK|MB_ICONEXCLAMATION "Stop and close AllAloud Private Beta before installing or uninstalling." /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}
  StrCpy $LockHandle $0
FunctionEnd
Function ${PREFIX}CheckDirectory
  ; Reject redirected or foreign installation directories; never remove unknown files.
  System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR") i .r0'
  ${If} $0 != -1
    IntOp $1 $0 & 0x400
    ${If} $1 != 0
      MessageBox MB_OK|MB_ICONSTOP "Refused redirected installation folder." /SD IDOK
      SetErrorLevel 3
      Abort
    ${EndIf}
    IfFileExists "$INSTDIR\${MARK}" marked 0
    MessageBox MB_OK|MB_ICONSTOP "Refused an unmarked existing installation folder." /SD IDOK
    SetErrorLevel 3
    Abort
    marked:
    FileOpen $2 "$INSTDIR\${MARK}" r
    FileRead $2 $3
    FileClose $2
    ${If} $3 != "AllAloud Private Beta installation v1"
      MessageBox MB_OK|MB_ICONSTOP "Refused an invalid installation marker." /SD IDOK
      SetErrorLevel 3
      Abort
    ${EndIf}
  ${EndIf}
FunctionEnd
!macroend
!insertmacro Guard ""
!insertmacro Guard "un."
Function .onInit
  SetShellVarContext current
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\AllAloud Private Beta"
  ${IfNot} ${IsNativeAMD64}
    MessageBox MB_OK|MB_ICONSTOP "This installer is only for x64 Windows. Use the appropriate architecture." /SD IDOK
    SetErrorLevel 4
    Abort
  ${EndIf}
  Call AcquireLock
  Call CheckDirectory
FunctionEnd
Function un.onInit
  SetShellVarContext current
  ${If} $INSTDIR != "$LOCALAPPDATA\Programs\AllAloud Private Beta"
    MessageBox MB_OK|MB_ICONSTOP "Refused unexpected uninstall location." /SD IDOK
    SetErrorLevel 3
    Abort
  ${EndIf}
  Call un.AcquireLock
  Call un.CheckDirectory
FunctionEnd
Section "Install"
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  ; Mark a fresh application directory before extraction, so a failed copy can
  ; be repaired by reinstall rather than requiring broad deletion.
  ClearErrors
  FileOpen $0 "$INSTDIR\${MARK}" w
  IfErrors 0 +3
  SetErrorLevel 5
  Abort
  FileWrite $0 "AllAloud Private Beta installation v1"
  FileClose $0
  SetOverwrite on
  File "${PAYLOAD}\AllAloud.exe"
  File "${PAYLOAD}\AllAloudUI.exe"
  File "${PAYLOAD}\AllAloudLauncher.exe"
  File "${PAYLOAD}\AllAloud.png"
  File "${PAYLOAD}\LICENSE"
  File "${PAYLOAD}\NOTICE"
  File "${PAYLOAD}\upstream-colors-NOTICE.txt"
  File "${PAYLOAD}\xa11y-IA2-LICENSE.txt"
  File "${PAYLOAD}\xa11y-LICENSE"
  File "${PAYLOAD}\READ-ME-FIRST.txt"
  File "${PAYLOAD}\READ-ME-RU.txt"
  File "${PAYLOAD}\NSIS-LICENSE.txt"
  File "${PAYLOAD}\QUALIFICATION.md"
  File "${PAYLOAD}\PORTABLE-BUILD.json"
  File "${PAYLOAD}\INSTALLER-MANIFEST.json"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateDirectory "$SMPROGRAMS\AllAloud Private Beta"
  CreateShortCut "$SMPROGRAMS\AllAloud Private Beta\AllAloud Private Beta.lnk" "$INSTDIR\AllAloudLauncher.exe"
  CreateShortCut "$SMPROGRAMS\AllAloud Private Beta\Read me (English).lnk" "$INSTDIR\READ-ME-FIRST.txt"
  CreateShortCut "$SMPROGRAMS\AllAloud Private Beta\Read me (Russian).lnk" "$INSTDIR\READ-ME-RU.txt"
  CreateShortCut "$SMPROGRAMS\AllAloud Private Beta\Uninstall AllAloud Private Beta.lnk" "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "AllAloud Private Beta"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "0.1.0-beta-setup-${SETUP_REVISION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "AllAloud"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\AllAloudLauncher.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '$\"$INSTDIR\Uninstall.exe$\"'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd
Section "Uninstall"
  SetShellVarContext current
  !macro DeleteOwned F
    Delete "$INSTDIR\${F}"
  !macroend
  !insertmacro DeleteOwned "AllAloud.exe"
  !insertmacro DeleteOwned "AllAloudUI.exe"
  !insertmacro DeleteOwned "AllAloudLauncher.exe"
  !insertmacro DeleteOwned "AllAloud.png"
  !insertmacro DeleteOwned "LICENSE"
  !insertmacro DeleteOwned "NOTICE"
  !insertmacro DeleteOwned "upstream-colors-NOTICE.txt"
  !insertmacro DeleteOwned "xa11y-IA2-LICENSE.txt"
  !insertmacro DeleteOwned "xa11y-LICENSE"
  !insertmacro DeleteOwned "READ-ME-FIRST.txt"
  !insertmacro DeleteOwned "READ-ME-RU.txt"
  !insertmacro DeleteOwned "NSIS-LICENSE.txt"
  !insertmacro DeleteOwned "QUALIFICATION.md"
  !insertmacro DeleteOwned "PORTABLE-BUILD.json"
  !insertmacro DeleteOwned "INSTALLER-MANIFEST.json"
  !insertmacro DeleteOwned "${MARK}"
  !insertmacro DeleteOwned "Uninstall.exe"
  Delete "$SMPROGRAMS\AllAloud Private Beta\AllAloud Private Beta.lnk"
  Delete "$SMPROGRAMS\AllAloud Private Beta\Read me (English).lnk"
  Delete "$SMPROGRAMS\AllAloud Private Beta\Read me (Russian).lnk"
  Delete "$SMPROGRAMS\AllAloud Private Beta\Uninstall AllAloud Private Beta.lnk"
  RMDir "$SMPROGRAMS\AllAloud Private Beta"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  RMDir "$INSTDIR"
  ; Explicitly preserve the independent marked beta profile, not legacy/user data.
SectionEnd

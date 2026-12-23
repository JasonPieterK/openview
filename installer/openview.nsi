; Per-user installer, no admin rights. Build: makensis -DVERSION=x.y.z installer/openview.nsi
Unicode true
!include "MUI2.nsh"
!ifndef VERSION
  !define VERSION "0.1.0"
!endif
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenView"

Name "OpenView"
OutFile "..\dist\OpenView-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\OpenView"
RequestExecutionLevel user
SetCompressor /SOLID lzma
!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\OpenView.exe"

!insertmacro MUI_PAGE_LICENSE "..\LICENSE"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section
  SetOutPath "$INSTDIR"
  File /oname=OpenView.exe "..\target\x86_64-pc-windows-gnu\release\openview.exe"
  File "..\LICENSE"
  File "..\THIRD_PARTY_NOTICES.md"
  File "..\assets\fonts\OFL.txt"
  SetOutPath "$INSTDIR\mt5"
  File "..\mt5\OpenViewBridge.mq5"
  File "..\mt5\README.txt"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\OpenView.lnk" "$INSTDIR\OpenView.exe"
  CreateShortcut "$DESKTOP\OpenView.lnk" "$INSTDIR\OpenView.exe"
  WriteRegStr HKCU "${KEY}" "DisplayName" "OpenView"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\OpenView.exe"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
SectionEnd

; Settings in %APPDATA%\OpenView are kept.
Section "Uninstall"
  Delete "$INSTDIR\OpenView.exe"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\THIRD_PARTY_NOTICES.md"
  Delete "$INSTDIR\OFL.txt"
  Delete "$INSTDIR\mt5\OpenViewBridge.mq5"
  Delete "$INSTDIR\mt5\README.txt"
  RMDir "$INSTDIR\mt5"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\OpenView.lnk"
  Delete "$DESKTOP\OpenView.lnk"
  DeleteRegKey HKCU "${KEY}"
SectionEnd

; Per-user setup, no admin rights. Build: makensis -DVERSION=x.y.z installer/openview.nsi
; Art: python installer/art.py
Unicode true
!include "MUI2.nsh"
!include "Sections.nsh"
!ifndef VERSION
  !define VERSION "0.1.0"
!endif
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenView"

Name "OpenView"
Caption "OpenView ${VERSION} Setup"
BrandingText "OpenView ${VERSION}  |  MIT"
OutFile "..\dist\OpenView-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\OpenView"
InstallDirRegKey HKCU "${KEY}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ManifestDPIAware true
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "OpenView"
VIAddVersionKey "FileDescription" "OpenView Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "MIT License"

; Ledger: graphite panels, light ink.
!define MUI_BGCOLOR "171B21"
!define MUI_TEXTCOLOR "E3E7EC"
!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "side.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "side.bmp"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "header.bmp"
!define MUI_HEADERIMAGE_UNBITMAP "header.bmp"
!define MUI_ABORTWARNING

!define MUI_WELCOMEPAGE_TITLE "Set up OpenView"
!define MUI_WELCOMEPAGE_TEXT "Live market charts with 142 indicators and drawing tools.$\r$\n$\r$\nOpenView shows prices only. It cannot trade.$\r$\n$\r$\nNo admin rights are needed."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "..\LICENSE"
!define MUI_COMPONENTSPAGE_SMALLDESC
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "OpenView is ready"
!define MUI_FINISHPAGE_RUN "$INSTDIR\OpenView.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start OpenView"
!define MUI_FINISHPAGE_SHOWREADME "$INSTDIR\mt5\README.txt"
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Read how to connect MetaTrader 5"
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!define MUI_PAGE_CUSTOMFUNCTION_SHOW FinishShow
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_WELCOME
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

InstType "Full"
InstType "Minimal"

Section "OpenView (required)" SecApp
  SectionIn 1 2 RO
  SetOutPath "$INSTDIR"
  File /oname=OpenView.exe "..\target\x86_64-pc-windows-gnu\release\openview.exe"
  File "..\LICENSE"
  File "..\THIRD_PARTY_NOTICES.md"
  File "..\assets\fonts\OFL.txt"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "${KEY}" "DisplayName" "OpenView"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\OpenView.exe"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
SectionEnd

Section "MetaTrader 5 bridge" SecMt5
  SectionIn 1
  SetOutPath "$INSTDIR\mt5"
  File "..\mt5\OpenViewBridge.mq5"
  File "..\mt5\README.txt"
SectionEnd

Section "Start menu shortcut" SecStart
  SectionIn 1 2
  SetOutPath "$INSTDIR"
  CreateShortcut "$SMPROGRAMS\OpenView.lnk" "$INSTDIR\OpenView.exe"
SectionEnd

Section "Desktop shortcut" SecDesk
  SectionIn 1
  SetOutPath "$INSTDIR"
  CreateShortcut "$DESKTOP\OpenView.lnk" "$INSTDIR\OpenView.exe"
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecApp} "The chart app."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMt5} "Read-only price bridge for gold, forex, indices and stocks."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecStart} "OpenView in the Start menu."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesk} "OpenView on the desktop."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function FinishShow
  ; Windows themes ignore checkbox text colours; unthemed boxes stay readable on graphite.
  System::Call 'uxtheme::SetWindowTheme(p $mui.FinishPage.Run, w " ", w " ")'
  System::Call 'uxtheme::SetWindowTheme(p $mui.FinishPage.ShowReadme, w " ", w " ")'
  SetCtlColors $mui.FinishPage.Run "E3E7EC" "171B21"
  SetCtlColors $mui.FinishPage.ShowReadme "E3E7EC" "171B21"
  ; Hide the MetaTrader option when the bridge was not installed.
  IfFileExists "$INSTDIR\mt5\README.txt" +2
    ShowWindow $mui.FinishPage.ShowReadme 0
FunctionEnd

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

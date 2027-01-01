; Per-user setup, no admin rights. Build: makensis -DVERSION=x.y.z installer/openview.nsi
; Art: python installer/art.py
Unicode true
!include "MUI2.nsh"
!include "Sections.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "nsDialogs.nsh"
!ifndef VERSION
  !define VERSION "0.1.0"
!endif
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenView"

Name "OpenView"
Caption "OpenView ${VERSION} Setup"
BrandingText "OpenView ${VERSION}  |  MIT"
OutFile "..\dist\OpenView-Setup-core.exe"
InstallDir "$LOCALAPPDATA\Programs\OpenView"
InstallDirRegKey HKCU "${KEY}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
; Files get the time they are written: the installer window counts the new ones for its bar.
SetDateSave off
ManifestDPIAware true
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "OpenView"
VIAddVersionKey "FileDescription" "OpenView Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "MIT License"

; Ledger: graphite panels, light ink.
!define MUI_BGCOLOR "111111"
!define MUI_TEXTCOLOR "E6E6E6"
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
!define MUI_WELCOMEPAGE_TEXT "Charts with 181 indicators, and trading through your MetaTrader 5.$\r$\n$\r$\nTrading is risky: you can lose money. Try a demo account first. The terms and privacy policy are in the app under Settings, Legal.$\r$\n$\r$\nNo admin rights are needed."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "..\LICENSE"
!define MUI_COMPONENTSPAGE_SMALLDESC
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
; Only shown when the program or its file is in use.
Page custom RunningPage RunningLeave
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "OpenView is ready"
!define MUI_FINISHPAGE_RUN "$INSTDIR\OpenView.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start OpenView"
!define MUI_FINISHPAGE_SHOWREADME "$INSTDIR\openview-mt5\README.txt"
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Read how to connect MetaTrader 5"
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!define MUI_PAGE_CUSTOMFUNCTION_SHOW FinishShow
!insertmacro MUI_PAGE_FINISH

!define MUI_WELCOMEPAGE_TITLE "Remove OpenView"
!define MUI_WELCOMEPAGE_TEXT "This removes the app and everything it saved on this computer: settings, drawings, sign-in and logs. There is no undo.$\r$\n$\r$\nIf OpenView is running it is closed, and its automatic close rules stop. Your positions stay with your broker."
!insertmacro MUI_UNPAGE_WELCOME
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

InstType "Full"
InstType "Minimal"

; Every program that runs from our own folder (the app, its MetaTrader link, an agent's
; copy), and nothing else that happens to share a name. StopPass leaves their number in $R4,
; and ends them when $R6 is 1. StopOurs ends them, again until a pass finds nothing: the app
; restarts its helper when one dies.
!macro OurPrograms un
Function ${un}StopOurs
  StrCpy $R6 1
  ${For} $R3 1 10
    Call ${un}StopPass
    ${If} $R4 == 0
      ${ExitFor}
    ${EndIf}
    Sleep 500
  ${Next}
FunctionEnd
Function ${un}StopPass
  StrCpy $R4 0
  StrLen $R1 "$INSTDIR\"
  System::Call 'kernel32::GetCurrentProcessId() i .R2'
  System::Alloc 16384
  Pop $1
  System::Call 'kernel32::K32EnumProcesses(p r1, i 16384, *i .r2) i .r3'
  ${If} $3 != 0
    IntOp $2 $2 / 4
    ${For} $3 1 $2
      IntOp $4 $3 - 1
      IntOp $4 $4 * 4
      IntPtrOp $4 $1 + $4
      System::Call '*$4(i .r5)'
      ${If} $5 <> $R2
        ; ask its path; to end it also terminate and wait
        ${If} $R6 == 1
          System::Call 'kernel32::OpenProcess(i 0x101001, i 0, i r5) p .r6'
        ${Else}
          System::Call 'kernel32::OpenProcess(i 0x1000, i 0, i r5) p .r6'
        ${EndIf}
        ${If} $6 P<> 0
          System::Call 'kernel32::QueryFullProcessImageNameW(p r6, i 0, w .r7, *i ${NSIS_MAX_STRLEN} r8) i .r9'
          ${If} $9 <> 0
            StrCpy $8 $7 $R1
            ${If} $8 == "$INSTDIR\"
              IntOp $R4 $R4 + 1
              ${If} $R6 == 1
                System::Call 'kernel32::TerminateProcess(p r6, i 0)'
                System::Call 'kernel32::WaitForSingleObject(p r6, i 5000)'
              ${EndIf}
            ${EndIf}
          ${EndIf}
          System::Call 'kernel32::CloseHandle(p r6)'
        ${EndIf}
      ${EndIf}
    ${Next}
  ${EndIf}
  System::Free $1
FunctionEnd
!macroend
!insertmacro OurPrograms ""
!insertmacro OurPrograms "un."

; $R4: how many of our programs run. $R7: 1 when OpenView.exe cannot be written.
Function LookForOurs
  StrCpy $R6 0
  Call StopPass
  StrCpy $R7 0
  ${If} ${FileExists} "$INSTDIR\OpenView.exe"
    ; A read-only file would look like one in use for ever.
    SetFileAttributes "$INSTDIR\OpenView.exe" NORMAL
    ClearErrors
    FileOpen $0 "$INSTDIR\OpenView.exe" a
    ${If} ${Errors}
      StrCpy $R7 1
    ${Else}
      FileClose $0
    ${EndIf}
  ${EndIf}
FunctionEnd

Var RunningText
Var ForceButton

; What to say of what LookForOurs found.
Function SayFound
  ${If} $R4 != 0
    StrCpy $0 "OpenView is running ($R4 process(es)), maybe with no window: an AI agent can start it in the background.$\r$\n$\r$\nForce close ends it. Its automatic close rules stop; open trades stay with your broker."
    EnableWindow $ForceButton 1
  ${ElseIf} $R7 == 1
    StrCpy $0 "OpenView.exe is in use, but no OpenView process is visible to Setup. An antivirus may be scanning it, or it was started as administrator (end it in Task Manager). Then press Next."
    EnableWindow $ForceButton 0
  ${Else}
    StrCpy $0 "OpenView is closed. Press Next."
    EnableWindow $ForceButton 0
  ${EndIf}
  ${NSD_SetText} $RunningText "$0$\r$\n$\r$\n$INSTDIR"
FunctionEnd

Function ForceClose
  Call StopOurs
  Sleep 500
  Call LookForOurs
  Call SayFound
FunctionEnd

Function RunningPage
  Call LookForOurs
  ${If} $R4 == 0
  ${AndIf} $R7 == 0
    Abort
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "OpenView is in use" "It has to be closed before its files can be replaced."
  nsDialogs::Create 1018
  Pop $0
  SetCtlColors $0 "E6E6E6" "111111"
  ${NSD_CreateLabel} 0 0 100% 90u ""
  Pop $RunningText
  SetCtlColors $RunningText "E6E6E6" "111111"
  ${NSD_CreateButton} 0 100u 90u 16u "Force close"
  Pop $ForceButton
  ${NSD_OnClick} $ForceButton ForceCloseClick
  Call SayFound
  nsDialogs::Show
FunctionEnd

Function ForceCloseClick
  Pop $0
  Call ForceClose
FunctionEnd

Function RunningLeave
  Call LookForOurs
  ${If} $R4 != 0
  ${OrIf} $R7 == 1
    Call SayFound
    Abort
  ${EndIf}
FunctionEnd

; The last check, just before files are written: a program may have started since.
Function CloseFirst
  ; "Close OpenView and install" in the installer window.
  ${GetParameters} $1
  ClearErrors
  ${GetOptions} $1 "/FORCE" $0
  ${IfNot} ${Errors}
    Call StopOurs
  ${EndIf}
  ${If} ${Silent}
    ${For} $R5 1 40
      Call LookForOurs
      ${If} $R7 == 0
        ${ExitFor}
      ${EndIf}
      Sleep 250
    ${Next}
  ${EndIf}
  ${Do}
    Call LookForOurs
    ${If} $R4 == 0
    ${AndIf} $R7 == 0
      ${ExitDo}
    ${EndIf}
    ${If} ${Silent}
      ${If} $R7 == 0
        ${ExitDo}
      ${EndIf}
      Abort
    ${EndIf}
    MessageBox MB_YESNOCANCEL|MB_ICONEXCLAMATION "OpenView is in use.$\r$\n$\r$\nYes: force close it. No: check again. Cancel: stop setup." IDNO again IDCANCEL stop
    Call StopOurs
    Goto again
    stop:
      Abort
    again:
      Sleep 500
  ${Loop}
  ; The MetaTrader link ends with the app; give it a moment to let go of its files.
  Sleep 500
FunctionEnd

; Windows' own notes about a program it has run, each named by the program's full path.
Function un.ForgetInWindows
  DeleteRegValue HKCU "Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache" "$INSTDIR\OpenView.exe.FriendlyAppName"
  DeleteRegValue HKCU "Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache" "$INSTDIR\OpenView.exe.ApplicationCompany"
  DeleteRegValue HKCU "Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store" "$INSTDIR\OpenView.exe"
  DeleteRegValue HKCU "Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers" "$INSTDIR\OpenView.exe"
  DeleteRegValue HKCU "Software\Microsoft\DirectX\UserGpuPreferences" "$INSTDIR\OpenView.exe"
FunctionEnd

Section "OpenView (required)" SecApp
  SectionIn 1 2 RO
  Call CloseFirst
  ; Files of the earlier Expert Advisor bridge.
  Delete "$INSTDIR\mt5\OpenViewBridge.mq5"
  Delete "$INSTDIR\mt5\README.txt"
  RMDir "$INSTDIR\mt5"
  SetOutPath "$INSTDIR"
  File /oname=OpenView.exe "..\target\x86_64-pc-windows-gnu\release\openview.exe"
  File "..\LICENSE"
  File "..\THIRD_PARTY_NOTICES.md"
  File "..\assets\licenses.txt"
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

; The installer window passes /MT5=0 or 1 and /DESK=0 or 1. $0: what was said, or "".
!macro Said name
  ${GetParameters} $1
  ClearErrors
  ${GetOptions} $1 "/${name}=" $0
  ${If} ${Errors}
    StrCpy $0 ""
  ${EndIf}
!macroend

Section "MetaTrader 5 link" SecMt5
  SectionIn 1
  !insertmacro Said "MT5"
  ${If} $0 == "0"
    Return
  ${EndIf}
  ; A silent update keeps what was chosen at install time.
  ${If} ${Silent}
  ${AndIf} $0 != "1"
    IfFileExists "$INSTDIR\openview-mt5\*.*" +2
    Return
  ${EndIf}
  SetOutPath "$INSTDIR\openview-mt5"
  File "..\mt5\openview_mt5.py"
  ; Replay videos of closed trades.
  File "..\mt5\openview_replay.py"
  SetOutPath "$INSTDIR\openview-mt5\replay"
  File "..\mt5\replay\*.*"
  SetOutPath "$INSTDIR\openview-mt5"
  File "..\mt5\README.txt"
  SetOutPath "$INSTDIR\openview-mt5\python"
  File /r "..\target\mt5-python\*"
  ; So that the shortcuts below start in the program folder.
  SetOutPath "$INSTDIR"
SectionEnd

Section "Start menu shortcut" SecStart
  SectionIn 1 2
  SetOutPath "$INSTDIR"
  CreateShortcut "$SMPROGRAMS\OpenView.lnk" "$INSTDIR\OpenView.exe"
SectionEnd

Section "Desktop shortcut" SecDesk
  SectionIn 1
  !insertmacro Said "DESK"
  ${If} $0 == "0"
    Return
  ${EndIf}
  ${If} ${Silent}
  ${AndIf} $0 != "1"
    IfFileExists "$DESKTOP\OpenView.lnk" +2
    Return
  ${EndIf}
  SetOutPath "$INSTDIR"
  CreateShortcut "$DESKTOP\OpenView.lnk" "$INSTDIR\OpenView.exe"
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecApp} "The chart app."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMt5} "Gold, forex, indices and stocks, and trading, through your MetaTrader 5. Includes its own Python."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecStart} "OpenView in the Start menu."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesk} "OpenView on the desktop."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; An update runs silently with /R: open the app again when the files are in.
Function .onInstSuccess
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/R" $1
  ${IfNot} ${Errors}
    Exec '"$INSTDIR\OpenView.exe"'
  ${EndIf}
FunctionEnd

Function FinishShow
  ; Windows themes ignore checkbox text colours; unthemed boxes stay readable on graphite.
  System::Call 'uxtheme::SetWindowTheme(p $mui.FinishPage.Run, w " ", w " ")'
  System::Call 'uxtheme::SetWindowTheme(p $mui.FinishPage.ShowReadme, w " ", w " ")'
  SetCtlColors $mui.FinishPage.Run "E6E6E6" "111111"
  SetCtlColors $mui.FinishPage.ShowReadme "E6E6E6" "111111"
  ; Hide the MetaTrader option when the bridge was not installed.
  IfFileExists "$INSTDIR\openview-mt5\README.txt" +2
    ShowWindow $mui.FinishPage.ShowReadme 0
FunctionEnd

; The uninstaller runs from a copy of itself in the temp folder, which Windows would leave
; there. A hidden command removes it a moment after this program ends.
Function un.RemoveOwnCopy
  StrLen $0 "$TEMP\"
  StrCpy $1 "$EXEDIR\" $0
  ${If} $1 == "$TEMP\"
    ExecShell "" "$SYSDIR\cmd.exe" '/c "ping -n 4 127.0.0.1 >nul & del /f /q "$EXEPATH" & rmdir "$EXEDIR""' SW_HIDE
  ${EndIf}
FunctionEnd
Function un.onGUIEnd
  Call un.RemoveOwnCopy
FunctionEnd
Function un.onUninstSuccess
  IfSilent 0 +2
    Call un.RemoveOwnCopy
FunctionEnd

; Everything goes. An upgrade does not run this, so it keeps settings and sign-in.
Section "Uninstall"
  Call un.StopOurs
  ; Our own folder: its name is not one a person would use. Windows holds a program's files
  ; for a moment after it ends, so try until they go.
  ${For} $R5 1 40
    RMDir /r "$INSTDIR\openview-mt5"
    ${IfNot} ${FileExists} "$INSTDIR\openview-mt5\*.*"
      ${ExitFor}
    ${EndIf}
    Sleep 500
    Call un.StopOurs
  ${Next}
  ${If} ${FileExists} "$INSTDIR\openview-mt5\*.*"
    MessageBox MB_OK|MB_ICONEXCLAMATION "Another program is still using some files. Restart Windows, then delete the folder $INSTDIR." /SD IDOK
  ${EndIf}
  Delete "$INSTDIR\mt5\OpenViewBridge.mq5"
  Delete "$INSTDIR\mt5\README.txt"
  RMDir "$INSTDIR\mt5"
  Delete "$INSTDIR\OpenView.exe"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\THIRD_PARTY_NOTICES.md"
  Delete "$INSTDIR\licenses.txt"
  Delete "$INSTDIR\OFL.txt"
  Delete "$INSTDIR\Uninstall.exe"
  ; The running uninstaller's own folder must not be its working folder.
  SetOutPath "$TEMP"
  RMDir "$INSTDIR"
  ; Settings, drawings, sign-in, agent token and logs, by name, then the folder if empty.
  Delete "$APPDATA\OpenView\state.*"
  Delete "$APPDATA\OpenView\trade.*"
  Delete "$APPDATA\OpenView\account.*"
  Delete "$APPDATA\OpenView\agent.*"
  Delete "$APPDATA\OpenView\error.*"
  RMDir "$APPDATA\OpenView"
  Delete "$LOCALAPPDATA\CrashDumps\OpenView.exe.*.dmp"
  Delete "$SMPROGRAMS\OpenView.lnk"
  Delete "$DESKTOP\OpenView.lnk"
  Delete "$APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\OpenView.lnk"
  Call un.ForgetInWindows
  DeleteRegKey HKCU "${KEY}"
SectionEnd

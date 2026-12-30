; GFiles' setup program: installs it for the one who runs it, without administrator rights, and brings an installed one up
; to date. README.md says what it leaves where. The macros for shortcuts and for closing the app are those of Glint's
; installer (crates/glint/installer/utils.nsh).
;
; Given by scripts/gpui-installer.mjs (/D on makensis' command line):
;   STAGE      the folder holding the files as they are installed
;   OUTFILE    the setup program to write
;   VERSION    "0.1.0";  VERSIONWITHBUILD  "0.1.0.0"
;   FOR_ARM    set when the programs are for ARM
;   HAVE_SERVICE   set when STAGE has glint-index.exe
;   UNINSTALLERSIGNCOMMAND   optional: a command with %1 for the uninstaller's path (code signing)
Unicode true
ManifestDPIAware true
ManifestDPIAwareness PerMonitorV2
RequestExecutionLevel user
SetCompressor /SOLID lzma
; The setup is the same on every PC that packs it (docs/reproducible-builds.md), so the pictures go in without their dates.
SetDateSave off

!ifndef STAGE | OUTFILE | VERSION | VERSIONWITHBUILD
  !error "scripts/gpui-installer.mjs gives makensis the defines this needs"
!endif

!include MUI2.nsh
!include FileFunc.nsh
!include LogicLib.nsh
!include nsDialogs.nsh
!include WinVer.nsh
!include WordFunc.nsh
!include x64.nsh
!include "Win\COM.nsh"
!include "Win\Propkey.nsh"
!include "Win\RestartManager.nsh"
!include "${__FILEDIR__}\..\..\glint\installer\utils.nsh"
!insertmacro VersionCompare

!define NAME "GFiles"
!define PUBLISHER "Musiker15"
!define PAGE "https://github.com/Musiker15/GFiles"
; The app's identity, on its shortcuts and in the app (fg_shell::IDENTIFIER). utils.nsh reads this name.
!define BUNDLEID "dev.musiker15.gfiles"
!define APPKEY "Software\${PUBLISHER}\${NAME}"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"
; What waits for Win+E while the app is closed (fg_shell::win_e): what starts it, and the name it holds while it runs.
!define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define HELPER_VALUE "GFiles Win+E"
!define HELPER_MUTEX "Local\GFiles.WinE.Helper"
!define ART "${__FILEDIR__}\art"

Name "${NAME}"
BrandingText "${NAME} ${VERSION}"
OutFile "${OUTFILE}"
; The folder scripts/install.ps1 uses too, whose copy this one takes the place of. /D= comes first, then where the last
; one went.
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
InstallDirRegKey HKCU "${APPKEY}" ""

!if "${UNINSTALLERSIGNCOMMAND}" != ""
  !uninstfinalize '${UNINSTALLERSIGNCOMMAND}'
!endif

Var PassiveMode
Var UpdateMode
Var NoShortcutMode
; What starts the helper, while it is stopped.
Var Helper
Var DeleteData
Var DeleteDataBox
; Where the last one went.
Var Previous

!define MUI_ICON "${__FILEDIR__}\..\resources\icon.ico"
!define MUI_UNICON "${__FILEDIR__}\..\resources\icon.ico"
!define MUI_ABORTWARNING
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_BITMAP "${ART}\header-100.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${ART}\sidebar-100.bmp"
!define MUI_CUSTOMFUNCTION_GUIINIT GuiInit
!define MUI_CUSTOMFUNCTION_UNGUIINIT un.GuiInit
SetFont "Segoe UI" 9

!define MUI_WELCOMEPAGE_TITLE "$(welcomeTitle)"
!define MUI_WELCOMEPAGE_TEXT "$(welcomeText)"
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipFolder
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "$(finishTitle)"
!define MUI_FINISHPAGE_TEXT "$(finishText)"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${NAME}.exe"
!define MUI_FINISHPAGE_SHOWREADME ""
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(desktopShortcut)"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION MakeDesktopShortcut
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_FINISH

!define MUI_PAGE_CUSTOMFUNCTION_PRE un.SkipIfPassive
!define MUI_PAGE_CUSTOMFUNCTION_SHOW un.ConfirmShow
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE un.ConfirmLeave
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

; The first one is for every language that has none here.
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "German"
!insertmacro MUI_LANGUAGE "French"
!insertmacro MUI_LANGUAGE "Italian"
!include "${__FILEDIR__}\words.nsh"

VIProductVersion "${VERSIONWITHBUILD}"
!macro VersionInfo LANG
  VIAddVersionKey /LANG=${LANG} "ProductName" "${NAME}"
  VIAddVersionKey /LANG=${LANG} "CompanyName" "${PUBLISHER}"
  VIAddVersionKey /LANG=${LANG} "FileDescription" "${NAME} Setup"
  VIAddVersionKey /LANG=${LANG} "LegalCopyright" "MIT License"
  VIAddVersionKey /LANG=${LANG} "FileVersion" "${VERSION}"
  VIAddVersionKey /LANG=${LANG} "ProductVersion" "${VERSION}"
!macroend
!insertmacro VersionInfo ${LANG_ENGLISH}
!insertmacro VersionInfo ${LANG_GERMAN}
!insertmacro VersionInfo ${LANG_FRENCH}
!insertmacro VersionInfo ${LANG_ITALIAN}

; ---- Pictures drawn for the screen's scaling, so that none is stretched ----

!macro ArtFor FILE_IN FILE_OUT
  ${If} $0 >= 264
    File "/oname=$PLUGINSDIR\${FILE_OUT}" "${ART}\${FILE_IN}-300.bmp"
  ${ElseIf} $0 >= 228
    File "/oname=$PLUGINSDIR\${FILE_OUT}" "${ART}\${FILE_IN}-250.bmp"
  ${ElseIf} $0 >= 204
    File "/oname=$PLUGINSDIR\${FILE_OUT}" "${ART}\${FILE_IN}-225.bmp"
  ${ElseIf} $0 >= 180
    File "/oname=$PLUGINSDIR\${FILE_OUT}" "${ART}\${FILE_IN}-200.bmp"
  ${ElseIf} $0 >= 156
    File "/oname=$PLUGINSDIR\${FILE_OUT}" "${ART}\${FILE_IN}-175.bmp"
  ${ElseIf} $0 >= 132
    File "/oname=$PLUGINSDIR\${FILE_OUT}" "${ART}\${FILE_IN}-150.bmp"
  ${ElseIf} $0 >= 108
    File "/oname=$PLUGINSDIR\${FILE_OUT}" "${ART}\${FILE_IN}-125.bmp"
  ${EndIf}
!macroend

!macro HeaderFor
  System::Call 'user32::GetDpiForWindow(p $HWNDPARENT) i .r0'
  ${If} $0 >= 108
    !insertmacro ArtFor header modern-header.bmp
    SetBrandingImage /IMGID=1046 /RESIZETOFIT "$PLUGINSDIR\modern-header.bmp"
  ${EndIf}
!macroend

Function GuiInit
  !insertmacro HeaderFor
  ${If} $0 >= 108
    !insertmacro ArtFor sidebar modern-wizard.bmp
  ${EndIf}
FunctionEnd

Function un.GuiInit
  !insertmacro HeaderFor
FunctionEnd

; ---- What the setup and the uninstaller both do ----

; Waits until Windows lets a program that has just ended be written, for five seconds at most. A PC with an ARM processor
; keeps one that it translates for a moment.
!macro WaitUntilFree PATH
  ${For} $0 1 20
    ${IfNot} ${FileExists} "${PATH}"
      ${ExitFor}
    ${EndIf}
    ClearErrors
    FileOpen $1 "${PATH}" a
    ${IfNot} ${Errors}
      FileClose $1
      ${ExitFor}
    ${EndIf}
    Sleep 250
  ${Next}
!macroend

!macro Shared UN
  Function ${UN}SkipIfPassive
    ${IfThen} $PassiveMode = 1 ${|} Abort ${|}
  FunctionEnd

  ; Ends the helper for Win+E, if it is this folder's: it goes by itself within seconds of nothing starting it any more.
  Function ${UN}StopHelper
    ReadRegStr $Helper HKCU "${RUNKEY}" "${HELPER_VALUE}"
    ${If} $Helper != '"$INSTDIR\${NAME}.exe" --win-e-helper'
      StrCpy $Helper ""
      Return
    ${EndIf}
    DetailPrint "$(stopsHelper)"
    DeleteRegValue HKCU "${RUNKEY}" "${HELPER_VALUE}"
    ${For} $0 1 48
      System::Call 'kernel32::OpenMutex(i 0x100000, i 0, w "${HELPER_MUTEX}") p .r1'
      ${IfThen} $1 P= 0 ${|} ${ExitFor} ${|}
      System::Call 'kernel32::CloseHandle(p r1)'
      Sleep 250
    ${Next}
  FunctionEnd

  ; Has Windows start it again, and starts it now.
  Function ${UN}RestoreHelper
    ${If} $Helper != ""
      WriteRegStr HKCU "${RUNKEY}" "${HELPER_VALUE}" $Helper
      ${If} ${FileExists} "$INSTDIR\${NAME}.exe"
        Exec $Helper
      ${EndIf}
      StrCpy $Helper ""
    ${EndIf}
  FunctionEnd

  ; Waits until nothing runs the program any more, or $0 quarters of a second are over.
  Function ${UN}WaitForEnd
    ${DoWhile} $0 > 0
      ${IfNot} ${FileExists} "$INSTDIR\${NAME}.exe"
        ${ExitDo}
      ${EndIf}
      ClearErrors
      FileOpen $1 "$INSTDIR\${NAME}.exe" a
      ${IfNot} ${Errors}
        FileClose $1
        ${ExitDo}
      ${EndIf}
      Sleep 250
      IntOp $0 $0 - 1
    ${Loop}
    ClearErrors
  FunctionEnd

  ; Ends the search tools beside the app that one which was killed left running, and the command in a terminal. Their files couldn't be written else.
  Function ${UN}CloseTools
    !insertmacro RestartManager_StartSession $R0
    ${If} $R0 != ""
      !insertmacro RestartManager_RegisterFile $R0 "$INSTDIR\rg.exe"
      ${If} $0 = 0
        !insertmacro RestartManager_RegisterFile $R0 "$INSTDIR\fd.exe"
      ${EndIf}
      ${If} $0 = 0
        !insertmacro RestartManager_RegisterFile $R0 "$INSTDIR\bin\gfiles.exe"
      ${EndIf}
      ${If} $0 = 0
        System::Call 'RSTRTMGR::RmShutdown(p R0, i ${RmForceShutdown}, p 0) i .r0'
      ${EndIf}
      !insertmacro RestartManager_EndSession $R0
    ${EndIf}
    !insertmacro WaitUntilFree "$INSTDIR\rg.exe"
    !insertmacro WaitUntilFree "$INSTDIR\fd.exe"
    !insertmacro WaitUntilFree "$INSTDIR\glint-index.exe"
    !insertmacro WaitUntilFree "$INSTDIR\bin\gfiles.exe"
    ClearErrors
  FunctionEnd
!macroend
!insertmacro Shared ""
!insertmacro Shared "un."

!macro ReadSwitches
  ${GetOptions} $CMDLINE "/P" $0
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
  ${EndIf}
!macroend

; ---- Setup ----

; A newer one goes where the last one is.
Function SkipFolder
  ${If} $PassiveMode = 1
  ${OrIf} ${FileExists} "$Previous\uninstall.exe"
    Abort
  ${EndIf}
FunctionEnd

Function .onInit
  SetShellVarContext current
  !insertmacro ReadSwitches
  ${GetOptions} $CMDLINE "/UPDATE" $0
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}
  ${GetOptions} $CMDLINE "/NS" $0
  ${IfNot} ${Errors}
    StrCpy $NoShortcutMode 1
  ${EndIf}

  ReadRegStr $Previous HKCU "${APPKEY}" ""

  !ifdef FOR_ARM
    ${IfNot} ${IsNativeARM64}
      MessageBox MB_OK|MB_ICONSTOP "$(needsArm)" /SD IDOK
      SetErrorLevel 2
      Quit
    ${EndIf}
  !endif
  ; Windows 10 1809. A PC with an ARM processor needs Windows 11, whichever of the two setups this is.
  StrCpy $0 17763
  ${If} ${IsNativeARM64}
    StrCpy $0 22000
  ${ElseIfNot} ${RunningX64}
    StrCpy $0 999999
  ${EndIf}
  ${IfNot} ${AtLeastBuild} $0
    MessageBox MB_OK|MB_ICONSTOP "$(needsWindows)" /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}

  ; An older one over a newer one is only for someone who wants it.
  ReadRegStr $0 HKCU "${UNINSTKEY}" "DisplayVersion"
  ${If} $0 != ""
    ${VersionCompare} "$0" "${VERSION}" $1
    ${If} $1 = 1
      MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "$(newerInstalled)" /SD IDYES IDYES +2
      Quit
    ${EndIf}
  ${EndIf}
FunctionEnd

; Deletes a program that has just ended. On a PC with an ARM processor Windows keeps one that it translates for a moment.
!macro DeleteEnded PATH
  ${For} $1 1 40
    Delete "${PATH}"
    ${IfNot} ${FileExists} "${PATH}"
      ${ExitFor}
    ${EndIf}
    Sleep 250
  ${Next}
!macroend

; The program from before, if a setup that broke off left it: what has the program's name then may be half of one.
Function PutBack
  ${If} ${FileExists} "$INSTDIR\${NAME}.exe.old"
    Delete "$INSTDIR\${NAME}.exe"
    Rename "$INSTDIR\${NAME}.exe.old" "$INSTDIR\${NAME}.exe"
  ${EndIf}
FunctionEnd

Section "${NAME}" SecInstall
  ; It goes to another folder than the last one, which only /D= does: that one is taken off first, or Windows would open a
  ; copy that nothing brings up to date any more.
  ${If} $Previous != ""
  ${AndIf} $Previous != $INSTDIR
  ${AndIf} ${FileExists} "$Previous\uninstall.exe"
    ClearErrors
    ExecWait '"$Previous\uninstall.exe" /S _?=$Previous' $0
    ${If} ${Errors}
    ${OrIf} $0 <> 0
      SetErrorLevel 2
      MessageBox MB_OK|MB_ICONSTOP "$(notMoved)" /SD IDOK
      Abort "$(notMoved)"
    ${EndIf}
    ; It runs from there, so these are left.
    !insertmacro DeleteEnded "$Previous\uninstall.exe"
    RMDir "$Previous"
  ${EndIf}
  SetOutPath "$INSTDIR"
  Call StopHelper
  ; Asked for by the app, which is on its way out. Else it only has to be the helper that is.
  StrCpy $0 4
  ${IfThen} $UpdateMode = 1 ${|} StrCpy $0 40 ${|}
  Call WaitForEnd
  !insertmacro CheckIfAppIsRunning "$INSTDIR\${NAME}.exe" "${NAME}"
  Call CloseTools

  ; The old one is kept until the new one is whole: a full disk leaves a program that starts (.onInstFailed). The name in
  ; here is the one that Scoop and the portable zip take out (scripts/portable.mjs), so it is the program's own.
  Call PutBack
  Rename "$INSTDIR\${NAME}.exe" "$INSTDIR\${NAME}.exe.old"
  ClearErrors
  ; These have the commit's, from scripts/gpui-installer.mjs.
  SetDateSave on
  File "${STAGE}\${NAME}.exe"
  File "${STAGE}\rg.exe"
  File "${STAGE}\fd.exe"
  !ifdef HAVE_SERVICE
    File "${STAGE}\glint-index.exe"
  !endif
  File "${STAGE}\LICENSE.txt"
  File "${STAGE}\THIRD_PARTY_NOTICES.md"
  File "${STAGE}\THIRD_PARTY_LICENSES.md"
  File "${STAGE}\THIRD_PARTY_CRATES.md"
  ; The command for the terminal, in a folder of its own: beside the app it would have the app's name.
  SetOutPath "$INSTDIR\bin"
  File "${STAGE}\bin\gfiles.exe"
  SetOutPath "$INSTDIR"
  SetDateSave off
  WriteUninstaller "$INSTDIR\uninstall.exe"
  ; The app looks for it before it has Windows run it from here (fg_shell::INSTALL_MARK), and scripts/install.ps1 knows
  ; the folder by it.
  FileOpen $0 "$INSTDIR\GFiles.install.json" w
  FileWrite $0 '{"version":"${VERSION}","by":"setup","files":["${NAME}.exe","bin","rg.exe","fd.exe","glint-index.exe","LICENSE.txt","THIRD_PARTY_NOTICES.md","THIRD_PARTY_LICENSES.md","THIRD_PARTY_CRATES.md","uninstall.exe"]}'
  FileClose $0
  ${If} ${Errors}
    SetErrorLevel 2
    MessageBox MB_OK|MB_ICONSTOP "$(notWritten)" /SD IDOK
    Abort "$(notWritten)"
  ${EndIf}
  !insertmacro DeleteEnded "$INSTDIR\${NAME}.exe.old"

  !ifdef FOR_ARM
    ; Someone who goes back to the one for x64 keeps it: its updater looks for this (fg_shell's updates.rs).
    ; Not with CreateDirectory and FileOpen: 7-Zip, which makes the portable zip and which Scoop takes, would unpack those.
    System::Call 'kernel32::CreateDirectoryW(w "$LOCALAPPDATA\${BUNDLEID}", p 0)'
    WriteINIStr "$LOCALAPPDATA\${BUNDLEID}\had-arm" "setup" "version" "${VERSION}"
    ClearErrors
  !endif

  WriteRegStr HKCU "${APPKEY}" "" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayIcon" '"$INSTDIR\${NAME}.exe"'
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTKEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegStr HKCU "${UNINSTKEY}" "URLInfoAbout" "${PAGE}"
  WriteRegStr HKCU "${UNINSTKEY}" "HelpLink" "${PAGE}/issues"
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoRepair" 1
  SectionGetSize ${SecInstall} $0
  WriteRegDWORD HKCU "${UNINSTKEY}" "EstimatedSize" $0

  ; An update leaves the shortcuts as someone wants them.
  ${If} $UpdateMode <> 1
  ${AndIf} $NoShortcutMode <> 1
    CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\${NAME}.exe"
    !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${NAME}.lnk"
  ${EndIf}
  Call RestoreHelper
  ${IfThen} $PassiveMode = 1 ${|} SetAutoClose true ${|}
SectionEnd

Function MakeDesktopShortcut
  CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\${NAME}.exe"
  !insertmacro SetLnkAppUserModelId "$DESKTOP\${NAME}.lnk"
FunctionEnd

; /R starts the app when it is done, with what follows /ARGS. The updater asks for that. With pages the last one offers it.
Function .onInstSuccess
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    ${GetOptions} $CMDLINE "/R" $0
    ${IfNot} ${Errors}
      ${GetOptions} $CMDLINE "/ARGS" $0
      Exec '"$INSTDIR\${NAME}.exe" $0'
    ${EndIf}
  ${EndIf}
FunctionEnd

Function .onInstFailed
  Call PutBack
  Call RestoreHelper
FunctionEnd

; ---- Uninstaller ----

Function un.onInit
  SetShellVarContext current
  !insertmacro ReadSwitches
FunctionEnd

; It breaks off, as someone wants it to or because something stands in the way: what is left works as before.
Function un.onUninstFailed
  Call un.RestoreHelper
FunctionEnd

; A box under the question, for the settings.
Function un.ConfirmShow
  FindWindow $1 "#32770" "" $HWNDPARENT
  System::Call 'user32::GetDpiForWindow(p r1) i .r2'
  IntOp $3 100 * $2
  IntOp $3 $3 / 96
  IntOp $4 400 * $2
  IntOp $4 $4 / 96
  IntOp $5 25 * $2
  IntOp $5 $5 / 96
  System::Call 'user32::CreateWindowEx(i ${__NSD_CheckBox_EXSTYLE}, w "${__NSD_CheckBox_CLASS}", w "$(deleteData)", i ${__NSD_CheckBox_STYLE}, i 0, i r3, i r4, i r5, p r1, p 0, p 0, p 0) p .r0'
  StrCpy $DeleteDataBox $0
  SendMessage $HWNDPARENT ${WM_GETFONT} 0 0 $1
  SendMessage $DeleteDataBox ${WM_SETFONT} $1 1
FunctionEnd

Function un.ConfirmLeave
  SendMessage $DeleteDataBox ${BM_GETCHECK} 0 0 $DeleteData
FunctionEnd

; Offers to take the instant search service with it, where no Glint is left that uses it. Without anyone to ask it stays.
Function un.OfferService
  ${IfNot} ${FileExists} "$INSTDIR\glint-index.exe"
    Return
  ${EndIf}
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glint" "DisplayName"
  ${IfThen} $0 != "" ${|} Return ${|}
  ; Or from Scoop.
  ReadEnvStr $0 SCOOP
  ${IfThen} $0 == "" ${|} StrCpy $0 "$PROFILE\scoop" ${|}
  ${IfThen} ${FileExists} "$0\apps\glint\current\Glint.exe" ${|} Return ${|}
  nsExec::Exec 'sc.exe query GlintIndex'
  Pop $0
  ${If} $0 == 0
    MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "$(serviceLeft)" /SD IDNO IDNO +2
    ExecShellWait "runas" "$INSTDIR\glint-index.exe" "uninstall" SW_HIDE
  ${EndIf}
FunctionEnd

; Only a shortcut to this copy goes.
!macro RemoveShortcut PATH
  !insertmacro IsShortcutTarget "${PATH}" "$INSTDIR\${NAME}.exe"
  Pop $0
  ${If} $0 = 1
    !insertmacro UnpinShortcut "${PATH}"
    Delete "${PATH}"
  ${EndIf}
!macroend

Section Uninstall
  Call un.StopHelper
  StrCpy $0 4
  Call un.WaitForEnd
  !insertmacro CheckIfAppIsRunning "$INSTDIR\${NAME}.exe" "${NAME}"

  ; Win+E, folders and File Explorer's menu go back to what had them. The app put its entries into the registry, and knows
  ; what was there before. Without that they would open a program that is gone.
  ${If} ${FileExists} "$INSTDIR\${NAME}.exe"
    ClearErrors
    ExecWait '"$INSTDIR\${NAME}.exe" --remove-integration' $0
    ${If} ${Errors}
    ${OrIf} $0 <> 0
      MessageBox MB_YESNO|MB_ICONEXCLAMATION|MB_DEFBUTTON2 "$(notGivenBack)" /SD IDNO IDYES goes_on
      SetErrorLevel 3
      Abort
      goes_on:
    ${EndIf}
  ${EndIf}
  StrCpy $Helper ""
  Call un.CloseTools
  Call un.OfferService

  Delete "$INSTDIR\${NAME}.exe"
  Delete "$INSTDIR\${NAME}.exe.old"
  Delete "$INSTDIR\bin\gfiles.exe"
  RMDir "$INSTDIR\bin"
  Delete "$INSTDIR\rg.exe"
  Delete "$INSTDIR\fd.exe"
  Delete "$INSTDIR\glint-index.exe"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\THIRD_PARTY_NOTICES.md"
  Delete "$INSTDIR\THIRD_PARTY_LICENSES.md"
  Delete "$INSTDIR\THIRD_PARTY_CRATES.md"
  Delete "$INSTDIR\GFiles.install.json"
  Delete "$INSTDIR\uninstall.exe"
  ; Stays if someone put something of their own there.
  RMDir "$INSTDIR"

  !insertmacro DeleteAppUserModelId
  !insertmacro RemoveShortcut "$SMPROGRAMS\${NAME}.lnk"
  !insertmacro RemoveShortcut "$DESKTOP\${NAME}.lnk"
  DeleteRegKey HKCU "${UNINSTKEY}"
  DeleteRegKey HKCU "${APPKEY}"
  DeleteRegKey /ifempty HKCU "Software\${PUBLISHER}"

  ${If} $DeleteData = ${BST_CHECKED}
    RMDir /r "$APPDATA\${BUNDLEID}"
    RMDir /r "$LOCALAPPDATA\${BUNDLEID}"
  ${EndIf}
  ${IfThen} $PassiveMode = 1 ${|} SetAutoClose true ${|}
SectionEnd

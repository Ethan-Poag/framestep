; FrameStep installer (NSIS 3). Per-user install, no administrator rights.
; Build: scripts/build_installer.sh   (defines VERSION, STAGE, OUTFILE)
; Silent update (used by the in-app updater):  Setup.exe /S /UPDATE=<pid of the running FrameStep> /RELAUNCH=1
Unicode true
Target amd64-unicode

!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!ifndef VERSION_NUM
  ; numeric part for the Windows version resource (a pre-release suffix such as "-dev" is not allowed there)
  !define VERSION_NUM "${VERSION}"
!endif
!ifndef STAGE
  !error "define STAGE (folder with framestep.exe and the FFmpeg DLLs)"
!endif
!ifndef OUTFILE
  !define OUTFILE "FrameStep-Setup-v${VERSION}.exe"
!endif
!ifndef ICON
  !define ICON "..\assets\icons\framestep.ico"
!endif

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"

Name "FrameStep"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\FrameStep"
InstallDirRegKey HKCU "Software\FrameStep" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ShowInstDetails show
ShowUninstDetails show
BrandingText "FrameStep ${VERSION}"

VIProductVersion "${VERSION_NUM}.0"
VIAddVersionKey "ProductName" "FrameStep"
VIAddVersionKey "LegalCopyright" "FrameStep"
VIAddVersionKey "FileDescription" "FrameStep installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\FrameStep"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING
!define MUI_WELCOMEFINISHPAGE_BITMAP "welcome.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "welcome.bmp"
!define MUI_WELCOMEPAGE_TITLE "Welcome to FrameStep"
!define MUI_WELCOMEPAGE_TEXT "FrameStep is a free, open-source video player for research and analysis. Step through videos frame by frame, flag moments, and save native-pixel screenshots with annotations and a time/frame stamp.$\r$\n$\r$\nThis installs FrameStep for you only. You do not need administrator rights, and it only takes a moment.$\r$\n$\r$\nClick Install to continue."
!define MUI_FINISHPAGE_TITLE "FrameStep is installed"
!define MUI_FINISHPAGE_RUN "$INSTDIR\framestep.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Launch FrameStep"
!define MUI_UNCONFIRMPAGE_TEXT_TOP "FrameStep will be removed from this computer.$\r$\n$\r$\nYour screenshots, drawings, flags, exported pictures (the .framestep folders next to your videos) and your settings are NOT deleted."

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var Relaunch

Function .onInit
  StrCpy $Relaunch 0
  ${GetParameters} $R0
  ; update mode: wait until the running FrameStep (given pid) has exited so its files can be replaced
  ClearErrors
  ${GetOptions} $R0 "/UPDATE=" $0
  ${IfNot} ${Errors}
    System::Call 'kernel32::OpenProcess(i 0x00100000, i 0, i $0) p .r1'
    ${If} $1 P<> 0
      System::Call 'kernel32::WaitForSingleObject(p $1, i 60000)'
      System::Call 'kernel32::CloseHandle(p $1)'
    ${EndIf}
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/RELAUNCH=" $2
  ${IfNot} ${Errors}
    StrCpy $Relaunch 1
  ${EndIf}
  ClearErrors
FunctionEnd

Section "FrameStep" SecMain
  SetOutPath "$INSTDIR"

  ; keep one backup of the previous version (only program files; never user data)
  ${If} ${FileExists} "$INSTDIR\framestep.exe"
    RMDir /r "$INSTDIR\previous"
    CreateDirectory "$INSTDIR\previous"
    CopyFiles /SILENT "$INSTDIR\*.exe" "$INSTDIR\previous"
    CopyFiles /SILENT "$INSTDIR\*.dll" "$INSTDIR\previous"
  ${EndIf}

  File "${STAGE}\framestep.exe"
  File "${STAGE}\*.dll"
  File "${STAGE}\LICENSE.txt"
  SetOutPath "$INSTDIR\licenses"
  File "${STAGE}\licenses\*.*"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; shortcuts (Start Menu + desktop) with the whale-tail icon (embedded in framestep.exe)
  CreateShortcut "$SMPROGRAMS\FrameStep.lnk" "$INSTDIR\framestep.exe" "" "$INSTDIR\framestep.exe" 0
  CreateShortcut "$DESKTOP\FrameStep.lnk" "$INSTDIR\framestep.exe" "" "$INSTDIR\framestep.exe" 0

  ; Add/Remove Programs entry (current user)
  WriteRegStr HKCU "Software\FrameStep" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "FrameStep"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "FrameStep"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\framestep.exe"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" "$0"

  ; started by the in-app updater: open the new version
  ${If} $Relaunch == 1
    Exec '"$INSTDIR\framestep.exe"'
  ${EndIf}
SectionEnd

Section "Uninstall"
  ; program files only. Settings (%APPDATA%\FrameStep) and the users' .framestep folders / exports are never touched.
  Delete "$INSTDIR\framestep.exe"
  Delete "$INSTDIR\*.dll"
  RMDir /r "$INSTDIR\previous"
  RMDir /r "$INSTDIR\licenses"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\FrameStep.lnk"
  Delete "$DESKTOP\FrameStep.lnk"
  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "Software\FrameStep"
SectionEnd

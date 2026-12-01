; Per-user installer for Claude Science Launcher (no administrator rights needed).
;
; Build (see ci/local-ci.sh windows, or .github/workflows/release.yml):
;   makensis -DVERSION=0.4.0 -DEXE=path\to\claude-science-launcher.exe -DOUT=setup.exe installer.nsi
;
; An organisation can bundle a ready configuration with -DCONFIG=path\to\config.toml: it is
; installed as the user's %APPDATA%\claude-science-launcher\config.toml unless one exists already
; (updates and reinstalls never overwrite the user's file).
;
; It can also preset the first-run setup form with -DSETUP_DEFAULTS=path\to\setup-defaults.toml
; (server address, sign-in method, Claude Science paths with {user}); that file is the
; organisation's and is replaced on every install. See docs/distribution.md.
;
; The installer is not code-signed yet, so Windows SmartScreen warns on first run
; ("More info" -> "Run anyway"). See docs/distribution.md.

Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"

!ifndef VERSION
  !error "pass -DVERSION=<version>"
!endif
!ifndef EXE
  !error "pass -DEXE=<path to claude-science-launcher.exe>"
!endif
!ifndef OUT
  !define OUT "claude-science-launcher-${VERSION}-windows-x86_64-setup.exe"
!endif

!define APP "Claude Science Launcher"
!define EXE_NAME "claude-science-launcher.exe"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\ClaudeScienceLauncher"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"

Name "${APP}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\${APP}"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma

VIProductVersion "0.0.0.0"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "${APP} setup"
VIAddVersionKey "FileVersion" "${VERSION}"

!define MUI_ICON "claude-science-launcher.ico"
!define MUI_UNICON "claude-science-launcher.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE_NAME}"
!define MUI_FINISHPAGE_RUN_TEXT "Start ${APP}"

!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section "Install"
  SetOutPath "$INSTDIR"
  ; An older copy may still be running. A polite taskkill only asks the window to close, and
  ; with "close to tray" the launcher just hides, keeping the file locked: force it after a pause.
  nsExec::Exec 'taskkill /IM "${EXE_NAME}"'
  Sleep 1500
  nsExec::Exec 'taskkill /F /IM "${EXE_NAME}"'
  Sleep 500
  File "/oname=${EXE_NAME}" "${EXE}"
  File "claude-science-launcher.ico"
  WriteUninstaller "$INSTDIR\uninstall.exe"

!ifdef CONFIG
  ${IfNot} ${FileExists} "$APPDATA\claude-science-launcher\config.toml"
    SetOutPath "$APPDATA\claude-science-launcher"
    File "/oname=config.toml" "${CONFIG}"
    SetOutPath "$INSTDIR"
  ${EndIf}
!endif

!ifdef SETUP_DEFAULTS
  SetOutPath "$APPDATA\claude-science-launcher"
  File "/oname=setup-defaults.toml" "${SETUP_DEFAULTS}"
  SetOutPath "$INSTDIR"
!endif

  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EXE_NAME}" "gui" "$INSTDIR\claude-science-launcher.ico"

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "Claude Science Launcher contributors"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\claude-science-launcher.ico"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  nsExec::Exec 'taskkill /IM "${EXE_NAME}"'
  Sleep 1500
  nsExec::Exec 'taskkill /F /IM "${EXE_NAME}"'
  Sleep 500
  Delete "$INSTDIR\${EXE_NAME}"
  Delete "$INSTDIR\claude-science-launcher.ico"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP}.lnk"
  ; "Start at login" (Settings) writes this value; remove it with the program.
  DeleteRegValue HKCU "${RUN_KEY}" "ClaudeScienceLauncher"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  ; Settings and the launcher configuration in the user's profile are kept.
SectionEnd

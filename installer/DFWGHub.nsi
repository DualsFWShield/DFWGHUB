; DFWGHub — installateur Windows (NSIS 3, Unicode)
; Installation par utilisateur dans %LOCALAPPDATA%\Programs\DFWGHub, sans droits administrateur.
; Compilation :  makensis /DVERSION=0.1.0 installer\DFWGHub.nsi

Unicode true

!ifndef VERSION
  !define VERSION "0.1.0"
!endif

!define APP_NAME "DFWGHub"
!define APP_EXE "DFWGHub.exe"
!define WM_TRAY_QUIT 0x8003
!define APP_PUBLISHER "DFWGHub contributors"
!define APP_REGKEY "Software\DFWGHub"
!define UNINST_REGKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\DFWGHub"
!define APP_ICON "..\crates\dfwghub\assets\dfwghub.ico"

Name "${APP_NAME}"
Caption "${APP_NAME} ${VERSION}"
BrandingText "${APP_NAME} ${VERSION}"
OutFile "..\dist\DFWGHub-Setup-${VERSION}.exe"
InstallDir "$LOCALAPPDATA\Programs\${APP_NAME}"
InstallDirRegKey HKCU "${APP_REGKEY}" "InstallDir"
RequestExecutionLevel user
ShowInstDetails show
ShowUninstDetails show
SetCompressor /SOLID lzma
Icon "${APP_ICON}"
UninstallIcon "${APP_ICON}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "${APP_NAME} - pilote Logitech HID++ 2.0"
VIAddVersionKey "FileVersion" "${VERSION}.0"
VIAddVersionKey "CompanyName" "${APP_PUBLISHER}"
VIAddVersionKey "LegalCopyright" "MIT"

!include "MUI2.nsh"

!define MUI_ICON "${APP_ICON}"
!define MUI_UNICON "${APP_ICON}"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Lancer ${APP_NAME}"
!define MUI_FINISHPAGE_RUN_NOTCHECKED

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "French"

; Demande un arrêt propre à toute instance active (la souris est rendue à son
; firmware avant la sortie), puis vérifie que l'exécutable cible n'est plus
; verrouillé avant de le remplacer ou de le supprimer.
!macro DEFINE_ENSURE_NOT_RUNNING UN LBL
Function ${UN}EnsureNotRunning
  Push $0
  Push $1
  Push $2

${LBL}_retry:
  FindWindow $0 "dfwghub-tray-window"
  StrCmp $0 0 ${LBL}_wait_lock_init

  DetailPrint "Arrêt propre de ${APP_NAME} en cours…"
  System::Call 'user32::PostMessageW(p r0, i ${WM_TRAY_QUIT}, p 0, p 0)'
  StrCpy $1 0

${LBL}_wait_tray:
  Sleep 250
  IntOp $1 $1 + 1
  FindWindow $0 "dfwghub-tray-window"
  StrCmp $0 0 ${LBL}_check_file_after_tray
  IntCmp $1 32 ${LBL}_still_running ${LBL}_wait_tray ${LBL}_still_running

${LBL}_check_file_after_tray:
  IfFileExists "$INSTDIR\${APP_EXE}" 0 ${LBL}_ok
  System::Call 'kernel32::CreateFileW(w "$INSTDIR\${APP_EXE}", i 0x40000000, i 0, p 0, i 3, i 0, p 0) p .r2'
  IntCmp $2 -1 ${LBL}_after_tray_busy 0 0
  System::Call 'kernel32::CloseHandle(p r2)'
  Goto ${LBL}_ok

${LBL}_after_tray_busy:
  IntCmp $1 32 ${LBL}_still_running ${LBL}_wait_tray ${LBL}_still_running

${LBL}_wait_lock_init:
  StrCpy $1 0

${LBL}_wait_lock:
  IfFileExists "$INSTDIR\${APP_EXE}" 0 ${LBL}_ok
  System::Call 'kernel32::CreateFileW(w "$INSTDIR\${APP_EXE}", i 0x40000000, i 0, p 0, i 3, i 0, p 0) p .r2'
  IntCmp $2 -1 ${LBL}_lock_busy 0 0
  System::Call 'kernel32::CloseHandle(p r2)'
  Goto ${LBL}_ok

${LBL}_lock_busy:
  Sleep 250
  IntOp $1 $1 + 1
  IntCmp $1 16 ${LBL}_still_running ${LBL}_wait_lock ${LBL}_still_running

${LBL}_still_running:
  IfSilent ${LBL}_abort
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${APP_NAME} est encore en cours d'exécution ou verrouille « ${APP_EXE} ».$\r$\n$\r$\nQuittez-le depuis la zone de notification (clic droit → « Quitter ») ou depuis le Gestionnaire des tâches (s'il tourne en administrateur ou sans icône), puis cliquez sur Recommencer." IDRETRY ${LBL}_retry

${LBL}_abort:
  Pop $2
  Pop $1
  Pop $0
  Abort

${LBL}_ok:
  Pop $2
  Pop $1
  Pop $0
FunctionEnd
!macroend

!insertmacro DEFINE_ENSURE_NOT_RUNNING "" "inst"
!insertmacro DEFINE_ENSURE_NOT_RUNNING "un." "uninst"

Section "!${APP_NAME} (obligatoire)" SecMain
  SectionIn RO
  Call EnsureNotRunning
  SetOutPath "$INSTDIR"
  Delete "$INSTDIR\${APP_EXE}.old*"
  SetOverwrite on
  File "..\target\release\${APP_EXE}"
  File "..\LICENSE"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  WriteRegStr HKCU "${APP_REGKEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${APP_REGKEY}" "Version" "${VERSION}"

  WriteRegStr HKCU "${UNINST_REGKEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINST_REGKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_REGKEY}" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr HKCU "${UNINST_REGKEY}" "DisplayIcon" "$INSTDIR\${APP_EXE}"
  WriteRegStr HKCU "${UNINST_REGKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_REGKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINST_REGKEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_REGKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_REGKEY}" "NoRepair" 1

  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\Désinstaller ${APP_NAME}.lnk" "$INSTDIR\Uninstall.exe" "" "$INSTDIR\Uninstall.exe" 0
SectionEnd

Section "Raccourci sur le Bureau" SecDesktop
  CreateShortCut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0
SectionEnd

Section /o "Lancer au démarrage de session" SecStartup
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${APP_NAME}" '"$INSTDIR\${APP_EXE}" --startup-entry --minimized'
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "Le programme, sa licence et le désinstallateur."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "Ajoute un raccourci DFWGHub sur le Bureau."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecStartup} "Lance DFWGHub automatiquement à l'ouverture de session."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  Call un.EnsureNotRunning
  nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /TN "${APP_NAME}" /F'
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${APP_NAME}"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "${APP_NAME}"
  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\${APP_EXE}.old*"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\Désinstaller ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"
  Delete "$DESKTOP\${APP_NAME}.lnk"
  Delete "$SMSTARTUP\${APP_NAME}.lnk"

  DeleteRegKey HKCU "${UNINST_REGKEY}"
  DeleteRegKey HKCU "${APP_REGKEY}"
SectionEnd
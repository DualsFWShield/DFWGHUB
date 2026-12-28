; DFWGHub — installateur Windows (NSIS 3, Unicode)
; Installation par utilisateur dans %LOCALAPPDATA%\Programs\DFWGHub, sans droits administrateur.
; Compilation :  makensis /DVERSION=0.1.0 installer\DFWGHub.nsi

Unicode true

!ifndef VERSION
  !define VERSION "0.1.0"
!endif

!define APP_NAME "DFWGHub"
!define APP_EXE "DFWGHub.exe"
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

; Refuse d'installer par-dessus une instance en cours : la fermer proprement
; (menu Quitter de l'icône) rend d'abord la souris à son firmware.
Function .onInit
  FindWindow $0 "dfwghub-tray-window"
  StrCmp $0 0 done
  MessageBox MB_OK|MB_ICONEXCLAMATION "DFWGHub est en cours d'exécution. Quittez-le depuis la zone de notification (clic droit sur son icône, puis « Quitter »), puis relancez l'installation."
  Abort
  done:
FunctionEnd

Section "!${APP_NAME} (obligatoire)" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"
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
  CreateShortCut "$SMSTARTUP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "Le programme, sa licence et le désinstallateur."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "Ajoute un raccourci DFWGHub sur le Bureau."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecStartup} "Lance DFWGHub automatiquement à l'ouverture de session."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function un.onInit
  FindWindow $0 "dfwghub-tray-window"
  StrCmp $0 0 done
  MessageBox MB_OK|MB_ICONSTOP "DFWGHub est en cours d'exécution. Quittez-le depuis la zone de notification (clic droit sur son icône, puis « Quitter »), puis relancez la désinstallation."
  Abort
  done:
FunctionEnd

Section "Uninstall"
  Delete "$INSTDIR\${APP_EXE}"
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
!include "MUI2.nsh"

Name "SafeFold"
OutFile "SafeFold-Setup-0.1.0.exe"
InstallDir "$LOCALAPPDATA\Programs\SafeFold"
RequestExecutionLevel user

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_LANGUAGE "English"

Section "Install"
  SetOutPath "$INSTDIR"
  File "safefold.exe"
  File "safefold-desktop.exe"

  CreateDirectory "$SMPROGRAMS\SafeFold"
  CreateShortcut "$SMPROGRAMS\SafeFold\SafeFold.lnk" "$INSTDIR\safefold-desktop.exe"
  CreateShortcut "$SMPROGRAMS\SafeFold\Uninstall SafeFold.lnk" "$INSTDIR\Uninstall.exe"

  ; Start background daemon silently at user logon
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SafeFoldDaemon" '"$INSTDIR\safefold.exe" daemon'
  WriteUninstaller "$INSTDIR\Uninstall.exe"
SectionEnd

Section "Uninstall"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SafeFoldDaemon"
  Delete "$SMPROGRAMS\SafeFold\SafeFold.lnk"
  Delete "$SMPROGRAMS\SafeFold\Uninstall SafeFold.lnk"
  RMDir "$SMPROGRAMS\SafeFold"
  Delete "$INSTDIR\safefold.exe"
  Delete "$INSTDIR\safefold-desktop.exe"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd

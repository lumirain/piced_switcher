; NSIS 安装脚本：Piced Switcher Windows 安装包
Unicode true
ManifestDPIAware true

Name "Piced Switcher"
OutFile "..\dist\piced-switcher-windows-x64-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\piced-switcher"
RequestExecutionLevel user
ShowInstDetails show
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!include "LogicLib.nsh"

!define MUI_ABORTWARNING
!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"

!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

Section "Install"
  SetOutPath "$INSTDIR"
  File "..\target\release\piced-switcher.exe"

  CreateDirectory "$SMPROGRAMS\Piced Switcher"
  CreateShortcut "$SMPROGRAMS\Piced Switcher\Piced Switcher.lnk" "$INSTDIR\piced-switcher.exe"
  CreateShortcut "$DESKTOP\Piced Switcher.lnk" "$INSTDIR\piced-switcher.exe"

  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\piced-switcher" "DisplayName" "Piced Switcher"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\piced-switcher" "DisplayIcon" "$INSTDIR\piced-switcher.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\piced-switcher" "UninstallString" "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\piced-switcher" "DisplayVersion" "0.1.0"
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\piced-switcher.exe"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Piced Switcher\Piced Switcher.lnk"
  RMDir "$SMPROGRAMS\Piced Switcher"
  Delete "$DESKTOP\Piced Switcher.lnk"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\piced-switcher"
SectionEnd

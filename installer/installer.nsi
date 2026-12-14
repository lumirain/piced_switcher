; NSIS 安装脚本：Piced Switcher（简体中文 / English 双语，安装时可选语言）
Unicode true
ManifestDPIAware true

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"

!define APP_NAME "Piced Switcher"
!define APP_EXE "piced-switcher.exe"
!define APP_VERSION "0.3.0"
!define APP_PUBLISHER "lumirain"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\piced-switcher"

Name "${APP_NAME}"
OutFile "..\dist\piced-switcher-windows-x64-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\piced-switcher"
InstallDirRegKey HKCU "${UNINST_KEY}" "InstallLocation"
RequestExecutionLevel user
ShowInstDetails show
ShowUninstDetails show
SetCompressor /SOLID lzma
BrandingText "${APP_NAME} ${APP_VERSION}"

; ---- 版本信息（安装包文件属性） ----
VIProductVersion "0.3.0.0"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "FileDescription" "Markdown 图床切换器 / Markdown image host switcher"
VIAddVersionKey "CompanyName" "${APP_PUBLISHER}"
VIAddVersionKey "LegalCopyright" "MIT License"
VIAddVersionKey "ProductVersion" "${APP_VERSION}"
VIAddVersionKey "FileVersion" "${APP_VERSION}"

; ---- 界面外观 ----
!define MUI_ABORTWARNING
!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "$(FINISH_RUN_TEXT)"

; ---- 语言选择：每次安装都提示，默认跟随上一次选择 ----
!define MUI_LANGDLL_ALWAYSSHOW
!define MUI_LANGDLL_REGISTRY_ROOT "HKCU"
!define MUI_LANGDLL_REGISTRY_KEY "Software\piced-switcher"
!define MUI_LANGDLL_REGISTRY_VALUENAME "InstallerLanguage"

!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

; ---- 语言文件 ----
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

; ---- 自定义文案 ----
LangString SEC_MAIN ${LANG_SIMPCHINESE} "主程序（必需）"
LangString SEC_MAIN ${LANG_ENGLISH} "Main program (required)"
LangString SHORTCUT_GROUP ${LANG_SIMPCHINESE} "Piced Switcher"
LangString SHORTCUT_GROUP ${LANG_ENGLISH} "Piced Switcher"
LangString SHORTCUT_NAME ${LANG_SIMPCHINESE} "Piced Switcher"
LangString SHORTCUT_NAME ${LANG_ENGLISH} "Piced Switcher"
LangString FINISH_RUN_TEXT ${LANG_SIMPCHINESE} "立即运行 Piced Switcher"
LangString FINISH_RUN_TEXT ${LANG_ENGLISH} "Run Piced Switcher now"
LangString UNINST_DISPLAY ${LANG_SIMPCHINESE} "Piced Switcher（Markdown 图床切换器）"
LangString UNINST_DISPLAY ${LANG_ENGLISH} "Piced Switcher (Markdown image host switcher)"
LangString UNINST_MSG ${LANG_SIMPCHINESE} "将卸载 Piced Switcher。是否继续？"
LangString UNINST_MSG ${LANG_ENGLISH} "This will uninstall Piced Switcher. Continue?"
LangString UNINST_DATA_HINT ${LANG_SIMPCHINESE} "配置文件与密钥（已加密）保存在安装目录的 config 文件夹，不会被删除。"
LangString UNINST_DATA_HINT ${LANG_ENGLISH} "Your encrypted settings in the install dir\config folder will be kept."

Function .onInit
  !insertmacro MUI_LANGDLL_DISPLAY
FunctionEnd

Function un.onInit
  !insertmacro MUI_UNGETLANGUAGE
  MessageBox MB_YESNO|MB_ICONQUESTION "$(UNINST_MSG)" IDYES +2
  Abort
FunctionEnd

Section "$(SEC_MAIN)" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"
  SetOverwrite on
  File "..\target\release\${APP_EXE}"

  WriteUninstaller "$INSTDIR\Uninstall.exe"

  CreateDirectory "$SMPROGRAMS\$(SHORTCUT_GROUP)"
  CreateShortcut "$SMPROGRAMS\$(SHORTCUT_GROUP)\$(SHORTCUT_NAME).lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0
  CreateShortcut "$DESKTOP\$(SHORTCUT_NAME).lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0

  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "$(UNINST_DISPLAY)"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE}"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1

  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" "$0"
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\$(SHORTCUT_GROUP)\$(SHORTCUT_NAME).lnk"
  RMDir "$SMPROGRAMS\$(SHORTCUT_GROUP)"
  Delete "$DESKTOP\$(SHORTCUT_NAME).lnk"

  DeleteRegKey HKCU "${UNINST_KEY}"
  ; 保留用户配置与密钥，便于重装后继续使用
SectionEnd

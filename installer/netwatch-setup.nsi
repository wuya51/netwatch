; Netwatch Windows 中文版安装包
; 用 NSIS 3 编译：makensis /DAPP_VERSION=x.y.z netwatch-setup.nsi
Unicode true

!include "MUI2.nsh"
!include "x64.nsh"
!include "LogicLib.nsh"

!ifndef APP_VERSION
!define APP_VERSION "1.1.6"
!endif

Name "Netwatch 网络监控 ${APP_VERSION}"
OutFile "E:\netwatch\dist\Netwatch-Setup-${APP_VERSION}.exe"
InstallDir "$PROGRAMFILES64\Netwatch"
InstallDirRegKey HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\Netwatch" "InstallLocation"
RequestExecutionLevel admin
ShowInstDetails show
ShowUninstDetails show
SetCompressor /SOLID lzma


; ── 界面 ───────────────────────────────────────────────
!define MUI_ICON "E:\netwatch\resources\netwatch.ico"
!define MUI_UNICON "E:\netwatch\resources\netwatch.ico"
!define MUI_WELCOMEPAGE_TITLE "Netwatch 网络监控 ${APP_VERSION} 安装向导"
!define MUI_WELCOMEPAGE_TEXT "本安装程序将安装 Netwatch 网络监控中文版，并自动配置所需的运行环境。$\r$\n$\r$\n点击“下一步”继续。"
!define MUI_FINISHPAGE_TITLE "安装完成"
!define MUI_FINISHPAGE_TEXT "Netwatch 已安装完成。$\r$\n$\r$\n桌面和开始菜单中已创建快捷方式。"
!define MUI_FINISHPAGE_RUN "$INSTDIR\netwatch-gui.exe"
!define MUI_FINISHPAGE_RUN_TEXT "立即启动 Netwatch 网络监控（GUI 版）"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "E:\netwatch\LICENSE"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "SimpChinese"

; ── 安装主段 ───────────────────────────────────────────
Section "Netwatch 主程序" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"

  ; 主程序与图标
  File "E:\netwatch\dist\netwatch-gui.exe"
  File "E:\netwatch\dist\netwatch.exe"
  File "E:\netwatch\resources\netwatch.ico"
  File "E:\netwatch\使用说明.md"

  ; 运行环境安装包（先落到临时目录，装完删除）
  File "E:\netwatch\installer-npcap.exe"
  File "E:\netwatch\installer-vcredist.exe"

  DetailPrint "正在安装 Visual C++ 运行库（静默）..."
  ExecWait '"$INSTDIR\installer-vcredist.exe" /install /quiet /norestart' $0
  DetailPrint "VC++ 运行库返回码: $0"
  Delete "$INSTDIR\installer-vcredist.exe"

  ; Npcap 免费版不支持 /S 静默安装：先检测是否已安装
  ReadRegStr $1 HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\Npcap" "DisplayName"
  StrCmp $1 "" 0 npcap_already
    DetailPrint "正在启动 Npcap 驱动安装向导（请在弹出的窗口中点击安装）..."
    ExecWait '"$INSTDIR\installer-npcap.exe" /winpcap_mode=yes' $0
    DetailPrint "Npcap 安装返回码: $0"
    Goto npcap_done
  npcap_already:
    DetailPrint "检测到已安装 Npcap，跳过驱动安装。"
  npcap_done:
  Delete "$INSTDIR\installer-npcap.exe"

  ; 卸载信息
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\Netwatch" "DisplayName" "Netwatch 网络监控 ${APP_VERSION}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\Netwatch" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\Netwatch" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\Netwatch" "Publisher" "wuya51"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\Netwatch" "URLInfoAbout" "https://github.com/wuya51/netwatch"
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\Netwatch" "NoModify" 1
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\Netwatch" "NoRepair" 1
  WriteUninstaller "$INSTDIR\uninstall.exe"
SectionEnd

Section "桌面快捷方式" SecDesktop
  CreateShortCut "$DESKTOP\Netwatch 网络监控.lnk" "$INSTDIR\netwatch-gui.exe" "" "$INSTDIR\netwatch.ico" 0
SectionEnd

Section "开始菜单" SecStartMenu
  CreateDirectory "$SMPROGRAMS\Netwatch 网络监控"
  CreateShortCut "$SMPROGRAMS\Netwatch 网络监控\Netwatch 网络监控.lnk" "$INSTDIR\netwatch-gui.exe" "" "$INSTDIR\netwatch.ico" 0
  CreateShortCut "$SMPROGRAMS\Netwatch 网络监控\TUI 终端版.lnk" "$INSTDIR\netwatch.exe" "" "$INSTDIR\netwatch.ico" 0
  CreateShortCut "$SMPROGRAMS\Netwatch 网络监控\使用说明.lnk" "$INSTDIR\使用说明.md" "" "$INSTDIR\netwatch.ico" 0
  CreateShortCut "$SMPROGRAMS\Netwatch 网络监控\卸载.lnk" "$INSTDIR\uninstall.exe" "" "$INSTDIR\netwatch.ico" 0
SectionEnd

; ── 卸载 ───────────────────────────────────────────────
Section "Uninstall"
  Delete "$INSTDIR\netwatch-gui.exe"
  Delete "$INSTDIR\netwatch.exe"
  Delete "$INSTDIR\netwatch.ico"
  Delete "$INSTDIR\使用说明.md"
  Delete "$INSTDIR\installer-npcap.exe"
  Delete "$INSTDIR\installer-vcredist.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$DESKTOP\Netwatch 网络监控.lnk"
  Delete "$SMPROGRAMS\Netwatch 网络监控\Netwatch 网络监控.lnk"
  Delete "$SMPROGRAMS\Netwatch 网络监控\TUI 终端版.lnk"
  Delete "$SMPROGRAMS\Netwatch 网络监控\使用说明.lnk"
  Delete "$SMPROGRAMS\Netwatch 网络监控\卸载.lnk"
  RMDir "$SMPROGRAMS\Netwatch 网络监控"

  DeleteRegKey HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\Netwatch"
SectionEnd

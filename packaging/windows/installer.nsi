Unicode true
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetCompressorDictSize 32
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"
!include "Sections.nsh"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\Possu"
!define MUI_ICON "${PAYLOAD}/resources/icons/possu.ico"
!define MUI_UNICON "${PAYLOAD}/resources/icons/possu.ico"
Name "Possu ${VERSION}"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Possu"
InstallDirRegKey HKCU "${ARP}" "InstallLocation"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Possu"
VIAddVersionKey "FileDescription" "Possu 安装程序"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Possu"
Var Standalone
!define MUI_WELCOMEPAGE_TEXT "请先从系统托盘退出正在运行的 Possu。$\r$\n$\r$\n安装位置可以自行选择。请使用当前用户可写的独立文件夹，设置、索引、插件和录屏将保存在其中的 UserData 目录。$\r$\n$\r$\n如需沿用旧版数据，请在组件页选择复制。旧数据保持原样。"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!define MUI_PAGE_CUSTOMFUNCTION_PRE ConfigureMigration
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\bin\possu.exe"
!insertmacro MUI_PAGE_FINISH
!define MUI_UNCONFIRMPAGE_TEXT_TOP "请先退出 Possu。卸载将保留 UserData 中的设置、索引、学习记录、插件和录屏。"
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Section "Possu 主程序、字体和资源" Core
    SectionIn RO
    SetShellVarContext current
    StrCmp $INSTDIR "$LOCALAPPDATA\Possu" badpath
    IfFileExists "$INSTDIR\Uninstall.exe" 0 fresh
    IfFileExists "$INSTDIR\bin\possu.exe" install badpath
fresh:
    IfFileExists "$INSTDIR\bin" badpath
    IfFileExists "$INSTDIR\fonts" badpath
    IfFileExists "$INSTDIR\resources" badpath
    IfFileExists "$INSTDIR\licenses" badpath install
badpath:
    MessageBox MB_ICONSTOP "请选择独立的 Possu 安装目录，避免覆盖其他文件。" /SD IDOK
    SetErrorLevel 2
    Abort
install:
    SetOutPath "$INSTDIR"
    SetOverwrite on
    File /r "${PAYLOAD}/*"
    ClearErrors
    ExecWait '"$INSTDIR\bin\possu.exe" --check-install' $0
    IfErrors failed
    StrCmp $0 0 verified
failed:
    MessageBox MB_ICONSTOP "安装文件校验失败。请退出 Possu 后重新安装。" /SD IDOK
    SetErrorLevel 3
    Abort
verified:
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    ${If} $Standalone != 1
        SetOutPath "$INSTDIR\bin"
        CreateShortcut "$SMPROGRAMS\Possu.lnk" "$INSTDIR\bin\possu.exe"
        CreateShortcut "$SMPROGRAMS\Possu 检查更新.lnk" "$INSTDIR\PossuUpdate.exe" "" "$INSTDIR\bin\possu.exe"
        WriteRegStr HKCU "${ARP}" "DisplayName" "Possu"
        WriteRegStr HKCU "${ARP}" "DisplayVersion" "${VERSION}"
        WriteRegStr HKCU "${ARP}" "DisplayIcon" "$INSTDIR\bin\possu.exe"
        WriteRegStr HKCU "${ARP}" "InstallLocation" "$INSTDIR"
        WriteRegStr HKCU "${ARP}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
        WriteRegDWORD HKCU "${ARP}" "NoModify" 1
        WriteRegDWORD HKCU "${ARP}" "NoRepair" 1
        WriteRegDWORD HKCU "${ARP}" "EstimatedSize" ${SIZE_KB}
    ${EndIf}
SectionEnd

Section /o "复制旧版用户数据（不覆盖已有数据）" Migration
    ClearErrors
    ExecWait '"$INSTDIR\bin\possu.exe" --migrate-data' $0
    IfErrors migration_failed
    StrCmp $0 0 done
migration_failed:
    MessageBox MB_ICONSTOP "主程序已安装，但旧数据未复制。请检查旧版本是否已退出、磁盘空间是否足够，以及 UserData 是否已存在。旧数据未删除。" /SD IDOK
    SetErrorLevel 4
    Abort
done:
SectionEnd

Section "创建桌面快捷方式" Desktop
    ${If} $Standalone != 1
        SetOutPath "$INSTDIR\bin"
        CreateShortcut "$DESKTOP\Possu.lnk" "$INSTDIR\bin\possu.exe"
    ${EndIf}
SectionEnd

!ifndef SERVICE_SETUP
!error "Missing embedded Possu NTFS installer"
!else
!define INDEX_ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\PossuIndex"
Section /o "NTFS 索引服务" IndexService
    StrCmp $Standalone 1 done
    IfSilent done
    SetRegView 64
    ReadRegStr $1 HKLM "${INDEX_ARP}" "DisplayVersion"
    StrCmp $1 "" install
    StrCmp $1 "${INDEX_VERSION}" 0 install
    IfFileExists "$PROGRAMFILES64\Possu Index\possu-index.exe" done conflict
install:
    InitPluginsDir
    SetOutPath "$PLUGINSDIR"
    ClearErrors
    File /oname=PossuIndexSetup.exe "${SERVICE_SETUP}"
    IfErrors failed
    ExecShellWait "runas" "$PLUGINSDIR\PossuIndexSetup.exe" "/S" SW_SHOWNORMAL
    IfErrors failed
    ; ExecShellWait doesn't return the child exit code. Check its completed registration.
    ReadRegStr $1 HKLM "${INDEX_ARP}" "DisplayVersion"
    StrCmp $1 "${INDEX_VERSION}" 0 failed
    IfFileExists "$PROGRAMFILES64\Possu Index\possu-index.exe" done failed
conflict:
    MessageBox MB_ICONEXCLAMATION "检测到旧版或不完整的索引服务。请先卸载 Possu NTFS Index，再重新运行本安装程序。主程序仍可使用。"
    Goto done
failed:
    MessageBox MB_ICONEXCLAMATION "索引服务未安装或授权已取消。Possu 已安装，将使用普通权限索引。可稍后重新运行本安装程序添加服务。"
done:
    SetRegView 32
SectionEnd
!endif

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
!insertmacro MUI_DESCRIPTION_TEXT ${Core} "安装 Possu 和运行资源。程序使用 HarmonyOS Sans 字体，许可文件位于 licenses 目录。"
!insertmacro MUI_DESCRIPTION_TEXT ${Migration} "从旧版的本地应用数据目录复制设置、剪贴板收藏、学习记录、索引、插件和录屏。仅适用于尚无 UserData 的安装目录。"
!insertmacro MUI_DESCRIPTION_TEXT ${Desktop} "在当前用户的桌面创建快捷方式。"
!ifdef SERVICE_SETUP
!insertmacro MUI_DESCRIPTION_TEXT ${IndexService} "需管理员授权。服务以 LocalSystem 随系统启动。授权账户下的所有程序可读取其他用户的文件名和变更记录。仅建议个人电脑启用。服务单独卸载。"
!endif
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function .onInit
    ${IfNot} ${RunningX64}
        MessageBox MB_ICONSTOP "此安装包需要 64 位 Windows。" /SD IDOK
        Abort
    ${EndIf}
    ${GetParameters} $R0
    ClearErrors
    ${GetOptions} $R0 "/NOINTEGRATION" $R1
    ${IfNot} ${Errors}
        StrCpy $Standalone 1
!ifdef SERVICE_SETUP
        SectionSetText ${IndexService} ""
!endif
    ${EndIf}
    ClearErrors
    ${GetOptions} $R0 "/MIGRATE" $R1
    ${IfNot} ${Errors}
        !insertmacro SelectSection ${Migration}
    ${Else}
        IfFileExists "$LOCALAPPDATA\Possu\*.*" +2
        SectionSetText ${Migration} ""
    ${EndIf}
FunctionEnd

Function ConfigureMigration
    IfFileExists "$INSTDIR\UserData" existing
    IfFileExists "$LOCALAPPDATA\Possu\*.*" 0 existing
    SectionSetText ${Migration} "复制旧版用户数据（不覆盖已有数据）"
    Return
existing:
    !insertmacro UnselectSection ${Migration}
    SectionSetText ${Migration} ""
FunctionEnd

Section "Uninstall"
    SetShellVarContext current
    ; The loader can hold the image briefly after a migration helper exits.
    StrCpy $2 20
retry:
    IfFileExists "$INSTDIR\bin\possu.exe" 0 proceed
    ClearErrors
    Delete "$INSTDIR\bin\possu.exe"
    IfErrors 0 proceed
    Sleep 250
    IntOp $2 $2 - 1
    IntCmp $2 0 busy busy retry
busy:
    MessageBox MB_ICONSTOP "请从托盘退出 Possu 后重试卸载。" /SD IDOK
    SetErrorLevel 7
    Abort
proceed:
    ReadRegStr $0 HKCU "${ARP}" "InstallLocation"
    StrCmp $0 "$INSTDIR" 0 files
    Delete "$SMPROGRAMS\Possu.lnk"
    Delete "$DESKTOP\Possu.lnk"
    Delete "$SMPROGRAMS\Possu 检查更新.lnk"
    DeleteRegKey HKCU "${ARP}"
files:
    Delete "$INSTDIR\.running.lock"
    Delete "$INSTDIR\.update.lock"
    !include "${REMOVE_LIST}"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
SectionEnd

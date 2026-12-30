Unicode true
RequestExecutionLevel admin
SetCompressor /SOLID lzma
!include "MUI2.nsh"
!include "x64.nsh"
!include "WordFunc.nsh"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\PossuIndex"
!define BASE "$PROGRAMFILES64\Possu Index"
!define MUI_ICON "${PAYLOAD}/resources/icons/possu.ico"
!define MUI_UNICON "${PAYLOAD}/resources/icons/possu.ico"
Name "Possu NTFS Index ${VERSION}"
OutFile "${OUTPUT}"
!define MUI_WELCOMEPAGE_TEXT "可选预览组件。将以 LocalSystem 身份安装随系统启动的只读索引服务。主程序继续使用普通权限。$\r$\n$\r$\n授权安装的管理员账户下的所有本地程序都能读取 NTFS 卷的文件名和变更记录，包括其他用户的文件名。只建议在个人电脑上启用。$\r$\n$\r$\n请使用与 Possu 相同的账户授权。服务可在已安装的应用中单独卸载。"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Section
    SetRegView 64
    IfFileExists "${BASE}\possu-index.exe" upgrade
    IfFileExists "${BASE}" conflict
    ClearErrors
    SetOutPath "${BASE}"
    IfErrors failed
    SetOverwrite off
    File "${SERVICE}"
    File "${PAYLOAD}/licenses/ThirdParty.txt"
    WriteUninstaller "${BASE}\Uninstall.exe"
    IfErrors rollback
    WriteRegStr HKLM "${ARP}" "DisplayName" "Possu NTFS Index"
    WriteRegStr HKLM "${ARP}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKLM "${ARP}" "UninstallString" '"${BASE}\Uninstall.exe"'
    IfErrors cleanup
    ExecWait '"${BASE}\possu-index.exe" --install' $0
    IfErrors cleanup
    StrCmp $0 0 stamp cleanup
upgrade:
    ReadRegStr $1 HKLM "${ARP}" "DisplayVersion"
    StrCmp $1 "" conflict
    ${VersionCompare} "$1" "${VERSION}" $2
    StrCmp $2 2 +2
    Goto done
    IfFileExists "${BASE}\possu-index-next.exe" conflict
    ClearErrors
    SetOutPath "${BASE}"
    SetOverwrite off
    File /oname=possu-index-next.exe "${SERVICE}"
    IfErrors failed
    ExecWait '"${BASE}\possu-index-next.exe" --upgrade' $0
    IfErrors upgrade_failed
    StrCmp $0 0 upgraded
upgrade_failed:
    Delete "${BASE}\possu-index-next.exe"
    Goto failed
upgraded:
    Delete "${BASE}\possu-index-next.exe"
    SetOverwrite on
    File "${PAYLOAD}/licenses/ThirdParty.txt"
    WriteRegStr HKLM "${ARP}" "DisplayVersion" "${VERSION}"
stamp:
    SetOverwrite on
    File /oname=version.txt "index-version.txt"
    Goto done
cleanup:
    DeleteRegKey HKLM "${ARP}"
rollback:
    Delete "${BASE}\Uninstall.exe"
    Delete "${BASE}\possu-index.exe"
    Delete "${BASE}\ThirdParty.txt"
    SetOutPath "$TEMP"
    RMDir "${BASE}"
failed:
    MessageBox MB_ICONSTOP "服务安装失败，请检查管理员权限、账户及同名服务。主程序仍可正常使用。" /SD IDOK
    SetErrorLevel 2
    Abort
conflict:
    MessageBox MB_ICONSTOP "安装目录已存在，请先卸载旧版 Possu NTFS Index。" /SD IDOK
    SetErrorLevel 3
    Abort
done:
SectionEnd

Section "Uninstall"
    SetRegView 64
    ClearErrors
    ExecWait '"${BASE}\possu-index.exe" --remove' $0
    IfErrors failed
    StrCmp $0 0 removed
failed:
    MessageBox MB_ICONSTOP "无法安全移除服务，已保留安装文件。请退出 Possu 后重试。" /SD IDOK
    SetErrorLevel 4
    Abort
removed:
    DeleteRegKey HKLM "${ARP}"
    Delete "${BASE}\version.txt"
    Delete /REBOOTOK "${BASE}\possu-index.exe"
    Delete "${BASE}\ThirdParty.txt"
    Delete "${BASE}\Uninstall.exe"
    RMDir /REBOOTOK "${BASE}"
SectionEnd

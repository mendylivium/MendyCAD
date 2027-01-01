; The Windows installer. For the current user only, so it needs no
; administrator. Made by:
;   makensis -DVERSION=1.2.3 -DSOURCE=<folder with mendy-cad.exe> -DOUT=<setup.exe> mendy-cad.nsi
Unicode true
!ifndef VERSION
  !error "VERSION is not defined"
!endif
!ifndef SOURCE
  !error "SOURCE is not defined"
!endif
!ifndef OUT
  !define OUT "mendy-cad-setup.exe"
!endif

!include MUI2.nsh
!include FileFunc.nsh
!include x64.nsh
!include WinVer.nsh

!define APP "Mendy CAD"
; The library that gives Explorer the pictures of our files (crates/thumbnails,
; the class of its shell.rs), and what Explorer calls such a one.
!define THUMBS "{3e83f000-2caf-4d5c-afa5-aff6816f434a}"
!define PROVIDER "{E357FCCD-A995-4576-B01F-234630154E96}"
; Where that library lies for all users, in a folder only administrators write to.
!define SHARED "$COMMONFILES64\Mendy CAD"
!define UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\MendyCAD"

Name "${APP}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Mendy CAD"
InstallDirRegKey HKCU "${UNINST}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "${APP} ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "${APP}"
VIAddVersionKey FileDescription "${APP} Setup"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey LegalCopyright "GPL-3.0"

!define MUI_ICON "mendy-cad.ico"
!define MUI_UNICON "mendy-cad.ico"
!define MUI_COMPONENTSPAGE_NODESC
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\mendy-cad.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Run ${APP}"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; The program cannot be replaced while it runs.
!macro WaitClosed un
Function ${un}WaitClosed
  again:
  IfFileExists "$INSTDIR\mendy-cad.exe" 0 done
  ClearErrors
  FileOpen $0 "$INSTDIR\mendy-cad.exe" a
  IfErrors 0 free
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${APP} is running. Save your work, close it, and press Retry." /SD IDCANCEL IDRETRY again
  SetErrorLevel 2
  Quit
  free:
  FileClose $0
  done:
FunctionEnd
!macroend
!insertmacro WaitClosed ""
!insertmacro WaitClosed "un."

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "${APP} needs 64-bit Windows." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

!macro Type ext name
  WriteRegStr HKCU "Software\Classes\MendyCAD.${ext}" "" "${name}"
  WriteRegStr HKCU "Software\Classes\MendyCAD.${ext}\DefaultIcon" "" '"$INSTDIR\mendy-cad.exe",0'
  WriteRegStr HKCU "Software\Classes\MendyCAD.${ext}\shell\open\command" "" '"$INSTDIR\mendy-cad.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\.${ext}" "" "MendyCAD.${ext}"
  WriteRegStr HKCU "Software\Classes\MendyCAD.${ext}\ShellEx\${PROVIDER}" "" "${THUMBS}"
  WriteRegStr HKCU "Software\Classes\.${ext}\ShellEx\${PROVIDER}" "" "${THUMBS}"
!macroend

!macro UnType ext
  DeleteRegKey HKCU "Software\Classes\MendyCAD.${ext}"
  ; Only if it is still ours.
  ReadRegStr $0 HKCU "Software\Classes\.${ext}" ""
  StrCmp $0 "MendyCAD.${ext}" 0 +2
  DeleteRegKey HKCU "Software\Classes\.${ext}"
  DeleteRegKey HKCU "Software\Classes\.${ext}\ShellEx\${PROVIDER}"
!macroend

; Where Explorer runs as an administrator (User Account Control is off, or it
; is the built-in Administrator), Windows does not load a class that only one
; user has: the pictures are set up for all users as well. This installer then
; has the rights for it without asking; anywhere else the first step fails, and
; what the user has will do.
!macro AllType ext
  WriteRegStr HKLM "Software\Classes\.${ext}\ShellEx\${PROVIDER}" "" "${THUMBS}"
!macroend

Function ForAll
  ClearErrors
  CreateDirectory "${SHARED}"
  FileOpen $0 "${SHARED}\mendy-cad.tmp" w
  IfErrors done
  FileClose $0
  Delete "${SHARED}\mendy-cad.tmp"
  Delete "${SHARED}\mendy-thumbnails-*.dll"
  SetOutPath "${SHARED}"
  SetOverwrite try
  File "/oname=mendy-thumbnails-${VERSION}.dll" "${SOURCE}\thumbnails\mendy_thumbnails.dll"
  SetOverwrite on
  SetOutPath "$INSTDIR"
  SetRegView 64
  WriteRegStr HKLM "Software\Classes\CLSID\${THUMBS}" "" "Mendy CAD Thumbnails"
  WriteRegStr HKLM "Software\Classes\CLSID\${THUMBS}\InprocServer32" "" "${SHARED}\mendy-thumbnails-${VERSION}.dll"
  WriteRegStr HKLM "Software\Classes\CLSID\${THUMBS}\InprocServer32" "ThreadingModel" "Apartment"
  !insertmacro AllType mcpart
  !insertmacro AllType mcasm
  !insertmacro AllType mcdrw
  !insertmacro AllType mendy
  !insertmacro AllType mendyasm
  !insertmacro AllType mendydrw
  SetRegView lastused
  done:
  ClearErrors
FunctionEnd

!macro UnAllType ext
  DeleteRegKey HKLM "Software\Classes\.${ext}\ShellEx\${PROVIDER}"
  DeleteRegKey /ifempty HKLM "Software\Classes\.${ext}\ShellEx"
  DeleteRegKey /ifempty HKLM "Software\Classes\.${ext}"
!macroend

Section "${APP}" Main
  SectionIn RO
  Call WaitClosed
  SetOutPath "$INSTDIR"
  File "${SOURCE}\mendy-cad.exe"
  ; The Visual C++ runtime, so that nothing else must be installed.
  File /nonfatal "${SOURCE}\*.dll"
  File "/oname=LICENSE.txt" "..\..\LICENSE.txt"
  ; The plugins that come with it.
  RMDir /r "$INSTDIR\plugins"
  SetOutPath "$INSTDIR\plugins"
  File /nonfatal /r "${SOURCE}\plugins\*.*"
  ; The parts of the Design Library that come with it.
  SetOutPath "$INSTDIR\library"
  File /nonfatal /r "${SOURCE}\library\*.*"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\mendy-cad.exe"

  WriteRegStr HKCU "${UNINST}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINST}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST}" "DisplayIcon" "$INSTDIR\mendy-cad.exe"
  WriteRegStr HKCU "${UNINST}" "Publisher" "mendylivium"
  WriteRegStr HKCU "${UNINST}" "URLInfoAbout" "https://github.com/mendylivium/MendyCAD"
  WriteRegStr HKCU "${UNINST}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINST}" "EstimatedSize" "$0"
SectionEnd

Section "Desktop shortcut" Desktop
  CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\mendy-cad.exe"
SectionEnd

Section "Open Mendy CAD files by double-click, with pictures" Types
  ; Explorer may have the one of the version before loaded still: each has a
  ; name of its own, and those no longer in use go.
  Delete "$INSTDIR\mendy-thumbnails-*.dll"
  SetOverwrite try
  File "/oname=mendy-thumbnails-${VERSION}.dll" "${SOURCE}\thumbnails\mendy_thumbnails.dll"
  SetOverwrite on
  ; (This program is a 32-bit one, Explorer is not.)
  SetRegView 64
  WriteRegStr HKCU "Software\Classes\CLSID\${THUMBS}" "" "Mendy CAD Thumbnails"
  WriteRegStr HKCU "Software\Classes\CLSID\${THUMBS}\InprocServer32" "" "$INSTDIR\mendy-thumbnails-${VERSION}.dll"
  WriteRegStr HKCU "Software\Classes\CLSID\${THUMBS}\InprocServer32" "ThreadingModel" "Apartment"
  SetRegView lastused
  !insertmacro Type mcpart "Mendy CAD Part"
  !insertmacro Type mcasm "Mendy CAD Assembly"
  !insertmacro Type mcdrw "Mendy CAD Drawing"
  ; As versions before 0.17.9 named them.
  !insertmacro Type mendy "Mendy CAD Part"
  !insertmacro Type mendyasm "Mendy CAD Assembly"
  !insertmacro Type mendydrw "Mendy CAD Drawing"
  Call ForAll
  ; Only icons in all folders: a setting of Windows (Folder Options, View;
  ; also "Adjust for best performance").
  ReadRegDWORD $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced" "IconsOnly"
  ${If} $0 == 1
    MessageBox MB_YESNO|MB_ICONQUESTION "Windows is set to always show icons, never pictures of files. Show pictures (thumbnails) of files in folders?" /SD IDNO IDNO keep
    WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced" "IconsOnly" 0
    keep:
  ${EndIf}
  ${RefreshShellIcons}
SectionEnd

Section "Uninstall"
  Call un.WaitClosed
  ; Only what was installed: the folder may hold files of the user.
  Delete "$INSTDIR\mendy-cad.exe"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\concrt140.dll"
  Delete "$INSTDIR\msvcp140*.dll"
  Delete "$INSTDIR\vccorlib140.dll"
  Delete "$INSTDIR\vcruntime140*.dll"
  Delete "$INSTDIR\mendy-thumbnails-*.dll"
  Delete "$INSTDIR\uninstall.exe"
  RMDir /r "$INSTDIR\plugins"
  RMDir /r "$INSTDIR\library\Drone Parts"
  RMDir "$INSTDIR\library"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP}.lnk"
  Delete "$DESKTOP\${APP}.lnk"
  !insertmacro UnType mcpart
  !insertmacro UnType mcasm
  !insertmacro UnType mcdrw
  !insertmacro UnType mendy
  !insertmacro UnType mendyasm
  !insertmacro UnType mendydrw
  SetRegView 64
  DeleteRegKey HKCU "Software\Classes\CLSID\${THUMBS}"
  ; What was set up for all users, as far as this one may.
  DeleteRegKey HKLM "Software\Classes\CLSID\${THUMBS}"
  !insertmacro UnAllType mcpart
  !insertmacro UnAllType mcasm
  !insertmacro UnAllType mcdrw
  !insertmacro UnAllType mendy
  !insertmacro UnAllType mendyasm
  !insertmacro UnAllType mendydrw
  Delete "${SHARED}\mendy-thumbnails-*.dll"
  RMDir "${SHARED}"
  SetRegView lastused
  DeleteRegKey HKCU "${UNINST}"
  ${RefreshShellIcons}
SectionEnd

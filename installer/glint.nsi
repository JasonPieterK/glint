; Glint installer. Build with scripts\build-installer.ps1, which passes:
;   /DVERSION=x.y.z  /DSTAGE=<dist\stage>  /DROOT=<repo root>  /DOUTFILE=<setup exe>
;   /DEMBED_MODEL (add the Qwen3-VL model section)  /DHAVE_CLI (glint-cli.exe is staged)
Unicode true
; Per-file LZMA (not solid) so SetCompress off works for the model and runtime files.
SetCompressor lzma
SetCompressorDictSize 32
ManifestDPIAware true
CRCCheck on

; Code signing placeholder. build-installer.ps1 signs only when GLINT_SIGN_THUMBPRINT is set.
!define SIGN_CERT "REPLACE_ME_CODE_SIGNING_CERT"

!ifndef VERSION
  !error "Pass /DVERSION=x.y.z"
!endif
!ifndef STAGE
  !error "Pass /DSTAGE=<stage dir>"
!endif
!ifndef ROOT
  !error "Pass /DROOT=<repo root>"
!endif
!ifndef OUTFILE
  !define OUTFILE "Glint-${VERSION}-win-x64-Setup.exe"
!endif

!define APP "Glint"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glint"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define APP_KEY "Software\Glint"

Name "${APP}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\Glint"
InstallDirRegKey HKCU "${APP_KEY}" "InstallDir"
RequestExecutionLevel user
BrandingText "Glint ${VERSION}"


!include MUI2.nsh
!include FileFunc.nsh
!include LogicLib.nsh
!include nsDialogs.nsh
!include Sections.nsh

!insertmacro GetParameters
!insertmacro GetOptions
!insertmacro GetSize
!insertmacro un.GetParameters
!insertmacro un.GetOptions

!define MUI_ICON "${ROOT}\assets\glint.ico"
!define MUI_UNICON "${ROOT}\assets\glint.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEFINISHPAGE_BITMAP "${ROOT}\installer\welcome.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "${ROOT}\installer\welcome.bmp"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_BITMAP "${ROOT}\installer\header.bmp"
!define MUI_HEADERIMAGE_RIGHT
!define MUI_FINISHPAGE_RUN "$INSTDIR\glint.exe"
!define MUI_FINISHPAGE_RUN_TEXT "$(RUN_GLINT)"

Var Purge
Var PurgeCheck

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${ROOT}\installer\LICENSE.txt"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
UninstPage custom un.PurgePage un.PurgeLeave
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Korean"
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "TradChinese"

!include "${ROOT}\installer\strings.nsh"

VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=${LANG_ENGLISH} "ProductName" "Glint"
VIAddVersionKey /LANG=${LANG_ENGLISH} "CompanyName" "Glint"
VIAddVersionKey /LANG=${LANG_ENGLISH} "FileDescription" "Glint installer"
VIAddVersionKey /LANG=${LANG_ENGLISH} "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "LegalCopyright" "Copyright (c) 2026 Glint. MIT License."

; ---------- helpers ----------

; 32-bit PowerShell cannot read the path of a 64-bit process, so use the 64-bit one.
!define PS '"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command'
; Glint and its helper servers that run from $INSTDIR. The folder goes through an env var so quotes in a user name cannot break the command.
!define PS_PROCS "Get-Process glint,glint-cli,whisper-server,llama-server -ErrorAction SilentlyContinue | Where-Object { $$_.Path -and $$_.Path.StartsWith($$env:GLINT_DIR + '\', 'OrdinalIgnoreCase') }"

!macro SETDIRENV
  System::Call 'kernel32::SetEnvironmentVariable(t "GLINT_DIR", t "$INSTDIR")'
!macroend

!macro KILL_FUNC un
Function ${un}KillGlint
  !insertmacro SETDIRENV
  nsExec::Exec `${PS} "${PS_PROCS} | Stop-Process -Force"`
  Pop $0
  Sleep 800
FunctionEnd
!macroend
!insertmacro KILL_FUNC ""
!insertmacro KILL_FUNC "un."

; Closes a running Glint from the install dir. Silent mode kills it, GUI mode asks.
Function CloseRunning
  ${Do}
    !insertmacro SETDIRENV
    nsExec::Exec `${PS} "exit @(${PS_PROCS}).Count"`
    Pop $0
    ; "error" and "timeout" mean the check failed: treat as not running.
    ${If} $0 == 0
    ${OrIf} $0 == "error"
    ${OrIf} $0 == "timeout"
      ${ExitDo}
    ${EndIf}
    ${IfNot} ${Silent}
      MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "$(MSG_RUNNING)" IDOK +2
      Abort
    ${EndIf}
    Call KillGlint
    ; shortcut: one kill per pass, no retry limit in GUI mode; silent mode goes on and lets File report locks.
    ${If} ${Silent}
      ${ExitDo}
    ${EndIf}
  ${Loop}
FunctionEnd

; Pushes 1 if the VC++ 2015-2022 x64 runtime is missing, else 0.
Function NeedVC
  SetRegView 64
  ReadRegDWORD $0 HKLM "SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64" "Installed"
  ${If} $0 != 1
    SetRegView 32
    ReadRegDWORD $0 HKLM "SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64" "Installed"
  ${EndIf}
  SetRegView 32
  ${If} $0 == 1
    Push 0
  ${Else}
    Push 1
  ${EndIf}
FunctionEnd

Function InstallVC
  Call NeedVC
  Pop $0
  ${If} $0 == 0
    DetailPrint "Visual C++ runtime: present"
    Return
  ${EndIf}
  DetailPrint "Visual C++ runtime: installing"
  InitPluginsDir
  SetCompress off
  File "/oname=$PLUGINSDIR\vc_redist.x64.exe" "${ROOT}\vendor\redist\vc_redist.x64.exe"
  SetCompress auto
  ; The runtime installer needs admin. Start-Process -Verb RunAs shows the UAC prompt.
  nsExec::ExecToStack 'powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "exit (Start-Process -FilePath ''$PLUGINSDIR\vc_redist.x64.exe'' -ArgumentList ''/install /quiet /norestart'' -Verb RunAs -Wait -PassThru).ExitCode"'
  Pop $0
  Pop $1
  ${If} $0 == 0
  ${OrIf} $0 == 1638
  ${OrIf} $0 == 3010
    DetailPrint "Visual C++ runtime: done (code $0)"
  ${Else}
    DetailPrint "Visual C++ runtime: failed (code $0)"
    MessageBox MB_ICONEXCLAMATION|MB_OK "$(MSG_VC_FAIL)$\r$\n(exit code $0)" /SD IDOK
  ${EndIf}
FunctionEnd

; ---------- sections ----------

Section "$(SEC_CORE)" SecCore
  SectionIn RO
  ; The uninstaller removes $INSTDIR\vendor, so never adopt a folder that has someone else's.
  ${If} ${FileExists} "$INSTDIR\vendor\*.*"
  ${AndIfNot} ${FileExists} "$INSTDIR\glint.exe"
    MessageBox MB_ICONSTOP "$(MSG_BADDIR)" /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}
  Call CloseRunning
  SetOverwrite on
  SetOutPath "$INSTDIR"
  File "${STAGE}\glint.exe"
!ifdef HAVE_CLI
  File "${STAGE}\glint-cli.exe"
!endif
  File "${STAGE}\glint.ico"
  File "${STAGE}\LICENSE.txt"

  SetOutPath "$INSTDIR\vendor\whisper\cuda"
  File "${STAGE}\vendor\whisper\cuda\*.*"
  SetOutPath "$INSTDIR\vendor\whisper"
  File /x *.bin /x cuda "${STAGE}\vendor\whisper\*.*"
  SetCompress off
  File "${STAGE}\vendor\whisper\*.bin"
  SetCompress auto

  SetOutPath "$INSTDIR\vendor\llama"
  File "${STAGE}\vendor\llama\*.*"

  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateDirectory "$SMPROGRAMS\Glint"
  CreateShortcut "$SMPROGRAMS\Glint\Glint.lnk" "$INSTDIR\glint.exe" "" "$INSTDIR\glint.ico"
  CreateShortcut "$SMPROGRAMS\Glint\Uninstall Glint.lnk" "$INSTDIR\uninstall.exe"

  Call InstallVC
SectionEnd

!ifdef EMBED_MODEL
Section /o "$(SEC_MODEL)" SecModel
  SetOverwrite on
  SetOutPath "$INSTDIR\vendor\llama"
  ; The model files ship beside the setup exe (NSIS size limit).
  ClearErrors
  CopyFiles /SILENT "$EXEDIR\Qwen3VL-2B-Instruct-Q4_K_M.gguf" "$INSTDIR\vendor\llama"
  CopyFiles /SILENT "$EXEDIR\mmproj-Qwen3VL-2B-Instruct-F16.gguf" "$INSTDIR\vendor\llama"
  ${If} ${Errors}
    DetailPrint "Qwen3-VL model files not found next to the setup file. Skipped."
    MessageBox MB_ICONEXCLAMATION|MB_OK "Put the two .gguf model files next to the setup file, then run it again." /SD IDOK
  ${EndIf}
SectionEnd
!endif

Section "$(SEC_AUTO)" SecAuto
  WriteRegStr HKCU "${RUN_KEY}" "Glint" '"$INSTDIR\glint.exe"'
SectionEnd

Section /o "$(SEC_DESK)" SecDesk
  CreateShortcut "$DESKTOP\Glint.lnk" "$INSTDIR\glint.exe" "" "$INSTDIR\glint.ico"
SectionEnd

Section "-Finish"
  WriteRegStr HKCU "${APP_KEY}" "InstallDir" "$INSTDIR"
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "Glint"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "Glint"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\glint.exe"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" $0
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
SectionEnd

; ---------- init ----------

Function .onInit
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/NOAUTOSTART" $R1
  ${IfNot} ${Errors}
    SectionSetFlags ${SecAuto} 0
  ${EndIf}
!ifdef EMBED_MODEL
  ; Model files beside the setup file: install them unless the user unticks.
  ${If} ${FileExists} "$EXEDIR\Qwen3VL-2B-Instruct-Q4_K_M.gguf"
  ${AndIf} ${FileExists} "$EXEDIR\mmproj-Qwen3VL-2B-Instruct-F16.gguf"
    SectionSetFlags ${SecModel} ${SF_SELECTED}
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/MODEL" $R1
  ${IfNot} ${Errors}
    SectionSetFlags ${SecModel} ${SF_SELECTED}
  ${EndIf}
!endif
FunctionEnd

; ---------- uninstaller ----------

Function un.onInit
  StrCpy $Purge 0
  ${un.GetParameters} $R0
  ClearErrors
  ${un.GetOptions} $R0 "/PURGE" $R1
  ${IfNot} ${Errors}
    StrCpy $Purge 1
  ${EndIf}
FunctionEnd

Function un.PurgePage
  !insertmacro MUI_HEADER_TEXT "Glint" ""
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateCheckbox} 0 20u 100% 12u "$(PURGE_TEXT)"
  Pop $PurgeCheck
  ; /PURGE on the command line shows as already ticked
  ${If} $Purge == 1
    ${NSD_Check} $PurgeCheck
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function un.PurgeLeave
  ${NSD_GetState} $PurgeCheck $0
  ${If} $0 == ${BST_CHECKED}
    StrCpy $Purge 1
  ${Else}
    StrCpy $Purge 0
  ${EndIf}
FunctionEnd

Section "Uninstall"
  Call un.KillGlint

  ${If} $Purge == 1
    ; Must run before the exe is deleted. Errors and hangs are ignored.
    nsExec::Exec /TIMEOUT=15000 '"$INSTDIR\glint.exe" --purge-credentials'
    Pop $0
    Call un.KillGlint
    RMDir /r "$APPDATA\Glint"
    ; Codex command line tool that the app downloads.
    RMDir /r "$LOCALAPPDATA\Glint"
  ${EndIf}

  Delete "$INSTDIR\glint.exe"
  Delete "$INSTDIR\glint-cli.exe"
  Delete "$INSTDIR\glint.ico"
  Delete "$INSTDIR\LICENSE.txt"
  RMDir /r "$INSTDIR\vendor"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\Glint\Glint.lnk"
  Delete "$SMPROGRAMS\Glint\Uninstall Glint.lnk"
  RMDir "$SMPROGRAMS\Glint"
  Delete "$DESKTOP\Glint.lnk"

  DeleteRegValue HKCU "${RUN_KEY}" "Glint"
  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "${APP_KEY}"
SectionEnd

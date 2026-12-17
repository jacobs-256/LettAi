!include "LogicLib.nsh"

; Note: Tauri's `installer.nsi` includes this file BEFORE defining PRODUCTNAME,
; MAINBINARYNAME, MANUPRODUCTKEY, STARTMENUFOLDER, etc. Never place top-level
; `!define` directives for Tauri symbols outside `!macro ... !macroend`, or
; `makensis` will abort with "already defined" during `tauri build`.

!macro _LettAiRefreshShortcutIfExists ShortcutPath
  ${If} ${FileExists} "${ShortcutPath}"
    CreateShortcut "${ShortcutPath}" "$INSTDIR\${MAINBINARYNAME}.exe"
    !ifmacrodef SetLnkAppUserModelId
      !insertmacro SetLnkAppUserModelId "${ShortcutPath}"
    !endif
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  !define /ifndef PRODUCTNAME "LettAi"
  !define /ifndef MANUPRODUCTKEY "Software\LettAi\LettAi"

  ; Migrate legacy `<= 0.7.0` custom install directories stored under
  ; `Software\lettai\LettAi` (before `bundle.publisher` was set to `"LettAi"`).
  ; Only run in non-interactive update/passive/silent modes so interactive GUI
  ; installs always honor the folder the user just chose on the Directory page.
  ${If} $UpdateMode = 1
  ${OrIf} $PassiveMode = 1
  ${OrIf} ${Silent}
    ReadRegStr $R8 SHCTX "${MANUPRODUCTKEY}" ""
    ${If} $R8 == ""
      ReadRegStr $R9 SHCTX "Software\lettai\${PRODUCTNAME}" ""
      ${If} $R9 != ""
      ${AndIf} ${FileExists} "$R9\*.*"
        StrCpy $INSTDIR "$R9"
        SetOutPath "$INSTDIR"
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !define /ifndef MAINBINARYNAME "lettai-desktop"
  !define /ifndef PRODUCTNAME "LettAi"

  ; Register LettAi as a selectable Default Programs email handler for `mailto:`
  ; under SHCTX (HKCU for currentUser installs) without touching the shared
  ; `Software\Classes\mailto` key.
  WriteRegStr SHCTX "Software\Classes\LettAi.mailto" "" "URL:MailTo Protocol"
  WriteRegStr SHCTX "Software\Classes\LettAi.mailto" "URL Protocol" ""
  WriteRegStr SHCTX "Software\Classes\LettAi.mailto\DefaultIcon" "" '"$INSTDIR\${MAINBINARYNAME}.exe",0'
  WriteRegStr SHCTX "Software\Classes\LettAi.mailto\shell\open\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'

  WriteRegStr SHCTX "Software\Clients\Mail\LettAi" "" "LettAi"
  WriteRegStr SHCTX "Software\Clients\Mail\LettAi\Capabilities" "ApplicationName" "LettAi"
  WriteRegStr SHCTX "Software\Clients\Mail\LettAi\Capabilities" "ApplicationDescription" "The local-first, AI-native email client"
  WriteRegStr SHCTX "Software\Clients\Mail\LettAi\Capabilities\URLAssociations" "mailto" "LettAi.mailto"

  WriteRegStr SHCTX "Software\RegisteredApplications" "LettAi" "Software\Clients\Mail\LettAi\Capabilities"

  ; Clean up the obsolete pre-0.7.1 publisher install-location key so future
  ; updates read only `${MANUPRODUCTKEY}`.
  DeleteRegKey SHCTX "Software\lettai\${PRODUCTNAME}"
  DeleteRegKey /ifempty SHCTX "Software\lettai"

  ; Refresh existing shortcuts so users whose install directory changed (for
  ; example across 0.7.0 -> 0.7.1+) do not keep launching an older binary.
  ; Guarded by `${FileExists}` so deleted shortcuts are never recreated.
  SetOutPath "$INSTDIR"
  !insertmacro _LettAiRefreshShortcutIfExists "$SMPROGRAMS\${PRODUCTNAME}.lnk"
  !ifdef STARTMENUFOLDER
    !if "${STARTMENUFOLDER}" != ""
      !insertmacro _LettAiRefreshShortcutIfExists "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk"
    !endif
  !endif
  !insertmacro _LettAiRefreshShortcutIfExists "$DESKTOP\${PRODUCTNAME}.lnk"

  ; Refresh existing login autostart entry (owned by `desktop/src/autostart/windows.rs`
  ; under HKCU) without touching `StartupApproved\Run`.
  ReadRegStr $R8 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "app.lettai.desktop.autostart"
  ${If} $R8 != ""
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "app.lettai.desktop.autostart" '"$INSTDIR\${MAINBINARYNAME}.exe" --lettai-autostart'
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  !define /ifndef PRODUCTNAME "LettAi"

  ; Remove only LettAi-owned keys; never delete the shared `Software\Classes\mailto`.
  DeleteRegValue SHCTX "Software\RegisteredApplications" "LettAi"
  DeleteRegKey SHCTX "Software\Clients\Mail\LettAi"
  DeleteRegKey SHCTX "Software\Classes\LettAi.mailto"
  DeleteRegKey SHCTX "Software\lettai\${PRODUCTNAME}"
  DeleteRegKey /ifempty SHCTX "Software\lettai"
!macroend

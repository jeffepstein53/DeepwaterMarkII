; Deepwater's NSIS installer hooks (tauri.windows.conf.json > bundle.windows.nsis.installerHooks).
;
; The installer installs for every user in Program Files\Deepwater (installMode perMachine), where the Qt app's installer
; (CPack, 2.5.0 and before) put it. A Qt Deepwater found there is uninstalled first, silently, as the Qt installer itself
; did with an older version (CPACK_NSIS_ENABLE_UNINSTALL_BEFORE_INSTALL): its Qt DLLs and plug-ins would otherwise stay
; beside the new app, and its Start menu folder and desktop link with them. The user's data (AppData) is not touched: the
; new app reads the same folder.

!macro NSIS_HOOK_PREINSTALL
  ${If} ${FileExists} "$INSTDIR\Qt6Core.dll"
  ${AndIf} ${FileExists} "$INSTDIR\Uninstall.exe"
    DetailPrint "Removing the previous Deepwater (Qt) from $INSTDIR"
    ; _?= runs the uninstaller in place and waits for it
    ExecWait '"$INSTDIR\Uninstall.exe" /S _?=$INSTDIR'
    Delete "$INSTDIR\Uninstall.exe"
  ${EndIf}
!macroend

; Uninstall: the background daemon's login item (crates/dw-daemon/src/service.rs, HKCU Run "DeepwaterDaemon") goes
; with the app; left there it pointed at the removed Deepwater.exe. Not on an update (/UPDATE): the new version keeps it.
!macro NSIS_HOOK_PREUNINSTALL
  ClearErrors
  ${GetOptions} $CMDLINE "/UPDATE" $R0
  ${If} ${Errors}
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "DeepwaterDaemon"
  ${EndIf}
  ClearErrors
!macroend

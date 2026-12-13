; Included by the installer Tauri generates (tauri.conf.json, bundle.windows.nsis.installerHooks).
;
; Shortcuts on an update. Prism Hub, and any installer run with /UPDATE, installs over a program it finds already there as an
; update, and Tauri's installer then keeps the shortcuts that exist but makes none. A program whose folder was there without
; any shortcut (a copy put there by hand, or one whose shortcuts were never made) would stay without a Start menu entry or a
; desktop icon, as Prism Codebook 0.1.1 did. So when neither shortcut exists after an update, both are made, as a first
; installation makes them. A shortcut the person removed while the other remains is not put back, and /NS still means no
; shortcuts. The same block is in each of the suite's Tauri installers.

!macro SUITE_SHORTCUTS_AFTER_UPDATE
  ${If} $UpdateMode = 1
  ${AndIf} $NoShortcutMode <> 1
  ${AndIfNot} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
  ${AndIfNot} ${FileExists} "$SMPROGRAMS\${PRODUCTNAME}.lnk"
  ${AndIfNot} ${FileExists} "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk"
    ; Tauri's own functions make the shortcuts, so they are the same as a first installation's. They make nothing in
    ; update mode, so it is set aside while they run.
    StrCpy $UpdateMode 0
    Call CreateOrUpdateStartMenuShortcut
    Call CreateOrUpdateDesktopShortcut
    StrCpy $UpdateMode 1
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro SUITE_SHORTCUTS_AFTER_UPDATE
!macroend

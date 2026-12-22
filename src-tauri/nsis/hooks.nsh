; Compatibility hook for in-app updates (especially when upgrading from v2.2.0/v2.2.1
; where the old process invokes NSIS right before exiting).
; Wait up to 10 seconds for the previous executable handle to be released before
; Tauri's CheckIfAppIsRunning runs Restart Manager.
!macro NSIS_HOOK_PREINSTALL
  ${If} $UpdateMode = 1
    ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
      StrCpy $R1 0
      wait_prev_exit_loop:
        ClearErrors
        FileOpen $R0 "$INSTDIR\${MAINBINARYNAME}.exe" a
        ${IfNot} ${Errors}
          FileClose $R0
          Goto wait_prev_exit_done
        ${EndIf}
        IntOp $R1 $R1 + 1
        ${If} $R1 < 20
          Sleep 500
          Goto wait_prev_exit_loop
        ${EndIf}
      wait_prev_exit_done:
    ${EndIf}
  ${EndIf}
!macroend

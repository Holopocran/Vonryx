!macro NSIS_HOOK_POSTINSTALL
  ; Garante o atalho no Menu Iniciar mesmo em auto-updates silenciosos (onde $UpdateMode = 1 pula shortcuts.nsh)
  ; Usa LogicLib (${IfNot} ${FileExists}) em vez de salto relativo porque SetLnkAppUserModelId expande varias instrucoes
  ${IfNot} ${FileExists} "$SMPROGRAMS\VONRYX.lnk"
    CreateShortcut "$SMPROGRAMS\VONRYX.lnk" "$INSTDIR\vonryx.exe" "" "$INSTDIR\vonryx.exe" 0
    !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\VONRYX.lnk"
  ${EndIf}
  ; Registra tarefa agendada elevada uma unica vez durante a instalacao (sem UAC futuro)
  nsExec::ExecToLog 'schtasks.exe /Create /TN "VONRYX" /TR "\"$INSTDIR\vonryx.exe\" --minimized" /SC ONLOGON /RL HIGHEST /F'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::ExecToLog 'schtasks.exe /Delete /TN "VONRYX" /F'
  nsExec::ExecToLog '"$INSTDIR\presentmon.exe" --terminate_existing_session --session_name VONRYX'
!macroend

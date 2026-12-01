!macro NSIS_HOOK_POSTINSTALL
  ; Registra tarefa agendada elevada uma unica vez durante a instalacao (sem UAC futuro)
  nsExec::ExecToLog 'schtasks.exe /Create /TN "VONRYX" /TR "\"$INSTDIR\vonryx.exe\" --minimized" /SC ONLOGON /RL HIGHEST /F'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::ExecToLog 'schtasks.exe /Delete /TN "VONRYX" /F'
  nsExec::ExecToLog '"$INSTDIR\presentmon.exe" --terminate_existing_session --session_name VONRYX'
!macroend

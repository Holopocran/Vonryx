!macro NSIS_HOOK_POSTINSTALL
  ; Garante o atalho no Menu Iniciar mesmo em atualizações (onde $UpdateMode = 1 pula shortcuts.nsh)
  ; Não cria tarefas agendadas elevadas (`schtasks /RL HIGHEST`), evitando falsos positivos de persistência no Defender
  ${IfNot} ${FileExists} "$SMPROGRAMS\VONRYX.lnk"
    CreateShortcut "$SMPROGRAMS\VONRYX.lnk" "$INSTDIR\vonryx.exe" "" "$INSTDIR\vonryx.exe" 0
    !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\VONRYX.lnk"
  ${EndIf}
  ; Concede permissão nativa ETW (grupo Performance Log Users / S-1-5-32-559) via Win32 NetLocalGroupAddMembers
  ; para que o PresentMon funcione sem pedir UAC repetido (zero PowerShell, zero schtasks)
  nsExec::ExecToLog '"$INSTDIR\vonryx.exe" --grant-etw-access'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "VONRYX"
  nsExec::ExecToLog '"$INSTDIR\presentmon.exe" --terminate_existing_session --session_name VONRYX'
!macroend

; Puts the folder of the command in the PATH of the user, and takes it out. The
; program does it, because NSIS cuts texts at 1024 characters: a PATH can be longer.

; The next terminals see the change without a new session.
!macro BENZAITEN_TELL_ENVIRONMENT
  SendMessage 0xffff 0x001A 0 "STR:Environment" /TIMEOUT=5000 ; WM_SETTINGCHANGE to all
!macroend

; Without the PATH, the application still works: a failure does not stop anything.
!macro BENZAITEN_CHANGE_PATH ARGUMENT
  Push $0
  nsExec::ExecToLog '"$INSTDIR\benzaiten-app.exe" ${ARGUMENT}'
  Pop $0
  ${If} $0 == 0
    !insertmacro BENZAITEN_TELL_ENVIRONMENT
  ${Else}
    DetailPrint "The PATH was not changed ($0)"
  ${EndIf}
  Pop $0
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro BENZAITEN_CHANGE_PATH --add-to-path
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; An update puts the command back at the same place.
  ${If} $UpdateMode <> 1
    !insertmacro BENZAITEN_CHANGE_PATH --remove-from-path
  ${EndIf}
!macroend

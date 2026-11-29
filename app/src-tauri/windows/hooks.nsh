; The Windows installer's hooks (Tauri's NSIS template includes this file): the install puts the app's folder, where
; tlmbench.exe is, on the user's PATH, and the uninstall takes it off again, as Help > Install command-line tool... does
; (app/src-tauri/src/install.rs). Only the user's own PATH (HKCU\Environment) changes; no password.
;
; NSIS reads at most 1024 characters into a variable: a PATH that long or longer is left as it is (writing it back would
; cut it short), and Help > Install command-line tool... still adds the folder.

!include "LogicLib.nsh"
!include "WordFunc.nsh"
!include "WinMessages.nsh"

!macro TLM_PATH op
  ClearErrors
  ReadRegStr $R0 HKCU "Environment" "Path"
  StrLen $R1 $R0
  ${If} $R1 < 1000
    ${If} $R0 == ""
      ${If} "${op}" == "+"
        WriteRegExpandStr HKCU "Environment" "Path" "$INSTDIR"
      ${EndIf}
    ${Else}
      ${WordAdd} "$R0" ";" "${op}$INSTDIR" $R2
      ${If} $R2 != $R0
        WriteRegExpandStr HKCU "Environment" "Path" "$R2"
      ${EndIf}
    ${EndIf}
    ; running programs (Explorer, so new terminals) read PATH again
    SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=5000
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro TLM_PATH "+"
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  !insertmacro TLM_PATH "-"
!macroend

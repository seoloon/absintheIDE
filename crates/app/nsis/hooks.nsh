; An update never keeps files of a server removed or changed since: the shipped servers are replaced as a whole.
; Only our platform folder: the user chooses the install folder, which may hold a `servers` of their own.
!macro NSIS_HOOK_PREINSTALL
  RMDir /r "$INSTDIR\servers\windows-x64"
!macroend

; ---- « Ouvrir avec Absinthe » -------------------------------------------------------------------
; Per user, only verbs: no file type is taken over. The choice is remembered in ABS_SETTINGS, so an update never
; adds back what was unchecked. Windows 11 shows these under « Afficher plus d'options ».
!define ABS_SETTINGS "Software\${MANUFACTURER}\${PRODUCTNAME}\Installer"
!define ABS_EXTENSIONS ".md .markdown .json .jsonc .toml .yaml .yml .xml .rs .ts .tsx .js .jsx .mjs .cjs .html .htm .css .scss .vue .svelte .py .go .java .c .h .cpp .hpp .cs .sql .slint .lua .sh .ps1 .txt .log .env .ini .conf"

!macro ABS_VERB KEY ARG
  ; The installer's language (1036: French).
  ${If} $LANGUAGE = 1036
    WriteRegStr HKCU "${KEY}\shell\${PRODUCTNAME}" "" "Ouvrir avec ${PRODUCTNAME}"
  ${Else}
    WriteRegStr HKCU "${KEY}\shell\${PRODUCTNAME}" "" "Open with ${PRODUCTNAME}"
  ${EndIf}
  WriteRegStr HKCU "${KEY}\shell\${PRODUCTNAME}" "Icon" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr HKCU "${KEY}\shell\${PRODUCTNAME}\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "${ARG}"'
!macroend

; Writes (or removes) the verbs on folders, folder backgrounds and every extension of the list.
!macro ABS_CONTEXT_MENU UN
Function ${UN}AbsContextMenu
  Pop $R0 ; "1" to add, anything else to remove
  ${If} $R0 == "1"
    !insertmacro ABS_VERB "Software\Classes\Directory" "%1"
    !insertmacro ABS_VERB "Software\Classes\Directory\Background" "%V"
  ${Else}
    DeleteRegKey HKCU "Software\Classes\Directory\shell\${PRODUCTNAME}"
    DeleteRegKey HKCU "Software\Classes\Directory\Background\shell\${PRODUCTNAME}"
  ${EndIf}
  StrCpy $R1 "${ABS_EXTENSIONS} "
  StrCpy $R2 ""
  abs_char:
    StrCpy $R3 $R1 1
    StrCpy $R1 $R1 "" 1
    StrCmp $R3 "" abs_done
    StrCmp $R3 " " abs_extension
    StrCpy $R2 "$R2$R3"
    Goto abs_char
  abs_extension:
    ${If} $R0 == "1"
      !insertmacro ABS_VERB "Software\Classes\SystemFileAssociations\$R2" "%1"
    ${Else}
      DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\$R2\shell\${PRODUCTNAME}"
    ${EndIf}
    StrCpy $R2 ""
    Goto abs_char
  abs_done:
FunctionEnd
!macroend

; The remembered choice, "1" when never made.
!macro ABS_CHOICE
  ReadRegStr $R4 HKCU "${ABS_SETTINGS}" "ContextMenu"
  ${If} $R4 == ""
    StrCpy $R4 "1"
  ${EndIf}
!macroend

; ---- absinthe:// links (« Install in Absinthe » on the website) ------------------------------------
; Per user. The IDE only shows the linked plugin's page of the signed catalogue: installing it is asked there.
!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "Software\Classes\absinthe" "" "URL:${PRODUCTNAME}"
  WriteRegStr HKCU "Software\Classes\absinthe" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\absinthe\DefaultIcon" "" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr HKCU "Software\Classes\absinthe\shell\open\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
  !insertmacro ABS_CHOICE
  Push $R4
  Call AbsContextMenu
!macroend

; The option, after the files are copied (the finish page only has room for « lancer » and « raccourci »).
!macro NSIS_HOOK_PREFINISHPAGE
  ; The desktop shortcut is offered, not chosen for the user.
  !define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
  Var AbsCheckbox
  !insertmacro ABS_CONTEXT_MENU ""
  !insertmacro ABS_CONTEXT_MENU "un."

  Function AbsOptionsShow
    ${If} $PassiveMode = 1
    ${OrIf} $UpdateMode = 1
      Abort
    ${EndIf}
    ${If} $LANGUAGE = 1036
      StrCpy $R6 "Intégration à l’Explorateur Windows"
      StrCpy $R7 "Ajouter « Ouvrir avec ${PRODUCTNAME} » au menu clic droit"
    ${Else}
      StrCpy $R6 "Windows Explorer integration"
      StrCpy $R7 "Add “Open with ${PRODUCTNAME}” to the right-click menu"
    ${EndIf}
    !insertmacro MUI_HEADER_TEXT "Options" "$R6"
    nsDialogs::Create 1018
    Pop $R5
    ${NSD_CreateCheckbox} 0 0 100% 12u "$R7"
    Pop $AbsCheckbox
    !insertmacro ABS_CHOICE
    ${If} $R4 == "1"
      ${NSD_Check} $AbsCheckbox
    ${EndIf}
    nsDialogs::Show
  FunctionEnd

  Function AbsOptionsLeave
    ${NSD_GetState} $AbsCheckbox $R4
    ${If} $R4 <> ${BST_CHECKED}
      StrCpy $R4 "0"
    ${EndIf}
    WriteRegStr HKCU "${ABS_SETTINGS}" "ContextMenu" "$R4"
    Push $R4
    Call AbsContextMenu
  FunctionEnd

  Page custom AbsOptionsShow AbsOptionsLeave
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  Push "0"
  Call un.AbsContextMenu
  ${If} $UpdateMode <> 1
    DeleteRegKey HKCU "${ABS_SETTINGS}"
    DeleteRegKey HKCU "Software\Classes\absinthe"
  ${EndIf}
!macroend

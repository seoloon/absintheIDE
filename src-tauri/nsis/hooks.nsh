; An update never keeps files of a server removed or changed since: the shipped servers are replaced as a whole.
; Only our platform folder: the user chooses the install folder, which may hold a `servers` of their own.
!macro NSIS_HOOK_PREINSTALL
  RMDir /r "$INSTDIR\servers\windows-x64"
!macroend

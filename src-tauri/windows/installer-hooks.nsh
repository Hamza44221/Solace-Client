Var SolacePreviousInstallDir

!macro NSIS_HOOK_PREINSTALL
  ; Tauri keys NSIS installations by product name. Reuse the old location
  ; when installing to the default location or directly over the old copy.
  ReadRegStr $SolacePreviousInstallDir SHCTX "${MANUKEY}\Solace" ""
  ReadRegStr $0 SHCTX "${WINDOWSUNINSTKEY}\Solace" "UninstallString"
  ReadRegStr $1 SHCTX "${UNINSTKEY}" "UninstallString"
  ${If} $1 == ""
  ${AndIf} $SolacePreviousInstallDir != ""
  ${AndIf} $0 == '$\"$SolacePreviousInstallDir\uninstall.exe$\"'
  ${AndIf} ${FileExists} "$SolacePreviousInstallDir\${MAINBINARYNAME}.exe"
    ${If} $CmdLineInstallDir == ""
    ${AndIf} $INSTDIR == "$LOCALAPPDATA\${PRODUCTNAME}"
      SetOutPath "$SolacePreviousInstallDir"
      StrCpy $INSTDIR $SolacePreviousInstallDir
    ${EndIf}
  ${Else}
    StrCpy $SolacePreviousInstallDir ""
  ${EndIf}
!macroend

!macro SolaceRenameShortcut FOLDER
  !insertmacro IsShortcutTarget "${FOLDER}\Solace.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
  Pop $0
  ${If} $0 = 1
    ${IfNot} ${FileExists} "${FOLDER}\${PRODUCTNAME}.lnk"
      Rename "${FOLDER}\Solace.lnk" "${FOLDER}\${PRODUCTNAME}.lnk"
    ${Else}
      !insertmacro IsShortcutTarget "${FOLDER}\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
      Pop $0
      ${If} $0 = 1
        Delete "${FOLDER}\Solace.lnk"
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; The replacement executable and uninstall registration now exist.
  ${If} $SolacePreviousInstallDir != ""
  ${AndIf} $INSTDIR == "$SolacePreviousInstallDir"
    !insertmacro SolaceRenameShortcut "$SMPROGRAMS"
    !insertmacro SolaceRenameShortcut "$DESKTOP"
    DeleteRegKey SHCTX "${WINDOWSUNINSTKEY}\Solace"
  ${EndIf}
!macroend

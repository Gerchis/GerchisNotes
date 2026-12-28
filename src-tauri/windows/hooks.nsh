; Hooks del instalador NSIS (tauri.conf.json: bundle.windows.nsis.installerHooks).
;
; Añaden la carpeta de la aplicación al PATH del usuario (HKCU\Environment, sin permisos de
; administrador) para que gnotes funcione en cualquier consola, y la quitan al desinstalar.
; Las consolas abiertas no ven el cambio hasta reabrirlas.
;
; gnotes.exe no se copia aquí: Tauri empaqueta y borra él solo los demás binarios del crate
; (src/bin), junto al principal.
;
; El PATH lo cambia gnotes-path.ps1 y no NSIS: las cadenas de NSIS se cortan a 1024 caracteres
; y un PATH más largo quedaría truncado al escribirlo. Un fallo no detiene la instalación;
; queda en el detalle del instalador.

!include WinMessages.nsh

!define GNOTES_HOOKS_DIR "${__FILEDIR__}"

!macro GNOTES_PATH ACTION
  InitPluginsDir
  File "/oname=$PLUGINSDIR\gnotes-path.ps1" "${GNOTES_HOOKS_DIR}\gnotes-path.ps1"
  ; "\." evita que una barra final escape las comillas; el script normaliza la ruta.
  nsExec::ExecToLog '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\gnotes-path.ps1" ${ACTION} "$INSTDIR\."'
  Pop $0
  DetailPrint "PATH ${ACTION} $INSTDIR: $0"
  ; Avisa a los programas abiertos (el Explorador, sobre todo) de que el entorno ha cambiado.
  SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=5000
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro GNOTES_PATH add
!macroend

; Después de desinstalar y no antes: si la aplicación está abierta y se cancela, el PATH
; sigue como estaba. Al actualizar (/UPDATE) la carpeta se queda en el PATH.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    !insertmacro GNOTES_PATH remove
  ${EndIf}
!macroend

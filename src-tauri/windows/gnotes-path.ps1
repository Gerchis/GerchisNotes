# Añade (add) o quita (remove) una carpeta del PATH del usuario. Lo usa el instalador
# (hooks.nsh) con la carpeta de la aplicación, para que `gnotes` funcione en cualquier consola.
#
# - Lee y escribe el registro sin expandir las variables (%USERPROFILE%...) y conserva el tipo
#   del valor. [Environment]::SetEnvironmentVariable las expandiría y las dejaría fijas.
# - Solo toca la entrada de esa carpeta: las demás se quedan como estaban y en su orden.
# - Añadir dos veces no la repite; quitar la última entrada borra el valor, como estaba.
#
# Uso: powershell -NoProfile -ExecutionPolicy Bypass -File gnotes-path.ps1 add|remove <carpeta>
param(
    [Parameter(Mandatory)] [ValidateSet('add', 'remove')] [string]$Action,
    [Parameter(Mandatory)] [string]$Dir
)
$ErrorActionPreference = 'Stop'
$dir = [IO.Path]::GetFullPath($Dir).TrimEnd('\')
$key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
try {
    $exists = $null -ne $key.GetValue('Path')
    $current = $key.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    $kind = if ($exists) { $key.GetValueKind('Path') } else { [Microsoft.Win32.RegistryValueKind]::ExpandString }
    $parts = @($current -split ';' | Where-Object { $_ -ne '' })
    # Una entrada es la carpeta aunque lleve variables, otra barra al final u otras mayúsculas.
    $others = @($parts | Where-Object { [Environment]::ExpandEnvironmentVariables($_).TrimEnd('\') -ine $dir })
    if ($Action -eq 'add') {
        if ($others.Count -eq $parts.Count) {
            $key.SetValue('Path', (@($parts) + $dir) -join ';', $kind)
        }
    } elseif ($others.Count -ne $parts.Count) {
        if ($others.Count -eq 0) {
            $key.DeleteValue('Path')
        } else {
            $key.SetValue('Path', $others -join ';', $kind)
        }
    }
} finally {
    $key.Close()
}

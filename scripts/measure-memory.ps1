# Memoria de Gerchis' Notes: el proceso de la aplicación y los de WebView2 que cuelgan de él.
# Uso: powershell -File scripts/measure-memory.ps1 [-Samples 10] [-Interval 1]
# "Privado" es la columna "Memoria" del Administrador de tareas (conjunto de trabajo privado).
param(
    [int]$Samples = 1,
    [int]$Interval = 1,
    # GerchisNotes.exe es el instalado y el de la build de release (mainBinaryName); notas-diarias.exe, el del crate.
    [string[]]$Name = @('GerchisNotes.exe', 'notas-diarias.exe')
)

function Get-AppTree {
    $procs = Get-CimInstance Win32_Process
    $ids = @($procs | Where-Object { $Name -contains $_.Name } | ForEach-Object { $_.ProcessId })
    $i = 0
    while ($i -lt $ids.Count) {
        $parent = $ids[$i]
        $ids += @($procs | Where-Object ParentProcessId -eq $parent | ForEach-Object { $_.ProcessId })
        $i++
    }
    # Un proceso sin hijos no añade nada; sin el @() de arriba añadiría $null y el bucle no acabaría.
    $ids
}

$ids = Get-AppTree
if ($ids.Count -eq 0) { Write-Error "$($Name -join ' / ') no está en marcha"; exit 1 }

$totals = @()
for ($s = 1; $s -le $Samples; $s++) {
    # Win32_PerfFormattedData no depende del idioma de Windows, a diferencia de Get-Counter.
    $perf = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process |
        Where-Object { $ids -contains $_.IDProcess }
    $total = ($perf | Measure-Object WorkingSetPrivate -Sum).Sum / 1MB
    $totals += $total
    if ($s -eq 1) {
        $perf | Sort-Object WorkingSetPrivate -Descending |
            Select-Object Name, IDProcess, @{ n = 'Privado (MB)'; e = { [math]::Round($_.WorkingSetPrivate / 1MB, 1) } } |
            Format-Table -AutoSize | Out-String | Write-Host
    }
    Write-Host ('{0:HH:mm:ss}  total privado: {1:N1} MB' -f (Get-Date), $total)
    if ($s -lt $Samples) { Start-Sleep -Seconds $Interval }
}
if ($Samples -gt 1) {
    $m = $totals | Measure-Object -Minimum -Maximum -Average
    Write-Host ('mínimo {0:N1} MB, media {1:N1} MB, máximo {2:N1} MB' -f $m.Minimum, $m.Average, $m.Maximum)
}

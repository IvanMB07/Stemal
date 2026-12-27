<#
.SYNOPSIS
  Vuelta atrás al Stemal de Python.

.DESCRIPTION
  Detiene SOLO el stemal.exe de la carpeta de instalación, quita el arranque
  de la versión Rust (Run\StemalRust) y restaura el arranque del Python al
  estado que tenía antes de instalar (install-state.json). Por defecto no borra
  ningún fichero. -StartPython lo arranca con el comando de su clave Run.
  -RemoveFiles borra solo stemal.exe, llama\ e install-state.json (nunca
  models\ ni settings.json).
#>
[CmdletBinding()]
param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'Programs\Stemal'),
    [switch]$StartPython,
    [switch]$RemoveFiles
)
Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'

$RunKey      = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$ApprovedKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
$PythonValue = 'Stemal'
$RustValue   = 'StemalRust'
$exe   = Join-Path $InstallDir 'stemal.exe'
$state = Join-Path $InstallDir 'install-state.json'

function Step([string]$m) { Write-Host "==> $m" }

# 1. Parar la versión Rust (y con ella su llama-server, que cuelga de un Job).
$procs = @(Get-Process -Name stemal -ErrorAction SilentlyContinue | Where-Object {
    try { $_.Path -eq $exe } catch { $false } })
foreach ($p in $procs) {
    Step "Cerrando stemal.exe (PID $($p.Id))"
    Stop-Process -Id $p.Id -Force
    [void]$p.WaitForExit(10000)
}

# 2. Quitar el arranque de la versión Rust
Remove-ItemProperty -Path $RunKey -Name $RustValue -ErrorAction SilentlyContinue
if (Test-Path $ApprovedKey) {
    Remove-ItemProperty -Path $ApprovedKey -Name $RustValue -ErrorAction SilentlyContinue
}
Step 'Arranque de la versión Rust eliminado'

# 3. Restaurar el arranque del Python
if (Test-Path $state) {
    $s = Get-Content $state -Raw | ConvertFrom-Json
    if ($s.pythonStartupApprovedOriginal) {
        $bytes = [Convert]::FromBase64String($s.pythonStartupApprovedOriginal)
        New-ItemProperty -Path $ApprovedKey -Name $PythonValue -PropertyType Binary -Value $bytes -Force | Out-Null
        Step 'Arranque del Python restaurado a su estado original'
    } elseif (Test-Path $ApprovedKey) {
        Remove-ItemProperty -Path $ApprovedKey -Name $PythonValue -ErrorAction SilentlyContinue
        Step 'Arranque del Python reactivado (no había marca previa)'
    }
} else {
    Write-Warning 'No hay install-state.json: no sé qué estado tenía el arranque del Python. Se deja como está.'
}

# 4. Arrancar el Python
if ($StartPython) {
    $cmd = $null
    try { $cmd = (Get-ItemProperty -Path $RunKey -Name $PythonValue -ErrorAction Stop).$PythonValue } catch { }
    if ($cmd) {
        Step 'Iniciando el Stemal de Python'
        Start-Process -FilePath 'cmd.exe' -ArgumentList '/c', ('start "" ' + $cmd) -WindowStyle Hidden
    } else {
        Write-Warning 'No encuentro la clave Run "Stemal" del Python: inícialo a mano (python run_stemal.py).'
    }
}

# 5. Limpieza opcional
if ($RemoveFiles) {
    foreach ($item in @($exe, (Join-Path $InstallDir 'llama'), $state)) {
        if (Test-Path $item) { Remove-Item $item -Recurse -Force; Step "Borrado $item" }
    }
    Write-Host 'models\ y settings.json no se tocan.'
}
Write-Host 'Hecho.'

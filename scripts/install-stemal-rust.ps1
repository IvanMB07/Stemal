<#
.SYNOPSIS
  Instala Stemal (Rust) en %LOCALAPPDATA%\Programs\Stemal, idempotente.

.DESCRIPTION
  1. Compila en release (cargo build --release -p stemal) salvo -SkipBuild.
  2. Instala llama-server (build Vulkan fijada b13710) en <instalación>\llama\,
     verificando el SHA256 al descargar. Si ya está instalada esa build
     (marca llama\.build-sha256), no se vuelve a descargar. El residente NO
     verifica nada al arrancar.
  3. Copia stemal.exe (detiene antes SOLO el stemal.exe de esta carpeta).
  4. Desactiva el arranque del Python sin borrarlo (StartupApproved\Run) y
     guarda el estado original en install-state.json para poder revertirlo.
  5. Registra el arranque con Windows de la versión Rust (Run\StemalRust).
  6. Arranca Stemal, salvo que el Python siga en marcha (comparten atajo).

  No toca settings.json (los ajustes y el atajo Ctrl+Alt+A se comparten con el
  Python), ni models\, ni ningún fichero del Python.
#>
[CmdletBinding()]
param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'Programs\Stemal'),
    [switch]$SkipBuild,
    [switch]$NoAutostart,
    [switch]$KeepPythonStartup,
    [switch]$NoStart
)
Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'

# Build de llama.cpp fijada. El SHA256 es el del activo de la release (el mismo
# que usa scripts/spike-inferencia.ps1).
$LlamaBuild = 'b13710'
$LlamaZip   = "llama-$LlamaBuild-bin-win-vulkan-x64.zip"
$LlamaUrl   = "https://github.com/ggml-org/llama.cpp/releases/download/$LlamaBuild/$LlamaZip"
$LlamaSha   = '0fc304dd213c509effb10065311497023d1e708f69e0a7aee3a666812d4fd0e4'

$RunKey      = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$ApprovedKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
$PythonValue = 'Stemal'
$RustValue   = 'StemalRust'

$repo     = Split-Path -Parent $PSScriptRoot
$exeDst   = Join-Path $InstallDir 'stemal.exe'
$llamaDir = Join-Path $InstallDir 'llama'
$marker   = Join-Path $llamaDir '.build-sha256'
$state    = Join-Path $InstallDir 'install-state.json'

function Step([string]$m) { Write-Host "==> $m" }

function Stop-StemalAt([string]$exePath) {
    # Solo procesos cuyo ejecutable es exactamente este.
    $procs = @(Get-Process -Name stemal -ErrorAction SilentlyContinue | Where-Object {
        try { $_.Path -eq $exePath } catch { $false } })
    foreach ($p in $procs) {
        Step "Cerrando stemal.exe (PID $($p.Id))"
        Stop-Process -Id $p.Id -Force
        [void]$p.WaitForExit(10000)
    }
}

function Test-PythonRunning {
    # El Python guarda este mutex mientras corre (stemal/instance.py).
    try {
        $m = [System.Threading.Mutex]::OpenExisting('Local\Stemal.SingleInstance')
        $m.Dispose()
        return $true
    } catch [System.Threading.WaitHandleCannotBeOpenedException] {
        return $false
    } catch [System.UnauthorizedAccessException] {
        return $true
    }
}

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null

# 1. Compilar
$exeSrc = Join-Path $repo 'target\release\stemal.exe'
if (-not $SkipBuild) {
    Step 'Compilando (cargo build --release -p stemal)'
    Push-Location $repo
    try {
        & cargo build --release -p stemal
        if ($LASTEXITCODE -ne 0) { throw "cargo build falló (código $LASTEXITCODE)" }
    } finally { Pop-Location }
}
if (-not (Test-Path $exeSrc)) { throw "No existe $exeSrc (¿compilaste?)" }

# 2. llama-server fijado y verificado
$haveLlama = (Test-Path (Join-Path $llamaDir 'llama-server.exe')) -and
             (Test-Path $marker) -and
             ((Get-Content $marker -Raw).Trim() -eq $LlamaSha)
if ($haveLlama) {
    Step "llama-server $LlamaBuild ya instalado (SHA256 de la instalación coincide)"
} else {
    $zip = Join-Path $env:TEMP $LlamaZip
    Step "Descargando $LlamaZip"
    Invoke-WebRequest -Uri $LlamaUrl -OutFile $zip -UseBasicParsing
    $hash = (Get-FileHash -Path $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($hash -ne $LlamaSha) {
        Remove-Item $zip -Force
        throw "SHA256 de la descarga no coincide.`n  esperado: $LlamaSha`n  obtenido: $hash"
    }
    Step 'SHA256 verificado'
    $staging = Join-Path $InstallDir 'llama.staging'
    if (Test-Path $staging) { Remove-Item $staging -Recurse -Force }
    Expand-Archive -Path $zip -DestinationPath $staging -Force
    # Algunas builds traen una carpeta intermedia.
    $found = Get-ChildItem -Path $staging -Filter 'llama-server.exe' -Recurse | Select-Object -First 1
    if (-not $found) { throw 'El zip no contiene llama-server.exe' }
    Stop-StemalAt $exeDst  # el exe de llama\ podría estar en uso por el hijo
    if (Test-Path $llamaDir) {
        $backup = "$llamaDir.previous-$(Get-Date -Format 'yyyyMMddHHmmss')"
        Rename-Item -Path $llamaDir -NewName (Split-Path -Leaf $backup)
        Step "Instalación anterior de llama conservada en $backup"
    }
    Move-Item -Path $found.DirectoryName -Destination $llamaDir
    Set-Content -Path $marker -Value $LlamaSha -Encoding ASCII
    if (Test-Path $staging) { Remove-Item $staging -Recurse -Force }
    Remove-Item $zip -Force -ErrorAction SilentlyContinue
}

# 3. Binario
Stop-StemalAt $exeDst
Step "Copiando stemal.exe a $InstallDir"
Copy-Item -Path $exeSrc -Destination "$exeDst.new" -Force
Move-Item -Path "$exeDst.new" -Destination $exeDst -Force

# 4. Desactivar (sin borrar) el arranque del Python y guardar el estado original
$pythonCmd = $null
try { $pythonCmd = (Get-ItemProperty -Path $RunKey -Name $PythonValue -ErrorAction Stop).$PythonValue } catch { }
if (-not $KeepPythonStartup -and $pythonCmd) {
    if (-not (Test-Path $state)) {
        $orig = $null
        try { $orig = (Get-ItemProperty -Path $ApprovedKey -Name $PythonValue -ErrorAction Stop).$PythonValue } catch { }
        $obj = [ordered]@{
            savedAt                      = (Get-Date).ToString('o')
            pythonRunCommand             = $pythonCmd
            pythonStartupApprovedOriginal = if ($orig) { [Convert]::ToBase64String([byte[]]$orig) } else { $null }
        }
        $obj | ConvertTo-Json | Set-Content -Path $state -Encoding UTF8
        Step "Estado original del arranque del Python guardado en $state"
    }
    if (-not (Test-Path $ApprovedKey)) { New-Item -Path $ApprovedKey -Force | Out-Null }
    # 03 00 00 00 + FILETIME = "desactivado" (lo mismo que hace el Administrador de tareas).
    $disabled = [byte[]](@(3,0,0,0) + [BitConverter]::GetBytes([DateTime]::UtcNow.ToFileTimeUtc()))
    New-ItemProperty -Path $ApprovedKey -Name $PythonValue -PropertyType Binary -Value $disabled -Force | Out-Null
    Step 'Arranque del Python desactivado (su clave Run no se ha borrado)'
} elseif (-not $pythonCmd) {
    Step 'El Python no tenía arranque con Windows: nada que desactivar'
}

# 5. Arranque de la versión Rust
if (-not $NoAutostart) {
    New-ItemProperty -Path $RunKey -Name $RustValue -PropertyType String -Value ('"' + $exeDst + '"') -Force | Out-Null
    if (Test-Path $ApprovedKey) {
        Remove-ItemProperty -Path $ApprovedKey -Name $RustValue -ErrorAction SilentlyContinue
    }
    Step 'Arranque con Windows registrado (Run\StemalRust)'
}

# 6. Arrancar
if (-not $NoStart) {
    if (Test-PythonRunning) {
        Write-Warning 'El Stemal de Python sigue en marcha y usa el mismo atajo. Ciérralo (icono de la bandeja -> Salir) y ejecuta:'
        Write-Warning "  Start-Process '$exeDst'"
    } else {
        Start-Process -FilePath $exeDst -WorkingDirectory $InstallDir
        Step 'Stemal (Rust) iniciado'
    }
}

Write-Host ''
Write-Host "Listo. Instalación: $InstallDir"
Write-Host 'Volver al Python: scripts\rollback-stemal-python.ps1 -StartPython'

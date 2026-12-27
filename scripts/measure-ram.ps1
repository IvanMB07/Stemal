<#
.SYNOPSIS
  Mide la RAM de Stemal en reposo, tras una corrección y tras 10 min de inactividad.

.DESCRIPTION
  -Target Rust   (por defecto): proceso stemal.exe y su hijo llama-server.exe.
  -Target Python: el proceso python/pythonw que ejecuta run_stemal.py.
  Mide Working Set y Memoria privada. Procedimiento:
    A) reposo inicial; B) haces UNA corrección y pulsas Intro; C) espera
    IdleMinutes (por defecto 11) con muestreo cada 30 s, anotando cuándo
    desaparece llama-server; D) muestra final.
  Escribe ram-<target>.json y ram-<target>.csv en -OutDir y, si existen los
  dos JSON, imprime la comparación.
#>
[CmdletBinding()]
param(
    [ValidateSet('Rust', 'Python')][string]$Target = 'Rust',
    [int]$IdleMinutes = 11,
    [int]$SampleSeconds = 30,
    [string]$OutDir = (Join-Path $PSScriptRoot '..\measurements')
)
Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

function Find-Main {
    if ($Target -eq 'Rust') {
        return @(Get-Process -Name stemal -ErrorAction SilentlyContinue) | Select-Object -First 1
    }
    $cands = Get-CimInstance Win32_Process |
        Where-Object { $_.Name -match '^pythonw?\.exe$' -and $_.CommandLine -match 'run_stemal|stemal' }
    $first = @($cands) | Select-Object -First 1
    if ($first) { return Get-Process -Id $first.ProcessId -ErrorAction SilentlyContinue }
    return $null
}

function Mb([double]$bytes) { [math]::Round($bytes / 1MB, 1) }

function Sample([string]$phase) {
    $main = Find-Main
    if (-not $main) { throw "No encuentro el proceso de Stemal ($Target). ¿Está en marcha?" }
    $main.Refresh()
    $child = @(Get-Process -Name llama-server -ErrorAction SilentlyContinue)
    $childWs = 0; $childPriv = 0
    foreach ($c in $child) { $childWs += $c.WorkingSet64; $childPriv += $c.PrivateMemorySize64 }
    [pscustomobject][ordered]@{
        phase        = $phase
        time         = (Get-Date).ToString('s')
        pid          = $main.Id
        wsMB         = Mb $main.WorkingSet64
        privateMB    = Mb $main.PrivateMemorySize64
        serverCount  = $child.Count
        serverWsMB   = Mb $childWs
        serverPrivMB = Mb $childPriv
    }
}

$rows = New-Object System.Collections.Generic.List[object]

$a = Sample 'A reposo inicial'
$rows.Add($a)
$a | Format-List | Out-String | Write-Host
Read-Host 'Haz UNA corrección (selecciona texto, Ctrl+Alt+A), espera a que termine y pulsa Intro'
$b = Sample 'B tras una corrección'
$rows.Add($b)
$b | Format-List | Out-String | Write-Host

$t0 = Get-Date
$serverGoneAtMin = $null
Write-Host "Esperando $IdleMinutes min sin usar Stemal (muestreo cada $SampleSeconds s)..."
while (((Get-Date) - $t0).TotalMinutes -lt $IdleMinutes) {
    Start-Sleep -Seconds $SampleSeconds
    $s = Sample 'C espera'
    $rows.Add($s)
    if ($null -eq $serverGoneAtMin -and $s.serverCount -eq 0 -and $b.serverCount -gt 0) {
        $serverGoneAtMin = [math]::Round(((Get-Date) - $t0).TotalMinutes, 1)
        Write-Host "llama-server desapareció a los $serverGoneAtMin min"
    }
}
$d = Sample 'D tras inactividad'
$rows.Add($d)
$d | Format-List | Out-String | Write-Host

$rows | Export-Csv -Path (Join-Path $OutDir "ram-$($Target.ToLower()).csv") -NoTypeInformation -Encoding UTF8
$summary = [ordered]@{
    target                 = $Target
    idleInitialWsMB        = $a.wsMB
    idleInitialPrivateMB   = $a.privateMB
    afterCorrectionWsMB    = $b.wsMB
    afterCorrectionServerWsMB = $b.serverWsMB
    afterIdleWsMB          = $d.wsMB
    afterIdlePrivateMB     = $d.privateMB
    afterIdleServerCount   = $d.serverCount
    serverGoneAtMinutes    = $serverGoneAtMin
    totalAfterIdleWsMB     = [math]::Round($d.wsMB + $d.serverWsMB, 1)
}
$summary | ConvertTo-Json | Set-Content -Path (Join-Path $OutDir "ram-$($Target.ToLower()).json") -Encoding UTF8
$summary | ConvertTo-Json | Write-Host

$rj = Join-Path $OutDir 'ram-rust.json'; $pj = Join-Path $OutDir 'ram-python.json'
if ((Test-Path $rj) -and (Test-Path $pj)) {
    $r = Get-Content $rj -Raw | ConvertFrom-Json
    $p = Get-Content $pj -Raw | ConvertFrom-Json
    Write-Host ''
    Write-Host ('Tras inactividad: Rust {0} MB (+servidor {1}) frente a Python {2} MB (+servidor {3})' -f `
        $r.afterIdleWsMB, $r.totalAfterIdleWsMB, $p.afterIdleWsMB, $p.totalAfterIdleWsMB)
}

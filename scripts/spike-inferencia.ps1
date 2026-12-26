# Spike F1: llama-server oficial (Vulkan) con el GGUF de Stemal.
# Descarga una build fijada de llama.cpp, verifica su SHA256, lista los
# dispositivos Vulkan, arranca el servidor en loopback con clave aleatoria,
# mide el tiempo hasta /health y una corrección de prueba, y lo cierra.
param(
    [string]$Model = "$env:LOCALAPPDATA\Programs\Stemal\models\gemma-4-E2B-it-UD-Q4_K_XL.gguf",
    [int]$Port = 9931,
    [int]$Ctx = 4096
)
$ErrorActionPreference = "Stop"

$build = "b13710"
$zipName = "llama-$build-bin-win-vulkan-x64.zip"
$url = "https://github.com/ggml-org/llama.cpp/releases/download/$build/$zipName"
$sha256 = "0fc304dd213c509effb10065311497023d1e708f69e0a7aee3a666812d4fd0e4"
$dir = Join-Path $env:LOCALAPPDATA "Stemal-spike\$build"
$zip = Join-Path $env:TEMP $zipName

if (-not (Test-Path $Model)) { throw "No se encuentra el modelo: $Model" }

if (-not (Test-Path (Join-Path $dir "llama-server.exe"))) {
    Write-Host "Descargando $zipName..."
    Invoke-WebRequest -Uri $url -OutFile $zip
    $hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
    if ($hash -ne $sha256) { throw "SHA256 no coincide: $hash" }
    Write-Host "SHA256 verificado."
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    Expand-Archive -Path $zip -DestinationPath $dir -Force
}

$server = Join-Path $dir "llama-server.exe"
Write-Host "`nDispositivos Vulkan detectados:"
& $server --list-devices

$apiKey = [guid]::NewGuid().ToString("N")
$args = @("-m", $Model, "-ngl", "99", "-np", "1", "--device", "Vulkan1", "-c", "$Ctx",
    "--host", "127.0.0.1", "--port", "$Port",
    "--api-key", $apiKey, "--no-webui")
Write-Host "`nArrancando llama-server (build $build, Vulkan, -ngl 99, ctx $Ctx)..."
$sw = [System.Diagnostics.Stopwatch]::StartNew()
$proc = Start-Process -FilePath $server -ArgumentList $args -PassThru -WindowStyle Hidden
try {
    $ready = $false
    while ($sw.Elapsed.TotalSeconds -lt 180) {
        try {
            $r = Invoke-WebRequest -Uri "http://127.0.0.1:$Port/health" -TimeoutSec 2 -UseBasicParsing
            if ($r.StatusCode -eq 200) { $ready = $true; break }
        }
        catch { Start-Sleep -Milliseconds 200 }
    }
    if (-not $ready) { throw "El servidor no respondió a /health en 180 s." }
    Write-Host ("Tiempo hasta /health OK: {0:N2} s" -f $sw.Elapsed.TotalSeconds)

    $body = @{
        model       = "stemal"
        temperature = 0.0
        messages    = @(
            @{ role = "system"; content = "Eres un corrector ortográfico en español de España. Corrige solo errores ortográficos claros y devuelve únicamente el texto corregido, sin explicaciones." },
            @{ role = "user"; content = "CONTENT_BEGIN`nAyer estube estudiando para el examen de informatica y despues fui a casa.`nCONTENT_END" }
        )
    } | ConvertTo-Json -Depth 5
    $headers = @{ Authorization = "Bearer $apiKey" }
    $sw2 = [System.Diagnostics.Stopwatch]::StartNew()
    $resp = Invoke-RestMethod -Uri "http://127.0.0.1:$Port/v1/chat/completions" -Method Post `
        -Headers $headers -ContentType "application/json" -Body $body
    $sw2.Stop()
    Write-Host ("Primera corrección: {0:N2} s" -f $sw2.Elapsed.TotalSeconds)
    Write-Host "Respuesta: $($resp.choices[0].message.content)"

    $sw3 = [System.Diagnostics.Stopwatch]::StartNew()
    $resp2 = Invoke-RestMethod -Uri "http://127.0.0.1:$Port/v1/chat/completions" -Method Post `
        -Headers $headers -ContentType "application/json" -Body $body
    $sw3.Stop()
    Write-Host ("Segunda corrección (caliente): {0:N2} s" -f $sw3.Elapsed.TotalSeconds)

    $mem = (Get-Process -Id $proc.Id).WorkingSet64 / 1MB
    Write-Host ("RAM del servidor con el modelo cargado: {0:N0} MB" -f $mem)
}
finally {
    if ($proc -and -not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
    Write-Host "Servidor cerrado."
}

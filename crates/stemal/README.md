# stemal (residente Win32)

Binario residente de Stemal para Windows: atajo global, bandeja del sistema,
flujo de portapapeles (Ctrl+C → corregir → Ctrl+V → restaurar) y cliente del
sidecar `llama-server` detrás del trait `Inferencer` de `stemal-core`.

Estado: en uso diario desde el 27 de diciembre de 2026. 112 tests en verde en
Windows y en CI; RAM en reposo medida en 13,4 MB; corrección en caliente en
~314–339 ms en una RTX 4060 Laptop.

## Contenido y estructura

Puro (compila y se prueba en cualquier sistema):

| Módulo | Qué hace |
|---|---|
| `hotkey` | Parseo del atajo y conversión al control `msctls_hotkey32` |
| `config` | `%APPDATA%\Stemal\settings.json`, conserva claves desconocidas, copia `.corrupt` antes de sobrescribir un fichero ilegible |
| `diagnostics` | `%LOCALAPPDATA%\Stemal\diagnostics.log`, rotación manual a 512 KiB |
| `flow` | Máquina de estados del portapapeles sobre el trait `Desktop`, con tests sobre escritorio simulado |
| `http` | Cliente HTTP del sidecar (`ureq`), cuerpo de la petición, espera de disponibilidad |
| `sidecar_cfg` | Argumentos de `llama-server`, elección de GPU dedicada por nombre, búsqueda del exe, plazo de inactividad |
| `icon` / `icon_data` | Icono propio carbón/naranja embebido (fuente en `assets/stemal.svg`) |
| `wstr` | UTF-16 ↔ `String`, copia a búferes fijos |
| `debug_inferencer` | Inferencia falsa para probar el portapapeles sin modelo |

Solo Windows (`#[cfg(windows)] mod win`): `clipboard`, `desktop`, `registry`
(clave Run), `sidecar` (Job object + proceso hijo), `worker`, `dialog`
(atajo y selector de modelo), `app` (ventana oculta, bandeja, menú, bucle de
mensajes). `build.rs` incrusta el icono como recurso del ejecutable.

## Compilar y probar

```powershell
cargo build --release -p stemal   # target\release\stemal.exe
cargo test -p stemal              # 125 tests
```

Instalación completa (sidecar verificado, arranque con Windows):
`scripts\install-stemal-rust.ps1` desde la raíz del repo.

## Decisiones

- Portapapeles como vía única de captura e inserción. El contenido anterior
  (texto, imagen, archivos, HTML, RTF...) se conserva copiando sus formatos
  con memoria global y se restaura tal cual, con un techo de 128 MiB; solo
  aborta sin tocar nada ante formatos especiales no conservables sin riesgo
  (p. ej. archivos virtuales) o contenidos demasiado grandes.
- Terminales con Ctrl+Shift+C/V y Shift+Insert en PuTTY; el terminal integrado
  de VS Code/JetBrains se trata como editor.
- Sidecar lanzado al pulsar el atajo, apagado tras 10 minutos de inactividad,
  solo loopback con clave aleatoria por lanzamiento.
- Sin async: bucle Win32, un hilo de trabajo y `std::process::Command`.

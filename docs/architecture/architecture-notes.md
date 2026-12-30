# Stemal — Notas de arquitectura

Estado: vigente desde la migración a Rust (diciembre de 2026). Sustituye a las notas preliminares de la etapa Python/UI Automation.

## Flujo

`Global Hotkey → Clipboard Capture → Strict Spanish Spelling Correction → Paste → Restore Clipboard`

## Componentes

1. **Residente Win32** (`crates/stemal`): ventana oculta, bucle de mensajes, atajo global, bandeja con menú nativo, icono propio y mutex de instancia única. Sin async: un hilo de interfaz y un hilo de trabajo.
2. **Flujo de portapapeles** (`flow` sobre el trait `Desktop`): máquina de estados pura y testeable con escritorio simulado. Fija la ventana destino, espera a que se suelten los modificadores, comprueba identidad de ventana y secuencia del portapapeles, y restaura solo si el contenido sigue siendo el propio. El contenido anterior se conserva copiando sus formatos con memoria global (clasificación pura en `clipboard_formats`, techo de 128 MiB) y se restaura tal cual; los formatos especiales no conservables abortan antes de enviar teclas.
3. **Núcleo de corrección** (`crates/stemal-core`): pipeline puro sin E/S tras el trait `Inferencer`. Enmascara protegidos (URLs, correos, rutas, código), trocea en fragmentos de hasta 120 palabras, envuelve con delimitadores y valida palabra a palabra que solo haya sustituciones ortográficas seguras.
4. **Sidecar de inferencia**: `llama-server` oficial precompilado (Vulkan, versión y SHA256 fijados), lanzado en el instante del atajo para solapar carga y captura, en un Job object con `KILL_ON_JOB_CLOSE`. Escucha solo en 127.0.0.1 con puerto efímero y clave aleatoria; la identidad se verifica antes de enviar texto. Se apaga tras 10 minutos de inactividad para que el modelo no cueste RAM en reposo.
5. **Configuración**: mismo fichero y formato que la versión Python (`%APPDATA%\Stemal\settings.json`), claves desconocidas conservadas.
6. **Diagnósticos**: log local con rotación por tamaño, metadatos de etapas y errores, nunca texto del usuario.

## Restricciones

- Windows exclusivamente.
- Procesamiento local; el texto no sale del equipo.
- Sin almacenamiento del texto, historial, cuentas, sincronización ni telemetría.
- Sin avisos de éxito; errores discretos.
- Dependencias mínimas: `windows`, `serde_json`, `ureq` sin TLS en el residente; `regex` en el núcleo.

## Decisiones relevantes

- **Portapapeles como vía única**: UI Automation no funcionaba de forma fiable en las aplicaciones de uso real; el portapapeles sí. Decisión del usuario, cerrada.
- **Proceso separado para inferencia**: descargar el modelo dentro del mismo proceso no garantiza devolver la memoria; matar el sidecar sí. El residente en reposo queda en ~13 MB.
- **Vulkan antes que CUDA**: build oficial precompilada, GPU dedicada elegida por nombre para no caer en la integrada.
- **`enable_thinking=false` obligatorio**: sin ello el modelo razona y la corrección pasa de ~0,4 s a ~5 s.
- **Constantes, no ajustes**: timeout de inactividad y tamaño de fragmento son constantes del código.

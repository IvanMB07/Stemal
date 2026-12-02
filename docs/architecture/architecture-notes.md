# Stemal — Notas iniciales de arquitectura

Estado: preliminar. No constituye todavía una arquitectura aprobada.

## Flujo objetivo

`Global Hotkey → Direct Selection Capture → Strict Spanish Spelling Correction → Replace Selection`

## Responsabilidades previstas

1. **Hotkey Manager:** registrar y gestionar Ctrl + Alt + A.
2. **Selection Manager:** obtener la selección mediante accesibilidad directa; sin fallback de portapapeles.
3. **Correction Engine:** preparar la petición Spelling Only en español, invocar el modelo y validar la salida.
4. **Model Manager:** cargar y mantener el backend y el GGUF seleccionado.
5. **Text Replacement:** devolver el resultado al control original de forma segura.
6. **Tray & Settings:** estado mínimo, ruta GGUF, atajo y arranque con Windows.
7. **Error Notifier:** avisos específicos, discretos y no persistentes.

## Restricciones

- Windows exclusivamente.
- Procesamiento local.
- Sin almacenamiento del texto.
- Sin historial, undo, chat, perfiles, plantillas o modos alternativos.
- Sin notificaciones de éxito.
- Sin portapapeles como fallback.

## Reutilización por verificar

Inspeccionar el código fuente original de Stet para confirmar responsabilidades y dependencias de:
- Captura y sustitución mediante UI Automation.
- Broker Rust e IPC.
- Motor llama.cpp y carga de GGUF.
- Pipeline Spelling Only.
- Validación y protección de segmentos.
- Bandeja del sistema y configuración de inicio.

No se asumirán rutas de archivos, interfaces o contratos hasta inspeccionar el commit fuente que se incorpore al repositorio.

## Riesgos arquitectónicos

- UI Automation no ofrece compatibilidad uniforme entre aplicaciones.
- El control objetivo puede cambiar o perder el foco durante la inferencia.
- La salida de un LLM puede alterar estructura aun con instrucciones estrictas; hace falta validación.
- Eliminar el fallback de portapapeles reduce la cobertura de aplicaciones compatibles.
- El backend puede tener dependencias o configuración propias que deban mantenerse.

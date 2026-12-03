# Emenda — Notas iniciales de arquitectura

Estado: preliminar. No constituye todavía una arquitectura aprobada.

Emenda es el nombre de producto aprobado. Los módulos y rutas de código conservan temporalmente el namespace técnico anterior `stemal`.

## Flujo objetivo

`Global Hotkey → Direct Selection Capture → Strict Spanish Spelling Correction → Replace Selection`

## Responsabilidades previstas

1. **Hotkey Manager:** registrar y gestionar el atajo global configurable.
2. **Selection Manager:** obtener la selección mediante UI Automation; el uso del portapapeles como fallback queda condicionado a un ajuste opcional desactivado por defecto.
3. **Correction Engine:** preparar la petición Spelling Only en español, invocar el modelo y validar la salida.
4. **Model Manager:** cargar y mantener el backend y el GGUF seleccionado.
5. **Text Replacement:** devolver el resultado al control original de forma segura; el fallback de portapapeles queda sujeto al mismo consentimiento.
6. **Tray & Settings:** estado mínimo, ruta GGUF, atajo, arranque con Windows y consentimiento opcional para portapapeles.
7. **Error Notifier:** avisos específicos, discretos y no persistentes.

## Restricciones

- Windows exclusivamente.
- Procesamiento local.
- No almacenar el texto seleccionado, corregido ni los prompts.
- Sin historial, undo propio, chat, perfiles, plantillas o modos alternativos.
- Sin notificaciones de éxito.
- Diagnósticos técnicos limitados a metadatos, en archivos temporales con limpieza al cerrar y al iniciar.
- El uso del portapapeles como fallback debe estar desactivado por defecto.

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
- Desactivar el fallback de portapapeles puede reducir la cobertura de aplicaciones compatibles.
- El backend puede tener dependencias o configuración propias que deban mantenerse.

## Consideraciones para la migración de marca

El namespace Python, las rutas de configuración/diagnóstico, el registro de inicio de Windows y los nombres de artefactos deben migrarse coordinadamente. La migración debe reconocer los datos existentes bajo el identificador Stemal y trasladarlos o leerlos sin pérdida. La actualización del nombre visible no debe confundirse con un cambio de arquitectura.

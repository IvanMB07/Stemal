# Stet 1.5.0 — Mapa de reutilización para Stemal

> Nota (2026-12-27): documento histórico de la etapa inicial. La arquitectura vigente está en `docs/architecture/architecture-notes.md`.

Estado: análisis estático del ZIP `Stet-main.zip`; no se han ejecutado Stet ni sus pruebas en Windows. Las rutas y contratos deberán confirmarse al incorporar el código fuente al repositorio.

## Hallazgos confirmados en el código inspeccionado

### Corrección
- `stet/core/text_utils.py` define perfiles `spelling_only`, `full_correction`, `rewrite_polish` y `template_transform`.
- El perfil `spelling_only` usa tarea `minimal_edit`, fragmentos de 60 palabras, no permite nuevas líneas y tiene guardas de cambios.
- `stet/llm/model_manager.py::correct_text_patch()` implementa un pipeline de corrección, protección de URLs/correos/rutas, prepaso determinista y validación anti-alucinación.
- El prepaso determinista de `spelling_only` utiliza un diccionario documentado explícitamente como inglés (aprox. 4.300 entradas). No debe utilizarse sin adaptación para español.
- `stet/llm/messages.py` construye los mensajes de sistema/usuario y resuelve instrucciones según el modo.

### Atajos y captura
- `stet/core/app.py` gestiona el flujo de aplicación y el registro de hotkeys; contiene integración con el daemon nativo y registro Win32.
- `stet/core/input.py` declara abstracciones de entrada y hotkeys.
- `stet/core/clipboard.py` contiene captura UI Automation directa mediante `_read_selection_uia_struct()`.
- El flujo actual también contiene fallback de Ctrl+C/portapapeles. No es compatible con el requisito de Stemal y debe aislarse/eliminarse del flujo nuevo.
- El flujo silencioso actual de `stet/core/app.py` muestra OSD y utiliza métodos de pegado; también crea una entrada de historial. No puede reutilizarse sin modificaciones sustanciales.

### UI y persistencia
- `stet/ui/osd.py`: notificaciones OSD; fuera del alcance salvo que se reutilice únicamente un canal de errores rediseñado.
- `stet/core/history.py`: historial/deshacer; fuera de alcance.
- `stet/core/config.py`: contiene configuración y migraciones de versiones anteriores; simplificar con migración controlada.
- `stet/ui/tray.py` y `stet/ui/settings.py`: candidatos a reutilización parcial para bandeja y ajustes mínimos.
- `stet/core/utils.py` proporciona logging usado transversalmente. No basta con borrar los ficheros de log: hay que revisar todas las llamadas que registran texto y evitar persistencia de contenido.

## Matriz inicial

| Área | Decisión | Trabajo requerido |
|---|---|---|
| Model manager llama.cpp | Reutilizar | Confirmar carga de GGUF elegido y contrato de inferencia |
| Pipeline `correct_text_patch` | Reutilizar parcialmente | Desactivar diccionario inglés; revisar validación y prompt español |
| `messages.py` | Simplificar | Fijar una única instrucción estricta española |
| UIA capture | Reutilizar parcialmente | Crear ruta directa aislada, sin fallback |
| Inserción del texto | Investigar antes de elegir | Evitar portapapeles; validar inserción directa y conservación del foco/selección |
| Native daemon / IPC | Investigar y probablemente reutilizar | Confirmar si captura y/o inserta texto y su protocolo |
| App orchestration | Rehacer o reducir | El flujo actual está acoplado a OSD, portapapeles, modos e historial |
| OSD | Retirar del flujo normal | Añadir notificador solo para errores |
| History / undo | Retirar | Eliminar llamadas y dependencias |
| Chat / ventanas / plantillas | Retirar | Excluir del arranque y empaquetado |
| Tray/settings | Simplificar | Tres ajustes: hotkey, GGUF y startup |

## Bloqueo técnico prioritario

El requisito «sin portapapeles» afecta tanto a la captura como a la sustitución. La captura UIA directa está identificada, pero el flujo actual de reemplazo utiliza pegado. Antes de construir el MVP debe verificarse un mecanismo de escritura directa en el control original (por ejemplo, UI Automation cuando el control exponga un patrón de escritura, o entrada Unicode sintetizada mientras se conserva la selección). No se debe declarar resuelto hasta probarlo en aplicaciones reales.

## Modelo

`stet/constants.py` declara:
- `RECOMMENDED_MODEL_FILE = gemma-4-E2B-it-UD-Q4_K_XL.gguf`
- URL de Hugging Face y SHA-256 publicados por el proyecto.
- Backend llama.cpp Windows CUDA fijado a `b10639`.

El archivo GGUF no está incluido en el ZIP de código. La captura del usuario muestra el modelo como Ready en su instalación actual, pero no demuestra su ruta física ni que el backend existente pueda reutilizarse desde Stemal. La selección de ruta GGUF debe permitir al usuario apuntar al archivo existente; la ruta del ejecutable llama-server y su compatibilidad deben verificarse aparte.

## Consecuencia para el MVP

El primer vertical slice debe resolver en este orden:
1. Carga del GGUF existente y petición al backend local.
2. Captura directa UIA de la selección.
3. Inserción sin portapapeles.
4. Prompt estricto español y preservación estructural.
5. Hotkey global y notificación de errores.
6. Bandeja y arranque automático.

No eliminar módulos del original antes de verificar sus dependencias.
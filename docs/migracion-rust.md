# Migración de Stemal a Rust

> Estado (2026-12-27): migración completada e instalada. Residente en uso diario, 13,4 MB en reposo, PR #14 fusionada a `main` y versión Python retirada. Este documento queda como registro del plan y las decisiones.


Estado: propuesta revisada · Repositorio: IvanMB07/Stemal · Base: implementación Python en `main` (~1.373 líneas, 7 módulos, 94 tests, evaluación de 32 casos)

## 1. Objetivo

Misma funcionalidad que la versión Python, con:

- **RAM en reposo mínima:** proceso residente de pocos MB y ningún proceso hijo cuando no se corrige.
- **Primera corrección lo más rápida posible**, aunque el modelo se descargue entre usos.

Fuera de alcance: cambios de comportamiento de la corrección, nuevas funciones, soporte multiplataforma.

## 2. Decisiones de arquitectura

| # | Decisión | Motivo |
|---|---|---|
| D1 | **Residente Win32 + trabajador de inferencia en otro proceso.** | Descargar dentro del mismo proceso no garantiza devolver la memoria (contexto GPU, DLL de backend, heap). Terminar el proceso sí. |
| D2 | **Trabajador = `llama-server` oficial precompilado (sidecar)**, versión y SHA256 fijados, descargado por la CI. Alternativa: `llama-cpp-2` dentro de un modo `--worker`. | Evita compilar llama.cpp en CI. La plantilla de chat de Gemma 4, la caché de prefijo y el soporte de modelos nuevos quedan en manos de llama.cpp. |
| D3 | **Trait `Inferencer`** (`complete(prompt) -> texto`). El pipeline vive en el residente como lógica pura. | Permite cambiar de runtime sin tocar nada más y probar con un falso. |
| D4 | **Vulkan primero, CUDA solo si se mide una ganancia clara.** | Paquete pequeño, sin toolkit CUDA en CI. Verificar que se elige la RTX y no la iGPU. |
| D5 | **El portapapeles sigue siendo la única vía de captura e inserción.** Se elimina UI Automation y la inserción Unicode directa. | Es lo que funciona en todas las aplicaciones. El pegado cuenta como un solo paso de deshacer. |
| D6 | **Ciclo de vida del trabajador en el residente:** se lanza al pulsar el atajo (antes del Ctrl+C), se mata tras 10 min sin correcciones, va en un Job object con `KILL_ON_JOB_CLOSE`. | El trabajador no tiene lógica de ciclo de vida. La carga se solapa con la captura. |
| D7 | **Sin async ni tokio:** bucle de mensajes Win32 más un hilo de trabajo. | Binario y RAM mínimos. |
| D8 | **Ajustes como menú nativo de bandeja,** no panel: casilla "Iniciar con Windows", "Cambiar atajo…" (diálogo con control `msctls_hotkey32`), "Elegir modelo…", "Ver diagnóstico", "Salir". | Es más pequeño que el panel actual y cubre las mismas funciones. |
| D9 | **Constantes en vez de ajustes** para el timeout de inactividad y el tamaño de fragmento. | Menos superficie. |
| D10 | **Mismo formato JSON y misma ruta de configuración** que la versión Python. | El primer arranque de Rust hereda los ajustes. |

Seguridad del sidecar: escuchar solo en 127.0.0.1, puerto aleatorio, `--api-key` aleatoria por arranque, cliente HTTP mínimo (`ureq` sin TLS).

## 3. Estructura del repositorio

Workspace de Cargo:

- `stemal-core` (lib): enmascarado, troceado, validación, restauración, configuración, formato del log. Sin dependencias de Windows, así que compila y se testea en un runner Linux.
- `stemal` (bin, solo Windows): residente Win32, bandeja, atajo, portapapeles, gestión del sidecar.

Perfil `release`: `lto`, `opt-level = "s"`, `strip`, subsistema `windows`. Pocas dependencias: `windows`, `serde_json`, un motor de regex, `ureq`.

## 4. Mapa de módulos

| Python | Decisión |
|---|---|
| `correction.py` | **Portar casi literal** a `stemal-core`, separando el pipeline de `LocalCorrector` mediante `Inferencer`. Trampas: `regex` de Rust no tiene lookaround (usar `fancy-regex` o reescribir los patrones); si la validación usa `difflib`, `similar` puede dar opcodes distintos; revisar la semántica Unicode de `split()` y `\w`. Se verifica con vectores de prueba generados desde Python. |
| `config.py` | Reescribir con serde, manteniendo claves y formato. El arranque con Windows escribe la clave `Run` con la ruta entrecomillada. |
| `diagnostics.py` | Portar casi literal, con el mismo formato de eventos y rotación a 512 KiB (renombrado a `.1`). Nunca se registra el texto. |
| `instance.py` | Reescribir (`CreateMutexW` + `ERROR_ALREADY_EXISTS`). |
| `hotkey.py` | Reescribir. `RegisterHotKey` en el bucle del residente con `MOD_NOREPEAT`. Si el atajo nuevo falla, se conserva el anterior. Mismo formato de texto del atajo. |
| `app.py` | Reescribir como **máquina de estados**: `Idle → Capturando → Corrigiendo → Pegando → Restaurando`, una sola corrección en curso, timeouts y abortos limpios. Probar con traits falsos `Clipboard`, `Keyboard`, `Window`. |
| `windows_text.py` | Se mantiene y se porta: acorde de copiado, lectura y escritura del portapapeles, identidad de ventana, **tratamiento de terminales** (detección por clase de ventana y ejecutable, Ctrl+Shift+C en lugar de Ctrl+C, sin vaciar el portapapeles antes de copiar), re-copia y comparación de la selección antes de pegar, espera a que se suelten los modificadores y no reintentar si la inserción fue parcial. Se elimina UI Automation y la inserción Unicode directa. |
| `run_stemal.py` | Desaparece (es el ejecutable). |
| Dependencias | Desaparecen PySide6, uiautomation, pyperclip y llama-cpp-python. |

### Tests

De los 94 casos (74 funciones parametrizadas):

- **Se portan primero (lógica pura):** `test_correction` (18), `test_correction_pipeline` (10), `test_correction_prompt` (2), `test_model_adapter` (7, con modelo falso), `test_hotkey` (parseo, 16 parametrizados).
- **Se portan con adaptación (algo de filesystem):** config, diagnostics y settings.
- **No se portan (mocks de Win32/Qt):** `test_windows_text` (15), `test_replacement` (6), `test_instance` (4), `test_app_lifecycle` (2). Se sustituyen por tests con traits falsos y por la matriz manual de aplicaciones.

## 5. Plan de fases

Cada fase es una rama con PR pequeñas. Se revisa cada una contra sus criterios de aceptación.

| Fase | Contenido | Criterio de aceptación |
|---|---|---|
| **F0** | Mediciones de la sección 6, incluido el control "Python + descarga tras inactividad". Ampliar la evaluación a ≥100 casos. | Línea base documentada. |
| **F1** | **Spike de inferencia.** CLI que lanza `llama-server` Vulkan con el GGUF, pasa la evaluación y mide carga en frío y en caliente. Se prueba también `llama-cpp-2` si el sidecar falla. | Carga el Gemma, ≥31/32 sin regresiones y tiempos dentro de umbral; RAM tras cerrar el proceso ≤ línea base. Decide D2, D4 y `n_ctx`. |
| **F2** | **Spike de portapapeles.** Exe mínimo con atajo, captura, transformación trivial, pegado y restauración. | Matriz de aplicaciones sin pérdida de texto ni de portapapeles. Decide la viabilidad del residente. |
| **F3** | `stemal-core` (en paralelo con F1 y F2): port de `correction.py`, `config` y `diagnostics`, con los tests de lógica pura. | Los tests portados pasan y los vectores de Python coinciden. |
| **F4** | Residente: bandeja con menú, atajo, instancia única, arranque con Windows, log, `TaskbarCreated`. | Funciona sin inferencia (corrección simulada). RAM del residente dentro de umbral. |
| **F5** | Integración residente↔sidecar: lanzar al pulsar el atajo, inactividad, caída, relanzado y Job object. | Ciclo completo y sin procesos huérfanos. |
| **F6** | Optimizaciones opcionales: reutilizar prefijo (solo si ahorra ≥100 ms medidos), `n_ctx` reducido, restaurar formatos (ver sección 9). | Mejora medida y sin regresión de precisión. |
| **F7** | Empaquetado sin PyInstaller (exe + sidecar con SHA256). Convivencia con Python usando otro atajo y otro nombre de mutex. | Instalable y arrancando con Windows. |
| **F8** | Uso real unas semanas y comparación de RAM y latencia contra Python. | Se cumple la sección 8. |

## 6. Fase 0: mediciones y umbrales

Los umbrales de latencia son **provisionales** y se calibran con la línea base.

| Métrica | Cómo | Umbral |
|---|---|---|
| RAM del residente en reposo | Working set privado + commit (`PROCESS_MEMORY_COUNTERS_EX`), árbol de procesos completo | ≤ 15 MB, 0 procesos hijos |
| RAM 5 s tras cerrar el trabajador | Suma del árbol | residente + ≤ 2 MB |
| RAM y VRAM con trabajador vivo | Igual + `nvidia-smi` | informativo, no peor que Python |
| Latencia, trabajador caliente | Atajo → texto pegado, p50 y p95, textos de 10 / 60 / 300 palabras | ≤ Python; ≤ 1,5 s con 60 palabras |
| Latencia con modelo descargado y archivo en caché | Igual | p50 ≤ 3 s, p95 ≤ 5 s con 60 palabras |
| Arranque en frío real (tras reinicio) | Igual | informativo |
| Primer uso de la dGPU tras inactividad | Latencia añadida | informativo (portátil híbrido) |
| Precisión | Evaluación ampliada | ≥ 31/32 en los 32 actuales, sin regresiones, sin falsos positivos nuevos |
| Fiabilidad del portapapeles | 20 intentos por aplicación | 0 textos perdidos o incorrectos; los fallos son abortos limpios con aviso |
| CPU en reposo | 10 min | ~0 % |
| Robustez | Suspensión y reanudación, bloqueo, reinicio de `explorer.exe`, tras RDP | Atajo e icono operativos |

Medidas a documentar: las líneas base **B** (Python actual) y **C** (Python con descarga tras inactividad). Rust debe justificarse frente a **C**.

Con 32 casos un fallo vale 3,1 puntos: la evaluación se amplía a ≥100, con casos de "no tocar" y de estructura (listas, saltos de línea). La GPU puede voltear un caso por diferencias numéricas; la paridad se define como "sin regresiones en lo que Python acierta".

## 7. Portapapeles: riesgos y estado

| Riesgo | Mitigación | Estado |
|---|---|---|
| Modificadores del atajo aún pulsados | Esperar a que se suelten; acorde completo en una sola llamada a `SendInput` | Ya en Python: portar |
| Sincronización con el Ctrl+C | Polling de `GetClipboardSequenceNumber` con timeout; sin cambio, abortar | Ya en Python: portar |
| Selección cambiada antes de pegar | Re-copia y comparación de la selección; identidad de ventana | Ya en Python: portar |
| Terminales | Ctrl+Shift+C, sin vaciar el portapapeles | Ya en Python: portar |
| Inserción parcial | No reintentar | Ya en Python: portar |
| Apps elevadas (UIPI): `SendInput` falla sin avisar | Comprobar `TokenElevation` del proceso en primer plano y avisar | **Añadir** |
| Escrituras temporales en historial Win+V y nube | `CanIncludeInClipboardHistory=0`, `CanUploadToCloudClipboard=0`, `ExcludeClipboardContentFromMonitorProcessing` | **Añadir** |
| `OpenClipboard` ocupado | Reintentos con backoff (~10×20 ms) y cierre con guard RAII | Verificar |
| Restaurar antes de que la app lea el pegado | Retardo configurable; si no basta, renderizado diferido (`WM_RENDERFORMAT`). Restaurar solo si el número de secuencia sigue siendo el propio | Verificar |
| Copiar sin selección (VS Code y Sublime copian la línea) | Heurística y test | **Añadir** |
| Saltos de línea y UTF-16 | Normalizar CRLF/LF y restituir; tests con emojis, NBSP, tabulaciones y saltos finales | Verificar |
| Icono perdido si `explorer.exe` se reinicia | Gestionar `TaskbarCreated` | **Añadir** |
| Falsos positivos de antivirus | Publicar hashes del binario | **Añadir** |

Matriz manual de aplicaciones (20 intentos cada una): Notepad, Word, Outlook, Chrome/Edge (textarea), VS Code, Slack/Discord/Teams, Windows Terminal, cmd, RDP y una aplicación elevada.

## 8. Criterio de sustitución

Stemal en Rust sustituye al arranque de la versión Python solo cuando, tras uso real, cumple todos estos puntos:

- Cumple los umbrales de RAM y precisión de la sección 6.
- La latencia es igual o mejor que la de Python.
- La matriz de aplicaciones pasa sin pérdidas.
- Funciona tras suspensión y reanudación.

## 9. Decisiones abiertas

1. **Restauración del portapapeles.** Hoy solo se restaura texto (pyperclip): una imagen o archivos copiados se pierden al corregir. Por paridad se mantiene en F2 y se decide en F6 si se restauran los formatos con memoria global, con límite de tamaño.
2. **Plantilla de Gemma 4.** Con el sidecar la resuelve llama.cpp. Si se pasa al binding, hay que fijarla y comparar los tokens del prompt con los de llama-cpp-python.
3. **Timeout de inactividad.** Empezar en 10 min y ajustar con datos de uso.
4. **GPU.** Vulkan frente a CUDA y elección de dispositivo, según F1.

## 10. Licencia

Stemal deriva de Stet 1.5.0 (GPL-3.0). El port a Rust es obra derivada: se mantiene GPL-3.0, se conservan los avisos de copyright en las cabeceras de los ficheros portados y se añade un `NOTICE` en la primera PR (incluida la atribución a llama.cpp, MIT, por el sidecar).

# Estado del proyecto Stemal

> Documento descriptivo del estado observado en `main`, revisado el 27 de diciembre de 2026. No sustituye a los requisitos aprobados ni convierte las pruebas de otras ramas en validación de esta rama.

## 1. Producto y alcance acordado

Stemal es una aplicación para Windows que permanece en la bandeja del sistema y corrige ortografía en español mediante un modelo GGUF ejecutado localmente.

Decisiones de producto confirmadas:

- Un único comportamiento: **Spelling Only** estricto. No reformular, cambiar el estilo ni reescribir por motivos gramaticales.
- Un único atajo global configurable; valor inicial: `Ctrl+Alt+A`.
- Modelo GGUF elegido por ruta desde el menú de bandeja. El modelo en uso es Gemma 4 E2B IT UD Q4_K_XL.
- Inferencia local con `llama-server` (llama.cpp) como proceso sidecar; no se envía el texto a servicios externos.
- Interfaz mínima desde la bandeja: atajo, ruta del modelo, inicio con Windows y salir.
- Sin chat, perfiles, plantillas, historial, cuentas, sincronización ni telemetría.
- No guardar el texto original ni el texto corregido.
- Avisos discretos; sin mensajes de éxito.
- Mantener párrafos, saltos de línea, espacios, listas y estructura.
- No incluir modelos GGUF ni binarios de modelo en el repositorio.
- Mantener los avisos y obligaciones de la licencia GPL-3.0 del proyecto de origen Stet.

## 2. Funcionalidad observada en `main`

La inspección del código de `main` confirma:

- Residente Win32 nativo en Rust (`crates/stemal`), sin runtime de Python ni Qt.
- Atajo global registrado mediante la API de Windows (`RegisterHotKey`), configurable desde el menú de bandeja.
- Captura e inserción mediante portapapeles como vía única: copia la selección, corrige, pega el resultado y restaura el contenido anterior. Es la vía que funciona en las aplicaciones de uso real (navegador, WhatsApp); la captura por UI Automation de la versión Python se retiró en la migración.
- Si el portapapeles contiene una imagen, archivos o texto enriquecido, sus formatos con memoria global se copian antes de corregir (techo de 128 MiB) y se restauran tal cual; solo se aborta sin tocar nada ante formatos especiales no conservables sin riesgo (p. ej. archivos virtuales) o contenidos demasiado grandes.
- Tratamiento especial para terminales (Ctrl+Shift+C/V; Shift+Insert en PuTTY) y rechazo de destinos del propio proceso o elevados (UIPI).
- Inferencia en un sidecar `llama-server` separado (build Vulkan fijada y verificada por SHA256 en la instalación), con GPU dedicada elegida por nombre, `enable_thinking=false`, puerto efímero en 127.0.0.1 y clave aleatoria por lanzamiento.
- El sidecar arranca en la primera corrección y se apaga tras 10 minutos de inactividad; el residente permanece en bandeja.
- Mutex de instancia única.
- Inicio con Windows mediante la clave `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (`StemalRust`).
- Diagnósticos locales limitados por tamaño; se registran metadatos de etapas y errores, no el texto seleccionado ni el corregido.
- Icono propio carbón/naranja en bandeja, notificaciones y recurso del ejecutable.

## 3. Corrección ortográfica y evaluación

El pipeline (`crates/stemal-core`) incorpora:

- Protección de URLs, correos electrónicos, rutas y fragmentos de código.
- División del texto en fragmentos de hasta 120 palabras, conservando separadores.
- Validación palabra a palabra de la salida del modelo antes de aplicarla; solo sustituciones ortográficas seguras.
- Normalización NFD → NFC a la entrada y a la salida del modelo.
- Conservación de los separadores y espacios originales en la validación de cambios.

El repositorio incluye un conjunto fijo de evaluación de 102 casos en `evaluation/spanish_spelling.json`, ejercitado por los tests de `stemal-core`. El caso `typo_19` («Haber si» → «A ver si») es un rechazo por diseño: el validador no sustituye una palabra por dos.

**Resultados medidos en el equipo del usuario (Lenovo LOQ, RTX 4060 Laptop):**

- RAM del residente en reposo: **13,4 MB** de working set (2,1 MB privados); 14,8 MB tras una corrección. La versión Python ocupaba unos 150 MB en reposo.
- Corrección en caliente: **~314–339 ms** con el modelo cargado.
- Arranque en frío del sidecar hasta estar listo: **~2,6 s**.
- Apagado del sidecar tras 10 minutos de inactividad comprobado; el residente sigue en bandeja.
- Tests: 112 del residente y 37 del núcleo, en verde en Windows y en CI.

Son resultados de ese equipo, modelo y conjunto; no representan una garantía general.

## 4. Distribución y ramas

- `main`: versión vigente, solo Rust.
- `develop`: rama de integración, alineada con `main`; las ramas nuevas salen de aquí.
- `feature/migracion-rust`: rama de la migración, conservada como historial.
- `stable/v1.0.0`: snapshot de la versión Python, conservado como referencia. La versión Python se retiró del repositorio y del equipo del usuario el 27 de diciembre de 2026; queda en el historial de Git y en esta rama.
- El modelo GGUF se mantiene fuera del repositorio.
- Instalación: `scripts/install-stemal-rust.ps1` compila en release, descarga la build fijada de llama.cpp verificando su SHA256, instala en `%LOCALAPPDATA%\Programs\Stemal` y registra el inicio con Windows.
- CI (GitHub Actions, Windows): `cargo test --workspace` en PR y push; build release y artefacto solo en ejecución manual, con retención de 7 días.

## 5. Decisiones cerradas y limitaciones conocidas

### D-01 — Captura mediante portapapeles

- **Requisito original:** UI Automation como captura primaria, sin Ctrl+C.
- **Decisión:** el usuario confirmó que la vía de portapapeles era la única que funcionaba en todas sus aplicaciones y autorizó conservarla; en la migración a Rust quedó como vía única y se eliminó UI Automation.
- **Estado:** cerrada. La restauración conserva los formatos con memoria global (texto, imagen, archivos, HTML, RTF) hasta 128 MiB; los formatos especiales sin memoria global se omiten como auxiliares o abortan sin tocarse si son el contenido principal.

### D-02 — Log de diagnósticos

- **Requisito original:** sin logs persistentes.
- **Decisión:** el usuario autorizó conservar el log de diagnósticos local con rotación por tamaño, sin texto del usuario.
- **Estado:** cerrada.

### Limitaciones conocidas

- El terminal integrado de VS Code y de JetBrains se trata como editor normal (Ctrl+C/Ctrl+V).
- En editores que copian la línea entera sin selección, la corrección actúa sobre esa línea; sin selección detectable se muestra un aviso.
- La clave del sidecar viaja en su línea de comandos, visible para procesos del mismo usuario; decisión consciente documentada en el código.
- La compatibilidad depende de la aplicación destino; no se declara compatibilidad universal.
- Pendiente de comprobar en uso real: arranque automático tras reiniciar sesión o el equipo.

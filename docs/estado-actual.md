# Estado del proyecto Stemal

> Documento descriptivo del estado observado en la rama `stable/v1.0.0`, revisado el 3 de diciembre de 2026. No sustituye a los requisitos aprobados ni convierte las pruebas de otras ramas en validación de esta rama.

## 1. Producto y alcance acordado

Stemal es una aplicación para Windows que permanece en la bandeja del sistema y corrige ortografía en español mediante un modelo GGUF ejecutado localmente.

Decisiones de producto confirmadas:

- El uso del portapapeles como mecanismo alternativo es opcional y estará desactivado por defecto. El usuario podrá activarlo desde los ajustes; cuando esté desactivado, Stemal no recurrirá al portapapeles para capturar ni insertar texto.
- Los logs de diagnóstico serán archivos TXT temporales en una ubicación temporal del sistema. Se eliminarán al cerrar normalmente la aplicación y se limpiarán restos de sesiones anteriores al iniciar. No se registrará el texto seleccionado, el texto corregido ni el prompt.
- Un único comportamiento: **Spelling Only** estricto. No reformular, cambiar el estilo ni reescribir por motivos gramaticales.
- Un único atajo global configurable; valor inicial: `Ctrl+Alt+A`.
- Modelo GGUF elegido por ruta desde los ajustes. El modelo previsto para las primeras pruebas es Gemma 4 E2B IT UD Q4_K_XL.
- Inferencia local con `llama-cpp-python`; no se envía el texto a servicios externos.
- Interfaz mínima desde la bandeja: atajo, ruta del modelo, inicio con Windows, diagnóstico y salir.
- Sin chat, perfiles, plantillas, historial, cuentas, sincronización ni telemetría.
- No guardar el texto original ni el texto corregido.
- Sin avisos de éxito o progreso; errores discretos.
- Mantener párrafos, saltos de línea, espacios, listas y estructura.
- No incluir modelos GGUF ni binarios de modelo en el repositorio.
- Mantener los avisos y obligaciones de la licencia GPL-3.0 del proyecto de origen Stet.

## 2. Funcionalidad observada en la rama Stable

La inspección del código de `stable/v1.0.0` confirma:

- Aplicación Windows con icono y panel de ajustes emergente asociado a la bandeja.
- Atajo global registrado mediante la API de Windows (`RegisterHotKey`), configurable desde el panel.
- Validación del atajo y conservación del anterior si Windows no permite registrar el nuevo.
- Selección de modelo GGUF mediante diálogo de archivos.
- Carga diferida del modelo en la primera corrección.
- Inferencia local con `llama-cpp-python`.
- Captura de selección mediante UI Automation cuando el control expone un `TextPattern` legible.
- Mecanismos alternativos de captura e inserción mediante portapapeles en determinados casos (detallados en el apartado 5 porque existe una discrepancia con los requisitos).
- Comprobación de identidad de ventana/selección antes de ciertas operaciones de sustitución.
- Inserción directa de Unicode como ruta primaria para selecciones capturadas por UI Automation.
- Mutex de instancia única para evitar que un segundo lanzamiento registre otra bandeja o atajo.
- Ajuste de inicio con Windows implementado mediante la clave `HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run`.
- Diagnósticos locales limitados por tamaño; el código registra metadatos de etapas y errores, no el texto seleccionado ni el corregido.

## 3. Corrección ortográfica y evaluación

El pipeline incorpora:

- Protección de URLs, correos electrónicos, rutas y fragmentos de código.
- División del texto en fragmentos para procesar entradas extensas.
- Validación de la salida del modelo antes de aplicarla.
- Aceptación independiente de cambios de palabra para evitar descartar varias correcciones ortográficas adyacentes.
- Conservación de los separadores y espacios originales en la validación de cambios.

El repositorio incluye un conjunto fijo de evaluación en `evaluation/spanish_spelling.json` y un ejecutor en `scripts/evaluate_corrections.py`.

**Resultado registrado en una ejecución local del modelo Gemma 4 E2B IT UD Q4_K_XL:** 31 de 32 casos exactos (96,9 %) en aproximadamente 19,8 segundos. Es un resultado de ese conjunto, modelo y entorno; no representa una garantía de calidad lingüística general.

**CI registrado en la rama de empaquetado experimental:** 94 pruebas pasaron en el workflow asociado a PR #11. No debe interpretarse como una nueva ejecución sobre cada rama ni como validación completa de UI Automation en todas las aplicaciones.

## 4. Distribución y ramas

- `develop`: rama de integración.
- `main`: se ha mantenido sin incorporar esta línea de trabajo.
- `stable/v1.0.0`: snapshot separado que el usuario ha instalado y probado ejecutándolo desde `%LOCALAPPDATA%\\Programs\\Stemal`. Es una rama de trabajo estable, no una publicación oficial ni un tag de Git.
- El modelo GGUF se mantiene fuera del repositorio.

### Optimización del paquete Windows

En pruebas manuales locales se comprobó que la aplicación seguía arrancando y realizando correcciones tras retirar determinados componentes Qt y `mtmd.dll`. El ZIP de prueba resultante quedó en 118,70 MB descomprimido y 46,18 MB comprimido.

La compilación automatizada con PyInstaller tuvo un problema distinto: el ejecutable presentó el error Windows `0xc000001d` (`STATUS_ILLEGAL_INSTRUCTION`) en el equipo de prueba. Se investigó la diferencia entre las DLL de `llama-cpp-python` del entorno local y las incluidas en el paquete. Una rama experimental copió también las DLL de `site-packages/bin`, pero el artefacto de CI resultante fue puesto en cuarentena por Microsoft Defender (`Behavior:Win32/DefenseEvasion.A!ml`). No se ha confirmado la causa raíz ni que el aviso sea un falso positivo. **El ejecutable empaquetado no se considera validado para distribución.**

La instalación ejecutada desde Python en el entorno virtual Stable sí fue probada por el usuario y funciona en su equipo. Por ahora es la vía de uso recomendada mientras el empaquetado ejecutable siga sin resolver.

## 5. Decisiones aprobadas y discrepancias de implementación

Las decisiones siguientes fueron confirmadas por el responsable de producto el 3 de diciembre de 2026. Su aprobación define el comportamiento objetivo, pero no acredita que ya esté implementado en `stable/v1.0.0`.

### D-01 — Uso opcional del portapapeles

- **Decisión aprobada:** UI Automation y la inserción Unicode directa continúan siendo las rutas principales. El uso del portapapeles como fallback de captura o inserción queda sujeto a un ajuste explícito del usuario, desactivado por defecto.
- **Comportamiento cuando está desactivado:** no utilizar el portapapeles; si la ruta principal no puede completar la operación, informar del error y cancelar.
- **Comportamiento cuando está activado:** permitir los mecanismos alternativos de portapapeles ya contemplados por la aplicación cuando la captura directa no sea posible o la inserción directa falle antes de insertar cualquier carácter. No reintentar mediante portapapeles si la inserción directa fue parcial.
- **Privacidad:** conservar/restaurar el contenido previo del portapapeles cuando sea técnicamente posible. La restauración puede conservar solo texto plano y no todos los formatos.
- **Implementación observada en `stable/v1.0.0`:** existen rutas alternativas de portapapeles en `windows_text.py`; todavía no se ha verificado que estén protegidas por un ajuste de consentimiento desactivado por defecto.
- **Estado:** decisión aprobada; implementación pendiente de adaptación y validación.

### D-02 — Logs TXT temporales

- **Decisión aprobada:** utilizar archivos de diagnóstico en formato TXT dentro de una ubicación temporal del sistema, en lugar de mantener `%LOCALAPPDATA%\\Stemal\\diagnostics.log`.
- **Ciclo de vida:** eliminar los logs al cerrar normalmente Stemal y limpiar al iniciar los restos de ejecuciones anteriores. La limpieza al inicio cubre los casos en que un cierre inesperado impida ejecutar la limpieza final.
- **Contenido permitido:** metadatos de etapas y errores técnicos. No registrar texto seleccionado, texto corregido ni prompts.
- **Implementación observada en `stable/v1.0.0`:** `diagnostics.py` escribe actualmente en `%LOCALAPPDATA%\\Stemal\\diagnostics.log` y rota el archivo al superar 512 KiB.
- **Estado:** decisión aprobada; implementación pendiente de adaptación y validación. La limpieza tras un cierre normal será el mecanismo principal; la limpieza al inicio será una recuperación adicional.

### D-03 — Inicio con Windows

### D-03 — Inicio con Windows

- **Implementación observada:** el ajuste de inicio automático escribe o elimina el valor `Stemal` en la clave Run del usuario actual. El valor predeterminado del código es `true`.
- **Uso actual del usuario:** se ha preparado un acceso directo en la carpeta Inicio para la instalación Stable. Los dos mecanismos pueden coexistir si el ajuste de la aplicación vuelve a activar la entrada del registro.
- **Estado:** revisar en el uso real que solo quede un mecanismo activo. No cambiar el comportamiento predeterminado sin decisión expresa.

### D-04 — Compatibilidad de aplicaciones

- **Implementación observada:** UI Automation y el comportamiento del portapapeles dependen de la aplicación de destino.
- **Estado:** no se declara compatibilidad universal. Conviene registrar las aplicaciones probadas y los fallos reproducibles durante el periodo de uso.

### D-05 — Latencia de la primera corrección

- **Observación del usuario:** la primera corrección parece tardar más que las siguientes.
- **Decisión:** aplazar cualquier optimización hasta observar el comportamiento durante más uso. No introducir por ahora precarga del modelo ni cambios en el ciclo de vida de Gemma.
- **Estado:** aplazado; si la demora sigue siendo relevante, medir por separado inicialización del modelo, preparación de entrada e inferencia antes de elegir una solución.

## 6. Pull requests e issue conocidos

Estado observado en GitHub el 3 de diciembre de 2026:

| Elemento | Estado observado | Contenido |
|---|---|---|
| PR #9 | Abierta | Panel de ajustes integrado en la bandeja. El usuario ya probó el panel y confirmó que funciona. |
| PR #10 | Abierta | Optimización del paquete Windows y retirada de binarios probados manualmente. |
| PR #11 | Abierta | Copia del conjunto adicional de DLL nativas de llama.cpp; artefacto de CI relacionado con la alerta de Defender. |
| Issue #1 | Abierta | Seguimiento del MVP Windows; parte de su descripción inicial ya no refleja las decisiones y el comportamiento actuales. |

El estado de GitHub puede cambiar después de la fecha de revisión. Véanse las PR y el issue directamente en el repositorio.

## 7. Próximos pasos recomendados

1. Mantener la instalación Python Stable durante un periodo de uso real y recopilar incidencias concretas.
2. Implementar y validar D-01 y D-02 para alinear la versión Stable con las decisiones aprobadas.
3. Mantener el empaquetado PyInstaller separado del flujo de uso estable hasta disponer de una compilación reproducible y validada en Windows sin alertas de seguridad pendientes.
4. Actualizar o cerrar las PR experimentales cuando se decida qué camino de empaquetado conservar.
5. Revisar la descripción del issue #1 para que represente el alcance actual, o cerrarlo cuando el MVP esté formalmente aceptado.

## 8. Referencias del repositorio

- [Requisitos funcionales v1.0](requirements/v1.0.md)
- [Código de captura e inserción](../stemal/windows_text.py)
- [Pipeline de corrección](../stemal/correction.py)
- [Configuración e inicio con Windows](../stemal/config.py)
- [Diagnósticos locales](../stemal/diagnostics.py)
- [Evaluación del modelo](../evaluation/spanish_spelling.json)
- [Ejecutor de evaluación](../scripts/evaluate_corrections.py)

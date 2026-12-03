# Emenda

Emenda es una aplicación mínima para Windows que corrige ortografía en español mediante un modelo GGUF ejecutado localmente. Permanece en la bandeja del sistema y se activa con un atajo global.

> **Estado del cambio de marca:** Emenda es el nombre de producto aprobado. La migración de identificadores internos, rutas de datos, nombre del ejecutable y recursos de interfaz todavía no se ha realizado; algunos comandos y rutas conservan temporalmente el identificador técnico anterior `stemal`.

> **Estado del producto:** versión de trabajo `stable/v1.0.0`. La instalación desde Python en el entorno virtual Stable ha sido probada por el usuario. El ejecutable empaquetado con PyInstaller todavía no se considera validado para distribución.

## Funcionalidad

- Atajo global configurable; valor inicial `Ctrl+Alt+A`.
- Registro del atajo mediante la API de Windows. Si la combinación está ocupada, se informa del conflicto y se conserva el atajo anterior.
- Panel de ajustes emergente desde la bandeja: atajo, modelo GGUF, inicio con Windows, diagnóstico y salir.
- Selección del modelo GGUF por ruta; carga diferida en la primera corrección.
- Inferencia local con `llama-cpp-python`; no se envía el texto a servicios externos.
- Corrección ortográfica estricta en español, con validación de cambios y protección de URLs, correos, rutas y código.
- Mutex de instancia única para evitar dos instancias funcionales simultáneas.
- Sin historial de textos ni almacenamiento del texto original o corregido.

## Instalación y ejecución desde el código

Requiere Windows y Python 3.11.

Los nombres de paquete y script aún conservan el identificador técnico anterior durante la transición:

```powershell
py -3.11 -m venv .venv
.\\.venv\\Scripts\\Activate.ps1
python -m pip install -r requirements-dev.txt
python run_stemal.py
```

Después, configura en el panel de la bandeja la ruta a un modelo GGUF compatible. La primera carga puede tardar; por ahora se ha decidido observar su comportamiento antes de plantear optimizaciones.

Para una instalación de uso separada del repositorio de desarrollo, utiliza una copia de trabajo Stable con su propio entorno virtual. No ejecutes simultáneamente la instalación Stable y la de desarrollo: el mutex de instancia única evita una segunda instancia funcional.

## Atajo de ratón

Emenda no remapea botones del ratón por sí mismo. Si se desea activar la corrección con un botón lateral, puede utilizarse una herramienta externa de remapeo y asignarle el atajo configurado en Emenda. No se debe asignar `Ctrl+A`: selecciona todo el contenido del control enfocado.

## Captura e inserción: limitaciones conocidas

La ruta primaria utiliza UI Automation para leer una selección y entrada Unicode directa para sustituirla. La implementación contiene también rutas alternativas mediante portapapeles, cuya compatibilidad depende de la aplicación de destino y cuya restauración puede conservar solo texto plano, no todos sus formatos.

**Decisión aprobada (3 de diciembre de 2026):** el uso del portapapeles como fallback de captura o inserción será opcional y estará desactivado por defecto. El usuario podrá activarlo desde los ajustes. Cuando esté desactivado, Emenda no debe recurrir al portapapeles. La implementación de este consentimiento todavía está pendiente; consulta [D-01 en el estado del proyecto](docs/estado-actual.md#d-01--uso-opcional-del-portapapeles).

La compatibilidad de UI Automation varía según la aplicación. No se declara compatibilidad universal.

## Privacidad y diagnósticos

El código actual no registra el texto seleccionado ni el corregido. La implementación actual escribe metadatos de ejecución y errores en `%LOCALAPPDATA%\\Stemal\\diagnostics.log`.

**Decisión aprobada (3 de diciembre de 2026):** los diagnósticos pasarán a archivos TXT temporales en una ubicación temporal del sistema. Se eliminarán al cerrar normalmente Emenda y se limpiarán restos de sesiones anteriores al iniciar. Solo incluirán metadatos de etapas y errores técnicos, nunca texto seleccionado, texto corregido ni prompts. La adaptación del código está pendiente; consulta [D-02 en el estado del proyecto](docs/estado-actual.md#d-02--logs-txt-temporales).

El ajuste de inicio con Windows utiliza la clave Run del usuario actual. Durante la migración de marca también habrá que migrar el nombre del valor de inicio y cualquier ruta de configuración, sin perder los ajustes existentes.

## Pruebas y evaluación

Ejecutar las pruebas:

```powershell
python -m pytest --cov=stemal --cov-report=term-missing
```

Evaluar el modelo con el conjunto fijo:

```powershell
python scripts/evaluate_corrections.py --model "C:\\ruta\\al\\modelo.gguf"
```

La evaluación compara los resultados exactos con casos de corrección, texto limpio, puntuación, formato, contenido protegido y ambigüedad. La tasa exacta es una métrica del conjunto y del entorno de ejecución; no representa por sí sola la calidad lingüística general. No se deben versionar resultados que contengan texto privado.

## Documentación

- [Identidad de marca y plan de migración](docs/BRAND-IDENTITY.md)
- [Estado actual, decisiones, validaciones y pendientes](docs/estado-actual.md)
- [Requisitos funcionales v1.0](docs/requirements/v1.0.md)
- [Notas iniciales de arquitectura](docs/architecture/architecture-notes.md)

## Licencia y proyecto de origen

Emenda deriva de Stet 1.5.0. Deben conservarse los avisos de copyright y cumplirse las obligaciones de la licencia GPL-3.0 del proyecto de origen. Consulta [NOTICE.md](NOTICE.md).

# Identidad de marca — Emenda

Estado: nombre de producto aprobado por el responsable del proyecto el 3 de diciembre de 2026. La disponibilidad legal y comercial del nombre todavía no se ha comprobado.

## Nombre

**Emenda**

Sustituye a Stemal como nombre de producto. La elección se inspira en el verbo latino *emendare*, asociado a corregir o enmendar. La relación semántica con la corrección encaja con una herramienta especializada, sin presentarla como asistente de escritura o herramienta de reformulación.

## Posicionamiento

Emenda es una utilidad de Windows discreta, local y especializada en corrección ortográfica en español. Su propuesta se basa en corregir lo necesario y respetar el texto del usuario.

Atributos de marca:
- Precisión y rigor.
- Sobriedad y elegancia.
- Discreción.
- Privacidad local.
- Respeto por la voz y la estructura del texto original.

## Principios de comunicación

- Hablar de corrección ortográfica, no de reescritura ni mejora general de textos.
- Evitar promesas absolutas de precisión o compatibilidad.
- No describir la aplicación como chatbot o asistente conversacional.
- Comunicar el procesamiento local sin sugerir que eso sustituye una auditoría de seguridad.
- Mantener una voz breve, clara, profesional y no intrusiva.

## Estado de disponibilidad

[No verificado] No se ha realizado una búsqueda formal de marcas registradas, nombres comerciales, dominios, paquetes ni productos de software homónimos. Antes de publicar o distribuir Emenda, revisar al menos:
- EUIPO y OEPM para marcas relevantes.
- Dominios principales y variantes razonables.
- GitHub, Microsoft Store y repositorios de paquetes.
- Colisiones con software existente en categorías próximas.

La aprobación del nombre dentro del proyecto no equivale a autorización legal para su uso comercial.

## Migración técnica pendiente

El cambio de marca no debe limitarse a sustituir cadenas a ciegas. Debe coordinarse con pruebas y compatibilidad de datos.

1. Renombrar el repositorio GitHub a `Emenda` y actualizar la descripción y los topics.
2. Migrar el namespace Python `stemal`, imports, entry point y script `run_stemal.py`.
3. Migrar nombres visibles de ventana, bandeja, menús y notificaciones.
4. Migrar carpetas de configuración y diagnóstico de `%APPDATA%\\Stemal` y `%LOCALAPPDATA%\\Stemal`, conservando los ajustes preexistentes.
5. Migrar el valor de inicio automático de Windows sin dejar entradas duplicadas ni perder la preferencia del usuario.
6. Actualizar nombre del ejecutable, artefactos de CI, comandos, pruebas, documentación y referencias.
7. Revisar la configuración de PyInstaller y las rutas de recursos.
8. Ejecutar la suite completa y pruebas manuales en Windows antes de integrar.

## Fuera del cambio actual

El icono y el sistema visual no se rediseñan en esta decisión. El SVG existente se conserva provisionalmente y deberá sustituirse o adaptarse en una tarea específica de identidad visual.

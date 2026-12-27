# stemal-core

Librería pura de corrección de Stemal: pipeline Spelling Only en español sin
dependencias de Windows ni E/S. Única dependencia externa: el crate `regex`.
Compila y se testea en cualquier sistema.

## Qué hace

- Enmascarado y restauración de protegidos: bloques e inline de código, URLs,
  correos y rutas de Windows, con marcadores `STEMALPROTECTEDTOKEN{n}END` y
  error si el modelo los altera, duplica o inventa.
- Troceado en fragmentos de hasta 120 palabras por límites de frase/párrafo,
  conservando todos los separadores.
- Validación palabra a palabra: solo sustituciones ortográficas pequeñas,
  inserciones y eliminaciones revertidas, puntuación y formato intactos.
- Pipeline `correct(text, &inferencer)`: enmascarado, troceado, envoltura
  `CONTENT_BEGIN/END`, validación por fragmento y global, restauración.
- Normalización NFD → NFC a la entrada y a la salida del modelo.
- Trait `Inferencer: Send + Sync` con errores tipados
  (`Unavailable`/`Timeout`/`InvalidResponse`/`Other`). El implementador debe
  enviar `temperature=0.0`, `top_p=1.0` y, con modelos que razonan,
  `enable_thinking=false`.

## Verificación

```
cargo test -p stemal-core   # 37 tests
```

Incluye propiedad de identidad, casos dorados y el oráculo de la evaluación
de 102 casos (`tests/fixtures/spanish_spelling.json`); `typo_19` es un
rechazo por diseño, el validador no sustituye una palabra por dos.

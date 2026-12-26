# Stemal en Rust — fase F3 inicial (`stemal-core`)

Workspace Cargo mínimo con la librería `stemal-core`: port del pipeline de
`stemal/correction.py` sin dependencias de Windows. Única dependencia
externa: el crate `regex`, para `PROTECTED_RE` literal (revisión de Claude:
los escáneres manuales eran cuadráticos y no compensaban). Compila y se
testea en Linux.

## Qué se portó

- `SYSTEM_PROMPT` exacto, byte a byte, extraído del Python.
- Enmascarado/restauración de protegidos: bloques e inline de código, URLs
  con esquema, `www.`, correos y rutas de Windows `X:\...` / `X:/...`, con
  los mismos marcadores `STEMALPROTECTEDTOKEN{n}END` y los mismos errores si
  el modelo los altera, duplica o inventa. Patrón literal del Python con
  una adaptación: `[^\s<>]` → `[^<>\s\x1c-\x1f]`, porque el `\s` de Rust
  excluye \x1c–\x1f y el de Python los incluye.
- Troceado en fragmentos de hasta 120 palabras por límites de frase/párrafo,
  conservando todos los separadores (escáner manual, sin lookaround).
- Validación palabra a palabra (`validate_correction`): solo sustituciones
  ortográficas pequeñas (distancia de edición ≤3 o ≤60 % de la longitud),
  inserciones/eliminaciones revertidas, puntuación y formato originales
  intactos, mayúsculas completas y números intocables.
- Pipeline `correct(text, &inferencer)`: texto vacío sin llamar al modelo,
  enmascarado, troceado, envoltura `CONTENT_BEGIN/END`, desempaquetado si el
  modelo devuelve los delimitadores, validación por fragmento y global, y
  restauración de protegidos.
- **Normalización NFD → NFC al entrar** en `correct` (y a la salida del
  modelo), con tabla manual de parejas vocal/n/c/y + marca combinante sin
  crate `unicode-normalization`: si el texto viene en NFD (macOS, PDF, web),
  el resultado es NFC aunque no haya correcciones. Sin esto, el Python
  duplica acentos y el Rust anterior no corregía en silencio.
- Trait `Inferencer: Send + Sync` con
  `complete(system, user, max_tokens) -> Result<String, InferencerError>`.
  `max_tokens_for(chunk)` replica la fórmula del Python
  (`max(96, min(1024, caracteres*2))`, caracteres, no bytes) y el núcleo lo
  pasa en cada llamada. `InferencerError` es un enum
  (`Unavailable`/`Timeout`/`InvalidResponse`/`Other`) para que el residente
  decida si relanzar el sidecar. El implementador debe enviar
  explícitamente `temperature=0.0` y `top_p=1.0` y verificar el resto de
  parámetros de muestreo frente a llama-cpp-python (F5).
- 37 tests: 32 portados de `test_correction.py`,
  `test_correction_pipeline.py`, `test_correction_prompt.py` y
  `test_model_adapter.py` con un `Inferencer` falso, más 5 en
  `tests/golden.rs`: propiedad de identidad (modelo identidad ⇒
  `correct(x) == x`), oráculo de la evaluación de 102 casos
  (`tests/fixtures/spanish_spelling.json`; `typo_19` documentado como
  rechazo por diseño, el guard no sustituye 1 palabra por 2), NFD y casos
  dorados de mask/split/validate.

## Trampas de equivalencia Python → Rust y cómo se resolvieron

- **Lookaround en el troceado** (`(?<=[.!?…])(?=\s)|(?<=\n)(?=\S)`): escáner
  manual carácter a carácter; no hace falta `fancy-regex`.
- **`difflib.SequenceMatcher`**: se replicó su algoritmo (bloque coincidente
  más largo recursivo, `autojunk=False`, mismo desempate) en vez de usar un
  diff tipo Myers/`similar`, cuyos opcodes pueden diferir en alineaciones
  ambiguas y cambiar qué sustituciones se aceptan (medido por Claude:
  Myers cambiaba la salida en 25 de 4.102 casos; la réplica, en 0).
- **`\w` Unicode**: el `\w` de Python **no** incluye marcas combinantes
  (U+0301 es token de puntuación); la tokenización manual lo replica
  (alfanuméricos + `_`). Divergencia residual: caracteres de conexión (Pc)
  distintos de `_`. En cambio el `\w`/`\b` del crate `regex` **sí** incluye
  marcas, así que `mask_protected` llamado directamente sobre texto NFD con
  una marca pegada a un correo/ruta puede diferir del Python (187 de 4.102
  en el diferencial con marcas forzadas); dentro de `correct` no ocurre,
  porque la normalización a NFC va antes.
- **`split()` / `strip()` / `\s`**: Python trata como espacio \x1c–\x1f y
  \x85, entre otros; tabla explícita `is_py_whitespace` y `py_strip` en
  todos los sitios donde el Python hace `strip()`.
- **`casefold()` frente a `to_lowercase()`**: difieren en `ß → ss`; se
  especializa. El resto de diferencias (p. ej. ligaduras) no afectan a la
  distancia de edición en español.
- **`isdigit()` / `isupper()` / `isalnum()`**: aproximados con
  `is_numeric` / comprobación de caja / `is_alphanumeric`. `isdigit` de
  Python acepta dígitos como `²` y rechaza fracciones como `½`;
  `is_numeric` acepta ambas, así que una «palabra» `½` no se corregiría en
  Rust y sí podría en Python. Irrelevante en la práctica.
- **Longitudes**: Python cuenta puntos de código; Rust, `char`s (valores
  escalares). Coinciden salvo en surrogados sueltos, imposibles en `String`.

## Divergencias a revisar

- La de `\w`/`\b` del crate `regex` con marcas combinantes en
  `mask_protected` directo (arriba) y la aproximación `isdigit` con
  fracciones.
- El logging de diagnósticos (`CORRECTION_MODEL_RESULT` /
  `CORRECTION_VALIDATION_RESULT`) no está en el núcleo: lo hará el residente
  al integrar, para mantener `stemal-core` sin E/S.
- Parámetros de muestreo más allá de `temperature`/`top_p`/`max_tokens`
  (`repeat_penalty`, `top_k`, `min_p`, `seed`): verificar en F5 contra los
  valores por defecto de llama-cpp-python y llama-server.

## Verificación

```
cargo test   # 37 tests, todos en verde
```

Diferencial de Claude (4.102 textos: 102 de evaluación + 4.000 generados,
mask/split 3/split 120/validate contra el Python original): **0 diferencias**
sin marcas combinantes forzadas; con `MARKS=1`, 187 diferencias solo en
mask, todas de la divergencia `\b` con marcas descrita arriba.

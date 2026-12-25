# F0 — Mediciones de la línea base (Python actual)

Objetivo: saber cuánto consume y cuánto tarda hoy Stemal, para poder justificar la migración a Rust frente a estos números (línea base **B**) y frente a la variante con descarga tras inactividad (línea base **C**, pendiente de implementar si se decide medirla).

## Preparación

- Cierra Stemal del todo y vuelve a abrirlo como lo usas normalmente (arranque sin ventana).
- Abre el Administrador de tareas, pestaña **Detalles**, y localiza los procesos `pythonw.exe` de Stemal. Anota la memoria de cada uno y la suma.
- Ten a mano un bloc de notas o un documento donde pegar texto y corregirlo.

## Textos de prueba

- **Corto (~10 palabras):** `Ayer estube estudiando para el examen de informatica.`
- **Medio (~60 palabras):** `Ayer estube en la biblioteca preparando el examen de informatica y despues fui a casa a terminar el trabajo de la asignatura. Tambien tenia que preparar la presentacion del proyecto y revisar los apuntes de la semana pasada, porque el miercoles tenemos la entrega final y todavia me faltan dos apartados por completar con calma.`
- **Largo (~300 palabras):** repite el texto medio cinco veces seguidas.

## Qué medir

| # | Medida | Cómo |
|---|---|---|
| 1 | RAM al arrancar | Suma de `pythonw.exe` nada más abrir Stemal, sin corregir nada. |
| 2 | Primera corrección en frío | Pega el texto medio, selecciónalo, pulsa el atajo y cronometra hasta que el texto corregido aparece pegado. |
| 3 | RAM tras la primera corrección | Suma de `pythonw.exe` justo después. |
| 4 | Corrección en caliente | Repite con el texto medio otras dos veces y cronometra cada una. |
| 5 | Texto corto y largo en caliente | Cronometra una corrección del corto y una del largo. |
| 6 | RAM tras 10 min sin usarlo | Deja Stemal abierto sin corregir 10 minutos y vuelve a sumar. |
| 7 | CPU en reposo | En Detalles, comprueba que la CPU de Stemal es ~0 % en reposo. |

## Resultados

| Medida | Valor |
|---|---|
| RAM al arrancar | |
| Primera corrección en frío (60 palabras) | |
| RAM tras la primera corrección | |
| Corrección en caliente 1 (60 palabras) | |
| Corrección en caliente 2 (60 palabras) | |
| Texto corto en caliente (10 palabras) | |
| Texto largo en caliente (300 palabras) | |
| RAM tras 10 min sin usarlo | |
| CPU en reposo | |

Notas: modelo `gemma-4-E2B-it-UD-Q4_K_XL.gguf`, Lenovo LOQ (RTX 4050, 16 GB). Anota también si el PC acababa de encenderse o llevaba horas encendido, porque la primera carga tras reinicio es la peor.

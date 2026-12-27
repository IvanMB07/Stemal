# stemal (residente Win32): F2 portapapeles + F4 residente

Binario residente de Stemal para Windows 11: atajo global, bandeja del sistema,
flujo de portapapeles (Ctrl+C → corregir → Ctrl+V → restaurar) y cliente del
sidecar `llama-server` detrás del trait `Inferencer` de `stemal-core`.

> **Estado honesto:** la rev1 (commit 891c503) la compilaste y probaste tú en
> Windows real: 108/108 tests del residente, restauración del portapapeles
> correcta, corrección con modelo real en caliente en ~314–339 ms. **Los cambios
> de F7 (este documento, `CAMBIOS.md` sección F7) no se han compilado ni
> ejecutado en Windows por mí**: solo 110 tests de lógica pura en Linux,
> `clippy -D warnings` y comprobación de tipos Win32. Los tres scripts de
> PowerShell **no se han podido ejecutar** (no hay PowerShell en mi entorno).

## Contenido y estructura

Puro (compila y se prueba en cualquier sistema):

| Módulo | Qué hace |
|---|---|
| `hotkey` | `parse_hotkey` del Python (mismos mensajes), conversión al control `msctls_hotkey32` |
| `config` | `%APPDATA%\Stemal\settings.json`: bytes idénticos a `json.dumps(..., ensure_ascii=False, indent=2)` (sin salto final), conserva claves desconocidas (reordenadas alfabéticamente), copia `.corrupt` antes de sobrescribir un fichero ilegible |
| `diagnostics` | `%LOCALAPPDATA%\Stemal\diagnostics.log`, rotación manual a 512 KiB → `.log.old` |
| `flow` | Máquina de estados del portapapeles sobre el trait `Desktop` (+ 55 tests con un escritorio simulado con reloj virtual y línea de tiempo de eventos) |
| `http` | Cliente HTTP del sidecar (`ureq`), cuerpo de la petición, `wait_ready` (tests con servidor simulado en `TcpListener`) |
| `sidecar_cfg` | Argumentos de `llama-server`, límites de `STEMAL_CTX`/`STEMAL_NGL`, elección de la GPU dedicada por nombre, filtro del final del log del hijo, citado de línea de comandos, búsqueda del exe, plazo de inactividad |
| `wstr` | UTF-16 ↔ `String`, copia a búferes fijos |
| `debug_inferencer` | Inferencia falsa para probar el portapapeles sin modelo |

Solo Windows (`#[cfg(windows)] mod win`): `clipboard`, `desktop` (impl. de `Desktop`),
`registry` (clave Run), `sidecar` (Job object + proceso hijo + `SidecarClient: Inferencer`),
`worker` (hilo de trabajo), `dialog` (atajo y selector de modelo), `app` (ventana oculta,
bandeja, menú, bucle de mensajes).

## Cómo integrarlo

1. Descomprime sobre la raíz del repo (el `Cargo.toml` raíz solo añade `crates/stemal` a `members`; `Cargo.lock` incluido).
2. En Windows: `cargo build --release -p stemal` → `target\release\stemal.exe`.
3. Pruebas en Linux/Windows de la parte pura: `cargo test -p stemal` (110 tests).

## Cómo se comprobó (y qué NO significa)

* **`cargo check --target x86_64-pc-windows-msvc` no fue posible aquí**:
  `rustup target add` falla en este entorno (`static.rust-lang.org` bloqueado, HTTP 403),
  así que no hay `rust-std` para ese target. **No hay resultado de compilación MSVC mío.**
* Alternativa: `RUSTFLAGS="--cfg windows"` sobre el host Linux, de modo que el crate
  `windows` expone sus bindings reales y rustc comprueba **tipos, firmas y features** de
  cada llamada Win32. Hay que parchear tres crates (`windows-link`, `windows-strings`,
  `serde_core`; usan `std::os::windows` o enlazan DLL). Es reproducible desde el repo:
  `SHIM=/dir/nuevo tools/make-shim.sh` copia las versiones exactas de `Cargo.lock` desde
  `~/.cargo/registry`, aplica los parches con `sed` y **falla si alguno no se aplica**;
  `SHIM=/dir/nuevo tools/wincheck.sh` ejecuta `cargo check` y `cargo clippy -D warnings`
  con `--all-targets`. Resultado actual: 0 errores, 0 avisos.
* Se comprobó que la verificación detecta errores reales (se introdujo un error de tipos a propósito: 2 errores).
* Esto **no** prueba: enlazado, manifiesto, ejecución, ni que las APIs hagan lo que se espera.
  Los módulos `win/*` no tienen tests unitarios: solo los cubre la comprobación de tipos.

Revisión manual de puntos que los tipos no cubren (y que suelen fallar):

* `CreateMutexW` devuelve `Ok` aunque el mutex ya exista; la detección usa `GetLastError() == ERROR_ALREADY_EXISTS` justo después. Si el wrapper de `windows` llegara a limpiar el último error, se vería como **dos instancias a la vez** (ver prueba 2).
* `TrackPopupMenu` con `TPM_RETURNCMD` devuelve el id del comando dentro de un `BOOL` (se lee `.0`).
* `HKM_GETHOTKEY`: byte bajo = VK, byte alto = `HOTKEYF_*` (Shift 1, Ctrl 2, Alt 4). `HKM_SETRULES` y los tres mensajes están como constantes numéricas propias.
* `SetClipboardData`: tras éxito el sistema es dueño de la memoria (no se libera); solo se libera en fallo.
* `GetAsyncKeyState` devuelve `i16`: se comprueba el bit 15.
* `NOTIFYICONDATAW`: `szInfo` admite 255 unidades UTF-16 y `szTip` 127; `copy_to_fixed` trunca sin partir pares sustitutos.

## Decisiones

**Flujo** (`flow.rs`, port de `windows_text.py` solo en su vía de portapapeles)
* Ventana de destino fijada en el hilo de la interfaz al pulsar el atajo. Cada vez que se va a enviar un acorde, el orden es: esperar a que se suelten las teclas → releer `window_info` (primer plano, PID, UIPI, terminal) → leer portapapeles previo y secuencia → enviar el acorde. Igual en la re-copia y justo antes de pegar (donde además se comprueba que el portapapeles sigue siendo el nuestro). Un destino del propio proceso de Stemal se rechaza.
* Detección de terminales por clase exacta/prefijo **y** ejecutable, sin subcadenas (sin falsos positivos como `windows.ui.core.corewindow` o `vte` dentro de otro nombre). Si no se puede obtener la clase → terminal. Copiar y pegar son simétricos: Ctrl+C/Ctrl+V en aplicaciones normales; Ctrl+Shift+C/Ctrl+Shift+V en terminales; Shift+Insert para PuTTY. **Limitación documentada:** el terminal integrado de VS Code y de JetBrains se ve como editor (Ctrl+C/Ctrl+V). En un terminal, si la selección corregida coincide con el portapapeles previo, la copia expira (comportamiento heredado del Python).
* Se espera (sondeo de 5 ms, máx. 200 ms) a que se suelten **todos** los modificadores (Ctrl, Shift, Alt, Win; izquierdo y derecho por separado) y la tecla del atajo; las que sigan pulsadas se sueltan dentro del mismo acorde. Los acordes usan `VK_LCONTROL`/`VK_LSHIFT`; las teclas extendidas (Insert, AltGr, Win, flechas…) llevan `KEYEVENTF_EXTENDEDKEY`. Un acorde = una llamada a `SendInput`. Si Windows inyecta solo una parte, se sueltan **solo** las teclas realmente pulsadas (`chord[..sent]`), se registra `GetLastError` y **no se reintenta**. Una copia parcial se distingue (`CopyPartial`) y, si llega a aterrizar, se restaura el portapapeles; un pegado parcial espera `paste_settle_ms` antes de restaurar.
* Sincronización con `GetClipboardSequenceNumber`, sin sleeps como mecanismo principal. No se vacía el portapapeles antes de copiar (en terminales además se exige contenido distinto del anterior, como el Python). Techo de espera 650 ms (equivale a 50 + 40×15 del Python).
* **Secuencia propia (medido en tu PC):** tras escribir nosotros, la secuencia avanza +3 entre leerla con el portapapeles abierto (`open`) y tras cerrarlo (`closed`) (`closed = open + 3`; causa probable: formatos sintetizados al cerrar [Inferencia]). La versión anterior trataba ese salto como escritura ajena y nunca restauraba. Ahora «lo nuestro» es un **rango** `open..=closed+8` **y** que el texto sea el escrito (`Expect::Ours`): una escritura ajena con otro texto se detecta aunque caiga dentro del margen. Escrituras y borrados comprueban lo esperado **con el portapapeles ya abierto y antes de `EmptyClipboard`**; la lectura del contenido previo y su secuencia se hacen bajo una sola apertura (secuencia antes y después iguales). Si otra aplicación escribió, se registra `CLIPBOARD_RESTORE_SKIPPED` y no se toca.
* Antes de pegar: re-copia, compara con el original y comprueba ventana (`SELECTION_CHANGED`, `WINDOW_CHANGED`). Una corrección vacía se rechaza (`EmptyCorrection`) sin tocar nada. Si la ventana cambia o alguien escribe en el portapapeles tras escribir el texto corregido, no se pega y se restaura.
* **Único retardo fijo:** `paste_settle_ms = 120` tras Ctrl+V y antes de restaurar. No existe señal fiable de que el destino ya leyó el portapapeles. El renderizado diferido (`WM_RENDERFORMAT`) se descartó: un gestor de portapapeles de terceros podría pedir el formato y dar una falsa señal de «pegado», con restauración prematura y pegado erróneo silencioso. Ajustable con `STEMAL_PASTE_SETTLE_MS` (0–2000).
* Límite de selección `>= 50000` caracteres, como el Python.
* **UIPI:** antes de tocar nada se mira `TokenElevation` del proceso destino; elevado (o token inaccesible con `ACCESS_DENIED`) y Stemal no elevado → `TARGET_BLOCKED_UIPI`, mensaje al usuario, cero teclas, cero cambios. Si no se puede determinar, se trata igual que bloqueado. **Limitación:** se detecta elevación, no el nivel de integridad exacto ni UIAccess.
* **Escrituras temporales:** primero los tres formatos `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory=0` y `CanUploadToCloudClipboard=0`, y **después** `CF_UNICODETEXT`. Los identificadores se validan (`RegisterClipboardFormatW` = 0 es error y nunca se cachea) y todos los bloques `HGLOBAL` se reservan **antes** de abrir/vaciar el portapapeles. Si algo falla tras vaciar, se vuelve a vaciar y se deja vacío (`Dirty`): nunca queda el texto sin sus exclusiones; el flujo intenta entonces restaurar el contenido previo. La **restauración no es transitoria** (sin formatos de exclusión): es contenido del usuario y debe poder entrar en el historial. El propietario es la ventana oculta de la interfaz (con propietario nulo `SetClipboardData` falla tras `EmptyClipboard`); el hilo de trabajo la usa para `OpenClipboard`, que no exige afinidad de hilo, y esa ventana no se destruye hasta que el hilo de trabajo ha terminado. Un contenido de texto de más de 16 Mi unidades UTF-16 es `TooLarge` y aborta antes del Ctrl+C.
* `OpenClipboard` con 10 intentos × 15 ms (máx. ~150 ms); después `ClipboardBusy`.
* Lectura UTF-16 estricta: un surrogate suelto no se convierte en U+FFFD (se escribiría alterado).
* **Restauración solo de texto** (como acordamos). Si el contenido previo no es texto puro (imagen, archivos…) se **aborta antes de enviar ninguna tecla** (`ClipboardUnpreservable`, también al pegar). **Corrección F7:** la rev1 documentaba esto pero el código solo abortaba con textos enormes y vaciaba el portapapeles con una imagen (lo que viste en las pruebas). Limitación que sigue: un portapapeles *mixto* (imagen + texto, p. ej. una imagen copiada desde un navegador) se lee como texto y se restaura solo el texto; no se ha añadido detección de formatos de imagen porque abortaría con cualquier copia de Excel/Office. La alternativa (snapshot por lista blanca de formatos) queda como decisión abierta para F6. Los textos con formato enriquecido pierden el formato al restaurarse.

**Sidecar** (`win/sidecar.rs`, `sidecar_cfg.rs`, `http.rs`)
* El hijo se lanza al pulsar el atajo, **antes** del Ctrl+C; la espera a `/health` ocurre en la primera petición. Así la carga del modelo se solapa con la captura.
* `127.0.0.1`, puerto efímero (se reserva y se suelta justo antes), `--api-key` de 256 bits de `BCryptGenRandom`, `--no-webui`. **Identidad:** antes de enviar texto se comprueba que `/health` devuelve `{"status":"ok"}` y que una petición con clave errónea recibe 401; el hijo se consulta vivo antes y después de cada sondeo, así que otro proceso que gane la carrera del puerto no recibe el texto. La clave va en la línea de comandos (visible para procesos del mismo usuario): `--api-key-file` no se adoptó (un proceso del mismo usuario también puede leer el fichero; [No verificado] que `b13710` lo soporte).
* **GPU dedicada por nombre** (medido en tu PC: `--device Vulkan1`, RTX 4060 Laptop; la integrada enumera primero): al lanzar, el residente ejecuta una vez `llama-server --list-devices` (con plazo y salida a fichero), elige por nombre (NVIDIA/GeForce/RTX/GTX/Quadro, Radeon RX/Pro, Arc… frente a Intel UHD/Iris, «Radeon(TM) Graphics», Vega…) y pasa `--device <id>`. `STEMAL_DEVICE=<id>` fuerza uno; `auto` o vacío = heurística; si no hay candidata no se pasa `--device`. [Inferencia]: el formato de `--list-devices` (`  Vulkan1: NVIDIA GeForce RTX 4060 Laptop GPU (8188 MiB, 7000 MiB free)`) está supuesto, no medido.
* **Razonamiento desactivado:** la petición lleva `chat_template_kwargs: {enable_thinking: false}`. Medido por ti con `b13710`: 509 tokens ocultos / 5,25 s sin él → 17 tokens / 461 ms con él.
* **Salida del hijo:** stdout/stderr a `%LOCALAPPDATA%\Stemal\llama-server.log` (se trunca en cada lanzamiento, así que está acotado por la vida de un servidor; stdin = NUL), sin depender de `--log-file`. Si el hijo muere, se vuelcan al diagnóstico las últimas 20 líneas **filtradas** (se descartan las que mencionan prompt/content/message/role/text/input o llevan barras invertidas, y se truncan a 200 caracteres).
* **`-np 1` imprescindible:** con varios slots el contexto se reparte y el prompt de sistema (~900 tokens) podría no caber. `-ngl 99 -c 4096` por defecto (`STEMAL_NGL`, `STEMAL_CTX`).
* Petición con `temperature=0.0`, `top_p=1.0`, `repeat_penalty=1.0`, `stream=false`, `cache_prompt=true` y `max_tokens` del contrato. Solo se acepta `finish_reason == "stop"` con contenido no vacío; cualquier otra cosa es `InvalidResponse`. Los cuerpos se leen con límite explícito (1 MiB) y solo tras comprobar el estado. `"model":"stemal"` se envía sin `--alias`: se supone que el servidor solo lo devuelve [No verificado].
* Job object con `KILL_ON_JOB_CLOSE`. Orden: `CREATE_SUSPENDED` → asignar al Job → `ResumeThread`, de modo que el hijo no puede sobrevivir a Stemal ni un instante. Un Job por lanzamiento.
* Política de errores: **un** relanzamiento por petición si no hay conexión o el hijo está muerto; 503 con el hijo vivo = ocupado (no se relanza); `Timeout` o error de E/S a mitad de petición **matan al hijo** (puede seguir generando) y se espera a su muerte antes de lanzar otro; `Drop` = `TerminateProcess` + espera de hasta 5 s. Un fallo de `/health` fatal (401/404/cuerpo inesperado) es `Unavailable` inmediato. Plazos de sondeo = mín(2 s, tiempo restante). En Windows conectar a un puerto cerrado de localhost no falla al instante (~2 s): se usa `timeout_connect` de 500 ms y los timeouts de conexión/resolución se clasifican como «sin conexión», no como `Timeout` (el fallo real de `connection_refused_is_unavailable`).
* Cierre tras 10 min de inactividad con un único temporizador (`SetTimer`) que solo existe mientras hay sidecar; sin despertares periódicos.
* Búsqueda de `llama-server.exe`: `STEMAL_LLAMA_SERVER` → `<carpeta del exe>\llama\` → `<carpeta del exe>\llama-server.exe`. Ya no se busca en `Stemal-spike`.
* Sin async ni tokio: bucle de mensajes Win32 + **un** hilo de trabajo permanente (dueño único del sidecar y del escritorio; recibe órdenes por un canal `mpsc`). **No es «sin cerrojos»:** hay un `Mutex` para la cola de avisos (hilo de trabajo → interfaz), otro dentro de `SidecarClient` (solo porque `Inferencer` exige `Sync`) y el del fichero de diagnóstico; ninguno se mantiene durante un diálogo ni se comparte entre interfaz y trabajo más allá de la cola de avisos.

**Dependencias** (además de `stemal-core`, que ya trae `regex`)
* `windows` 0.101 (solo `cfg(windows)`): bindings oficiales; 17 features (se añadió `Win32_Storage_FileSystem` para redirigir la salida del hijo).
* `serde_json`: configuración y cuerpos HTTP. Arrastra `serde_core`, `itoa`, `memchr` y `zmij`; no está contado en la cifra de `ureq`. No se usa `preserve_order` (añadiría `indexmap`): las claves desconocidas de `settings.json` se conservan pero quedan ordenadas alfabéticamente.
* `ureq` 3 con `default-features = false` (sin TLS, compresión ni cookies). Coste según `cargo tree`: **9 crates** propios de `ureq` (`ureq-proto`, `http`, `httparse`, `bytes`, `base64`, `itoa`, `log`, `percent-encoding`, `utf8-zero`) **más** los de `serde_json` arriba (`itoa` se comparte). No entra ningún crate de TLS. `http.rs` está aislado y es sustituible por un cliente sobre `TcpStream`.
* Nada más: sin `chrono`, `rand`, `anyhow`, `tracing`.
* **Perfil de release:** el `Cargo.toml` raíz impone `[profile.release]` a todo el workspace (`lto = true`, `opt-level = "s"`, `strip = true`), también a `stemal-core`.

**Residente**
* Ventana de nivel superior **nunca visible** (no solo de mensajes: esas no reciben `TaskbarCreated`). `TaskbarCreated` re-añade el icono.
* Menú nativo en clic izquierdo y derecho: atajo…, modelo…, iniciar con Windows (marcado), diagnóstico, salir. Patrón `SetForegroundWindow` + `WM_NULL` para que el menú se cierre al hacer clic fuera.
* Atajo: diálogo propio con `msctls_hotkey32`; no admite tecla sola ni solo Shift, y `parse_hotkey` exige Ctrl, Alt o Win. Cambio con retroceso: si no se puede registrar el nuevo, se vuelve a registrar el anterior. El control **no puede mostrar la tecla Windows**: si el atajo actual la usa, el diálogo arranca **vacío** con un aviso y Aceptar exige elegir uno conscientemente (ya no cambia el atajo en silencio). Estado del diálogo por instancia (sin global), `IsDialogMessageW` para Tab/Esc/Intro [No verificado en Windows], y un `WM_QUIT` recibido dentro del diálogo se reenvía al bucle principal.
* **Modales y salida:** mientras hay un menú o diálogo abierto (o se está saliendo) se ignoran el atajo y la bandeja. Salir quita primero icono y atajo, cancela el trabajo en curso, ordena `Shutdown` al hilo de trabajo y **espera** a que termine (hasta 5 s) antes de destruir la ventana (propietaria del portapapeles); nada se pega una vez pedida la salida.
* Instancia única: mutex `Local\Stemal.Rust.SingleInstance` (el Python usa `Local\Stemal.SingleInstance`).
* Arranque con Windows: valor **`StemalRust`** en `HKCU\...\Run` (el instalador lo crea; el Python usa `Stemal`). Al activarlo desde el menú también se elimina una marca `StartupApproved` de «desactivado» si existía. El registro **solo se toca al alternar la casilla del menú** (no en cada arranque ni con `STEMAL_CONFIG_PATH`); el menú muestra el estado real del registro; si la operación falla, la configuración no cambia y se avisa; se rechaza una ruta de ejecutable vacía o no Unicode.
* Configuración: **misma ruta y formato** que el Python (bytes idénticos, probado contra la salida de `json.dumps`). **Coexistencia con el Python solo es real con otro atajo y otra configuración** (`STEMAL_CONFIG_PATH`): comparten `settings.json` y los dos intentarían registrar el mismo atajo. Un `settings.json` ilegible se copia a `settings.json.corrupt` antes de sobrescribirlo y se avisa.
* Avisos: globo de la bandeja (`NIF_INFO`). Estado de la corrección: sin cambios → aviso informativo; errores → globo de error con el mensaje en español.
* Una corrección a la vez (`busy`); un segundo atajo durante una corrección avisa y se ignora.
* Un pánico en el hilo de trabajo se captura (`catch_unwind`), se registra **solo la ubicación** (nunca el mensaje, que podría contener texto) y se avisa.
* Icono estándar del sistema (`IDI_APPLICATION`): sin recursos. Sin manifiesto: los controles tienen aspecto clásico y no hay `longPathAware`/`supportedOS`. DPI: `PerMonitorV2` por código.

**Diagnóstico** (`diagnostics.log`): solo metadatos (etapa, códigos de error, recuentos de caracteres, clase de ventana y ejecutable de destino, secuencias del portapapeles). **Nunca** texto seleccionado ni corregido. Marcas de tiempo en UTC (`+00:00`). Rotación manual a `.log.old` con 512 KiB.

## F7: instalación y sustitución del Python

Carpeta fija `%LOCALAPPDATA%\Programs\Stemal` (ya contiene `models\`):

```
Stemal\stemal.exe
Stemal\llama\llama-server.exe (+ DLL)   build Vulkan b13710, SHA256 0fc304dd…fd0e4
Stemal\llama\.build-sha256              marca de lo instalado
Stemal\models\*.gguf                    no lo toca ningún script
Stemal\install-state.json                estado original del arranque del Python
```

| Script | Qué hace |
|---|---|
| `scripts/install-stemal-rust.ps1` | Compila en release, instala llama-server **verificando el SHA256 al descargar** (no en cada arranque; si la marca coincide no vuelve a descargar), copia `stemal.exe`, desactiva el arranque del Python **sin borrar su clave Run**, registra `Run\StemalRust`, arranca Stemal. Idempotente. Opciones: `-SkipBuild`, `-NoAutostart`, `-KeepPythonStartup`, `-NoStart`, `-InstallDir`. |
| `scripts/rollback-stemal-python.ps1` | Detiene el `stemal.exe` de la carpeta, quita `StemalRust`, restaura el arranque del Python a su estado original; `-StartPython` lo inicia; `-RemoveFiles` borra solo `stemal.exe`, `llama\` e `install-state.json`. |
| `scripts/measure-ram.ps1` | Mide Working Set y memoria privada en reposo, tras una corrección y tras `-IdleMinutes` (11) de inactividad, y cuándo desaparece `llama-server`. `-Target Python` mide el Python; con los dos JSON imprime la comparación. |

* **Cómo se desactiva el Python sin borrarlo:** `HKCU\...\Explorer\StartupApproved\Run\Stemal` = `03 00 00 00` + FILETIME, que es lo que escribe el Administrador de tareas al desactivar un elemento. [No verificado en tu PC] el formato exacto (documentado solo por ingeniería inversa); el script guarda el valor original en base64 para restaurarlo.
* **Mismos ajustes y atajo:** `settings.json` compartido, Ctrl+Alt+A por defecto.
* **Exclusión mutua con el Python:** la versión Rust toma `Local\Stemal.Rust.SingleInstance` **y** `Local\Stemal.SingleInstance` (el del Python, `stemal/instance.py`). Si el Python ya corre, la Rust muestra un aviso y sale con código 2; si la Rust corre, el Python ve su mutex ocupado y se comporta como con una segunda copia suya. Con `STEMAL_CONFIG_PATH` definido (pruebas con otro atajo) no se toma el mutex del Python y pueden convivir. [No verificado] el comportamiento del lado Python, solo su nombre de mutex en el código.
* **Medición final:** no realizada (requiere tu PC). Referencia ya medida: Rust en reposo 1,4 MB privados / ~11,6 MiB working set; Python ~150 MB (dato tuyo).

## Variables de entorno (solo pruebas)

`STEMAL_CONFIG_PATH`, `STEMAL_LOG_PATH`, `STEMAL_LLAMA_SERVER`, `STEMAL_NGL` (0–999), `STEMAL_CTX` (2048–32768), `STEMAL_DEVICE`; los valores fuera de rango se descartan y se anota en el diagnóstico solo el nombre de la variable,
`STEMAL_COPY_TIMEOUT_MS` (100–5000), `STEMAL_PASTE_SETTLE_MS` (0–2000) y
**`STEMAL_DEBUG_FAKE_INFERENCE=1`** (exactamente `1`; cualquier otro valor lo desactiva): omite modelo y servidor y «corrige» colapsando la primera letra duplicada («Holaa» → «Hola») pasando por el mismo `correct()` y la misma validación.

## Lo que no he podido verificar sin un Windows real

Medido por ti en la versión anterior (ya no es incertidumbre): compila y enlaza con MSVC; `-np 1`, `--device`, `--api-key`, `--no-webui` funcionan en `b13710`; `/health` responde tras la carga (~2,7 s); el modelo carga en 2,6 s a 102–114 tok/s en la RTX 4060; RAM en reposo 1,4 MB privados / ~11,6 MiB de working set; `closed = open + 3`.

Sigue sin verificar (esta versión corregida **no** se ha compilado ni ejecutado en Windows):

1. Que la versión corregida compile y enlace con MSVC (solo tipos y clippy aquí).
2. Que la corrección de `connection_refused_is_unavailable` funcione en Windows: está razonada y cubierta por un test de clasificación de errores que no depende del SO, pero [Inferencia] sobre el comportamiento real de `ureq`/WinSock.
3. Que `closed = open + 3` sea siempre +3 (el margen es +8) y que la restauración funcione ahora; el diagnóstico `CLIPBOARD_WRITE_SEQ open=… closed=…` se mantiene.
4. Que Win+V y la nube respeten los tres formatos de exclusión.
5. Detección UIPI en casos reales (app elevada, UWP, escritorio remoto).
6. Que `SendInput` entregue el acorde en cada aplicación; Ctrl+Shift+V en terminales; Shift+Insert en PuTTY [No verificado]; terminal integrado de VS Code/JetBrains (limitación); copiar con **selección vacía** en editores (copia la línea: riesgo conocido).
7. Globos de la bandeja.
8. Formato de salida de `llama-server --list-devices` (supuesto), 401 en `/v1/chat/completions` con clave errónea en `b13710`, `finish_reason == "stop"`, existencia de `--api-key-file` y comportamiento de `"model"` sin `--alias`.
9. Redirección de la salida del hijo con `STARTF_USESTDHANDLES` (código nuevo, solo tipos).
10. `IsDialogMessageW` con Intro/Esc en la clase propia del diálogo, `WM_QUIT` dentro del diálogo, secuencia de salida con trabajo en curso, `TaskbarCreated`, arranque con Windows.
11. Granularidad de `sleep` (~15 ms) y la carrera del puerto efímero.

## Qué probar primero en tu PC

**Paso 0 — sin modelo ni servidor (lo más arriesgado y lo que más valor da):**
```
set STEMAL_CONFIG_PATH=%TEMP%\stemal-test.json
set STEMAL_DEBUG_FAKE_INFERENCE=1
target\release\stemal.exe
```
Escribe «Holaa mundo» en el Bloc de notas, selecciónalo, Ctrl+Alt+A. Debe quedar «Hola mundo» y tu portapapeles anterior intacto. Después abre «Diagnóstico» desde el icono y mira: `TARGET`, `CAPTURED chars=…`, `CLIPBOARD_WRITE_SEQ open=… closed=…`, `PASTED`. Tres cosas a mirar: (a) `open` y `closed` (debería seguir siendo +3), (b) que **ya no** aparezca `CLIPBOARD_RESTORE_SKIPPED reason=sequence_changed` tras tu propia escritura, (c) que la prueba `cargo test -p stemal` pase 110/110, incluida `connection_refused_is_unavailable`.

**Paso 1 — con modelo:** quita `STEMAL_DEBUG_FAKE_INFERENCE`, elige el GGUF en el menú y repite en el Bloc de notas. Mide la primera corrección en frío (carga del modelo solapada con la captura) y la segunda en caliente.

**Matriz de aplicaciones (por riesgo, de mayor a menor):**

| Aplicación | Qué se comprueba |
|---|---|
| Bloc de notas | Camino feliz; restauración |
| Windows Terminal (PowerShell) y `cmd` clásico | Ctrl+Shift+C; que **nunca** llegue un Ctrl+C (SIGINT) a un proceso en marcha (`ping -t`) |
| VS Code y navegador (`<textarea>`, Gmail, Google Docs) | Selección vacía (copia la línea), editores que interceptan Ctrl+C/V, undo tras el pegado |
| Word y Outlook | Texto enriquecido: pierden formato al restaurarse el portapapeles (limitación conocida); undo |
| Slack, Discord, Teams (Electron) | Entrega del acorde; latencia al pegar |
| Escritorio remoto (mstsc) y una app **elevada** (Bloc de notas como administrador) | Escritorio remoto: sincronización del portapapeles remoto; elevada: aviso UIPI, y que **no** se toque nada |
| Con una imagen en el portapapeles | El flujo **aborta antes de enviar teclas** (`ClipboardUnpreservable`) y deja la imagen intacta |

Regla para depurar un fallo: lo primero es `diagnostics.log` (códigos `COPY_NO_RESULT`, `SELECTION_CHANGED`, `PASTE_PARTIAL`, `TARGET_BLOCKED_UIPI`…). Si el pegado llega tarde o restaura demasiado pronto en una aplicación lenta, sube `STEMAL_PASTE_SETTLE_MS`.

## Limitaciones conocidas

* **«Haber si» → «Habrá si»** (`typo_19`): el validador de `stemal-core` rechaza 1 palabra → 2 y deja pasar este caso; el guard no se ha tocado (pendiente de decidir contigo).

Restauración solo de texto; UIPI por elevación (no por nivel de integridad); el diálogo no captura la tecla Windows; icono genérico; marcas de tiempo en UTC; el texto seleccionado pasa por el historial de Win+V cuando la aplicación de destino lo copia con su propio Ctrl+C (no controlamos eso, solo nuestras escrituras temporales); `settings.json` compartido con la versión Python salvo `STEMAL_CONFIG_PATH`.

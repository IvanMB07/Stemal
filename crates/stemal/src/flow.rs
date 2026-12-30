//! Flujo de captura y sustitución por portapapeles, independiente de Windows.
//!
//! Port de `stemal/windows_text.py` (solo la vía del portapapeles) con las
//! mejoras del plan: sincronización por `GetClipboardSequenceNumber` en lugar
//! de sleeps, acorde de teclas en una sola llamada, detección de ventanas
//! elevadas (UIPI) antes de tocar nada y restauración del portapapeles solo
//! si la secuencia sigue siendo la nuestra.
//!
//! Todo el acceso al sistema pasa por el trait [`Desktop`]: en Windows lo
//! implementa `win::desktop`, y en las pruebas un escritorio simulado.

use std::fmt;

pub type WindowId = isize;

// Teclas virtuales. Se usan siempre las variantes izquierda/derecha: las
// genéricas (VK_SHIFT, VK_CONTROL, VK_MENU) no distinguen cuál está pulsada.
pub const VK_LSHIFT: u16 = 0xA0;
pub const VK_RSHIFT: u16 = 0xA1;
pub const VK_LCONTROL: u16 = 0xA2;
pub const VK_RCONTROL: u16 = 0xA3;
pub const VK_LMENU: u16 = 0xA4; // Alt izquierdo
pub const VK_RMENU: u16 = 0xA5; // Alt derecho (AltGr en teclado español)
pub const VK_LWIN: u16 = 0x5B;
pub const VK_RWIN: u16 = 0x5C;
pub const VK_INSERT: u16 = 0x2D;
/// Teclas que `SendInput` debe marcar con `KEYEVENTF_EXTENDEDKEY` para que
/// no se interpreten como su equivalente del teclado numérico (Insert/Supr/
/// Inicio/Fin/RePág/AvPág/flechas), ni AltGr/Ctrl derecho/Windows sin extensión.
pub fn is_extended_key(vk: u16) -> bool {
    matches!(
        vk,
        VK_RCONTROL
            | VK_RMENU
            | VK_LWIN
            | VK_RWIN
            | 0x5D // VK_APPS
            | 0x21
            ..=0x28 // PRIOR, NEXT, END, HOME, flechas
            | VK_INSERT
            | 0x2E // VK_DELETE
            | 0x6F // VK_DIVIDE
            | 0x90 // VK_NUMLOCK
    )
}

pub const VK_C: u16 = 0x43;
pub const VK_V: u16 = 0x56;

/// Todas las teclas modificadoras: hay que esperar a que estén sueltas.
const MODIFIERS: [u16; 8] = [
    VK_LSHIFT,
    VK_RSHIFT,
    VK_LCONTROL,
    VK_RCONTROL,
    VK_LMENU,
    VK_RMENU,
    VK_LWIN,
    VK_RWIN,
];

/// Como el Python: `if len(selected) >= 50000`.
pub const MAX_SELECTION_CHARS: usize = 50_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Uipi {
    /// Se pueden enviar teclas a la ventana.
    Allowed,
    /// La ventana tiene más privilegios (elevada): `SendInput` fallaría en silencio.
    Blocked,
    /// No se ha podido determinar; se trata como bloqueada.
    Unknown,
}

#[derive(Clone, Debug)]
pub struct WindowInfo {
    pub pid: u32,
    pub class_name: Option<String>,
    pub exe_name: Option<String>,
    pub uipi: Uipi,
}

/// Un formato del portapapeles respaldado por memoria global, copiado tal
/// cual para poder restaurarlo después (imagen, archivos, HTML, RTF...).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardFormat {
    pub id: u32,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipContent {
    Empty,
    Text(String),
    /// Contenido completo conservable: los formatos con memoria global que
    /// hay que restaurar tal cual. `text` es el texto plano si lo había
    /// (para comparar con la selección en terminales).
    Preserved {
        text: Option<String>,
        formats: Vec<ClipboardFormat>,
    },
    /// Hay datos, pero ninguno es texto. Solo lo devuelve la lectura ligera
    /// de texto; la lectura de conservación devuelve `Preserved` o
    /// `Unpreservable`.
    Other,
    /// Hay texto, pero demasiado grande para la lectura ligera de texto.
    TooLarge,
    /// El contenido no se puede conservar sin riesgo (formato especial sin
    /// memoria global, datos no entregados o demasiado grande): no se
    /// empieza el flujo y no se toca nada.
    Unpreservable,
}

impl ClipContent {
    /// Texto plano del contenido, si lo hay.
    pub fn text(&self) -> Option<&str> {
        match self {
            ClipContent::Text(text) => Some(text),
            ClipContent::Preserved { text, .. } => text.as_deref(),
            _ => None,
        }
    }
}

/// Margen que se tolera por encima del último valor de secuencia observado
/// tras nuestra propia escritura. En Windows 11 la secuencia avanzó siempre
/// +3 entre leerla con el portapapeles abierto y leerla tras cerrarlo
/// (medido; probablemente formatos sintetizados al cerrar [Inferencia]).
pub const SEQ_SLACK: u32 = 8;

/// Condición que debe cumplirse, con el portapapeles ya abierto y antes de
/// vaciarlo, para que una escritura o un borrado sigan adelante.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expect {
    /// Secuencia exacta: se acaba de leer el portapapeles (nada escrito por nosotros).
    Seq(u32),
    /// El contenido es el que escribimos nosotros. La secuencia de una
    /// escritura propia no es un único valor: avanza sola entre la lectura
    /// con el portapapeles abierto (`first`) y tras cerrarlo (`last`), así
    /// que se acepta el rango `first..=last+SEQ_SLACK` **y** que el texto
    /// siga siendo el escrito (una escritura ajena con otro texto se detecta
    /// aunque caiga dentro del margen).
    Ours { first: u32, last: u32, text: String },
}

impl Expect {
    pub fn holds(&self, seq: u32, content: &ClipContent) -> bool {
        match self {
            Expect::Seq(expected) => seq == *expected,
            Expect::Ours { first, last, text } => {
                let span = last.wrapping_sub(*first).saturating_add(SEQ_SLACK);
                seq.wrapping_sub(*first) <= span
                    && matches!(content, ClipContent::Text(t) if t == text)
            }
        }
    }

    /// `true` si hace falta leer el contenido para decidir.
    pub fn needs_content(&self) -> bool {
        matches!(self, Expect::Ours { .. })
    }
}

/// Secuencias observadas en una escritura nuestra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Written {
    /// Leída con el portapapeles todavía abierto (ya no puede escribir nadie más).
    pub open: u32,
    /// Leída justo tras cerrarlo.
    pub closed: u32,
}

/// Contenido y secuencia leídos bajo una sola apertura del portapapeles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub content: ClipContent,
    pub seq: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub vk: u16,
    pub up: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipError {
    /// Otra aplicación mantiene abierto el portapapeles tras los reintentos.
    Busy,
    /// La secuencia ya no es la esperada: otra aplicación ha escrito. No se ha tocado nada.
    Changed,
    /// La escritura falló **después** de vaciar: el portapapeles queda vacío
    /// (nunca con el texto sin sus exclusiones) con esta secuencia.
    Dirty(u32),
    Failed(String),
}

pub trait Desktop {
    fn foreground(&self) -> Option<WindowId>;
    fn window_info(&self, window: WindowId) -> WindowInfo;
    fn key_is_down(&self, vk: u16) -> bool;
    /// Inyecta los eventos en **una sola** llamada; devuelve cuántos se enviaron.
    fn send_keys(&self, events: &[KeyEvent]) -> usize;
    fn clipboard_sequence(&self) -> u32;
    /// Contenido conservable + secuencia coherentes (la secuencia no cambia
    /// durante la lectura). Copia los formatos con memoria global: es la
    /// lectura que se hace antes de tocar el portapapeles.
    fn clipboard_snapshot(&self) -> Result<Snapshot, ClipError>;
    /// Solo el texto + secuencia, sin copiar imagen ni archivos. Para sondear
    /// la copia de la selección y comprobar que el portapapeles sigue siendo
    /// el nuestro antes de pegar.
    fn clipboard_text_snapshot(&self) -> Result<Snapshot, ClipError>;
    /// Escribe texto. Comprueba `expect` con el portapapeles ya abierto y
    /// antes de vaciarlo (`ClipError::Changed` si no se cumple). Con
    /// `transient` el contenido se excluye del historial Win+V y de la nube;
    /// la restauración del contenido del usuario no lo es.
    fn clipboard_write_text(
        &self,
        text: &str,
        expect: &Expect,
        transient: bool,
    ) -> Result<Written, ClipError>;
    /// Restaura los formatos conservados tal cual, con la misma comprobación
    /// de `expect`. No es transitorio: es el contenido del usuario.
    fn clipboard_write_preserved(
        &self,
        formats: &[ClipboardFormat],
        expect: &Expect,
    ) -> Result<Written, ClipError>;
    /// Vacía el portapapeles con la misma comprobación.
    fn clipboard_clear(&self, expect: &Expect) -> Result<Written, ClipError>;
    fn sleep_ms(&self, ms: u64);
    fn now_ms(&self) -> u64;
    /// Solo metadatos; nunca texto del usuario.
    fn log(&self, stage: &str, detail: &str);
}

#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// Espera máxima a que la aplicación escriba la selección copiada
    /// (Python: 50 ms + 40 sondeos de 15 ms ≈ 650 ms).
    pub copy_timeout_ms: u64,
    pub poll_ms: u64,
    /// Espera máxima a que se suelten los modificadores (Python: 200 ms).
    pub modifier_release_timeout_ms: u64,
    /// Pausa tras enviar Ctrl+V antes de restaurar el portapapeles. No existe
    /// señal fiable de que el destino ya haya leído el portapapeles; es el
    /// único retardo fijo que queda (Python: 80 ms).
    pub paste_settle_ms: u64,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            copy_timeout_ms: 650,
            poll_ms: 5,
            modifier_release_timeout_ms: 200,
            paste_settle_ms: 120,
        }
    }
}

/// Espera tras una inyección parcial de la copia: lo bastante para ver si
/// la copia llega a aterrizar y restaurar el contenido anterior.
const PARTIAL_COPY_WAIT_MS: u64 = 300;

impl Timing {
    /// Ajustes de depuración (`STEMAL_COPY_TIMEOUT_MS`, `STEMAL_PASTE_SETTLE_MS`).
    /// Valores no numéricos o fuera de rango se ignoran.
    pub fn with_overrides(copy_timeout: Option<&str>, paste_settle: Option<&str>) -> Timing {
        let mut t = Timing::default();
        if let Some(v) = copy_timeout.and_then(|v| v.trim().parse::<u64>().ok()) {
            if (100..=5000).contains(&v) {
                t.copy_timeout_ms = v;
            }
        }
        if let Some(v) = paste_settle.and_then(|v| v.trim().parse::<u64>().ok()) {
            if v <= 2000 {
                t.paste_settle_ms = v;
            }
        }
        t
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FlowConfig {
    pub timing: Timing,
    /// Tecla principal del atajo (se espera a que se suelte).
    pub hotkey_vk: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlowError {
    NoTarget,
    WindowChanged,
    TargetBlocked,
    ClipboardBusy,
    /// Otra aplicación escribió en el portapapeles durante el flujo.
    ClipboardChanged,
    /// El contenido previo no se puede leer entero y restaurar.
    ClipboardUnpreservable,
    Clipboard(String),
    CopyNotInjected,
    /// Windows inyectó solo una parte del acorde de copia.
    CopyPartial,
    CopyNoResult,
    TooLong,
    SelectionChanged,
    EmptyCorrection,
    PasteNotInjected,
    PastePartial,
}

impl FlowError {
    /// Código estable para el diagnóstico.
    pub fn code(&self) -> &'static str {
        match self {
            FlowError::NoTarget => "NO_TARGET",
            FlowError::WindowChanged => "WINDOW_CHANGED",
            FlowError::TargetBlocked => "TARGET_BLOCKED_UIPI",
            FlowError::ClipboardBusy => "CLIPBOARD_BUSY",
            FlowError::ClipboardChanged => "CLIPBOARD_CHANGED",
            FlowError::ClipboardUnpreservable => "CLIPBOARD_UNPRESERVABLE",
            FlowError::Clipboard(_) => "CLIPBOARD_ERROR",
            FlowError::CopyNotInjected => "COPY_NOT_INJECTED",
            FlowError::CopyPartial => "COPY_PARTIAL",
            FlowError::CopyNoResult => "COPY_NO_RESULT",
            FlowError::TooLong => "SELECTION_TOO_LONG",
            FlowError::SelectionChanged => "SELECTION_CHANGED",
            FlowError::EmptyCorrection => "EMPTY_CORRECTION",
            FlowError::PasteNotInjected => "PASTE_NOT_INJECTED",
            FlowError::PastePartial => "PASTE_PARTIAL",
        }
    }
}

impl fmt::Display for FlowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            FlowError::NoTarget => "No se ha encontrado la ventana de destino.",
            FlowError::WindowChanged => {
                "La ventana de destino ha cambiado; no se ha modificado nada."
            }
            FlowError::TargetBlocked => {
                "La ventana de destino tiene más privilegios que Stemal (está elevada) y Windows no permite enviarle teclas. No se ha modificado nada."
            }
            FlowError::ClipboardBusy => {
                "El portapapeles está en uso por otra aplicación. Inténtalo de nuevo."
            }
            FlowError::ClipboardChanged => {
                "Otra aplicación ha usado el portapapeles durante la corrección; no se ha pegado nada."
            }
            FlowError::ClipboardUnpreservable => {
                "El portapapeles contiene algo que Stemal no puede conservar sin riesgo (un formato especial o un contenido demasiado grande). No se ha tocado nada: copia o vacía el portapapeles y vuelve a intentarlo."
            }
            FlowError::Clipboard(_) => "No se ha podido acceder al portapapeles de Windows.",
            FlowError::CopyNotInjected => "Windows no ha podido enviar el atajo de copia.",
            FlowError::CopyPartial => {
                "Windows ha enviado solo una parte del atajo de copia; no se ha modificado el texto."
            }
            FlowError::CopyNoResult => {
                "La aplicación no ha proporcionado el texto seleccionado. Selecciona primero el texto que quieres corregir."
            }
            FlowError::TooLong => "La selección es demasiado extensa.",
            FlowError::SelectionChanged => "La selección ha cambiado; no se modificará el texto.",
            FlowError::EmptyCorrection => {
                "La corrección ha quedado vacía; no se modificará el texto."
            }
            FlowError::PasteNotInjected => "Windows no ha permitido pegar el texto corregido.",
            FlowError::PastePartial => {
                "La inserción se interrumpió parcialmente; no se repetirá para evitar duplicados."
            }
        })
    }
}
impl std::error::Error for FlowError {}

fn clip_err(e: ClipError) -> FlowError {
    match e {
        ClipError::Busy => FlowError::ClipboardBusy,
        ClipError::Changed => FlowError::ClipboardChanged,
        ClipError::Dirty(_) => FlowError::Clipboard("escritura interrumpida".into()),
        ClipError::Failed(detail) => FlowError::Clipboard(detail),
    }
}

// ---------- Terminales (port de `_is_terminal_window`, con coincidencias más estrictas) ----------

/// Clases que se comparan por igualdad exacta (no por subcadena: `vte` casaba
/// con cualquier clase que lo contuviera, p. ej. `DevTextBox`).
const TERMINAL_CLASSES_EXACT: &[&str] = &[
    "consolewindowclass",
    "cascadiahostingwindowclass",
    "mintty",
    "vte",
];
const TERMINAL_CLASS_PREFIXES: &[&str] = &["cascadia"];

/// Clases de aplicaciones que NO son terminales, para decidir cuando no se
/// puede obtener el ejecutable. (`windows.ui.core.corewindow` del Python se
/// ha quitado: casa con cualquier aplicación UWP.)
const NON_TERMINAL_CLASS_PREFIXES: &[&str] = &[
    "chrome_widgetwin",
    "mozillawindowclass",
    "notepad",
    "opusapp",
    "xlmain",
    "rctrl_renwnd32",
];

const TERMINAL_EXECUTABLES: &[&str] = &[
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "windowsterminal.exe",
    "conhost.exe",
    "wt.exe",
    "mintty.exe",
    "bash.exe",
    "wsl.exe",
    "ubuntu.exe",
    "debian.exe",
    "alacritty.exe",
    "wezterm-gui.exe",
    "putty.exe",
];

/// Detecta terminales por clase de ventana y ejecutable. Si no se puede
/// identificar la ventana (sin clase), se trata como terminal (más
/// conservador: Ctrl+Shift+C no interrumpe un proceso en marcha). Si la clase
/// se conoce pero no el ejecutable, solo se trata como terminal cuando la
/// clase no es la de una aplicación de documentos conocida.
///
/// Limitación conocida: el terminal integrado de VS Code, JetBrains y los
/// terminales web viven dentro de una ventana de editor/navegador y no se
/// pueden distinguir por clase ni ejecutable.
pub fn is_terminal(info: &WindowInfo) -> bool {
    let Some(class) = &info.class_name else {
        return true;
    };
    let class = class.to_lowercase();
    if TERMINAL_CLASSES_EXACT.contains(&class.as_str())
        || TERMINAL_CLASS_PREFIXES.iter().any(|p| class.starts_with(p))
    {
        return true;
    }
    if info.pid != 0 {
        if let Some(exe) = &info.exe_name {
            return TERMINAL_EXECUTABLES.contains(&exe.to_lowercase().as_str());
        }
    }
    !NON_TERMINAL_CLASS_PREFIXES
        .iter()
        .any(|p| class.starts_with(p))
}

// ---------- Acordes de teclas ----------

fn down(vk: u16) -> KeyEvent {
    KeyEvent { vk, up: false }
}
fn up(vk: u16) -> KeyEvent {
    KeyEvent { vk, up: true }
}

/// Ctrl+C (Ctrl+Shift+C en terminales), precedido de los "key up" de las
/// teclas que sigan pulsadas.
pub fn copy_chord(terminal: bool, release: &[u16]) -> Vec<KeyEvent> {
    let mut events: Vec<KeyEvent> = release.iter().map(|&vk| up(vk)).collect();
    events.push(down(VK_LCONTROL));
    if terminal {
        events.push(down(VK_LSHIFT));
    }
    events.push(down(VK_C));
    events.push(up(VK_C));
    if terminal {
        events.push(up(VK_LSHIFT));
    }
    events.push(up(VK_LCONTROL));
    events
}

/// Atajo de pegado del destino.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasteKeys {
    CtrlV,
    /// Terminales: en mintty, Alacritty, WezTerm... Ctrl+V puede ser
    /// «quoted-insert» y no pega.
    CtrlShiftV,
    /// PuTTY.
    ShiftInsert,
}

pub fn paste_keys(info: &WindowInfo, terminal: bool) -> PasteKeys {
    if !terminal {
        PasteKeys::CtrlV
    } else if info
        .exe_name
        .as_deref()
        .is_some_and(|e| e.eq_ignore_ascii_case("putty.exe"))
    {
        PasteKeys::ShiftInsert
    } else {
        PasteKeys::CtrlShiftV
    }
}

pub fn paste_chord(keys: PasteKeys, release: &[u16]) -> Vec<KeyEvent> {
    let mut events: Vec<KeyEvent> = release.iter().map(|&vk| up(vk)).collect();
    match keys {
        PasteKeys::CtrlV => {
            events.extend([down(VK_LCONTROL), down(VK_V), up(VK_V), up(VK_LCONTROL)])
        }
        PasteKeys::CtrlShiftV => events.extend([
            down(VK_LCONTROL),
            down(VK_LSHIFT),
            down(VK_V),
            up(VK_V),
            up(VK_LSHIFT),
            up(VK_LCONTROL),
        ]),
        PasteKeys::ShiftInsert => events.extend([
            down(VK_LSHIFT),
            down(VK_INSERT),
            up(VK_INSERT),
            up(VK_LSHIFT),
        ]),
    }
    events
}

/// Espera (con sondeo acotado) a que se suelten **todos** los modificadores
/// (izquierdo y derecho por separado) y la tecla principal del atajo. Devuelve
/// las que siguen pulsadas al agotarse el plazo: el acorde las suelta.
fn wait_released<D: Desktop>(d: &D, cfg: &FlowConfig) -> Vec<u16> {
    let mut watch: Vec<u16> = MODIFIERS.to_vec();
    if cfg.hotkey_vk != 0 && !watch.contains(&cfg.hotkey_vk) {
        watch.push(cfg.hotkey_vk);
    }
    let start = d.now_ms();
    while d.now_ms().saturating_sub(start) < cfg.timing.modifier_release_timeout_ms
        && watch.iter().any(|&vk| d.key_is_down(vk))
    {
        d.sleep_ms(cfg.timing.poll_ms);
    }
    watch.into_iter().filter(|&vk| d.key_is_down(vk)).collect()
}

/// Suelta solo las teclas que el prefijo inyectado (`chord[..sent]`) dejó pulsadas.
fn release_pressed<D: Desktop>(d: &D, chord: &[KeyEvent], sent: usize) {
    let mut pressed: Vec<u16> = Vec::new();
    for e in &chord[..sent.min(chord.len())] {
        if e.up {
            pressed.retain(|&vk| vk != e.vk);
        } else if !pressed.contains(&e.vk) {
            pressed.push(e.vk);
        }
    }
    if pressed.is_empty() {
        return;
    }
    let cleanup: Vec<KeyEvent> = pressed.into_iter().rev().map(up).collect();
    let _ = d.send_keys(&cleanup);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SendOutcome {
    Complete,
    /// Ninguna tecla inyectada.
    None,
    /// Solo una parte: las teclas que quedaron pulsadas ya se han soltado.
    Partial,
}

/// Envía el acorde de una vez. Si Windows inyecta solo una parte, se sueltan
/// las teclas que hayan quedado pulsadas y no se reintenta.
fn send_chord<D: Desktop>(d: &D, chord: &[KeyEvent]) -> SendOutcome {
    let sent = d.send_keys(chord);
    if sent == chord.len() {
        return SendOutcome::Complete;
    }
    d.log(
        "SENDINPUT_SHORT",
        &format!("sent={sent} of={}", chord.len()),
    );
    release_pressed(d, chord, sent);
    if sent == 0 {
        SendOutcome::None
    } else {
        SendOutcome::Partial
    }
}

// ---------- Verificación de la ventana ----------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Captured {
    pub text: String,
    pub window: WindowId,
    pub pid: u32,
}

/// Ventana de primer plano igual a la esperada y con permiso para recibir
/// teclas. Relee siempre `window_info`.
fn check_target<D: Desktop>(d: &D, target: WindowId) -> Result<WindowInfo, FlowError> {
    if target == 0 {
        return Err(FlowError::NoTarget);
    }
    if d.foreground() != Some(target) {
        return Err(FlowError::WindowChanged);
    }
    let info = d.window_info(target);
    match info.uipi {
        Uipi::Allowed => Ok(info),
        Uipi::Blocked | Uipi::Unknown => Err(FlowError::TargetBlocked),
    }
}

/// Espera a soltar las teclas y **después** re-verifica ventana, PID y UIPI
/// con información fresca (un Alt+Tab o la reutilización de un HWND durante
/// la espera se detecta aquí). Devuelve la información actual y las teclas a soltar.
fn prepare_keys<D: Desktop>(
    d: &D,
    target: WindowId,
    expected_pid: u32,
    cfg: &FlowConfig,
) -> Result<(WindowInfo, Vec<u16>), FlowError> {
    let release = wait_released(d, cfg);
    let info = check_target(d, target)?;
    if info.pid != expected_pid {
        return Err(FlowError::WindowChanged);
    }
    Ok((info, release))
}

/// Restaura el contenido anterior. La comprobación de secuencia la hace la
/// propia escritura con el portapapeles abierto. Los fallos se registran.
/// La restauración **no** es transitoria: el elemento del usuario no debe
/// desaparecer del historial Win+V.
fn restore_clipboard<D: Desktop>(d: &D, previous: &ClipContent, expect: &Expect) {
    let result = match previous {
        ClipContent::Text(text) => d.clipboard_write_text(text, expect, false),
        ClipContent::Preserved { formats, .. } => d.clipboard_write_preserved(formats, expect),
        ClipContent::Empty => d.clipboard_clear(expect),
        // No se llega aquí: se aborta antes de empezar (nunca se destruye un
        // contenido que no se puede restaurar).
        ClipContent::Other | ClipContent::TooLarge | ClipContent::Unpreservable => return,
    };
    match result {
        Ok(_) => {}
        Err(ClipError::Changed) => d.log("CLIPBOARD_RESTORE_SKIPPED", "reason=sequence_changed"),
        Err(e) => d.log("CLIPBOARD_RESTORE_FAILED", &format!("{e:?}")),
    }
}

// ---------- Captura ----------

enum Polled {
    Copied {
        text: String,
        seq: u32,
    },
    /// Sin copia utilizable; secuencia observada la última vez.
    TimedOut {
        last_seq: u32,
    },
}

/// Sondea hasta que la secuencia cambie y el contenido sea una copia válida.
fn poll_copy<D: Desktop>(
    d: &D,
    seq0: u32,
    previous: &ClipContent,
    terminal: bool,
    timeout_ms: u64,
    poll_ms: u64,
) -> Polled {
    let start = d.now_ms();
    let mut last_seq = seq0;
    loop {
        let seq = d.clipboard_sequence();
        if seq != seq0 {
            last_seq = seq;
            // Vacío, sin texto o portapapeles ocupado: seguir sondeando.
            if let Ok(Snapshot {
                content: ClipContent::Text(text),
                seq,
            }) = d.clipboard_text_snapshot()
            {
                last_seq = seq;
                let same_as_before = previous.text() == Some(text.as_str());
                // En terminales se exige contenido distinto del anterior (como el Python).
                if !text.is_empty() && !(terminal && same_as_before) {
                    return Polled::Copied { text, seq };
                }
            }
        }
        if d.now_ms().saturating_sub(start) >= timeout_ms {
            return Polled::TimedOut { last_seq };
        }
        d.sleep_ms(poll_ms);
    }
}

/// Copia la selección con Ctrl+C (Ctrl+Shift+C en terminales), la lee y
/// restaura el portapapeles anterior. Orden: soltar teclas → re-verificar la
/// ventana → leer contenido anterior y secuencia → enviar el acorde.
fn copy_selection<D: Desktop>(
    d: &D,
    target: WindowId,
    expected_pid: u32,
    cfg: &FlowConfig,
) -> Result<String, FlowError> {
    let (info, release) = prepare_keys(d, target, expected_pid, cfg)?;
    let terminal = is_terminal(&info);
    let Snapshot {
        content: previous,
        seq: seq0,
    } = d.clipboard_snapshot().map_err(clip_err)?;
    if matches!(previous, ClipContent::Unpreservable) {
        return Err(FlowError::ClipboardUnpreservable);
    }

    let chord = copy_chord(terminal, &release);
    match send_chord(d, &chord) {
        SendOutcome::Complete => {}
        SendOutcome::None => return Err(FlowError::CopyNotInjected),
        SendOutcome::Partial => {
            // Si llegó Ctrl+C-down, la copia puede aterrizar igualmente.
            let wait = PARTIAL_COPY_WAIT_MS.min(cfg.timing.copy_timeout_ms);
            let seq = match poll_copy(d, seq0, &previous, terminal, wait, cfg.timing.poll_ms) {
                Polled::Copied { seq, .. } => seq,
                Polled::TimedOut { last_seq } => last_seq,
            };
            if seq != seq0 {
                restore_clipboard(d, &previous, &Expect::Seq(seq));
            }
            return Err(FlowError::CopyPartial);
        }
    }

    match poll_copy(
        d,
        seq0,
        &previous,
        terminal,
        cfg.timing.copy_timeout_ms,
        cfg.timing.poll_ms,
    ) {
        Polled::Copied { text, seq } => {
            restore_clipboard(d, &previous, &Expect::Seq(seq));
            Ok(text)
        }
        Polled::TimedOut { last_seq } => {
            // Si el destino llegó a escribir algo que no pudimos usar, el
            // portapapeles ya no es el original: restaurarlo.
            if last_seq != seq0 || d.clipboard_sequence() != seq0 {
                restore_clipboard(d, &previous, &Expect::Seq(d.clipboard_sequence()));
            }
            Err(FlowError::CopyNoResult)
        }
    }
}

/// Captura la selección de la ventana `target` (la de primer plano al pulsar
/// el atajo). No toca nada si la ventana está elevada.
pub fn capture<D: Desktop>(
    d: &D,
    target: WindowId,
    cfg: &FlowConfig,
) -> Result<Captured, FlowError> {
    let baseline = check_target(d, target)?;
    // `copy_selection` solo devuelve texto no vacío (si no, `CopyNoResult`).
    let text = copy_selection(d, target, baseline.pid, cfg)?;
    if text.chars().count() >= MAX_SELECTION_CHARS {
        return Err(FlowError::TooLong);
    }
    Ok(Captured {
        text,
        window: target,
        pid: baseline.pid,
    })
}

// ---------- Sustitución ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Replaced {
    Unchanged,
    Pasted,
}

/// Re-copia la selección, comprueba que es la original y pega el texto
/// corregido sobre ella.
pub fn replace<D: Desktop>(
    d: &D,
    original: &str,
    corrected: &str,
    captured: &Captured,
    cfg: &FlowConfig,
) -> Result<Replaced, FlowError> {
    if original == corrected {
        return Ok(Replaced::Unchanged);
    }
    // Pegar un texto vacío borraría la selección.
    if corrected.is_empty() {
        return Err(FlowError::EmptyCorrection);
    }
    let baseline = check_target(d, captured.window)?;
    if baseline.pid != captured.pid {
        return Err(FlowError::WindowChanged);
    }
    let again = copy_selection(d, captured.window, captured.pid, cfg)?;
    if again != original {
        return Err(FlowError::SelectionChanged);
    }
    paste(d, corrected, captured, cfg)?;
    Ok(Replaced::Pasted)
}

fn paste<D: Desktop>(
    d: &D,
    corrected: &str,
    captured: &Captured,
    cfg: &FlowConfig,
) -> Result<(), FlowError> {
    let Snapshot {
        content: previous,
        seq,
    } = d.clipboard_snapshot().map_err(clip_err)?;
    if matches!(previous, ClipContent::Unpreservable) {
        return Err(FlowError::ClipboardUnpreservable);
    }
    // La escritura comprueba, con el portapapeles abierto y antes de vaciarlo,
    // que nadie ha escrito desde la lectura.
    let written = match d.clipboard_write_text(corrected, &Expect::Seq(seq), true) {
        Ok(written) => written,
        Err(ClipError::Dirty(after)) => {
            restore_clipboard(d, &previous, &Expect::Seq(after));
            return Err(FlowError::Clipboard("escritura interrumpida".into()));
        }
        Err(e) => return Err(clip_err(e)),
    };
    d.log(
        "CLIPBOARD_WRITE_SEQ",
        &format!("open={} closed={}", written.open, written.closed),
    );
    let ours = Expect::Ours {
        first: written.open,
        last: written.closed,
        text: corrected.to_string(),
    };

    // A partir de aquí el portapapeles contiene el texto corregido: hay que
    // restaurarlo por cualquier camino de salida.
    let outcome = (|| {
        // Esperar a soltar teclas y re-verificar justo antes de enviar el pegado.
        let (info, release) = prepare_keys(d, captured.window, captured.pid, cfg)?;
        // ¿Sigue siendo nuestro el portapapeles? (secuencia en nuestro rango y mismo texto)
        match d.clipboard_text_snapshot() {
            Ok(snap) if ours.holds(snap.seq, &snap.content) => {}
            Ok(_) => return Err(FlowError::ClipboardChanged),
            Err(e) => return Err(clip_err(e)),
        }
        let keys = paste_keys(&info, is_terminal(&info));
        let chord = paste_chord(keys, &release);
        match send_chord(d, &chord) {
            SendOutcome::Complete => {}
            SendOutcome::None => return Err(FlowError::PasteNotInjected),
            SendOutcome::Partial => {
                // Un pegado parcial puede haber llegado: no restaurar antes de que lea.
                d.sleep_ms(cfg.timing.paste_settle_ms);
                return Err(FlowError::PastePartial);
            }
        }
        // No hay API para saber cuándo el destino ha leído el portapapeles.
        d.sleep_ms(cfg.timing.paste_settle_ms);
        Ok(())
    })();

    restore_clipboard(d, &previous, &ours);
    outcome
}

#[cfg(test)]
mod tests;

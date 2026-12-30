//! Portapapeles de Windows: apertura con reintentos acotados, lectura de
//! texto, conservación de los formatos con memoria global (imagen, archivos,
//! HTML, RTF...) para restaurarlos tal cual, comprobación de la secuencia
//! esperada **con el portapapeles abierto** y exclusión de las escrituras
//! temporales del historial (Win+V) y de la nube.

use windows::core::PCWSTR;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, CountClipboardFormats, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardFormatNameW, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};

use super::util::{from_wide, wide};
use crate::clipboard_formats::{self, FormatInfo};
use crate::flow::{ClipContent, ClipError, ClipboardFormat, Expect, Snapshot, Written};

const CF_UNICODETEXT: u32 = clipboard_formats::CF_UNICODETEXT;
const OPEN_ATTEMPTS: u32 = 10;
const OPEN_RETRY_MS: u64 = 15;
/// Techo de la lectura ligera de texto: 16 Mi unidades UTF-16 (32 MiB).
/// Más allá es `TooLarge`.
const MAX_UNITS: usize = 16 * 1024 * 1024;
/// Techo total de lo conservado para restaurar. Una captura 4K en DIB ronda
/// los 33 MiB; más allá de 128 MiB se aborta antes que disparar la RAM del
/// residente, que en reposo debe seguir siendo mínima.
const MAX_PRESERVED_BYTES: usize = 128 * 1024 * 1024;
/// Intentos de obtener contenido y secuencia coherentes.
const SNAPSHOT_ATTEMPTS: u32 = 3;

pub fn sequence() -> u32 {
    // SAFETY: función sin parámetros.
    unsafe { GetClipboardSequenceNumber() }
}

/// Portapapeles abierto; se cierra al soltarse.
struct Open;

impl Open {
    fn new(owner: HWND) -> Result<Open, ClipError> {
        for attempt in 0..OPEN_ATTEMPTS {
            // SAFETY: `owner` es la ventana de la interfaz (válida mientras
            // el hilo de trabajo vive, ver `app`).
            let result = unsafe { OpenClipboard(Some(owner)) };
            if result.is_ok() {
                return Ok(Open);
            }
            if attempt + 1 < OPEN_ATTEMPTS {
                std::thread::sleep(std::time::Duration::from_millis(OPEN_RETRY_MS));
            }
        }
        Err(ClipError::Busy)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: solo se construye tras un `OpenClipboard` correcto.
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// Lee solo el texto. **Requiere el portapapeles abierto** (`_open`).
fn read_text_open(_open: &Open) -> Result<ClipContent, ClipError> {
    // SAFETY: portapapeles abierto durante todo el bloque (garantizado por `_open`).
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() {
            return Ok(if CountClipboardFormats() > 0 {
                ClipContent::Other
            } else {
                ClipContent::Empty
            });
        }
        let handle = GetClipboardData(CF_UNICODETEXT)
            .map_err(|e| ClipError::Failed(format!("GetClipboardData: {e}")))?;
        let hglobal = HGLOBAL(handle.0);
        let size_units = GlobalSize(hglobal) / 2;
        if size_units > MAX_UNITS {
            return Ok(ClipContent::TooLarge);
        }
        let ptr = GlobalLock(hglobal) as *const u16;
        if ptr.is_null() {
            return Err(ClipError::Failed("GlobalLock".into()));
        }
        let units = std::slice::from_raw_parts(ptr, size_units);
        let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
        // Estricto: un surrogate suelto no se convierte en U+FFFD, porque ese
        // texto se escribiría de vuelta alterado.
        let decoded = String::from_utf16(&units[..end]);
        let _ = GlobalUnlock(hglobal);
        match decoded {
            Ok(text) => Ok(ClipContent::Text(text)),
            Err(_) => Err(ClipError::Failed(
                "UTF-16 inválido en el portapapeles".into(),
            )),
        }
    }
}

/// Formatos presentes, con nombre para los registrados.
/// **Requiere el portapapeles abierto** (`_open`).
fn enumerate_formats(_open: &Open) -> Vec<FormatInfo> {
    let mut formats = Vec::new();
    let mut current = 0u32;
    loop {
        // SAFETY: portapapeles abierto; 0 empieza la enumeración y cada
        // formato devuelto pide el siguiente. 0 también la termina.
        current = unsafe { EnumClipboardFormats(current) };
        if current == 0 {
            break;
        }
        let name = if current >= 0xC000 {
            let mut buf = [0u16; 256];
            // SAFETY: búfer propio; devuelve las unidades copiadas sin el NUL.
            let n = unsafe { GetClipboardFormatNameW(current, &mut buf) };
            (n > 0).then(|| from_wide(&buf[..n as usize]))
        } else {
            None
        };
        formats.push(FormatInfo { id: current, name });
    }
    formats
}

/// Copia los bytes de memoria global de un formato. `None` si la aplicación
/// de origen no entrega los datos o el manejador no es memoria global.
/// **Requiere el portapapeles abierto** (`_open`).
fn read_global_bytes(_open: &Open, format: u32, max_bytes: usize) -> Option<Vec<u8>> {
    // SAFETY: portapapeles abierto durante todo el bloque. El manejador
    // pertenece al sistema: solo se lee, nunca se libera.
    unsafe {
        let handle = GetClipboardData(format).ok()?;
        let hglobal = HGLOBAL(handle.0);
        let size = GlobalSize(hglobal);
        if size == 0 || size > max_bytes {
            return None;
        }
        let ptr = GlobalLock(hglobal) as *const u8;
        if ptr.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
        let _ = GlobalUnlock(hglobal);
        Some(bytes)
    }
}

/// Lee el contenido conservable: copia los formatos con memoria global según
/// el plan de `clipboard_formats`. **Requiere el portapapeles abierto**.
fn read_preserved_open(open: &Open) -> Result<ClipContent, ClipError> {
    let formats = enumerate_formats(open);
    if formats.is_empty() {
        return Ok(ClipContent::Empty);
    }
    let plan = clipboard_formats::plan(&formats);
    if plan.abort {
        return Ok(ClipContent::Unpreservable);
    }

    let mut copied: Vec<ClipboardFormat> = Vec::new();
    let mut copied_primary = false;
    let mut total = 0usize;
    for planned in &plan.copy {
        let remaining = MAX_PRESERVED_BYTES.saturating_sub(total);
        match read_global_bytes(open, planned.id, remaining) {
            Some(bytes) => {
                total += bytes.len();
                copied_primary |= planned.primary;
                copied.push(ClipboardFormat {
                    id: planned.id,
                    bytes,
                });
            }
            None => {
                // Un formato principal enorme puede omitirse si queda otro
                // principal (p. ej. el DIB de una imagen que también trae
                // PNG); el resto de esenciales aborta la conservación.
                let another_primary = plan.copy.iter().any(|f| f.primary && f.id != planned.id);
                if planned.essential && !(planned.primary && another_primary) {
                    return Ok(ClipContent::Unpreservable);
                }
            }
        }
    }
    if copied.is_empty() || !copied_primary {
        return Ok(ClipContent::Unpreservable);
    }

    // Texto plano asociado, si lo hay y cabe en la lectura ligera. Un texto
    // inválido o enorme no impide conservar los bytes tal cual.
    let text = match read_text_open(open) {
        Ok(ClipContent::Text(text)) => Some(text),
        _ => None,
    };
    // Solo texto: se restaura por la vía de texto de siempre.
    if copied.len() == 1 && copied[0].id == CF_UNICODETEXT {
        if let Some(text) = text {
            return Ok(ClipContent::Text(text));
        }
    }
    Ok(ClipContent::Preserved {
        text,
        formats: copied,
    })
}

/// Contenido y secuencia coherentes: la secuencia se lee antes de abrir y con
/// el portapapeles abierto tras leer; si difieren se repite.
fn snapshot_with(
    owner: HWND,
    read: fn(&Open) -> Result<ClipContent, ClipError>,
) -> Result<Snapshot, ClipError> {
    for _ in 0..SNAPSHOT_ATTEMPTS {
        let before = sequence();
        let open = Open::new(owner)?;
        let content = read(&open)?;
        let after = sequence();
        drop(open);
        if before == after {
            return Ok(Snapshot {
                content,
                seq: after,
            });
        }
    }
    Err(ClipError::Changed)
}

/// Contenido conservable (imagen, archivos, texto...) y su secuencia.
pub fn snapshot(owner: HWND) -> Result<Snapshot, ClipError> {
    snapshot_with(owner, read_preserved_open)
}

/// Solo el texto y su secuencia, sin copiar imagen ni archivos.
pub fn text_snapshot(owner: HWND) -> Result<Snapshot, ClipError> {
    snapshot_with(owner, read_text_open)
}

/// Identificadores de los tres formatos de exclusión. `RegisterClipboardFormatW`
/// devuelve 0 si falla: nunca se usa ni se cachea un 0.
fn exclusion_formats() -> Result<[u32; 3], ClipError> {
    let mut ids = [0u32; 3];
    for (slot, name) in ids.iter_mut().zip([
        "ExcludeClipboardContentFromMonitorProcessing",
        "CanIncludeInClipboardHistory",
        "CanUploadToCloudClipboard",
    ]) {
        let w = wide(name);
        // SAFETY: `w` termina en NUL y vive durante la llamada.
        *slot = unsafe { RegisterClipboardFormatW(PCWSTR(w.as_ptr())) };
        if *slot == 0 {
            return Err(ClipError::Failed(format!(
                "RegisterClipboardFormatW({name}) devolvió 0"
            )));
        }
    }
    Ok(ids)
}

/// Memoria global movible con `bytes`.
fn alloc_global(bytes: &[u8]) -> Result<HGLOBAL, ClipError> {
    // SAFETY: la memoria reservada se rellena con `bytes.len()` bytes como máximo.
    unsafe {
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1))
            .map_err(|e| ClipError::Failed(format!("GlobalAlloc: {e}")))?;
        let dst = GlobalLock(hmem) as *mut u8;
        if dst.is_null() {
            let _ = GlobalFree(Some(hmem));
            return Err(ClipError::Failed("GlobalLock".into()));
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
        let _ = GlobalUnlock(hmem);
        Ok(hmem)
    }
}

/// Bloques ya reservados, pendientes de entregar al portapapeles. Lo que no
/// se entrega (por error o por abandonar antes) se libera al soltarse.
struct Pending {
    items: Vec<(u32, Option<HGLOBAL>)>,
}

impl Pending {
    fn new() -> Pending {
        Pending { items: Vec::new() }
    }

    fn push(&mut self, format: u32, bytes: &[u8]) -> Result<(), ClipError> {
        let h = alloc_global(bytes)?; // si falla, `self` libera lo ya reservado
        self.items.push((format, Some(h)));
        Ok(())
    }

    /// Entrega todos los bloques, en orden. Con el portapapeles abierto.
    fn deliver(&mut self, _open: &Open) -> Result<(), ClipError> {
        for (format, slot) in &mut self.items {
            let Some(h) = slot.take() else { continue };
            // SAFETY: portapapeles abierto; `h` es memoria global movible nuestra.
            match unsafe { SetClipboardData(*format, Some(HANDLE(h.0))) } {
                Ok(_) => {} // el sistema es ahora el propietario
                Err(e) => {
                    // SAFETY: SetClipboardData falló: la memoria sigue siendo nuestra.
                    unsafe {
                        let _ = GlobalFree(Some(h));
                    }
                    return Err(ClipError::Failed(format!(
                        "SetClipboardData({format}): {e}"
                    )));
                }
            }
        }
        Ok(())
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        for (_, slot) in &mut self.items {
            if let Some(h) = slot.take() {
                // SAFETY: bloque no entregado, todavía nuestro.
                unsafe {
                    let _ = GlobalFree(Some(h));
                }
            }
        }
    }
}

/// Comprueba `expect` con el portapapeles abierto.
fn check_expect(open: &Open, expect: &Expect) -> Result<(), ClipError> {
    let seq = sequence();
    let content = if expect.needs_content() {
        read_text_open(open)?
    } else {
        ClipContent::Empty
    };
    if expect.holds(seq, &content) {
        Ok(())
    } else {
        Err(ClipError::Changed)
    }
}

/// Entrega los bloques ya reservados: comprueba `expect` con el portapapeles
/// abierto y antes de vaciarlo; si algo falla tras vaciar, el portapapeles
/// queda vacío (nunca a medias).
fn write_pending(owner: HWND, mut pending: Pending, expect: &Expect) -> Result<Written, ClipError> {
    let open = Open::new(owner)?;
    check_expect(&open, expect)?;
    // SAFETY: portapapeles abierto.
    unsafe { EmptyClipboard() }.map_err(|e| ClipError::Failed(format!("EmptyClipboard: {e}")))?;
    if let Err(e) = pending.deliver(&open) {
        // SAFETY: portapapeles abierto; se deja vacío.
        unsafe {
            let _ = EmptyClipboard();
        }
        drop(open);
        crate::diagnostics::log_event("CLIPBOARD_WRITE_FAILED", Some(&format!("{e:?}")));
        return Err(ClipError::Dirty(sequence()));
    }
    let seq_open = sequence();
    drop(open);
    Ok(Written {
        open: seq_open,
        closed: sequence(),
    })
}

/// Escribe `text`. Con `transient` añade, **antes** del texto, los tres
/// formatos de exclusión; si algo falla tras vaciar, el portapapeles queda
/// vacío (nunca con el texto sin sus exclusiones).
pub fn write_text(
    owner: HWND,
    text: &str,
    expect: &Expect,
    transient: bool,
) -> Result<Written, ClipError> {
    // Todo lo que puede fallar sin tocar el portapapeles, antes de abrirlo.
    let mut pending = Pending::new();
    if transient {
        let zero = 0u32.to_le_bytes();
        for format in exclusion_formats()? {
            // DWORD 0: "no incluir" en historial y nube.
            pending.push(format, &zero)?;
        }
    }
    let utf16: Vec<u8> = text
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(|u| u.to_le_bytes())
        .collect();
    pending.push(CF_UNICODETEXT, &utf16)?;
    drop(utf16);

    write_pending(owner, pending, expect)
}

/// Restaura los formatos conservados tal cual. No es transitorio: es el
/// contenido del usuario, con sus exclusiones si las traía.
pub fn write_preserved(
    owner: HWND,
    formats: &[ClipboardFormat],
    expect: &Expect,
) -> Result<Written, ClipError> {
    // Las exclusiones de historial/nube van primero, como en `write_text`,
    // para que el contenido restaurado nunca quede expuesto sin ellas.
    let exclusions = exclusion_formats().unwrap_or([0; 3]);
    let mut ordered: Vec<&ClipboardFormat> = formats.iter().collect();
    ordered.sort_by_key(|f| !exclusions.contains(&f.id));
    let mut pending = Pending::new();
    for format in ordered {
        pending.push(format.id, &format.bytes)?;
    }
    write_pending(owner, pending, expect)
}

/// Vacía el portapapeles (sin formatos de exclusión: vacío no entra en el historial).
pub fn clear(owner: HWND, expect: &Expect) -> Result<Written, ClipError> {
    let open = Open::new(owner)?;
    check_expect(&open, expect)?;
    // SAFETY: portapapeles abierto.
    unsafe { EmptyClipboard() }.map_err(|e| ClipError::Failed(format!("EmptyClipboard: {e}")))?;
    let seq_open = sequence();
    drop(open);
    Ok(Written {
        open: seq_open,
        closed: sequence(),
    })
}

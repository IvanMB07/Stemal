//! Arranque con Windows: valor en `HKCU\...\Run`.

use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    REG_VALUE_TYPE,
};

use super::util::wide;

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
/// Distinto del valor `Stemal` de la versión Python hasta que esta la sustituya (F7).
pub const RUN_VALUE: &str = "StemalRust";

fn open_run_key() -> Result<HKEY, String> {
    let key = wide(RUN_KEY);
    let mut hkey = HKEY::default();
    // SAFETY: cadenas con NUL final; `hkey` es una salida válida.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
    };
    status.ok().map_err(|e| format!("RegCreateKeyExW: {e}"))?;
    Ok(hkey)
}

pub fn set_startup(command: &str) -> Result<(), String> {
    let hkey = open_run_key()?;
    let name = wide(RUN_VALUE);
    let data: Vec<u8> = wide(command)
        .into_iter()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    // SAFETY: `hkey` abierto con KEY_SET_VALUE; búferes válidos.
    let status = unsafe { RegSetValueExW(hkey, PCWSTR(name.as_ptr()), None, REG_SZ, Some(&data)) };
    // SAFETY: `hkey` es nuestro.
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    status.ok().map_err(|e| format!("RegSetValueExW: {e}"))?;
    clear_startup_approved();
    Ok(())
}

const APPROVED_KEY: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";

/// Si el usuario (o el Administrador de tareas) desactivó antes este arranque,
/// Windows lo ignora aunque la clave `Run` exista: se elimina esa marca al
/// activarlo desde el menú. Un fallo aquí no es crítico.
fn clear_startup_approved() {
    let key = wide(APPROVED_KEY);
    let mut hkey = HKEY::default();
    // SAFETY: cadenas con NUL final; `hkey` salida válida.
    let opened = unsafe {
        RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), None, KEY_SET_VALUE, &mut hkey)
    };
    if opened.is_err() {
        return;
    }
    let name = wide(RUN_VALUE);
    // SAFETY: `hkey` abierto con KEY_SET_VALUE y propio.
    unsafe {
        let _ = RegDeleteValueW(hkey, PCWSTR(name.as_ptr()));
        let _ = RegCloseKey(hkey);
    }
}

pub fn clear_startup() -> Result<(), String> {
    let hkey = open_run_key()?;
    let name = wide(RUN_VALUE);
    // SAFETY: `hkey` abierto con KEY_SET_VALUE.
    let status = unsafe { RegDeleteValueW(hkey, PCWSTR(name.as_ptr())) };
    // SAFETY: `hkey` es nuestro.
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    status.ok().map_err(|e| format!("RegDeleteValueW: {e}"))
}

/// Valor actual de la clave `Run` (`None` si no existe o no se puede leer).
/// El menú refleja este estado real, no el de la configuración.
pub fn startup_value() -> Option<String> {
    let key = wide(RUN_KEY);
    let mut hkey = HKEY::default();
    // SAFETY: cadenas con NUL final; `hkey` salida válida.
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            None,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if opened.is_err() {
        return None;
    }
    let name = wide(RUN_VALUE);
    let mut buf = vec![0u16; 2048];
    let mut size = (buf.len() * 2) as u32;
    let mut kind = REG_VALUE_TYPE(0);
    // SAFETY: `buf` y `size` coherentes; `hkey` abierto.
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut size),
        )
    };
    // SAFETY: `hkey` es nuestro.
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if status.is_err() || kind != REG_SZ {
        return None;
    }
    let units = (size as usize / 2).min(buf.len());
    let end = buf[..units].iter().position(|&c| c == 0).unwrap_or(units);
    Some(super::util::from_wide(&buf[..end]))
}

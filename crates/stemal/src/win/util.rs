//! Utilidades Win32 comunes: cadenas anchas, manejadores y conversiones.

use std::ffi::c_void;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};

pub use crate::wstr::{copy_to_fixed, from_wide, wide};

/// `HWND` ↔ `isize`: los identificadores de ventana se pasan entre hilos como
/// enteros (los punteros crudos no son `Send`).
pub fn hwnd_to_isize(h: HWND) -> isize {
    h.0 as isize
}
pub fn isize_to_hwnd(v: isize) -> HWND {
    HWND(v as *mut c_void)
}

/// Manejador del kernel cerrado al soltarse.
pub struct OwnedHandle(pub HANDLE);

// SAFETY: un HANDLE del kernel es un entero opaco válido en todo el proceso.
unsafe impl Send for OwnedHandle {}
unsafe impl Sync for OwnedHandle {}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: el manejador es nuestro y se cierra una sola vez.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

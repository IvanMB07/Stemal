//! Implementación de [`Desktop`] sobre Win32. Vive en el hilo de trabajo.

use std::ffi::c_void;
use std::time::Instant;

use windows::core::PWSTR;
use windows::Win32::Foundation::{GetLastError, ERROR_ACCESS_DENIED, HANDLE, HWND};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId,
};

use super::clipboard;
use super::util::{from_wide, hwnd_to_isize, isize_to_hwnd, OwnedHandle};
use crate::diagnostics;
use crate::flow::{
    is_extended_key, ClipError, ClipboardFormat, Desktop, Expect, KeyEvent, Snapshot, Uipi,
    WindowId, WindowInfo, Written,
};

pub struct WinDesktop {
    epoch: Instant,
    /// Ventana propietaria del portapapeles: la ventana oculta del hilo de la
    /// interfaz. Con propietario nulo `SetClipboardData` falla tras
    /// `EmptyClipboard`, y una ventana de este hilo (que no bombea mensajes)
    /// bloquearía a las otras aplicaciones, que le envían `WM_DESTROYCLIPBOARD`
    /// al vaciar el portapapeles. `OpenClipboard` no exige afinidad de hilo.
    owner: HWND,
}

impl WinDesktop {
    pub fn new(owner: isize) -> WinDesktop {
        WinDesktop {
            epoch: Instant::now(),
            owner: isize_to_hwnd(owner),
        }
    }
}

fn process_is_elevated(process: HANDLE) -> Result<bool, ()> {
    let mut token = HANDLE::default();
    // SAFETY: `process` válido; `token` salida válida.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }.is_err() {
        // Un proceso elevado cuyo token no podemos abrir desde uno no elevado.
        // SAFETY: lectura del último error del hilo.
        return if unsafe { GetLastError() } == ERROR_ACCESS_DENIED {
            Ok(true)
        } else {
            Err(())
        };
    }
    let token = OwnedHandle(token);
    let mut elevation = TOKEN_ELEVATION::default();
    let mut returned = 0u32;
    // SAFETY: búfer del tamaño exacto de TOKEN_ELEVATION.
    let ok = unsafe {
        GetTokenInformation(
            token.0,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )
    };
    ok.map(|_| elevation.TokenIsElevated != 0).map_err(|_| ())
}

fn self_is_elevated() -> bool {
    // SAFETY: pseudo-manejador del proceso actual.
    process_is_elevated(unsafe { GetCurrentProcess() }).unwrap_or(false)
}

impl Desktop for WinDesktop {
    fn foreground(&self) -> Option<WindowId> {
        // SAFETY: sin parámetros.
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.is_invalid() {
            None
        } else {
            Some(hwnd_to_isize(hwnd))
        }
    }

    fn window_info(&self, window: WindowId) -> WindowInfo {
        let hwnd = isize_to_hwnd(window);
        let mut class_buf = [0u16; 256];
        // SAFETY: búfer propio de 256 unidades.
        let n = unsafe { GetClassNameW(hwnd, &mut class_buf) };
        let class_name = (n > 0).then(|| from_wide(&class_buf[..n as usize]));

        let mut pid = 0u32;
        // SAFETY: `pid` salida válida.
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        let mut info = WindowInfo {
            pid,
            class_name,
            exe_name: None,
            uipi: Uipi::Unknown,
        };
        if pid == 0 {
            return info;
        }
        // SAFETY: PROCESS_QUERY_LIMITED_INFORMATION basta para nombre y token.
        let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
        else {
            // SAFETY: último error del hilo.
            if unsafe { GetLastError() } == ERROR_ACCESS_DENIED && !self_is_elevated() {
                info.uipi = Uipi::Blocked;
            }
            return info;
        };
        let process = OwnedHandle(handle);

        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        // SAFETY: `path` y `len` coherentes.
        let queried = unsafe {
            QueryFullProcessImageNameW(
                process.0,
                PROCESS_NAME_WIN32,
                PWSTR(path.as_mut_ptr()),
                &mut len,
            )
        };
        if queried.is_ok() {
            let full = from_wide(&path[..len as usize]);
            info.exe_name = full
                .rsplit('\\')
                .next()
                .map(str::to_owned)
                .filter(|s| !s.is_empty());
        }

        info.uipi = match process_is_elevated(process.0) {
            Ok(false) => Uipi::Allowed,
            Ok(true) if self_is_elevated() => Uipi::Allowed,
            Ok(true) => Uipi::Blocked,
            Err(()) => Uipi::Unknown,
        };
        info
    }

    fn key_is_down(&self, vk: u16) -> bool {
        // SAFETY: sin punteros.
        (unsafe { GetAsyncKeyState(vk as i32) } as u16) & 0x8000 != 0
    }

    fn send_keys(&self, events: &[KeyEvent]) -> usize {
        let inputs: Vec<INPUT> = events
            .iter()
            .map(|e| {
                let mut flags = KEYBD_EVENT_FLAGS(0);
                if e.up {
                    flags |= KEYEVENTF_KEYUP;
                }
                if is_extended_key(e.vk) {
                    flags |= KEYEVENTF_EXTENDEDKEY;
                }
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VIRTUAL_KEY(e.vk),
                            wScan: 0,
                            dwFlags: flags,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                }
            })
            .collect();
        // SAFETY: una sola llamada con todo el acorde; tamaño de INPUT correcto.
        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) as usize };
        if sent != inputs.len() {
            // SAFETY: último error del hilo, leído justo tras la llamada.
            let code = unsafe { GetLastError() }.0;
            self.log(
                "SENDINPUT_ERROR",
                &format!("sent={sent} of={} last_error={code}", inputs.len()),
            );
        }
        sent
    }

    fn clipboard_sequence(&self) -> u32 {
        clipboard::sequence()
    }

    fn clipboard_snapshot(&self) -> Result<Snapshot, ClipError> {
        clipboard::snapshot(self.owner)
    }

    fn clipboard_text_snapshot(&self) -> Result<Snapshot, ClipError> {
        clipboard::text_snapshot(self.owner)
    }

    fn clipboard_write_text(
        &self,
        text: &str,
        expect: &Expect,
        transient: bool,
    ) -> Result<Written, ClipError> {
        clipboard::write_text(self.owner, text, expect, transient)
    }

    fn clipboard_write_preserved(
        &self,
        formats: &[ClipboardFormat],
        expect: &Expect,
    ) -> Result<Written, ClipError> {
        clipboard::write_preserved(self.owner, formats, expect)
    }

    fn clipboard_clear(&self, expect: &Expect) -> Result<Written, ClipError> {
        clipboard::clear(self.owner, expect)
    }

    fn sleep_ms(&self, ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }

    fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }

    fn log(&self, stage: &str, detail: &str) {
        diagnostics::log_event(stage, Some(detail));
    }
}

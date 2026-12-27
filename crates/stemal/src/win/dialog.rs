//! Diálogos nativos: captura del atajo (control `msctls_hotkey32`) y
//! selector de modelo (`GetOpenFileNameW`).

use std::cell::{Cell, RefCell};

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetStockObject, COLOR_BTNFACE, DEFAULT_GUI_FONT, HBRUSH, HFONT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST,
    OPENFILENAMEW,
};
use windows::Win32::UI::Controls::{InitCommonControlsEx, ICC_HOTKEY_CLASS, INITCOMMONCONTROLSEX};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetMessageW, GetSystemMetrics, GetWindowLongPtrW, IsDialogMessageW, LoadCursorW, MessageBoxW,
    PostQuitMessage, RegisterClassW, SendMessageW, SetForegroundWindow, SetWindowLongPtrW,
    ShowWindow, TranslateMessage, UnregisterClassW, BS_DEFPUSHBUTTON, GWLP_USERDATA, IDC_ARROW,
    MB_ICONWARNING, MB_OK, MSG, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_SETFONT, WNDCLASSW, WS_CAPTION, WS_CHILD,
    WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME, WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

use super::util::wide;
use crate::hotkey::{from_hotkey_control, to_hotkey_control, Hotkey};

const ID_OK: usize = 1;
const ID_CANCEL: usize = 2;
const HKM_SETHOTKEY: u32 = 0x0401;
const HKM_GETHOTKEY: u32 = 0x0402;
const HKM_SETRULES: u32 = 0x0403;
// HKCOMB_NONE | HKCOMB_S: no se admite tecla sola ni solo Shift.
const RULES_INVALID: usize = 0x1 | 0x2;
const FALLBACK_MODS: isize = 0x02 | 0x04; // Ctrl + Alt

/// Estado de **este** diálogo, en la pila de `pick_hotkey` y enlazado a la
/// ventana por `GWLP_USERDATA` (nada global: dos diálogos no se pisan).
#[derive(Default)]
struct DialogState {
    control: Cell<isize>,
    result: RefCell<Option<Hotkey>>,
    done: Cell<bool>,
}

fn hwnd_of(v: isize) -> HWND {
    super::util::isize_to_hwnd(v)
}

unsafe fn state_of<'a>(hwnd: HWND) -> Option<&'a DialogState> {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const DialogState;
    // SAFETY: el puntero lo fija `pick_hotkey` y apunta a su pila, que vive
    // mientras la ventana existe.
    ptr.as_ref()
}

unsafe extern "system" fn dialog_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let Some(state) = state_of(hwnd) else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };
    match msg {
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            if id == ID_OK {
                let control = state.control.get();
                let value = SendMessageW(hwnd_of(control), HKM_GETHOTKEY, None, None).0 as u32;
                match from_hotkey_control((value & 0xFF) as u8, ((value >> 8) & 0xFF) as u8) {
                    Ok(hotkey) => {
                        *state.result.borrow_mut() = Some(hotkey);
                        let _ = DestroyWindow(hwnd);
                    }
                    Err(message) => {
                        let text = wide(&message);
                        let _ = MessageBoxW(
                            Some(hwnd),
                            PCWSTR(text.as_ptr()),
                            w!("Stemal"),
                            MB_OK | MB_ICONWARNING,
                        );
                    }
                }
            } else if id == ID_CANCEL {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            state.done.set(true);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn child(
    parent: HWND,
    class: PCWSTR,
    text: &str,
    style: u32,
    ex: WINDOW_EX_STYLE,
    rect: (i32, i32, i32, i32),
    id: usize,
    font: HFONT,
) -> HWND {
    let text = wide(text);
    let hwnd = CreateWindowExW(
        ex,
        class,
        PCWSTR(text.as_ptr()),
        WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
        rect.0,
        rect.1,
        rect.2,
        rect.3,
        Some(parent),
        Some(windows::Win32::UI::WindowsAndMessaging::HMENU(
            id as *mut std::ffi::c_void,
        )),
        None,
        None,
    )
    .unwrap_or_default();
    SendMessageW(
        hwnd,
        WM_SETFONT,
        Some(WPARAM(font.0 as usize)),
        Some(LPARAM(1)),
    );
    hwnd
}

/// Diálogo modal de captura del atajo. `None` si se cancela.
pub fn pick_hotkey(owner: HWND, current: &Hotkey) -> Option<Hotkey> {
    // SAFETY: todo ocurre en el hilo de la interfaz; los búferes viven durante las llamadas.
    unsafe {
        let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_HOTKEY_CLASS,
        });
        let instance = GetModuleHandleW(None).ok()?;
        let class_name = w!("StemalHotkeyDialog");
        let class = WNDCLASSW {
            lpfnWndProc: Some(dialog_proc),
            hInstance: instance.into(),
            lpszClassName: class_name,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as usize as *mut std::ffi::c_void),
            ..Default::default()
        };
        RegisterClassW(&class); // ya registrada en usos posteriores: se ignora el fallo

        let state = DialogState::default();
        let (client_w, client_h) = (380, 130);
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
        let mut rect = windows::Win32::Foundation::RECT {
            left: 0,
            top: 0,
            right: client_w,
            bottom: client_h,
        };
        let _ = AdjustWindowRectEx(&mut rect, style, false, WS_EX_DLGMODALFRAME);
        let (w_, h_) = (rect.right - rect.left, rect.bottom - rect.top);
        let x = (GetSystemMetrics(SM_CXSCREEN) - w_) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - h_) / 3;
        let dialog = CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            class_name,
            w!("Stemal: atajo de teclado"),
            style,
            x,
            y,
            w_,
            h_,
            Some(owner),
            None,
            Some(instance.into()),
            None,
        )
        .ok()?;
        SetWindowLongPtrW(dialog, GWLP_USERDATA, &state as *const DialogState as isize);

        let font = HFONT(GetStockObject(DEFAULT_GUI_FONT).0);
        child(
            dialog,
            w!("STATIC"),
            if current.uses_win() {
                "El atajo actual usa Windows, que este control no puede mostrar. Pulsa uno nuevo (Ctrl/Alt + tecla):"
            } else {
                "Pulsa la combinación (Ctrl/Alt/Shift + tecla):"
            },
            0,
            WINDOW_EX_STYLE(0),
            (12, 12, 356, 20),
            0,
            font,
        );
        let control = child(
            dialog,
            w!("msctls_hotkey32"),
            "",
            WS_TABSTOP.0,
            WS_EX_CLIENTEDGE,
            (12, 38, 356, 26),
            100,
            font,
        );
        SendMessageW(
            control,
            HKM_SETRULES,
            Some(WPARAM(RULES_INVALID)),
            Some(LPARAM(FALLBACK_MODS)),
        );
        // Con Win en el atajo actual el control empezaría mostrando un atajo
        // distinto y Aceptar lo cambiaría sin avisar: se deja vacío y
        // Aceptar exige elegir uno conscientemente.
        if !current.uses_win() {
            SendMessageW(
                control,
                HKM_SETHOTKEY,
                Some(WPARAM(to_hotkey_control(current) as usize)),
                None,
            );
        }
        child(
            dialog,
            w!("BUTTON"),
            "Aceptar",
            WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32,
            WINDOW_EX_STYLE(0),
            (190, 90, 85, 28),
            ID_OK,
            font,
        );
        child(
            dialog,
            w!("BUTTON"),
            "Cancelar",
            WS_TABSTOP.0,
            WINDOW_EX_STYLE(0),
            (283, 90, 85, 28),
            ID_CANCEL,
            font,
        );
        state.control.set(control.0 as isize);

        let _ = EnableWindow(owner, false);
        let _ = ShowWindow(dialog, SW_SHOW);
        let _ = SetForegroundWindow(dialog);
        let _ = SetFocus(Some(control));
        let mut msg = MSG::default();
        while !state.done.get() {
            let got = GetMessageW(&mut msg, None, 0, 0).0;
            if got == 0 {
                // WM_QUIT (salida de la aplicación): se reenvía al bucle
                // principal y se cierra el diálogo sin aceptar nada.
                PostQuitMessage(msg.wParam.0 as i32);
                *state.result.borrow_mut() = None;
                let _ = DestroyWindow(dialog);
                break;
            }
            if got < 0 {
                break;
            }
            // Tab, Esc e Intro del diálogo.
            if !IsDialogMessageW(dialog, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let _ = EnableWindow(owner, true);
        let _ = SetForegroundWindow(owner);
        let _ = UnregisterClassW(class_name, Some(instance.into()));
        let result = state.result.borrow_mut().take();
        result
    }
}

/// Selector de archivo para el modelo GGUF.
pub fn pick_model(owner: HWND, current: &str) -> Option<String> {
    let mut file = [0u16; 2048];
    let initial: Vec<u16> = current.encode_utf16().take(file.len() - 1).collect();
    file[..initial.len()].copy_from_slice(&initial);
    let filter: Vec<u16> = "Modelos GGUF (*.gguf)\0*.gguf\0Todos los archivos\0*.*\0\0"
        .encode_utf16()
        .collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file.as_mut_ptr()),
        nMaxFile: file.len() as u32,
        lpstrTitle: w!("Elige el modelo GGUF"),
        Flags: OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: `ofn` referencia búferes que viven hasta que la llamada vuelve.
    let accepted = unsafe { GetOpenFileNameW(&mut ofn) }.as_bool();
    accepted.then(|| super::util::from_wide(&file))
}

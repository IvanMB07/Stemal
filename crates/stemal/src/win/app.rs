//! Aplicación residente: ventana oculta, icono de bandeja, atajo global y
//! bucle de mensajes. La corrección se hace en el hilo de trabajo.

use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS,
};
use windows::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_LARGE_ICON, NIIF_USER,
    NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    CreateIconFromResourceEx, DispatchMessageW, GetCursorPos, GetForegroundWindow, GetMessageW,
    GetSystemMetrics, KillTimer, LoadIconW,
    MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, TrackPopupMenu, TranslateMessage,
    CREATESTRUCTW, GWLP_USERDATA, IDI_APPLICATION, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK,
    HICON, LR_DEFAULTCOLOR, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG,
    SM_CXSMICON, SW_SHOWNORMAL, TPM_BOTTOMALIGN,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WM_CLOSE, WM_DESTROY, WM_HOTKEY, WM_LBUTTONUP,
    WM_NCCREATE, WM_NULL, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_OVERLAPPED,
};

use super::util::{copy_to_fixed, hwnd_to_isize, wide, OwnedHandle};
use super::worker::{
    self, Job, NoticeKind, Shared, WM_APP_ARM_IDLE, WM_APP_NOTICE, WM_APP_TRAY, WM_APP_WORKER_DONE,
};
use super::{dialog, registry};
use crate::config::{self, Settings};
use crate::diagnostics::{diagnostic_path, log_event};
use crate::icon::ico_entry;
use crate::hotkey::{display_hotkey, parse_hotkey, Hotkey, MOD_NOREPEAT};
use crate::sidecar_cfg::IDLE_LIMIT_MS;

const HOTKEY_ID: i32 = 1;
const TRAY_ID: u32 = 1;
const IDLE_TIMER_ID: usize = 1;
const CMD_HOTKEY: usize = 1001;
const CMD_MODEL: usize = 1002;
const CMD_STARTUP: usize = 1003;
const CMD_DIAGNOSTICS: usize = 1004;
const CMD_EXIT: usize = 1005;
const EXIT_TIMER_ID: usize = 2;
/// Plazo para que el hilo de trabajo termine antes de destruir la ventana.
const EXIT_WAIT_MS: u32 = 5_000;

struct App {
    hwnd: HWND,
    settings: Settings,
    hotkey: Hotkey,
    jobs: Sender<Job>,
    shared: Arc<Shared>,
    taskbar_created: u32,
    /// `None` si la ruta del ejecutable no es Unicode o no se conoce.
    exe_path: Option<String>,
    /// Claves desconocidas y estado "corrupto" del fichero de configuración.
    cfg: config::Loaded,
    /// Diálogos o menús abiertos: se ignoran el atajo y la bandeja.
    modal: u32,
    /// Salida solicitada: no se atiende nada más.
    exiting: bool,
    worker: Option<JoinHandle<()>>,
    /// Con `STEMAL_CONFIG_PATH` (pruebas junto a la versión Python) no se
    /// toca el registro de arranque.
    startup_managed: bool,
}

/// Marca "hay un modal abierto" mientras viva.
struct ModalGuard;

impl ModalGuard {
    fn enter() -> ModalGuard {
        with_app(|a| a.modal += 1);
        ModalGuard
    }
}

impl Drop for ModalGuard {
    fn drop(&mut self) {
        with_app(|a| a.modal = a.modal.saturating_sub(1));
    }
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Préstamo corto del estado. Nunca se mantiene durante un diálogo modal
/// (que reentra en el bucle de mensajes).
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| {
        cell.try_borrow_mut()
            .ok()
            .and_then(|mut a| a.as_mut().map(f))
    })
}

fn message_box(owner: Option<HWND>, text: &str, warning: bool) {
    let text = wide(text);
    // SAFETY: cadenas con NUL final.
    unsafe {
        let _ = MessageBoxW(
            owner,
            PCWSTR(text.as_ptr()),
            w!("Stemal"),
            MB_OK
                | if warning {
                    MB_ICONWARNING
                } else {
                    MB_ICONINFORMATION
                },
        );
    }
}

// ---------- bandeja ----------

fn tray_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ID,
        ..Default::default()
    };
    data.uCallbackMessage = WM_APP_TRAY;
    data
}

/// Icono propio embebido (ver `crate::icon`), al tamaño de bandeja del
/// sistema. Si algo falla, el genérico de Windows: la bandeja nunca se queda
/// sin icono por esto.
fn tray_icon() -> HICON {
    icon_at_size(0)
}

/// Icono propio al tamaño pedido (0 = tamaño de bandeja del sistema).
fn icon_at_size(requested: u32) -> HICON {
    // SAFETY: métrica del sistema, sin punteros.
    let size = if requested > 0 {
        requested
    } else {
        unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 256) as u32
    };
    if let Some(entry) = ico_entry(size) {
        // SAFETY: `entry` son los bytes PNG de una entrada del `.ico`
        // embebido, válidos durante la llamada; Windows copia el icono.
        let icon = unsafe {
            CreateIconFromResourceEx(
                entry,
                true,
                0x0003_0000, // versión del formato de icono (3.0)
                size as i32,
                size as i32,
                LR_DEFAULTCOLOR,
            )
        };
        if let Ok(icon) = icon {
            return icon;
        }
    }
    log_event("TRAY_ICON_FALLBACK", None);
    // SAFETY: icono estándar del sistema.
    unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap_or_default()
}

fn tray_add(hwnd: HWND, hotkey_text: &str) {
    let mut data = tray_data(hwnd);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.hIcon = tray_icon();
    copy_to_fixed(&format!("Stemal ({hotkey_text})"), &mut data.szTip);
    // SAFETY: `data` es válido durante la llamada.
    if !unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool() {
        log_event("TRAY_ADD_FAILED", None);
    }
}

fn tray_update_tip(hwnd: HWND, hotkey_text: &str) {
    let mut data = tray_data(hwnd);
    data.uFlags = NIF_TIP;
    copy_to_fixed(&format!("Stemal ({hotkey_text})"), &mut data.szTip);
    // SAFETY: `data` es válido durante la llamada.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}

fn tray_remove(hwnd: HWND) {
    let data = tray_data(hwnd);
    // SAFETY: `data` es válido durante la llamada.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data);
    }
}

/// Los avisos de Windows 11 dibujan el icono del globo a 40 DIP; crear el
/// HICON a ese tamaño físico evita que el shell lo reescale.
fn balloon_icon_size(hwnd: HWND) -> u32 {
    // SAFETY: ventana propia; si la consulta falla, se asume 96 DPI.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let dpi = if dpi == 0 { 96 } else { dpi };
    ((40 * dpi + 48) / 96).clamp(16, 256)
}

fn balloon(hwnd: HWND, kind: NoticeKind, message: &str) {
    let mut data = tray_data(hwnd);
    data.uFlags = NIF_INFO;
    // Icono propio en el globo en vez del aspa/info genéricos; el tipo de
    // aviso ya lo dice el texto. La cabecera («stemal.exe») usa el icono
    // genérico del shell: NOTIFYICONDATAW no permite cambiarla.
    let _ = kind;
    data.hBalloonIcon = icon_at_size(balloon_icon_size(hwnd));
    data.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON;
    copy_to_fixed("Stemal", &mut data.szInfoTitle);
    copy_to_fixed(message, &mut data.szInfo); // máx. 255 unidades UTF-16; se trunca
                                              // SAFETY: `data` es válido durante la llamada.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}

// ---------- atajo ----------

fn register_hotkey(hwnd: HWND, hotkey: &Hotkey) -> Result<(), String> {
    // SAFETY: ventana propia del hilo.
    unsafe {
        RegisterHotKey(
            Some(hwnd),
            HOTKEY_ID,
            HOT_KEY_MODIFIERS(hotkey.modifiers | MOD_NOREPEAT),
            hotkey.vk,
        )
    }
    .map_err(|_| {
        format!(
            "El atajo {} ya está en uso por otra aplicación.",
            display_hotkey(&hotkey.canonical)
        )
    })
}

fn unregister_hotkey(hwnd: HWND) {
    // SAFETY: ventana propia del hilo.
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
    }
}

/// Cambia el atajo con retroceso: si el nuevo no se puede registrar, se
/// vuelve a registrar el anterior.
fn change_hotkey(new: Hotkey) {
    let Some((hwnd, old)) = with_app(|a| (a.hwnd, a.hotkey.clone())) else {
        return;
    };
    unregister_hotkey(hwnd);
    match register_hotkey(hwnd, &new) {
        Ok(()) => {
            with_app(|a| {
                a.hotkey = new.clone();
                a.settings.hotkey = new.canonical.clone();
                save_settings(a);
            });
            tray_update_tip(hwnd, &display_hotkey(&new.canonical));
            log_event("HOTKEY_CHANGED", Some(&new.canonical));
        }
        Err(message) => {
            let restored = register_hotkey(hwnd, &old).is_ok();
            log_event(
                "HOTKEY_CHANGE_FAILED",
                Some(if restored {
                    "rolled_back"
                } else {
                    "rollback_failed"
                }),
            );
            let _modal = ModalGuard::enter();
            message_box(Some(hwnd), &message, true);
        }
    }
}

fn save_settings(app: &mut App) {
    app.cfg.settings = app.settings.clone();
    if let Err(e) = config::save(&config::config_path(), &mut app.cfg) {
        log_event("SETTINGS_SAVE_FAILED", Some(&e.to_string()));
    }
}

fn on_hotkey() {
    let Some((jobs, shared, hwnd, vk, model, blocked)) = with_app(|a| {
        (
            a.jobs.clone(),
            a.shared.clone(),
            a.hwnd,
            a.hotkey.vk as u16,
            a.settings.model_path.clone(),
            a.modal > 0 || a.exiting,
        )
    }) else {
        return;
    };
    if blocked {
        // Un diálogo/menú de Stemal está abierto (o se está saliendo): el
        // texto seleccionado sería el de nuestra propia ventana.
        log_event("HOTKEY_IGNORED", Some("modal_or_exiting"));
        return;
    }
    // Ventana de destino fijada aquí, en el hilo de la interfaz, al pulsar el atajo.
    // SAFETY: sin parámetros.
    let target = unsafe { GetForegroundWindow() };
    let me = hwnd_to_isize(hwnd);
    if shared.busy.swap(true, Ordering::SeqCst) {
        shared.push(me, NoticeKind::Info, "Ya hay una corrección en curso.");
        return;
    }
    if target.is_invalid() {
        shared.busy.store(false, Ordering::SeqCst);
        shared.push(
            me,
            NoticeKind::Error,
            "No hay ninguna ventana activa donde corregir.",
        );
        return;
    }
    if jobs
        .send(Job::Hotkey {
            target: hwnd_to_isize(target),
            hotkey_vk: vk,
            model,
        })
        .is_err()
    {
        shared.busy.store(false, Ordering::SeqCst);
    }
}

// ---------- menú ----------

fn show_menu(hwnd: HWND) {
    let Some((hotkey_text, model, managed)) = with_app(|a| {
        (
            display_hotkey(&a.hotkey.canonical),
            a.settings.model_path.clone(),
            a.startup_managed,
        )
    }) else {
        return;
    };
    // Estado real del registro, no el de la configuración.
    let startup = managed && registry::startup_value().is_some();
    let model_name = std::path::Path::new(&model)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "sin configurar".to_string());

    let items: [(usize, String, bool); 4] = [
        (CMD_HOTKEY, format!("Atajo: {hotkey_text}…"), false),
        (CMD_MODEL, format!("Modelo: {model_name}…"), false),
        (CMD_STARTUP, "Iniciar con Windows".to_string(), startup),
        (CMD_DIAGNOSTICS, "Diagnóstico".to_string(), false),
    ];
    // SAFETY: el menú y los textos viven hasta `DestroyMenu`.
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let title = wide("Stemal");
        let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, PCWSTR(title.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        for (id, text, checked) in &items {
            let text = wide(text);
            let flags = if *checked {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            };
            let _ = AppendMenuW(menu, flags, *id, PCWSTR(text.as_ptr()));
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let exit = wide("Salir");
        let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, PCWSTR(exit.as_ptr()));

        let mut point = POINT::default();
        let _ = GetCursorPos(&mut point);
        // Patrón documentado: sin SetForegroundWindow el menú no se cierra al hacer clic fuera.
        let _ = SetForegroundWindow(hwnd);
        let modal = ModalGuard::enter();
        let command = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_RETURNCMD,
            point.x,
            point.y,
            None,
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        // El modal sigue abierto mientras dure el comando (diálogos).
        handle_command(hwnd, command.0 as usize);
        drop(modal);
    }
}

fn handle_command(hwnd: HWND, command: usize) {
    match command {
        CMD_HOTKEY => {
            let Some(current) = with_app(|a| a.hotkey.clone()) else {
                return;
            };
            // Los diálogos corren su propio bucle de mensajes: sin préstamo de `APP`.
            if let Some(new) = dialog::pick_hotkey(hwnd, &current) {
                if new.canonical != current.canonical {
                    change_hotkey(new);
                }
            }
        }
        CMD_MODEL => {
            let Some(current) = with_app(|a| a.settings.model_path.clone()) else {
                return;
            };
            if let Some(path) = dialog::pick_model(hwnd, &current) {
                if path != current {
                    with_app(|a| {
                        a.settings.model_path = path;
                        save_settings(a);
                        // El servidor en marcha usa el modelo anterior: se libera.
                        let _ = a.jobs.send(Job::Stop);
                    });
                    log_event("MODEL_CHANGED", None);
                }
            }
        }
        CMD_STARTUP => toggle_startup(hwnd),
        CMD_DIAGNOSTICS => open_diagnostics(hwnd),
        CMD_EXIT => begin_exit(hwnd),
        _ => {}
    }
}

/// Cambia el arranque con Windows. El registro solo se toca aquí (nunca al
/// arrancar); si falla, la configuración no cambia y el menú sigue mostrando
/// el estado real.
fn toggle_startup(hwnd: HWND) {
    let Some((managed, exe)) = with_app(|a| (a.startup_managed, a.exe_path.clone())) else {
        return;
    };
    if !managed {
        return;
    }
    let enable = registry::startup_value().is_none();
    let result = if enable {
        match exe.as_deref() {
            Some(p) if !p.trim().is_empty() => registry::set_startup(&config::startup_command(p)),
            _ => Err("la ruta del ejecutable está vacía o no es Unicode".to_string()),
        }
    } else {
        registry::clear_startup()
    };
    match result {
        Ok(()) => {
            with_app(|a| {
                a.settings.start_with_windows = enable;
                save_settings(a);
            });
            log_event("STARTUP_TOGGLED", Some(if enable { "on" } else { "off" }));
        }
        Err(e) => {
            log_event("STARTUP_REGISTRY_FAILED", Some(&e));
            message_box(
                Some(hwnd),
                "No se ha podido cambiar el inicio con Windows.",
                true,
            );
        }
    }
}

/// Salida ordenada: se quitan primero el icono y el atajo (nada nuevo entra),
/// se cancela el trabajo en curso y se espera a que el hilo de trabajo
/// termine —sigue usando la ventana como propietaria del portapapeles— antes
/// de destruirla (o, pasado el plazo, se destruye igualmente).
fn begin_exit(hwnd: HWND) {
    let started = with_app(|a| {
        if a.exiting {
            return false;
        }
        a.exiting = true;
        a.shared.cancel.store(true, Ordering::SeqCst);
        let _ = a.jobs.send(Job::Shutdown);
        true
    })
    .unwrap_or(false);
    if !started {
        return;
    }
    tray_remove(hwnd);
    unregister_hotkey(hwnd);
    log_event("EXIT_REQUESTED", None);
    // SAFETY: ventana propia.
    unsafe {
        SetTimer(Some(hwnd), EXIT_TIMER_ID, EXIT_WAIT_MS, None);
    }
}

fn finish_exit(hwnd: HWND, worker_done: bool) {
    // SAFETY: ventana propia.
    unsafe {
        let _ = KillTimer(Some(hwnd), EXIT_TIMER_ID);
    }
    let handle = with_app(|a| a.worker.take()).flatten();
    if worker_done {
        if let Some(h) = handle {
            let _ = h.join();
        }
    } else {
        log_event("EXIT_WORKER_TIMEOUT", None);
    }
    // SAFETY: ventana propia.
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

fn open_diagnostics(hwnd: HWND) {
    log_event("DIAGNOSTICS_OPENED", None);
    let path = diagnostic_path();
    let args = wide(&format!("\"{}\"", path.display()));
    // SAFETY: cadenas con NUL final.
    unsafe {
        let _ = ShellExecuteW(
            Some(hwnd),
            w!("open"),
            w!("notepad.exe"),
            PCWSTR(args.as_ptr()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

// ---------- ventana ----------

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let create = lparam.0 as *const CREATESTRUCTW;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*create).lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    // Un pánico no puede cruzar la frontera `extern "system"`.
    let handled = catch_unwind(AssertUnwindSafe(|| dispatch(hwnd, msg, wparam, lparam)));
    match handled {
        Ok(Some(result)) => result,
        Ok(None) => DefWindowProcW(hwnd, msg, wparam, lparam),
        Err(_) => {
            log_event("UI_PANIC_CAUGHT", None);
            LRESULT(0)
        }
    }
}

fn dispatch(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    let taskbar_created = with_app(|a| a.taskbar_created).unwrap_or(0);
    if taskbar_created != 0 && msg == taskbar_created {
        // explorer.exe se ha reiniciado: el icono hay que volver a añadirlo.
        if let Some(text) = with_app(|a| display_hotkey(&a.hotkey.canonical)) {
            tray_add(hwnd, &text);
            log_event("TASKBAR_CREATED_READDED", None);
        }
        return Some(LRESULT(0));
    }
    match msg {
        WM_APP_WORKER_DONE => {
            finish_exit(hwnd, true);
            Some(LRESULT(0))
        }
        WM_TIMER if wparam.0 == EXIT_TIMER_ID => {
            finish_exit(hwnd, false);
            Some(LRESULT(0))
        }
        WM_HOTKEY if wparam.0 as i32 == HOTKEY_ID => {
            on_hotkey();
            Some(LRESULT(0))
        }
        WM_APP_TRAY => {
            let event = (lparam.0 as u32) & 0xFFFF;
            let idle = with_app(|a| a.modal == 0 && !a.exiting).unwrap_or(false);
            if idle && (event == WM_RBUTTONUP || event == WM_LBUTTONUP) {
                show_menu(hwnd);
            }
            Some(LRESULT(0))
        }
        WM_APP_NOTICE => {
            if let Some(shared) = with_app(|a| a.shared.clone()) {
                for notice in shared.drain() {
                    balloon(hwnd, notice.kind, &notice.message);
                }
            }
            Some(LRESULT(0))
        }
        WM_APP_ARM_IDLE => {
            let ms = if wparam.0 == 0 {
                IDLE_LIMIT_MS as usize
            } else {
                wparam.0
            };
            // SAFETY: ventana propia; reemplaza el temporizador anterior.
            unsafe {
                SetTimer(
                    Some(hwnd),
                    IDLE_TIMER_ID,
                    ms.min(u32::MAX as usize) as u32,
                    None,
                );
            }
            Some(LRESULT(0))
        }
        WM_TIMER if wparam.0 == IDLE_TIMER_ID => {
            // SAFETY: ventana propia.
            unsafe {
                let _ = KillTimer(Some(hwnd), IDLE_TIMER_ID);
            }
            with_app(|a| {
                let _ = a.jobs.send(Job::IdleCheck);
            });
            Some(LRESULT(0))
        }
        WM_CLOSE => {
            begin_exit(hwnd);
            Some(LRESULT(0))
        }
        WM_DESTROY => {
            // SAFETY: pone WM_QUIT en la cola de este hilo.
            unsafe { PostQuitMessage(0) };
            Some(LRESULT(0))
        }
        _ => None,
    }
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        // Solo la ubicación: el mensaje podría contener texto del usuario.
        let place = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "?".into());
        log_event("PANIC", Some(&place));
    }));
}

/// Toma el mutex de instancia única de la versión Python. `None` si ya existía
/// (el Python está en marcha). Mientras se conserve el manejador, el Python no
/// puede arrancar.
fn claim_python_mutex() -> Option<OwnedHandle> {
    let name = wide(config::PYTHON_MUTEX_NAME);
    // SAFETY: nombre con NUL final; `GetLastError` se lee justo tras la llamada.
    unsafe {
        let handle = CreateMutexW(None, false, PCWSTR(name.as_ptr())).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            drop(OwnedHandle(handle));
            return None;
        }
        Some(OwnedHandle(handle))
    }
}

pub fn run() -> i32 {
    install_panic_hook();
    // SAFETY: antes de crear ventanas.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // Instancia única. Nombre distinto al del Python para poder convivir en las pruebas.
    // SAFETY: nombre con NUL final.
    let own_name = wide(config::RUST_MUTEX_NAME);
    let mutex = unsafe { CreateMutexW(None, false, PCWSTR(own_name.as_ptr())) };
    let _mutex = match mutex {
        Ok(handle) => OwnedHandle(handle),
        Err(_) => {
            message_box(
                None,
                "No se ha podido comprobar si Stemal ya se está ejecutando.",
                true,
            );
            return 1;
        }
    };
    // SAFETY: lectura del último error justo tras CreateMutexW.
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        message_box(
            None,
            "Stemal ya se está ejecutando (icono en la bandeja del sistema).",
            false,
        );
        return 0;
    }
    // Exclusión con la versión Python (mismo atajo y mismos ajustes).
    let exclusive = config::exclusive_with_python(std::env::var_os("STEMAL_CONFIG_PATH").is_some());
    let _python_guard = if exclusive {
        match claim_python_mutex() {
            Some(guard) => Some(guard),
            None => {
                log_event("PYTHON_INSTANCE_RUNNING", None);
                message_box(
                    None,
                    "La versión Python de Stemal se está ejecutando y usa el mismo atajo y los mismos ajustes. Ciérrala (icono de la bandeja → Salir) y abre Stemal de nuevo.",
                    true,
                );
                return 2;
            }
        }
    } else {
        None
    };

    let loaded = config::load(&config::config_path());
    let settings = loaded.settings.clone();
    let config_corrupt = loaded.corrupt;
    let startup_managed = std::env::var_os("STEMAL_CONFIG_PATH").is_none();
    let (hotkey, hotkey_warning) = match parse_hotkey(&settings.hotkey) {
        Ok(h) => (h, None),
        Err(e) => (
            parse_hotkey(config::DEFAULT_HOTKEY).expect("atajo por defecto válido"),
            Some(format!(
                "El atajo guardado no es válido ({e}); se usa el predeterminado."
            )),
        ),
    };
    let exe_path = std::env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(str::to_owned));

    // SAFETY: registro de clase y creación de la ventana oculta; el puntero de
    // creación no se usa (el estado vive en el thread_local `APP`).
    let (hwnd, taskbar_created) = unsafe {
        let Ok(instance) = GetModuleHandleW(None) else {
            return 1;
        };
        let class = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance.into(),
            lpszClassName: w!("StemalTrayWindow"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return 1;
        }
        // Ventana de nivel superior pero nunca visible: los mensajes de
        // difusión (TaskbarCreated) no llegan a las ventanas solo de mensajes.
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("StemalTrayWindow"),
            w!("Stemal"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        ) else {
            return 1;
        };
        (hwnd, RegisterWindowMessageW(w!("TaskbarCreated")))
    };

    let (tx, rx) = channel();
    let shared = Arc::new(Shared::default());
    let worker_handle: JoinHandle<()> = {
        let shared = shared.clone();
        let me = hwnd_to_isize(hwnd);
        std::thread::Builder::new()
            .name("stemal-worker".into())
            .spawn(move || worker::run(rx, shared, me))
            .expect("no se pudo crear el hilo de trabajo")
    };

    let hotkey_text = display_hotkey(&hotkey.canonical);
    let registration = register_hotkey(hwnd, &hotkey);
    APP.with(|cell| {
        *cell.borrow_mut() = Some(App {
            hwnd,
            settings: settings.clone(),
            hotkey: hotkey.clone(),
            jobs: tx.clone(),
            shared: shared.clone(),
            taskbar_created,
            exe_path,
            cfg: loaded,
            modal: 0,
            exiting: false,
            worker: Some(worker_handle),
            startup_managed,
        });
    });
    tray_add(hwnd, &hotkey_text);
    log_event(
        "STARTED",
        Some(&format!(
            "hotkey={} version={}",
            hotkey.canonical,
            env!("CARGO_PKG_VERSION")
        )),
    );

    let me = hwnd_to_isize(hwnd);
    if config_corrupt {
        log_event("CONFIG_CORRUPT", None);
        shared.push(
            me,
            NoticeKind::Error,
            "El fichero de configuración está dañado; se usan los valores por defecto y se guardará una copia (.corrupt) antes de modificarlo.",
        );
    }
    if let Some(w) = hotkey_warning {
        shared.push(me, NoticeKind::Error, w);
    }
    if let Err(message) = registration {
        log_event("HOTKEY_REGISTER_FAILED", None);
        shared.push(me, NoticeKind::Error, message);
    }

    // SAFETY: bucle de mensajes estándar de este hilo.
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    // El bucle termina tras `finish_exit` (icono, atajo y hilo de trabajo ya
    // se han liberado en `begin_exit`).
    APP.with(|cell| *cell.borrow_mut() = None);
    log_event("EXITED", None);
    0
}

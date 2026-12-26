//! Hilo de trabajo: único propietario del sidecar y del flujo de portapapeles.
//! La interfaz (bucle de mensajes) nunca se bloquea.

use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use stemal_core::correct;

use super::desktop::WinDesktop;
use super::sidecar::SidecarClient;
use super::util::isize_to_hwnd;
use crate::debug_inferencer::DebugInferencer;
use crate::diagnostics::log_event;
use crate::flow::{self, Desktop, FlowConfig, Replaced, Timing, Uipi};
use crate::sidecar_cfg::{
    find_server_exe, idle_expired, idle_remaining_ms, ServerOptions, IDLE_LIMIT_MS,
};

pub const WM_APP_NOTICE: u32 = WM_APP + 1;
pub const WM_APP_ARM_IDLE: u32 = WM_APP + 2;
pub const WM_APP_TRAY: u32 = WM_APP + 3;
/// El hilo de trabajo ha terminado: la interfaz ya puede destruir la ventana.
pub const WM_APP_WORKER_DONE: u32 = WM_APP + 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Error,
}

#[derive(Clone, Debug)]
pub struct Notice {
    pub kind: NoticeKind,
    pub message: String,
}

#[derive(Default)]
pub struct Shared {
    pub notices: Mutex<VecDeque<Notice>>,
    /// `true` mientras hay una corrección en curso (una a la vez).
    pub busy: AtomicBool,
    /// Salida solicitada: no se empiezan correcciones ni se pega nada más.
    pub cancel: Arc<AtomicBool>,
}

impl Shared {
    pub fn push(&self, hwnd: isize, kind: NoticeKind, message: impl Into<String>) {
        self.notices
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(Notice {
                kind,
                message: message.into(),
            });
        post(hwnd, WM_APP_NOTICE, 0);
    }
    pub fn drain(&self) -> Vec<Notice> {
        self.notices
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect()
    }
}

/// `PostMessageW` es seguro entre hilos; la ventana se pasa como entero.
pub fn post(hwnd: isize, msg: u32, wparam: usize) {
    // SAFETY: si la ventana ya no existe, la llamada simplemente falla.
    unsafe {
        let _ = PostMessageW(Some(isize_to_hwnd(hwnd)), msg, WPARAM(wparam), LPARAM(0));
    }
}

pub enum Job {
    Hotkey {
        target: isize,
        hotkey_vk: u16,
        model: String,
    },
    IdleCheck,
    Stop,
    Shutdown,
}

pub fn run(jobs: Receiver<Job>, shared: Arc<Shared>, hwnd: isize) {
    let (mut options, warnings) = ServerOptions::from_env(
        std::env::var("STEMAL_NGL").ok().as_deref(),
        std::env::var("STEMAL_CTX").ok().as_deref(),
    );
    // Valores descartados: solo el nombre de la variable, nunca su contenido.
    for w in warnings {
        log_event("ENV_DISCARDED", Some(&w));
    }
    options.device = std::env::var("STEMAL_DEVICE").ok();
    let client = SidecarClient::new(options, shared.cancel.clone());
    let desktop = WinDesktop::new(hwnd);
    if !crate::debug_inferencer::is_enabled(
        std::env::var("STEMAL_DEBUG_FAKE_INFERENCE").ok().as_deref(),
    ) {
        if let Some(exe) = locate_server() {
            client.prefetch_devices(&exe);
        }
    }

    while let Ok(job) = jobs.recv() {
        match job {
            Job::Shutdown => break,
            Job::Stop => client.stop(),
            Job::IdleCheck => match client.idle_for() {
                Some(idle) if idle_expired(0, idle.as_millis() as u64) => client.stop(),
                Some(idle) => {
                    let remaining = idle_remaining_ms(0, idle.as_millis() as u64);
                    post(hwnd, WM_APP_ARM_IDLE, remaining as usize);
                }
                None => {}
            },
            Job::Hotkey {
                target,
                hotkey_vk,
                model,
            } => {
                let outcome = catch_unwind(AssertUnwindSafe(|| {
                    process(&desktop, &client, &shared, hwnd, target, hotkey_vk, &model)
                }));
                if outcome.is_err() {
                    // El payload del pánico podría contener texto del usuario: no se registra.
                    log_event("WORKER_PANIC_CAUGHT", None);
                    shared.push(
                        hwnd,
                        NoticeKind::Error,
                        "Error interno inesperado; no se ha modificado el texto.",
                    );
                }
                shared.busy.store(false, Ordering::SeqCst);
                if client.is_running() {
                    post(hwnd, WM_APP_ARM_IDLE, IDLE_LIMIT_MS as usize);
                }
            }
        }
    }
    // Soltar `client` mata al hijo y espera a que muera.
    drop(client);
    post(hwnd, WM_APP_WORKER_DONE, 0);
}

fn locate_server() -> Option<std::path::PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    let local = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from);
    find_server_exe(
        std::env::var("STEMAL_LLAMA_SERVER").ok().as_deref(),
        exe_dir.as_deref(),
        local.as_deref(),
    )
}

fn process(
    desk: &WinDesktop,
    client: &SidecarClient,
    shared: &Shared,
    hwnd: isize,
    target: isize,
    hotkey_vk: u16,
    model: &str,
) {
    let error = |msg: &str| shared.push(hwnd, NoticeKind::Error, msg);

    // Modo de prueba: flujo de portapapeles completo con una inferencia falsa,
    // sin modelo ni servidor.
    let debug = crate::debug_inferencer::is_enabled(
        std::env::var("STEMAL_DEBUG_FAKE_INFERENCE").ok().as_deref(),
    );
    if shared.cancel.load(Ordering::SeqCst) {
        return;
    }
    let mut server_exe = None;
    if !debug {
        if model.trim().is_empty() || !Path::new(model).is_file() {
            log_event("MODEL_MISSING", None);
            return error("Elige primero un modelo GGUF desde el menú del icono de la bandeja.");
        }
        let Some(exe) = locate_server() else {
            log_event("LLAMA_SERVER_MISSING", None);
            return error("No se encuentra llama-server.exe (carpeta llama junto a Stemal o STEMAL_LLAMA_SERVER).");
        };
        server_exe = Some(exe);
    }

    // Ventana de destino: metadatos para el diagnóstico (nunca texto).
    let info = desk.window_info(target);
    log_event(
        "TARGET",
        Some(&format!(
            "class={} exe={} terminal={} uipi={:?}",
            info.class_name.as_deref().unwrap_or("?"),
            info.exe_name.as_deref().unwrap_or("?"),
            flow::is_terminal(&info),
            info.uipi
        )),
    );
    if info.pid == std::process::id() {
        // Un diálogo o el menú de Stemal: nunca se corrige texto propio.
        log_event("TARGET_OWN_PROCESS", None);
        return;
    }
    if info.uipi != Uipi::Allowed {
        log_event("TARGET_BLOCKED_UIPI", None);
        return error(&flow::FlowError::TargetBlocked.to_string());
    }

    // Se lanza el servidor ya, antes del Ctrl+C: la carga del modelo se
    // solapa con la captura.
    if let Some(exe) = &server_exe {
        if let Err(e) = client.start(exe, model) {
            log_event("SIDECAR_START_FAILED", Some(&e));
            return error("No se ha podido iniciar el servidor del modelo local.");
        }
    }

    let cfg = FlowConfig {
        timing: Timing::with_overrides(
            std::env::var("STEMAL_COPY_TIMEOUT_MS").ok().as_deref(),
            std::env::var("STEMAL_PASTE_SETTLE_MS").ok().as_deref(),
        ),
        hotkey_vk,
    };

    let captured = match flow::capture(desk, target, &cfg) {
        Ok(c) => c,
        Err(e) => {
            log_event("CAPTURE_FAILED", Some(e.code()));
            return error(&e.to_string());
        }
    };
    log_event(
        "CAPTURED",
        Some(&format!("chars={}", captured.text.chars().count())),
    );

    if shared.cancel.load(Ordering::SeqCst) {
        log_event("CANCELLED_BEFORE_CORRECT", None);
        return;
    }
    let result = if debug {
        correct(&captured.text, &DebugInferencer)
    } else {
        correct(&captured.text, client)
    };
    let corrected = match result {
        Ok(text) => text,
        Err(e) => {
            // El mensaje de `CorrectionError` es fijo y no incluye texto del usuario.
            log_event("CORRECTION_FAILED", None);
            return error(&e.0);
        }
    };

    if shared.cancel.load(Ordering::SeqCst) {
        log_event("CANCELLED_BEFORE_REPLACE", None);
        return;
    }
    match flow::replace(desk, &captured.text, &corrected, &captured, &cfg) {
        Ok(Replaced::Pasted) => log_event(
            "PASTED",
            Some(&format!("chars={}", corrected.chars().count())),
        ),
        Ok(Replaced::Unchanged) => {
            log_event("UNCHANGED", None);
            shared.push(
                hwnd,
                NoticeKind::Info,
                "No he encontrado errores que corregir.",
            );
        }
        Err(e) => {
            log_event("REPLACE_FAILED", Some(e.code()));
            error(&e.to_string());
        }
    }
}

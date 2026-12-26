//! Sidecar `llama-server`: lanzamiento dentro de un Job object, claves
//! aleatorias, salida del hijo a un fichero acotado, elección de la GPU
//! dedicada por nombre y cliente `Inferencer` con política de relanzamiento.

use std::ffi::c_void;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::Threading::{
    CreateProcessW, ResumeThread, TerminateProcess, WaitForSingleObject, CREATE_NO_WINDOW,
    CREATE_SUSPENDED, PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOW,
};

use stemal_core::{Inferencer, InferencerError};

use super::util::{wide, OwnedHandle};
use crate::diagnostics::{diagnostic_path, log_event};
use crate::http::{wait_ready, Endpoint, Failure};
use crate::sidecar_cfg::{
    choose_device, command_line, parse_devices, read_log_tail, server_args, Device, ServerOptions,
    HEALTH_TIMEOUT_SECS, REQUEST_TIMEOUT_SECS,
};

/// Espera máxima a que muera un hijo al que se ha ordenado terminar.
const KILL_WAIT_MS: u32 = 5_000;
/// Plazo de `llama-server --list-devices`.
const LIST_DEVICES_TIMEOUT_MS: u32 = 15_000;
const LOG_TAIL_LINES: usize = 20;

/// Fichero donde se redirige la salida del hijo (se trunca en cada lanzamiento,
/// así que su tamaño queda acotado por la vida de un solo servidor).
fn child_log_path() -> PathBuf {
    diagnostic_path().with_file_name("llama-server.log")
}

pub struct Sidecar {
    /// El Job object cierra (y mata) al hijo al soltarse, aunque Stemal muera.
    _job: OwnedHandle,
    process: OwnedHandle,
    pub endpoint: Endpoint,
    pub model: String,
    ready: bool,
    pub last_used: Instant,
}

impl Sidecar {
    fn is_alive(&self) -> bool {
        // SAFETY: manejador de proceso válido mientras `self` exista.
        unsafe { WaitForSingleObject(self.process.0, 0) == WAIT_TIMEOUT }
    }
}

impl Drop for Sidecar {
    /// Termina al hijo y espera su muerte (el puerto y la VRAM quedan libres
    /// antes de que se pueda lanzar otro).
    fn drop(&mut self) {
        // SAFETY: manejador de proceso válido.
        unsafe {
            let _ = TerminateProcess(self.process.0, 1);
            let waited = WaitForSingleObject(self.process.0, KILL_WAIT_MS);
            if waited != WAIT_OBJECT_0 {
                log_event("SIDECAR_KILL_WAIT_TIMEOUT", None);
            }
        }
    }
}

fn random_hex(bytes: usize) -> Result<String, String> {
    let mut buf = vec![0u8; bytes];
    // SAFETY: búfer propio; RNG del sistema.
    let status = unsafe { BCryptGenRandom(None, &mut buf, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if status.0 != 0 {
        return Err(format!("BCryptGenRandom: 0x{:08X}", status.0 as u32));
    }
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

/// Puerto libre en 127.0.0.1: se reserva y se suelta justo antes de lanzar
/// (hay una carrera mínima; `verify_identity` detecta que otro proceso la gane).
fn free_port() -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("bind: {e}"))?;
    listener
        .local_addr()
        .map(|a| a.port())
        .map_err(|e| format!("local_addr: {e}"))
}

/// Abre un fichero heredable por el hijo (stdin = NUL, stdout/stderr = log).
fn open_inheritable(path: &Path, write: bool) -> Result<OwnedHandle, String> {
    let w = wide(&path.to_string_lossy());
    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: true.into(),
    };
    let (access, disposition) = if write {
        (GENERIC_WRITE.0, CREATE_ALWAYS)
    } else {
        (GENERIC_READ.0, OPEN_EXISTING)
    };
    // SAFETY: `w` termina en NUL; `sa` vive durante la llamada.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(w.as_ptr()),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            Some(&sa),
            disposition,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .map_err(|e| format!("CreateFileW({}): {e}", path.display()))?;
    Ok(OwnedHandle(handle))
}

struct Spawned {
    process: OwnedHandle,
    thread: OwnedHandle,
}

/// Crea el proceso con la salida redirigida a `out`. Sin ventana.
fn spawn(exe: &Path, args: &[String], out: &Path, suspended: bool) -> Result<Spawned, String> {
    if let Some(parent) = out.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let stdin = open_inheritable(Path::new("NUL"), false)?;
    let stdout = open_inheritable(out, true)?;
    let mut cmd = wide(&command_line(&exe.to_string_lossy(), args));
    let workdir = exe.parent().map(|p| wide(&p.to_string_lossy()));
    let startup = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_USESTDHANDLES,
        hStdInput: stdin.0,
        hStdOutput: stdout.0,
        hStdError: stdout.0,
        ..Default::default()
    };
    let mut info = PROCESS_INFORMATION::default();
    let flags = CREATE_NO_WINDOW
        | if suspended {
            CREATE_SUSPENDED
        } else {
            Default::default()
        };
    // SAFETY: estructuras locales; los búferes viven durante la llamada. Solo
    // los dos manejadores anteriores son heredables.
    unsafe {
        CreateProcessW(
            PCWSTR::null(),
            Some(PWSTR(cmd.as_mut_ptr())),
            None,
            None,
            true,
            flags,
            None,
            workdir
                .as_ref()
                .map(|w| PCWSTR(w.as_ptr()))
                .unwrap_or(PCWSTR::null()),
            &startup,
            &mut info,
        )
    }
    .map_err(|e| format!("CreateProcessW: {e}"))?;
    Ok(Spawned {
        process: OwnedHandle(info.hProcess),
        thread: OwnedHandle(info.hThread),
    })
}

/// `llama-server --list-devices` con salida a fichero y plazo.
fn list_devices(exe: &Path) -> Vec<Device> {
    let out = diagnostic_path().with_file_name("llama-devices.log");
    let spawned = match spawn(exe, &["--list-devices".to_string()], &out, false) {
        Ok(s) => s,
        Err(e) => {
            log_event("DEVICE_LIST_FAILED", Some(&e));
            return Vec::new();
        }
    };
    drop(spawned.thread);
    // SAFETY: manejador de proceso válido.
    let waited = unsafe { WaitForSingleObject(spawned.process.0, LIST_DEVICES_TIMEOUT_MS) };
    if waited != WAIT_OBJECT_0 {
        // SAFETY: idem.
        unsafe {
            let _ = TerminateProcess(spawned.process.0, 1);
            let _ = WaitForSingleObject(spawned.process.0, KILL_WAIT_MS);
        }
        log_event("DEVICE_LIST_TIMEOUT", None);
        return Vec::new();
    }
    drop(spawned.process);
    let raw = std::fs::read(&out)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let devices = parse_devices(&raw);
    log_event("DEVICE_LIST", Some(&format!("count={}", devices.len())));
    devices
}

pub fn launch(exe: &Path, model: &str, opts: &ServerOptions) -> Result<Sidecar, String> {
    let api_key = random_hex(32)?;
    let port = free_port()?;
    let args = server_args(model, port, &api_key, opts);

    // SAFETY: estructuras locales; los búferes viven durante las llamadas.
    unsafe {
        let job = OwnedHandle(
            CreateJobObjectW(None, PCWSTR::null()).map_err(|e| format!("CreateJobObjectW: {e}"))?,
        );
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            &limits as *const _ as *const c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
        .map_err(|e| format!("SetInformationJobObject: {e}"))?;

        let Spawned { process, thread } = spawn(exe, &args, &child_log_path(), true)?;

        // Primero al Job (suspendido, sin haber ejecutado nada) y luego a correr:
        // no hay ventana en la que el hijo pueda sobrevivir a Stemal.
        if let Err(e) = AssignProcessToJobObject(job.0, process.0) {
            let _ = TerminateProcess(process.0, 1);
            return Err(format!("AssignProcessToJobObject: {e}"));
        }
        if ResumeThread(thread.0) == u32::MAX {
            let _ = TerminateProcess(process.0, 1);
            return Err("ResumeThread falló".into());
        }
        drop(thread);
        Ok(Sidecar {
            _job: job,
            process,
            endpoint: Endpoint { port, api_key },
            model: model.to_string(),
            ready: false,
            last_used: Instant::now(),
        })
    }
}

struct State {
    sidecar: Option<Sidecar>,
    exe: Option<PathBuf>,
    options: ServerOptions,
    /// Lista de dispositivos, consultada una sola vez.
    devices: Option<Vec<Device>>,
}

impl State {
    /// Opciones de este lanzamiento con la GPU elegida por nombre (o la
    /// forzada con `STEMAL_DEVICE`).
    fn launch_options(&mut self, exe: &Path) -> ServerOptions {
        let mut opts = self.options.clone();
        let forced = self
            .options
            .device
            .as_deref()
            .map(str::trim)
            .filter(|d| !d.is_empty() && !d.eq_ignore_ascii_case("auto"))
            .is_some();
        if !forced && self.devices.is_none() {
            self.devices = Some(list_devices(exe));
        }
        let devices = self.devices.as_deref().unwrap_or(&[]);
        opts.device = choose_device(self.options.device.as_deref(), devices);
        log_event(
            "SIDECAR_DEVICE",
            Some(opts.device.as_deref().unwrap_or("default")),
        );
        opts
    }

    /// Si el hijo ha muerto por su cuenta, vuelca el final de su salida
    /// (filtrada: sin líneas que puedan llevar texto del usuario).
    fn reap_dead(&mut self) {
        let dead = matches!(&self.sidecar, Some(s) if !s.is_alive());
        if dead {
            log_event("SIDECAR_DIED", None);
            for line in read_log_tail(&child_log_path(), LOG_TAIL_LINES) {
                log_event("SIDECAR_LOG", Some(&line));
            }
            self.sidecar = None;
        }
    }
}

/// Cliente del sidecar. Lo posee el hilo de trabajo; el `Mutex` solo existe
/// porque el trait `Inferencer` exige `Sync`.
pub struct SidecarClient {
    state: Mutex<State>,
    /// Modelo con el que debe correr el servidor en la petición actual.
    model: Mutex<String>,
    /// Se activa al salir: aborta la espera de `/health`.
    cancel: Arc<AtomicBool>,
}

impl SidecarClient {
    pub fn new(options: ServerOptions, cancel: Arc<AtomicBool>) -> Self {
        SidecarClient {
            state: Mutex::new(State {
                sidecar: None,
                exe: None,
                options,
                devices: None,
            }),
            model: Mutex::new(String::new()),
            cancel,
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Consulta la lista de dispositivos por adelantado (en el arranque del
    /// hilo de trabajo, para que no retrase la primera corrección).
    pub fn prefetch_devices(&self, exe: &Path) {
        let mut st = self.state();
        st.exe = Some(exe.to_path_buf());
        let _ = st.launch_options(exe);
    }

    /// Lanza el servidor si no está ya corriendo con ese modelo. No espera a
    /// `/health`: así la carga se solapa con la captura del texto.
    pub fn start(&self, exe: &Path, model: &str) -> Result<(), String> {
        *self.model.lock().unwrap_or_else(|e| e.into_inner()) = model.to_string();
        let mut st = self.state();
        st.exe = Some(exe.to_path_buf());
        st.reap_dead();
        if let Some(s) = &st.sidecar {
            if s.model == model {
                return Ok(());
            }
            log_event("SIDECAR_RESTART", Some("model changed"));
            st.sidecar = None; // `Drop` espera a que muera antes de seguir
        }
        let opts = st.launch_options(exe);
        let sc = launch(exe, model, &opts)?;
        log_event(
            "SIDECAR_LAUNCHED",
            Some(&format!("port={}", sc.endpoint.port)),
        );
        st.sidecar = Some(sc);
        Ok(())
    }

    pub fn stop(&self) {
        if self.state().sidecar.take().is_some() {
            log_event("SIDECAR_STOPPED", None);
        }
    }

    pub fn is_running(&self) -> bool {
        self.state().sidecar.is_some()
    }

    pub fn idle_for(&self) -> Option<Duration> {
        self.state().sidecar.as_ref().map(|s| s.last_used.elapsed())
    }
}

impl Inferencer for SidecarClient {
    fn complete(
        &self,
        system: &str,
        user: &str,
        max_tokens: usize,
    ) -> Result<String, InferencerError> {
        let model = self.model.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut st = self.state();
        let mut last = InferencerError::Unavailable;
        // Como máximo un relanzamiento por petición.
        for attempt in 0..2 {
            if self.cancel.load(Ordering::SeqCst) {
                return Err(InferencerError::Unavailable);
            }
            st.reap_dead();
            if st.sidecar.is_none() {
                let Some(exe) = st.exe.clone() else {
                    return Err(InferencerError::Unavailable);
                };
                let opts = st.launch_options(&exe);
                match launch(&exe, &model, &opts) {
                    Ok(sc) => st.sidecar = Some(sc),
                    Err(e) => return Err(InferencerError::Other(e)),
                }
            }
            let cancel = self.cancel.clone();
            let sc = st.sidecar.as_mut().expect("lanzado arriba");
            if !sc.ready {
                let endpoint = sc.endpoint.clone();
                let mut alive = || sc.is_alive() && !cancel.load(Ordering::SeqCst);
                let result = wait_ready(
                    &endpoint,
                    Duration::from_secs(HEALTH_TIMEOUT_SECS),
                    &mut alive,
                );
                match result {
                    Ok(()) => sc.ready = true,
                    Err(e) => {
                        log_event(
                            "SIDECAR_NOT_READY",
                            Some(&format!("{e:?} attempt={attempt}")),
                        );
                        st.reap_dead();
                        st.sidecar = None; // mata y espera a que muera
                        if e == InferencerError::Timeout {
                            return Err(e);
                        }
                        last = e;
                        continue;
                    }
                }
            }
            let result = sc.endpoint.complete_raw(
                system,
                user,
                max_tokens,
                Duration::from_secs(REQUEST_TIMEOUT_SECS),
            );
            match result {
                Ok(text) => {
                    sc.last_used = Instant::now();
                    return Ok(text);
                }
                Err(Failure::Busy) => {
                    if sc.is_alive() {
                        // Vivo pero ocupado: relanzarlo no ayuda.
                        log_event("SIDECAR_BUSY", None);
                        sc.last_used = Instant::now();
                        return Err(InferencerError::Unavailable);
                    }
                    log_event("SIDECAR_UNAVAILABLE", Some("dead child"));
                    st.reap_dead();
                    st.sidecar = None;
                    last = InferencerError::Unavailable;
                }
                Err(Failure::NoConnection) => {
                    log_event("SIDECAR_UNAVAILABLE", Some("no connection"));
                    st.reap_dead();
                    st.sidecar = None;
                    last = InferencerError::Unavailable;
                }
                Err(f @ (Failure::Timeout | Failure::Io)) => {
                    // El servidor puede seguir generando: se mata para que la
                    // siguiente petición no encuentre el hueco ocupado.
                    log_event("SIDECAR_KILLED_AFTER", Some(&format!("{f:?}")));
                    st.sidecar = None;
                    return Err(f.into());
                }
                Err(f) => return Err(f.into()),
            }
        }
        Err(last)
    }
}

#[allow(dead_code)]
fn _assert_send(_: HANDLE) {}

//! Parte pura de la configuración del sidecar: argumentos, línea de comandos
//! de Windows, búsqueda del ejecutable y plazo de inactividad.

use std::path::{Path, PathBuf};

pub const IDLE_LIMIT_MS: u64 = 10 * 60 * 1000;
pub const HEALTH_TIMEOUT_SECS: u64 = 180;
pub const REQUEST_TIMEOUT_SECS: u64 = 60;

pub const MIN_CONTEXT: u32 = 2048;
pub const MAX_CONTEXT: u32 = 32768;
pub const MAX_GPU_LAYERS: u32 = 999;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerOptions {
    pub gpu_layers: u32,
    pub context: u32,
    /// Dispositivo para `--device` (p. ej. `Vulkan1`). `None`: el que elija llama.cpp.
    pub device: Option<String>,
}

impl Default for ServerOptions {
    fn default() -> Self {
        ServerOptions {
            gpu_layers: 99,
            context: 4096,
            device: None,
        }
    }
}

impl ServerOptions {
    /// Lee `STEMAL_NGL` y `STEMAL_CTX` con cotas (`ctx` 2048–32768: por
    /// debajo no cabrían el prompt de sistema y la salida; `ngl` 0–999).
    /// Devuelve también un aviso por cada valor descartado, para el diagnóstico.
    pub fn from_env(ngl: Option<&str>, ctx: Option<&str>) -> (Self, Vec<String>) {
        let d = ServerOptions::default();
        let mut warnings = Vec::new();
        let mut parse = |name: &str, raw: Option<&str>, min: i64, max: i64, default: u32| -> u32 {
            let Some(raw) = raw else { return default };
            match raw.trim().parse::<i64>() {
                Ok(v) if (min..=max).contains(&v) => v as u32,
                _ => {
                    warnings.push(format!(
                        "{name} descartado (válido: {min}..={max}); se usa {default}"
                    ));
                    default
                }
            }
        };
        let gpu_layers = parse("STEMAL_NGL", ngl, 0, MAX_GPU_LAYERS as i64, d.gpu_layers);
        let context = parse(
            "STEMAL_CTX",
            ctx,
            MIN_CONTEXT as i64,
            MAX_CONTEXT as i64,
            d.context,
        );
        (
            ServerOptions {
                gpu_layers,
                context,
                device: None,
            },
            warnings,
        )
    }
}

/// Argumentos de `llama-server`. `-np 1` es imprescindible: con varios slots
/// el contexto se reparte y el prompt de ~900 tokens podría no caber.
/// `-np`, `--device`, `--api-key` y `--no-webui` están verificados en el PC
/// del usuario con `b13710`.
pub fn server_args(model: &str, port: u16, api_key: &str, opts: &ServerOptions) -> Vec<String> {
    let s = |v: &str| v.to_string();
    let mut args = vec![
        s("-m"),
        model.to_string(),
        s("-ngl"),
        opts.gpu_layers.to_string(),
        s("-c"),
        opts.context.to_string(),
        s("-np"),
        s("1"),
        s("--host"),
        s("127.0.0.1"),
        s("--port"),
        port.to_string(),
        s("--api-key"),
        api_key.to_string(),
        s("--no-webui"),
    ];
    if let Some(device) = &opts.device {
        args.push(s("--device"));
        args.push(device.clone());
    }
    args
}

// ---------- Elección de GPU por nombre ----------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// Identificador para `--device` (`Vulkan1`).
    pub id: String,
    pub description: String,
    pub total_mib: u64,
}

/// Analiza la salida de `llama-server --list-devices`:
/// líneas `  Vulkan1: NVIDIA GeForce RTX 4060 Laptop GPU (8188 MiB, 7000 MiB free)`.
/// El resto de líneas (registros de ggml, cabeceras) se ignoran. [Inferencia]
/// sobre el formato exacto: se basa en el de llama.cpp y la prueba cubre variantes.
pub fn parse_devices(output: &str) -> Vec<Device> {
    output
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            let (id, rest) = line.split_once(": ")?;
            if id.is_empty() || id.contains(char::is_whitespace) {
                return None;
            }
            let open = rest.rfind(" (")?;
            let (description, mem) = (rest[..open].trim(), rest[open + 2..].strip_suffix(')')?);
            let total = mem.split_once(" MiB")?.0.trim().parse::<u64>().ok()?;
            Some(Device {
                id: id.to_string(),
                description: description.to_string(),
                total_mib: total,
            })
        })
        .collect()
}

const DEDICATED_MARKERS: &[&str] = &[
    "nvidia",
    "geforce",
    "rtx",
    "gtx",
    "quadro",
    "tesla",
    "radeon rx",
    "radeon pro",
    "radeon vii",
    "instinct",
    "intel(r) arc",
    "arc a",
    "arc b",
];
const INTEGRATED_MARKERS: &[&str] = &[
    "intel(r) uhd",
    "intel(r) iris",
    "intel(r) hd",
    "intel(r) graphics",
    "radeon(tm) graphics",
    "radeon graphics",
    "vega",
    "microsoft basic",
    "llvmpipe",
    "software",
];

fn gpu_score(d: &Device) -> u8 {
    let name = d.description.to_lowercase();
    if d.id.to_lowercase().contains("cpu") {
        0
    } else if DEDICATED_MARKERS.iter().any(|m| name.contains(m)) {
        2
    } else if INTEGRATED_MARKERS.iter().any(|m| name.contains(m)) {
        0
    } else {
        1
    }
}

/// La GPU dedicada, elegida por nombre: la integrada se enumera antes y
/// `Vulkan0` no es necesariamente la buena. Entre varias dedicadas, la de más
/// memoria. Sin candidata (solo integradas), `None`: que decida llama.cpp.
pub fn pick_dedicated(devices: &[Device]) -> Option<&Device> {
    devices
        .iter()
        .filter(|d| gpu_score(d) > 0)
        .max_by_key(|d| (gpu_score(d), d.total_mib))
}

/// `STEMAL_DEVICE` manda (valor literal para `--device`; `auto` = la heurística).
pub fn choose_device(env_override: Option<&str>, devices: &[Device]) -> Option<String> {
    match env_override.map(str::trim).filter(|v| !v.is_empty()) {
        Some(v) if !v.eq_ignore_ascii_case("auto") => Some(v.to_string()),
        _ => pick_dedicated(devices).map(|d| d.id.clone()),
    }
}

// ---------- Registro del hijo ----------

/// Últimas líneas del registro del hijo para el diagnóstico, **sin** líneas
/// que puedan llevar texto del usuario (peticiones, prompts, contenido) y con
/// cada línea truncada. [Inferencia] `llama-server` no registra los cuerpos de
/// las peticiones con la verbosidad por defecto; este filtro es la segunda barrera.
pub fn sanitize_log_tail(raw: &str, max_lines: usize) -> Vec<String> {
    const DENY: &[&str] = &[
        "prompt", "content", "message", "role", "text", "input", "\\",
    ];
    let kept: Vec<String> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .filter(|l| {
            let lower = l.to_lowercase();
            !DENY.iter().any(|w| lower.contains(w))
        })
        .map(|l| l.chars().take(200).collect::<String>())
        .collect();
    let skip = kept.len().saturating_sub(max_lines);
    kept.into_iter().skip(skip).collect()
}

/// Lee como mucho los últimos 16 KiB del registro y devuelve su cola saneada.
pub fn read_log_tail(path: &Path, max_lines: usize) -> Vec<String> {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(16 * 1024);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut buf = Vec::new();
    let _ = file.take(16 * 1024).read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    // Si se empezó a mitad del fichero, la primera línea puede estar cortada.
    let text = if start > 0 {
        text.split_once('\n').map(|x| x.1).unwrap_or("")
    } else {
        &text
    };
    sanitize_log_tail(text, max_lines)
}

/// Cita un argumento según las reglas de `CommandLineToArgvW`.
pub fn quote_arg(arg: &str) -> String {
    if !arg.is_empty()
        && !arg
            .chars()
            .any(|c| matches!(c, ' ' | '\t' | '\n' | '\x0b' | '"'))
    {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0usize;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(backslashes));
                backslashes = 0;
                out.push(c);
            }
        }
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

pub fn command_line(exe: &str, args: &[String]) -> String {
    let mut line = quote_arg(exe);
    for a in args {
        line.push(' ');
        line.push_str(&quote_arg(a));
    }
    line
}

/// Orden de búsqueda: variable de entorno, `<exe>\llama\`, y el spike del
/// usuario en `%LOCALAPPDATA%\Stemal-spike\*\llama-server.exe`.
pub fn find_server_exe(
    env_override: Option<&str>,
    exe_dir: Option<&Path>,
    local_app_data: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(p) = env_override.filter(|p| !p.trim().is_empty()) {
        let p = PathBuf::from(p);
        return p.is_file().then_some(p);
    }
    if let Some(dir) = exe_dir {
        let p = dir.join("llama").join("llama-server.exe");
        if p.is_file() {
            return Some(p);
        }
    }
    let spike = local_app_data?.join("Stemal-spike");
    let mut candidates: Vec<PathBuf> = std::fs::read_dir(&spike)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path().join("llama-server.exe"))
        .filter(|p| p.is_file())
        .collect();
    candidates.sort();
    candidates.pop() // la versión de nombre mayor (b13710 > b9000 solo por orden léxico; basta para el spike)
}

pub fn idle_expired(last_used_ms: u64, now_ms: u64) -> bool {
    now_ms.saturating_sub(last_used_ms) >= IDLE_LIMIT_MS
}

/// Milisegundos hasta el próximo cierre por inactividad (para `SetTimer`).
pub fn idle_remaining_ms(last_used_ms: u64, now_ms: u64) -> u64 {
    IDLE_LIMIT_MS
        .saturating_sub(now_ms.saturating_sub(last_used_ms))
        .max(1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_are_local_single_slot_and_keyed() {
        let a = server_args("C:\\m\\x.gguf", 5555, "KEY", &ServerOptions::default());
        let j = a.join(" ");
        assert!(j.contains("-np 1"));
        assert!(j.contains("--host 127.0.0.1"));
        assert!(j.contains("--port 5555"));
        assert!(j.contains("--api-key KEY"));
        assert!(j.contains("--no-webui"));
        assert!(j.contains("-ngl 99") && j.contains("-c 4096"));
        assert!(!j.contains("--device"));
        assert!(!j.contains("--device"));
    }

    #[test]
    fn env_options_are_bounded_and_discards_are_reported() {
        let (o, w) = ServerOptions::from_env(Some("0"), Some("8192"));
        assert_eq!((o.gpu_layers, o.context), (0, 8192));
        assert!(w.is_empty());
        for (ngl, ctx) in [
            ("-1", "4096"),
            ("x", "4096"),
            ("99", "12"),
            ("99", "4294967295"),
            ("1000", "1000000"),
            ("99", "2047"),
        ] {
            let (o, w) = ServerOptions::from_env(Some(ngl), Some(ctx));
            assert_eq!((o.gpu_layers, o.context), (99, 4096), "{ngl} {ctx}");
            assert!(!w.is_empty(), "debe avisar de {ngl} {ctx}");
        }
        let (o, w) = ServerOptions::from_env(Some("-1"), Some("32768"));
        assert_eq!((o.gpu_layers, o.context), (99, 32768));
        assert_eq!(w.len(), 1);
        assert!(w[0].contains("STEMAL_NGL"));
        assert_eq!(
            ServerOptions::from_env(None, None),
            (ServerOptions::default(), vec![])
        );
        assert_eq!(
            ServerOptions::from_env(Some("999"), Some("2048")).0.context,
            2048
        );
    }

    const LIST_DEVICES: &str = "ggml_vulkan: Found 2 Vulkan devices:
ggml_vulkan: 0 = AMD Radeon(TM) Graphics (AMD proprietary driver) | uma: 1 | fp16: 1
ggml_vulkan: 1 = NVIDIA GeForce RTX 4060 Laptop GPU (NVIDIA) | uma: 0 | fp16: 1
Available devices:
  Vulkan0: AMD Radeon(TM) Graphics (15930 MiB, 15800 MiB free)
  Vulkan1: NVIDIA GeForce RTX 4060 Laptop GPU (8188 MiB, 7000 MiB free)
";

    #[test]
    fn parses_list_devices_ignoring_log_noise() {
        let d = parse_devices(LIST_DEVICES);
        assert_eq!(d.len(), 2);
        assert_eq!(
            d[0],
            Device {
                id: "Vulkan0".into(),
                description: "AMD Radeon(TM) Graphics".into(),
                total_mib: 15930
            }
        );
        assert_eq!(d[1].id, "Vulkan1");
        assert_eq!(d[1].description, "NVIDIA GeForce RTX 4060 Laptop GPU");
        assert!(parse_devices("error: unknown argument\n").is_empty());
        assert!(parse_devices("").is_empty());
    }

    #[test]
    fn picks_the_dedicated_gpu_by_name_not_by_index() {
        let d = parse_devices(LIST_DEVICES);
        assert_eq!(
            pick_dedicated(&d).unwrap().id,
            "Vulkan1",
            "la integrada es Vulkan0 y tiene más memoria compartida"
        );
        let mut r = d.clone();
        r.reverse();
        assert_eq!(pick_dedicated(&r).unwrap().id, "Vulkan1");
        assert!(pick_dedicated(&d[..1]).is_none());
        let only_intel =
            parse_devices("  Vulkan0: Intel(R) UHD Graphics (8000 MiB, 7000 MiB free)");
        assert!(pick_dedicated(&only_intel).is_none());
        let two = parse_devices(
            "  Vulkan0: NVIDIA GeForce RTX 3050 (4096 MiB, 4000 MiB free)\n  Vulkan1: AMD Radeon RX 7900 XT (20464 MiB, 20000 MiB free)",
        );
        assert_eq!(pick_dedicated(&two).unwrap().id, "Vulkan1");
        let cuda =
            parse_devices("  CUDA0: NVIDIA GeForce RTX 4060 Laptop GPU (8188 MiB, 7000 MiB free)");
        assert_eq!(pick_dedicated(&cuda).unwrap().id, "CUDA0");
    }

    #[test]
    fn device_override_wins_and_auto_falls_back_to_the_heuristic() {
        let d = parse_devices(LIST_DEVICES);
        assert_eq!(choose_device(None, &d).as_deref(), Some("Vulkan1"));
        assert_eq!(choose_device(Some("auto"), &d).as_deref(), Some("Vulkan1"));
        assert_eq!(choose_device(Some(""), &d).as_deref(), Some("Vulkan1"));
        assert_eq!(
            choose_device(Some("Vulkan0"), &d).as_deref(),
            Some("Vulkan0")
        );
        assert_eq!(choose_device(None, &[]), None);
    }

    #[test]
    fn device_flag_only_present_when_chosen() {
        let mut o = ServerOptions::default();
        assert!(!server_args("m", 1, "k", &o).contains(&"--device".to_string()));
        o.device = Some("Vulkan1".into());
        let a = server_args("m", 1, "k", &o);
        let i = a.iter().position(|x| x == "--device").unwrap();
        assert_eq!(a[i + 1], "Vulkan1");
    }

    #[test]
    fn log_tail_drops_lines_that_could_carry_user_text_and_truncates() {
        let raw = "load_tensors: loading model\nsrv  params_from_: Chat format: content-only\nmain: model loaded\nslot update_slots: prompt = hola mundo\nerror: failed to bind port 8080\n";
        let tail = sanitize_log_tail(raw, 10);
        assert_eq!(
            tail,
            vec![
                "load_tensors: loading model",
                "main: model loaded",
                "error: failed to bind port 8080"
            ]
        );
        let long = format!("x{}", "y".repeat(500));
        assert_eq!(sanitize_log_tail(&long, 5)[0].chars().count(), 200);
        let many: String = (0..50).map(|i| format!("line {i}\n")).collect();
        let t = sanitize_log_tail(&many, 3);
        assert_eq!(t, vec!["line 47", "line 48", "line 49"]);
    }

    #[test]
    fn read_log_tail_reads_only_the_end_of_a_big_file() {
        let path = std::env::temp_dir().join(format!("stemal-tail-{}.log", std::process::id()));
        let big: String = (0..5000).map(|i| format!("linea numero {i}\n")).collect();
        std::fs::write(&path, &big).unwrap();
        let t = read_log_tail(&path, 2);
        assert_eq!(t, vec!["linea numero 4998", "linea numero 4999"]);
        let _ = std::fs::remove_file(&path);
        assert!(read_log_tail(Path::new("/no/existe.log"), 3).is_empty());
    }

    #[test]
    fn quoting_follows_argv_rules() {
        assert_eq!(quote_arg("abc"), "abc");
        assert_eq!(quote_arg(""), "\"\"");
        assert_eq!(
            quote_arg("C:\\Mis modelos\\a.gguf"),
            "\"C:\\Mis modelos\\a.gguf\""
        );
        assert_eq!(quote_arg("a\"b"), "\"a\\\"b\"");
        assert_eq!(quote_arg("dir with space\\"), "\"dir with space\\\\\"");
        assert_eq!(quote_arg("C:\\sin\\espacios\\"), "C:\\sin\\espacios\\");
    }

    #[test]
    fn command_line_quotes_exe_and_args() {
        let l = command_line("C:\\Program Files\\ls.exe", &["-m".into(), "a b".into()]);
        assert_eq!(l, "\"C:\\Program Files\\ls.exe\" -m \"a b\"");
    }

    #[test]
    fn exe_search_order() {
        let t = std::env::temp_dir().join(format!("stemal-sc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        std::fs::create_dir_all(t.join("app").join("llama")).unwrap();
        std::fs::create_dir_all(t.join("lad").join("Stemal-spike").join("b13710")).unwrap();
        let spike = t
            .join("lad")
            .join("Stemal-spike")
            .join("b13710")
            .join("llama-server.exe");
        std::fs::write(&spike, b"").unwrap();
        let lad = t.join("lad");
        let app = t.join("app");
        assert_eq!(
            find_server_exe(None, Some(&app), Some(&lad)),
            Some(spike.clone())
        );
        let own = app.join("llama").join("llama-server.exe");
        std::fs::write(&own, b"").unwrap();
        assert_eq!(
            find_server_exe(None, Some(&app), Some(&lad)),
            Some(own.clone())
        );
        assert_eq!(
            find_server_exe(Some(own.to_str().unwrap()), None, None),
            Some(own)
        );
        assert_eq!(
            find_server_exe(Some("Z:\\no\\existe.exe"), Some(&app), Some(&lad)),
            None
        );
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn idle_logic() {
        assert!(!idle_expired(0, IDLE_LIMIT_MS - 1));
        assert!(idle_expired(0, IDLE_LIMIT_MS));
        assert_eq!(idle_remaining_ms(0, 0), IDLE_LIMIT_MS);
        assert_eq!(idle_remaining_ms(0, IDLE_LIMIT_MS + 5), 1000);
    }
}

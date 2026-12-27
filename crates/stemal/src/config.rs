//! Configuración: mismo fichero, claves y formato JSON que `stemal/config.py`
//! (`%APPDATA%\Stemal\settings.json`), de modo que el primer arranque de la
//! versión Rust hereda los ajustes de la Python.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

pub const DEFAULT_HOTKEY: &str = "ctrl+alt+a";

/// Mutex de instancia única de esta versión y de la Python (`stemal/instance.py`).
/// La versión Rust toma **ambos**: así el Python no puede arrancar a la vez
/// (ve su propio mutex ocupado y avisa, como con una segunda copia suya) y,
/// si el Python ya corre, la Rust avisa y sale en lugar de pelearse por el atajo.
pub const RUST_MUTEX_NAME: &str = "Local\\Stemal.Rust.SingleInstance";
pub const PYTHON_MUTEX_NAME: &str = "Local\\Stemal.SingleInstance";

/// Con `STEMAL_CONFIG_PATH` (otra configuración, otro atajo) las dos versiones
/// pueden convivir para comparar; sin él comparten ajustes y atajo y no.
pub fn exclusive_with_python(config_path_override: bool) -> bool {
    !config_path_override
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub hotkey: String,
    pub model_path: String,
    pub start_with_windows: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            hotkey: DEFAULT_HOTKEY.to_string(),
            model_path: String::new(),
            start_with_windows: true,
        }
    }
}

fn home_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// `%APPDATA%\Stemal\settings.json`. `STEMAL_CONFIG_PATH` permite apuntar a
/// otra copia para probar junto a la versión Python (otro atajo, otro modelo).
pub fn config_path() -> PathBuf {
    if let Some(custom) = std::env::var_os("STEMAL_CONFIG_PATH") {
        return PathBuf::from(custom);
    }
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(home_dir);
    base.join("Stemal").join("settings.json")
}

/// Verdad de Python (`bool(x)`) para un valor JSON.
fn py_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// Resultado de leer el fichero: ajustes, claves desconocidas (se conservan al
/// guardar) y si el fichero existía pero no era un objeto JSON válido.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub settings: Settings,
    pub extra: Map<String, Value>,
    pub corrupt: bool,
}

impl Loaded {
    fn defaults(corrupt: bool) -> Self {
        Loaded {
            settings: Settings::default(),
            extra: Map::new(),
            corrupt,
        }
    }
}

const KNOWN_KEYS: [&str; 3] = ["hotkey", "model_path", "start_with_windows"];

/// Como `load_settings` de Python: un valor no textual en `hotkey`/`model_path`
/// vuelve al valor por defecto (Python haría `str()`; no ocurre con ficheros
/// escritos por Stemal). Un JSON ilegible o que no es un objeto devuelve los
/// valores por defecto marcado como `corrupt`, para no sobrescribirlo sin copia.
pub fn parse_settings(raw: &str) -> Loaded {
    let defaults = Settings::default();
    let value: Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(_) => return Loaded::defaults(true),
    };
    let Value::Object(object) = value else {
        return Loaded::defaults(true);
    };
    let text = |key: &str, default: &str| -> String {
        match object.get(key) {
            Some(Value::String(s)) => s.clone(),
            _ => default.to_string(),
        }
    };
    let settings = Settings {
        hotkey: text("hotkey", &defaults.hotkey),
        model_path: text("model_path", &defaults.model_path),
        start_with_windows: object
            .get("start_with_windows")
            .map(py_truthy)
            .unwrap_or(defaults.start_with_windows),
    };
    let extra = object
        .into_iter()
        .filter(|(k, _)| !KNOWN_KEYS.contains(&k.as_str()))
        .collect();
    Loaded {
        settings,
        extra,
        corrupt: false,
    }
}

pub fn load(path: &Path) -> Loaded {
    match fs::read(path) {
        // Bytes no UTF-8: tampoco es un JSON válido.
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(raw) => parse_settings(&raw),
            Err(_) => Loaded::defaults(true),
        },
        Err(_) => Loaded::defaults(false),
    }
}

/// Mismo contenido que `json.dumps(asdict(settings), ensure_ascii=False, indent=2)`
/// (sin salto de línea final). `serde_json::Map` ordena las claves
/// alfabéticamente, que coincide con el orden de los campos del dataclass;
/// las claves desconocidas se conservan pero también quedan ordenadas
/// alfabéticamente (no se usa `preserve_order` para no añadir dependencias).
pub fn serialize(settings: &Settings, extra: &Map<String, Value>) -> String {
    let mut object = extra.clone();
    object.insert("hotkey".into(), json!(settings.hotkey));
    object.insert("model_path".into(), json!(settings.model_path));
    object.insert(
        "start_with_windows".into(),
        json!(settings.start_with_windows),
    );
    serde_json::to_string_pretty(&Value::Object(object))
        .expect("serializar un objeto JSON no puede fallar")
}

/// Ruta de la copia previa de un fichero ilegible (`settings.json.corrupt`,
/// o `.corrupt.1`, `.corrupt.2`… si ya existía una).
fn corrupt_backup_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "settings.json".into());
    let first = path.with_file_name(format!("{name}.corrupt"));
    if !first.exists() {
        return first;
    }
    (1..1000)
        .map(|i| path.with_file_name(format!("{name}.corrupt.{i}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

/// Escritura atómica (temporal + renombrado). Si el fichero previo estaba
/// corrupto, se copia antes a `*.corrupt`; si la copia falla no se sobrescribe.
pub fn save(path: &Path, loaded: &mut Loaded) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if loaded.corrupt && path.exists() {
        fs::copy(path, corrupt_backup_path(path))?;
        loaded.corrupt = false;
    }
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, serialize(&loaded.settings, &loaded.extra))?;
    fs::rename(&temporary, path)
}

/// Comando para la clave `Run`: ruta absoluta entrecomillada, independiente
/// del directorio de trabajo.
pub fn startup_command(executable: &str) -> String {
    format!("\"{executable}\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("stemal-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn defaults() {
        let s = Settings::default();
        assert_eq!(s.hotkey, "ctrl+alt+a");
        assert!(s.start_with_windows);
        assert_eq!(s.model_path, "");
    }

    #[test]
    fn round_trip() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("settings.json");
        let mut l = Loaded::defaults(false);
        l.settings = Settings {
            hotkey: "ctrl+shift+f8".into(),
            model_path: "C:/models/ñandú.gguf".into(),
            start_with_windows: false,
        };
        save(&path, &mut l).unwrap();
        assert_eq!(load(&path), l);
        let raw = fs::read_to_string(&path).unwrap();
        assert!(raw.contains("ñandú"), "ensure_ascii=False: {raw}");
        assert!(raw.contains("\n  \"hotkey\""), "indent=2: {raw}");
    }

    #[test]
    fn bytes_are_identical_to_python_json_dumps() {
        // Generado con: json.dumps({...}, ensure_ascii=False, indent=2)
        let py_a = "{\n  \"hotkey\": \"ctrl+shift+f8\",\n  \"model_path\": \"C:\\\\models\\\\ñandú \\\"x\\\".gguf\",\n  \"start_with_windows\": false\n}";
        let a = Settings {
            hotkey: "ctrl+shift+f8".into(),
            model_path: "C:\\models\\ñandú \"x\".gguf".into(),
            start_with_windows: false,
        };
        assert_eq!(serialize(&a, &Map::new()), py_a);
        let py_b = "{\n  \"hotkey\": \"ctrl+alt+a\",\n  \"model_path\": \"\",\n  \"start_with_windows\": true\n}";
        assert_eq!(serialize(&Settings::default(), &Map::new()), py_b);
        assert!(
            !py_b.ends_with('\n'),
            "Python no añade salto de línea final"
        );
    }

    #[test]
    fn invalid_json_is_corrupt_and_uses_defaults() {
        for raw in ["{", "[1,2]", "", "null", "\"x\""] {
            let l = parse_settings(raw);
            assert_eq!(l.settings, Settings::default(), "{raw:?}");
            assert!(l.corrupt, "{raw:?}");
        }
    }

    #[test]
    fn missing_file_is_not_corrupt() {
        let l = load(Path::new("/no/existe/settings.json"));
        assert!(!l.corrupt);
        assert_eq!(l.settings, Settings::default());
    }

    #[test]
    fn non_utf8_file_is_corrupt() {
        let dir = temp_dir("nonutf8");
        let path = dir.join("settings.json");
        fs::write(&path, [0xff, 0xfe, 0x7b]).unwrap();
        assert!(load(&path).corrupt);
    }

    #[test]
    fn unknown_keys_survive_a_save() {
        let dir = temp_dir("unknown");
        let path = dir.join("settings.json");
        fs::write(
            &path,
            "{\"zeta\": [1, 2], \"hotkey\": \"ctrl+alt+b\", \"futuro\": {\"a\": true}}",
        )
        .unwrap();
        let mut l = load(&path);
        assert!(!l.corrupt);
        assert_eq!(l.settings.hotkey, "ctrl+alt+b");
        l.settings.start_with_windows = false;
        save(&path, &mut l).unwrap();
        let again: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(again["zeta"], json!([1, 2]));
        assert_eq!(again["futuro"], json!({"a": true}));
        assert_eq!(again["hotkey"], "ctrl+alt+b");
        assert_eq!(again["start_with_windows"], false);
        assert_eq!(load(&path).extra.len(), 2);
    }

    #[test]
    fn corrupt_file_is_backed_up_before_being_overwritten() {
        let dir = temp_dir("corrupt");
        let path = dir.join("settings.json");
        fs::write(&path, "{ esto no es json").unwrap();
        let mut l = load(&path);
        assert!(l.corrupt);
        save(&path, &mut l).unwrap();
        assert_eq!(
            fs::read_to_string(dir.join("settings.json.corrupt")).unwrap(),
            "{ esto no es json"
        );
        assert!(!load(&path).corrupt);
        // Segundo fichero corrupto: no pisa la primera copia.
        fs::write(&path, "{otra").unwrap();
        let mut l2 = load(&path);
        save(&path, &mut l2).unwrap();
        assert_eq!(
            fs::read_to_string(dir.join("settings.json.corrupt")).unwrap(),
            "{ esto no es json"
        );
        assert_eq!(
            fs::read_to_string(dir.join("settings.json.corrupt.1")).unwrap(),
            "{otra"
        );
    }

    #[test]
    fn reads_file_written_by_python() {
        let raw = "{\n  \"hotkey\": \"ctrl+alt+a\",\n  \"model_path\": \"C:\\\\Users\\\\Iván\\\\m.gguf\",\n  \"start_with_windows\": true\n}";
        let l = parse_settings(raw);
        assert_eq!(l.settings.model_path, "C:\\Users\\Iván\\m.gguf");
        assert!(l.settings.start_with_windows);
        assert!(l.extra.is_empty() && !l.corrupt);
    }

    #[test]
    fn missing_keys_use_defaults_and_truthiness_like_python() {
        let s = parse_settings("{\"model_path\": \"x\"}").settings;
        assert_eq!(s.hotkey, "ctrl+alt+a");
        assert!(s.start_with_windows);
        assert!(
            !parse_settings("{\"start_with_windows\": 0}")
                .settings
                .start_with_windows
        );
        assert!(
            !parse_settings("{\"start_with_windows\": \"\"}")
                .settings
                .start_with_windows
        );
        assert!(
            parse_settings("{\"start_with_windows\": \"no\"}")
                .settings
                .start_with_windows
        );
    }

    #[test]
    fn mutex_names_match_the_python_ones_and_are_distinct() {
        // `stemal/instance.py`: _MUTEX_NAME = "Local\\Stemal.SingleInstance"
        assert_eq!(PYTHON_MUTEX_NAME, "Local\\Stemal.SingleInstance");
        assert_ne!(PYTHON_MUTEX_NAME, RUST_MUTEX_NAME);
        assert!(exclusive_with_python(false));
        assert!(!exclusive_with_python(true));
    }

    #[test]
    fn startup_command_is_quoted() {
        assert_eq!(
            startup_command("C:\\Program Files\\Stemal\\stemal.exe"),
            "\"C:\\Program Files\\Stemal\\stemal.exe\""
        );
    }
}

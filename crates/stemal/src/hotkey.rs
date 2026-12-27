//! Análisis y formato del atajo global. Port de `stemal/hotkey.py::parse_hotkey`
//! (sin dependencias de Windows: se prueba en Linux).

pub const MOD_ALT: u32 = 0x0001;
pub const MOD_CONTROL: u32 = 0x0002;
pub const MOD_SHIFT: u32 = 0x0004;
pub const MOD_WIN: u32 = 0x0008;
pub const MOD_NOREPEAT: u32 = 0x4000;

/// Valores del control `msctls_hotkey32` (`HOTKEYF_*`).
const HOTKEYF_SHIFT: u8 = 0x01;
const HOTKEYF_CONTROL: u8 = 0x02;
const HOTKEYF_ALT: u8 = 0x04;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hotkey {
    /// Combinación de `MOD_*` (sin `MOD_NOREPEAT`).
    pub modifiers: u32,
    /// Código de tecla virtual de la tecla principal.
    pub vk: u32,
    /// Forma canónica, p. ej. `ctrl+alt+a`.
    pub canonical: String,
}

const SPECIAL_KEYS: &[(&str, u32)] = &[
    ("space", 0x20),
    ("tab", 0x09),
    ("enter", 0x0D),
    ("return", 0x0D),
    ("esc", 0x1B),
    ("escape", 0x1B),
    ("backspace", 0x08),
    ("delete", 0x2E),
    ("del", 0x2E),
    ("insert", 0x2D),
    ("ins", 0x2D),
    ("home", 0x24),
    ("end", 0x23),
    ("pageup", 0x21),
    ("pgup", 0x21),
    ("pagedown", 0x22),
    ("pgdn", 0x22),
    ("left", 0x25),
    ("up", 0x26),
    ("right", 0x27),
    ("down", 0x28),
];

/// Nombre canónico por tecla virtual para las teclas especiales (el primero
/// de cada grupo de alias de `SPECIAL_KEYS`).
const SPECIAL_CANONICAL: &[(u32, &str)] = &[
    (0x20, "space"),
    (0x09, "tab"),
    (0x0D, "enter"),
    (0x1B, "esc"),
    (0x08, "backspace"),
    (0x2E, "delete"),
    (0x2D, "insert"),
    (0x24, "home"),
    (0x23, "end"),
    (0x21, "pageup"),
    (0x22, "pagedown"),
    (0x25, "left"),
    (0x26, "up"),
    (0x27, "right"),
    (0x28, "down"),
];

fn modifier_flag(name: &str) -> Option<u32> {
    match name {
        "ctrl" | "control" => Some(MOD_CONTROL),
        "alt" => Some(MOD_ALT),
        "shift" => Some(MOD_SHIFT),
        "win" | "windows" => Some(MOD_WIN),
        _ => None,
    }
}

/// `f1`..`f24` → número de función.
fn function_key(key: &str) -> Option<u32> {
    let digits = key.strip_prefix('f')?;
    if digits.is_empty() || digits.len() > 2 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: u32 = digits.parse().ok()?;
    // Python: f(?:[1-9]|1[0-9]|2[0-4]) — sin ceros a la izquierda.
    if digits.starts_with('0') || !(1..=24).contains(&n) {
        return None;
    }
    Some(n)
}

/// Analiza un único acorde Ctrl/Alt/Shift/Win + tecla. Mensajes idénticos a
/// los del Python.
pub fn parse_hotkey(value: &str) -> Result<Hotkey, String> {
    if value.trim().is_empty() {
        return Err("Selecciona una combinación de teclas.".into());
    }
    let parts: Vec<String> = value
        .trim()
        .split('+')
        .map(|p| p.trim().to_lowercase())
        .collect();
    if parts.iter().any(|p| p.is_empty()) {
        return Err("La combinación de teclas no es válida.".into());
    }

    let mut modifiers = 0u32;
    let mut key_parts: Vec<&str> = Vec::new();
    for part in &parts {
        if let Some(flag) = modifier_flag(part) {
            if modifiers & flag != 0 {
                return Err("No repitas modificadores en el atajo.".into());
            }
            modifiers |= flag;
        } else {
            key_parts.push(part);
        }
    }
    if modifiers == 0 {
        return Err("El atajo debe incluir Ctrl, Alt, Shift o Windows.".into());
    }
    // Divergencia deliberada respecto al Python: con solo Shift el atajo
    // interceptaría globalmente la letra mayúscula (`shift+a`).
    if modifiers & (MOD_CONTROL | MOD_ALT | MOD_WIN) == 0 {
        return Err(
            "El atajo debe incluir Ctrl, Alt o Windows (solo Shift interceptaría las mayúsculas)."
                .into(),
        );
    }
    if key_parts.len() != 1 {
        return Err("El atajo debe contener exactamente una tecla principal.".into());
    }

    let key = key_parts[0];
    let mut chars = key.chars();
    let single = match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    };
    let (vk, display_key): (u32, String) =
        if let Some(c) = single.filter(|c| c.is_ascii_alphabetic()) {
            (
                c.to_ascii_uppercase() as u32,
                c.to_ascii_uppercase().to_string(),
            )
        } else if let Some(c) = single.filter(|c| c.is_ascii_digit()) {
            (c as u32, c.to_string())
        } else if let Some(n) = function_key(key) {
            if n == 12 {
                return Err("F12 está reservada por Windows y no se puede utilizar.".into());
            }
            (0x70 + n - 1, key.to_uppercase())
        } else if let Some((_, vk)) = SPECIAL_KEYS.iter().find(|(name, _)| *name == key) {
            (*vk, key.to_uppercase())
        } else {
            return Err(format!("La tecla «{key}» no está admitida."));
        };

    let mut names: Vec<String> = Vec::new();
    if modifiers & MOD_CONTROL != 0 {
        names.push("ctrl".into());
    }
    if modifiers & MOD_ALT != 0 {
        names.push("alt".into());
    }
    if modifiers & MOD_SHIFT != 0 {
        names.push("shift".into());
    }
    if modifiers & MOD_WIN != 0 {
        names.push("win".into());
    }
    names.push(display_key.to_lowercase());
    Ok(Hotkey {
        modifiers,
        vk,
        canonical: names.join("+"),
    })
}

/// Texto para el menú, como el campo de captura del Python: `Ctrl + Alt + A`.
pub fn display_hotkey(canonical: &str) -> String {
    canonical
        .split('+')
        .map(|part| {
            if part.chars().count() == 1 || part.starts_with('f') {
                part.to_uppercase()
            } else {
                let mut cs = part.chars();
                match cs.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + cs.as_str(),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

/// Convierte el valor del control `msctls_hotkey32` (`HKM_GETHOTKEY`: byte
/// bajo = tecla virtual, byte alto = `HOTKEYF_*`) en un atajo validado.
/// El control no puede capturar la tecla Windows.
pub fn from_hotkey_control(vk: u8, mods: u8) -> Result<Hotkey, String> {
    let key = vk_to_key_name(vk as u32)
        .ok_or_else(|| "Esa tecla no se puede usar como atajo.".to_string())?;
    let mut names: Vec<&str> = Vec::new();
    if mods & HOTKEYF_CONTROL != 0 {
        names.push("ctrl");
    }
    if mods & HOTKEYF_ALT != 0 {
        names.push("alt");
    }
    if mods & HOTKEYF_SHIFT != 0 {
        names.push("shift");
    }
    names.push(&key);
    parse_hotkey(&names.join("+"))
}

fn vk_to_key_name(vk: u32) -> Option<String> {
    match vk {
        0x41..=0x5A => Some(((vk as u8) as char).to_ascii_lowercase().to_string()),
        0x30..=0x39 => Some(((vk as u8) as char).to_string()),
        0x70..=0x87 => Some(format!("f{}", vk - 0x70 + 1)),
        _ => SPECIAL_CANONICAL
            .iter()
            .find(|(code, _)| *code == vk)
            .map(|(_, name)| name.to_string()),
    }
}

impl Hotkey {
    /// El control `msctls_hotkey32` no puede representar la tecla Windows.
    pub fn uses_win(&self) -> bool {
        self.modifiers & MOD_WIN != 0
    }
}

/// Valor `HKM_SETHOTKEY` para mostrar el atajo actual en el control.
pub fn to_hotkey_control(hotkey: &Hotkey) -> u16 {
    let mut mods = 0u16;
    if hotkey.modifiers & MOD_CONTROL != 0 {
        mods |= HOTKEYF_CONTROL as u16;
    }
    if hotkey.modifiers & MOD_ALT != 0 {
        mods |= HOTKEYF_ALT as u16;
    }
    if hotkey.modifiers & MOD_SHIFT != 0 {
        mods |= HOTKEYF_SHIFT as u16;
    }
    (mods << 8) | (hotkey.vk as u16 & 0xFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_hotkeys_like_python() {
        for (value, modifiers, vk, canonical) in [
            ("ctrl+alt+a", 0x0003, 0x41, "ctrl+alt+a"),
            ("Ctrl + Shift + F8", 0x0006, 0x77, "ctrl+shift+f8"),
            ("Win+1", 0x0008, 0x31, "win+1"),
            ("alt+pageup", 0x0001, 0x21, "alt+pageup"),
        ] {
            let h = parse_hotkey(value).unwrap();
            assert_eq!(
                (h.modifiers, h.vk, h.canonical.as_str()),
                (modifiers, vk, canonical)
            );
        }
    }

    #[test]
    fn rejects_invalid_hotkeys_like_python() {
        for value in [
            "",
            "a",
            "ctrl",
            "ctrl+a+b",
            "ctrl+ctrl+a",
            "ctrl+f12",
            "ctrl+f25",
            "ctrl+unknown",
        ] {
            assert!(parse_hotkey(value).is_err(), "{value:?} debería fallar");
        }
        assert!(parse_hotkey("ctrl+f01").is_err());
        assert!(parse_hotkey("ctrl+").is_err());
        // Solo Shift: interceptaría las mayúsculas en todas las aplicaciones.
        for v in ["shift+a", "shift+5", "Shift+F5", "shift+space"] {
            assert!(
                parse_hotkey(v).unwrap_err().contains("Ctrl, Alt o Windows"),
                "{v}"
            );
        }
        assert!(parse_hotkey("ctrl+shift+a").is_ok());
        assert!(parse_hotkey("win+shift+a").is_ok());
        assert!(parse_hotkey("ctrl+ñ").is_err());
    }

    #[test]
    fn error_messages_match_python() {
        assert_eq!(
            parse_hotkey("").unwrap_err(),
            "Selecciona una combinación de teclas."
        );
        assert_eq!(
            parse_hotkey("a").unwrap_err(),
            "El atajo debe incluir Ctrl, Alt, Shift o Windows."
        );
        assert_eq!(
            parse_hotkey("ctrl+ctrl+a").unwrap_err(),
            "No repitas modificadores en el atajo."
        );
        assert_eq!(
            parse_hotkey("ctrl+f12").unwrap_err(),
            "F12 está reservada por Windows y no se puede utilizar."
        );
        assert_eq!(
            parse_hotkey("ctrl+zz").unwrap_err(),
            "La tecla «zz» no está admitida."
        );
    }

    #[test]
    fn hotkey_control_round_trip() {
        // Ctrl+Alt+A: HOTKEYF_CONTROL|HOTKEYF_ALT = 0x06, VK 'A'.
        let h = from_hotkey_control(0x41, 0x06).unwrap();
        assert_eq!(h.canonical, "ctrl+alt+a");
        assert_eq!(to_hotkey_control(&h), 0x0641);
        let h = from_hotkey_control(0x77, 0x03).unwrap();
        assert_eq!(h.canonical, "ctrl+shift+f8");
    }

    #[test]
    fn hotkey_control_rejects_missing_modifier_and_unknown_key() {
        assert!(from_hotkey_control(0x41, 0).is_err());
        assert!(from_hotkey_control(0xBA, 0x06).is_err()); // VK_OEM_1
        assert!(from_hotkey_control(0x7B, 0x06).is_err()); // F12
    }

    #[test]
    fn win_is_detected_and_not_representable_in_the_control() {
        let h = parse_hotkey("ctrl+win+a").unwrap();
        assert!(h.uses_win());
        assert!(!parse_hotkey("ctrl+alt+a").unwrap().uses_win());
        // El valor del control pierde Win: por eso el diálogo no puede devolverlo tal cual.
        assert_eq!(
            to_hotkey_control(&h),
            to_hotkey_control(&parse_hotkey("ctrl+a").unwrap())
        );
    }

    #[test]
    fn display_matches_python_popup() {
        assert_eq!(display_hotkey("ctrl+alt+a"), "Ctrl + Alt + A");
        assert_eq!(display_hotkey("ctrl+shift+f8"), "Ctrl + Shift + F8");
        assert_eq!(display_hotkey("alt+pageup"), "Alt + Pageup");
    }
}

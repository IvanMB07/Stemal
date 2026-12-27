//! Inferencia falsa para probar el flujo de portapapeles en un Windows real
//! sin modelo ni servidor (`STEMAL_DEBUG_FAKE_INFERENCE=1`). Colapsa la
//! primera letra duplicada: «Holaa mundo» → «Hola mundo». Pasa por el mismo
//! `correct()` y la misma validación que la inferencia real.

use stemal_core::{Inferencer, InferencerError};

pub struct DebugInferencer;

/// Solo el valor exacto `1` activa el modo de prueba (`0`, vacío o cualquier
/// otro valor lo dejan desactivado).
pub fn is_enabled(value: Option<&str>) -> bool {
    value == Some("1")
}

fn collapse_first_double(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev: Option<char> = None;
    let mut done = false;
    for c in text.chars() {
        if !done && c.is_alphabetic() && prev == Some(c) {
            done = true;
            continue;
        }
        out.push(c);
        prev = Some(c);
    }
    out
}

impl Inferencer for DebugInferencer {
    fn complete(
        &self,
        _system: &str,
        user: &str,
        _max_tokens: usize,
    ) -> Result<String, InferencerError> {
        let inner = user
            .strip_prefix("CONTENT_BEGIN\n")
            .and_then(|u| u.strip_suffix("\nCONTENT_END"))
            .ok_or(InferencerError::InvalidResponse)?;
        Ok(collapse_first_double(inner))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stemal_core::correct;

    #[test]
    fn debug_mode_requires_exactly_one() {
        assert!(is_enabled(Some("1")));
        for v in [
            None,
            Some("0"),
            Some(""),
            Some("true"),
            Some("11"),
            Some(" 1"),
            Some("yes"),
        ] {
            assert!(!is_enabled(v), "{v:?} no debe activar la inferencia falsa");
        }
    }

    #[test]
    fn collapses_first_doubled_letter_through_the_real_pipeline() {
        assert_eq!(
            correct("Holaa mundo", &DebugInferencer).unwrap(),
            "Hola mundo"
        );
        assert_eq!(
            correct("Hola mundo", &DebugInferencer).unwrap(),
            "Hola mundo"
        );
    }

    #[test]
    fn keeps_multiline_text_separators() {
        let out = correct("Primeraa línea\n\nSegunda línea", &DebugInferencer).unwrap();
        assert_eq!(out, "Primera línea\n\nSegunda línea");
    }
}
